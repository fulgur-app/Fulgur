use super::{
    InitialSyncReport, InitialSyncStage, SseAgents, SseEvent, SseShareState, connect_sse,
    connect_sse_after_initial_sync,
};
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share::test_support::{
    CACHED_TOKEN, DEVICE_NAME, SHARE_ID, begin_response, make_http_agent, make_server_profile,
    make_share, make_sync_state, share_response, token_response,
};
use crate::fulgur::sync::synchronization::{
    FULGURANT_VERSION_HEADER, RECOMMENDED_FULGURANT_VERSION, SynchronizationStatus,
};
use crate::fulgur::utils::worker::Worker;
use crate::test_support::{ReceivedRequest, http_response, serve_responses};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Longest wait for an event of the worker.
const EVENT_TIMEOUT: Duration = Duration::from_secs(10);

/// An SSE worker running against a scripted server.
struct RunningWorker {
    /// Owns the worker thread, stopped when the test ends.
    _worker: Worker,
    /// The sync state the worker publishes to.
    sync_state: Arc<SyncState>,
    /// The events sent to the UI thread.
    events: UnboundedReceiver<SseEvent>,
    /// Yields the requests once every scripted response is served.
    server: Option<JoinHandle<Vec<ReceivedRequest>>>,
}

impl RunningWorker {
    /// Wait until every scripted response is served.
    ///
    /// ### Returns
    /// - `Vec<ReceivedRequest>`: The requests, in the order they were received
    fn requests(&mut self) -> Vec<ReceivedRequest> {
        let server = self.server.take().expect("requests are read once");
        server.join().expect("server")
    }

    /// Collect the events up to the first one that matches.
    ///
    /// ### Arguments
    /// - `is_last`: Tells whether an event is the awaited one
    ///
    /// ### Returns
    /// - `Vec<SseEvent>`: The events received, the awaited one last
    ///
    /// ### Panics
    /// - Panics if no matching event comes within `EVENT_TIMEOUT`.
    fn events_until(&mut self, is_last: impl Fn(&SseEvent) -> bool) -> Vec<SseEvent> {
        let deadline = Instant::now() + EVENT_TIMEOUT;
        let mut received = Vec::new();
        while Instant::now() < deadline {
            let Ok(event) = self.events.try_recv() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            let found = is_last(&event);
            received.push(event);
            if found {
                return received;
            }
        }
        panic!("the awaited event never came, received: {received:?}");
    }
}

/// Build the answer to `GET /api/sse`: a stream that ends after its last event.
///
/// ### Arguments
/// - `stream`: The raw content of the stream
///
/// ### Returns
/// - `String`: The raw HTTP response
fn sse_response(stream: &str) -> String {
    http_response(
        "200 OK",
        &[
            ("Content-Type", "text/event-stream"),
            (FULGURANT_VERSION_HEADER, RECOMMENDED_FULGURANT_VERSION),
        ],
        stream,
    )
}

/// Start an SSE worker with a cached token against a scripted server.
///
/// ### Arguments
/// - `responses`: The raw HTTP responses of the server, in request order
/// - `first_attempt_tx`: Receives the outcome of an initial synchronization;
///   `None` opens the stream without one
///
/// ### Returns
/// - `RunningWorker`: The worker and what it publishes to
fn start_worker(
    responses: Vec<String>,
    first_attempt_tx: Option<mpsc::Sender<InitialSyncReport>>,
) -> RunningWorker {
    let (base, server) = serve_responses(responses);
    let profile = make_server_profile(base);
    let sync_state = Arc::new(make_sync_state());
    *sync_state.connection_status.lock() = SynchronizationStatus::Connecting;
    sync_state
        .token_state
        .inject_token_for_test(CACHED_TOKEN.to_string(), Duration::from_hours(1));
    let agents = SseAgents {
        rest: Arc::new(make_http_agent()),
        stream: Arc::new(make_http_agent()),
    };
    let worker = Worker::new("test-sse", Duration::from_secs(5));
    let (event_tx, events) = unbounded();
    if first_attempt_tx.is_some() {
        let stage = InitialSyncStage {
            sync_state: Arc::clone(&sync_state),
            first_attempt_tx,
        };
        connect_sse_after_initial_sync(&profile, event_tx, &worker.hooks(), &agents, stage)
    } else {
        connect_sse(
            &profile,
            event_tx,
            &worker.hooks(),
            Arc::clone(&sync_state.connection_status),
            &sync_state.token_state,
            &agents,
            &SseShareState::from_sync_state(&sync_state),
        )
    }
    .expect("start the worker");
    RunningWorker {
        _worker: worker,
        sync_state,
        events,
        server: Some(server),
    }
}

#[test]
fn a_stream_delivers_its_events_and_downloads_the_announced_share() {
    let stream = format!(
        "event: heartbeat\ndata: {{\"timestamp\":\"now\"}}\n\n\
         event: share_available\r\ndata: {{\"share_id\":\"{SHARE_ID}\"}}\r\n\r\n"
    );
    let mut worker = start_worker(
        vec![
            sse_response(&stream),
            begin_response(&[]),
            share_response(&make_share(SHARE_ID)),
        ],
        None,
    );

    let events = worker.events_until(|event| matches!(event, SseEvent::ShareAvailable(_)));
    assert!(matches!(
        events.as_slice(),
        [
            SseEvent::ConnectionStatusChanged,
            SseEvent::Heartbeat { timestamp },
            SseEvent::ShareAvailable(notification),
        ] if timestamp == "now" && notification.share_id == SHARE_ID
    ));
    let state = &worker.sync_state;
    assert!(state.connection_status.lock().is_connected());
    assert_eq!(
        state.server_version.lock().as_deref(),
        Some(RECOMMENDED_FULGURANT_VERSION)
    );
    assert_eq!(state.pending_shared_files.lock()[0].id, SHARE_ID);
    assert!(state.pending_ack_share_ids.lock().contains(SHARE_ID));

    let requests = worker.requests();
    assert!(requests[0].is("GET /api/sse"));
    assert_eq!(requests[0].header("accept"), Some("text/event-stream"));
    assert_eq!(
        requests[0].header("authorization"),
        Some(format!("Bearer {CACHED_TOKEN}").as_str())
    );
}

#[test]
fn a_stream_that_ends_is_reopened_and_catches_up_on_missed_shares() {
    let mut worker = start_worker(
        vec![
            sse_response(""),
            begin_response(&[]),
            sse_response(""),
            begin_response(&[SHARE_ID]),
            share_response(&make_share(SHARE_ID)),
        ],
        None,
    );

    let events = worker.events_until(|event| matches!(event, SseEvent::ShareQueueChanged));
    assert!(
        matches!(
            events.as_slice(),
            [
                SseEvent::ConnectionStatusChanged,
                SseEvent::ShareQueueChanged
            ]
        ),
        "a short interruption must stay invisible, received: {events:?}"
    );
    assert_eq!(
        worker.sync_state.pending_shared_files.lock()[0].id,
        SHARE_ID
    );
    assert!(worker.requests()[2].is("GET /api/sse"));
}

#[test]
fn a_stream_refused_for_a_revoked_token_is_opened_with_a_new_one() {
    let mut worker = start_worker(
        vec![
            http_response("401 Unauthorized", &[], ""),
            token_response("minted"),
            sse_response(""),
            begin_response(&[]),
        ],
        None,
    );

    let events = worker.events_until(|event| matches!(event, SseEvent::ConnectionStatusChanged));
    assert!(matches!(events[0], SseEvent::Error(_)));
    assert!(worker.sync_state.connection_status.lock().is_connected());
    let requests = worker.requests();
    assert!(requests[1].is("POST /api/token"));
    assert!(requests[2].is("GET /api/sse"));
    assert_eq!(requests[2].header("authorization"), Some("Bearer minted"));
}

#[test]
fn a_busy_slot_is_retried_without_reporting_an_error() {
    let mut worker = start_worker(
        vec![
            http_response("429 Too Many Requests", &[], ""),
            sse_response(""),
            begin_response(&[]),
        ],
        None,
    );

    let events = worker.events_until(|event| matches!(event, SseEvent::ConnectionStatusChanged));
    assert_eq!(events.len(), 1, "received: {events:?}");
    assert!(worker.sync_state.connection_status.lock().is_connected());
    let requests = worker.requests();
    assert_eq!(
        requests[1].header("authorization"),
        requests[0].header("authorization"),
        "a busy slot says nothing about the token"
    );
}

#[test]
fn a_server_without_a_version_is_not_reported_as_connected() {
    let mut worker = start_worker(vec![http_response("200 OK", &[], "")], None);
    worker.events_until(|event| matches!(event, SseEvent::Error(_)));
    assert!(!worker.sync_state.connection_status.lock().is_connected());
}

#[test]
fn the_initial_synchronization_completes_before_the_stream_opens() {
    let (report_tx, report_rx) = mpsc::channel();
    let mut worker = start_worker(
        vec![
            begin_response(&[SHARE_ID]),
            share_response(&make_share(SHARE_ID)),
            sse_response(""),
            begin_response(&[SHARE_ID]),
        ],
        Some(report_tx),
    );

    let report = report_rx.recv_timeout(EVENT_TIMEOUT).expect("report");
    assert!(matches!(
        report,
        InitialSyncReport::Synced { device_name, .. } if device_name == DEVICE_NAME
    ));
    let requests = worker.requests();
    assert!(requests[0].is("POST /api/v2/begin"));
    assert!(requests[2].is("GET /api/sse"));
    assert_eq!(
        worker.sync_state.pending_shared_files.lock().len(),
        1,
        "the catch-up must not download the share again"
    );
}
