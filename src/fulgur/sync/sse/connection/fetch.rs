use crate::fulgur::{
    settings::ServerProfile,
    shared_state::AppNotification,
    sync::{
        access_token::TokenStateManager,
        share::{
            ClaimedFetch, failing_share_notification, fetch_share_by_id, fetch_unclaimed_share,
            rejected_share_notification,
        },
        synchronization::list_pending_share_ids,
    },
};
use fulgur_common::api::shares::SharedFileResponse;
use futures::channel::mpsc::UnboundedSender;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{Arc, atomic::Ordering};

use super::{SseEvent, SseShareState};

/// Failed downloads of the same share after which the user is told about it.
const DOWNLOAD_FAILURES_BEFORE_NOTICE: u32 = 3;

/// Count a failed share download and decide whether to tell the user.
///
/// ### Arguments
/// - `failures`: The profile's failed downloads per share id
/// - `share_id`: The share whose download failed
///
/// ### Returns
/// - `true`: The share just reached `DOWNLOAD_FAILURES_BEFORE_NOTICE` failures
/// - `false`: It failed fewer times, or the user was already told
fn should_report_download_failure(failures: &Mutex<HashMap<String, u32>>, share_id: &str) -> bool {
    let mut failures = failures.lock();
    let count = failures.entry(share_id.to_owned()).or_default();
    *count = count.saturating_add(1);
    *count == DOWNLOAD_FAILURES_BEFORE_NOTICE
}

/// Send a notification about a share download to the user.
///
/// ### Arguments
/// - `share_state`: The per-profile state holding the notification channel
/// - `notification`: The notification to deliver
fn notify_user(share_state: &SseShareState, notification: AppNotification) {
    if share_state
        .notification_tx
        .unbounded_send(notification)
        .is_err()
    {
        log::warn!("Notification channel closed, dropping share download notification");
    }
}

/// Wake the UI-thread share delivery when shares are waiting to be decrypted.
///
/// ### Arguments
/// - `pending_shared_files`: The profile's queue of shares awaiting decryption.
/// - `event_tx`: Channel to the profile's UI-thread event consumer.
pub(super) fn signal_queued_shares(
    pending_shared_files: &Mutex<Vec<SharedFileResponse>>,
    event_tx: &UnboundedSender<SseEvent>,
) {
    if pending_shared_files.lock().is_empty() {
        return;
    }
    if event_tx
        .unbounded_send(SseEvent::ShareQueueChanged)
        .is_err()
    {
        log::debug!("SSE event channel closed, queued shares not signaled");
    }
}

/// Decide whether a fetched share's encrypted payload is too large to queue,
/// based on the server-advertised max file size.
///
/// ### Arguments
/// - `content_len`: The encrypted payload length of the fetched share.
/// - `server_max_file_size`: The server-advertised max file size, or `u64::MAX`.
///
/// ### Returns
/// - `true`: The payload exceeds twice the server limit and should be dropped.
/// - `false`: The payload is within bounds, or the server advertises no limit.
fn share_payload_exceeds_limit(content_len: usize, server_max_file_size: u64) -> bool {
    server_max_file_size != u64::MAX && content_len as u64 > server_max_file_size.saturating_mul(2)
}

/// Fetch a single share by id via the read/ack flow into the shared queue.
///
/// ### Arguments
/// - `profile`: The server profile to fetch from
/// - `token_state`: Arc to the per-profile token state manager
/// - `http_agent`: Shared HTTP agent for connection pooling
/// - `share_state`: Per-profile queue, ack set, and server-advertised max file size
/// - `share_id`: The id announced by the doorbell event
pub(super) fn fetch_single_share_into(
    profile: &ServerProfile,
    token_state: &Arc<TokenStateManager>,
    http_agent: &Arc<ureq::Agent>,
    share_state: &SseShareState,
    share_id: &str,
) {
    let server_max_file_size = share_state.max_file_size_bytes.load(Ordering::Acquire);
    match fetch_unclaimed_share(&share_state.pending_ack_share_ids, share_id, || {
        fetch_share_by_id(
            profile,
            token_state,
            http_agent,
            share_id,
            server_max_file_size,
        )
    }) {
        ClaimedFetch::AlreadyClaimed => {
            log::debug!("Fetch (doorbell): share id {share_id} already claimed, skipping");
        }
        ClaimedFetch::Fetched(share) => {
            share_state.share_download_failures.lock().remove(share_id);
            if share_payload_exceeds_limit(share.content.len(), server_max_file_size) {
                log::warn!(
                    "Dropping shared file '{}' from device {}: encrypted payload ({} bytes) exceeds 2x the server max ({} bytes)",
                    share.file_name,
                    share.source_device_id,
                    share.content.len(),
                    server_max_file_size
                );
                return;
            }
            share_state.pending_shared_files.lock().push(share);
            log::info!("Fetch (doorbell): queued share id {share_id}, pending ack");
        }
        ClaimedFetch::Failed(e) => {
            log::warn!("Fetch (doorbell) for id {share_id} failed: {e}");
            if should_report_download_failure(&share_state.share_download_failures, share_id) {
                notify_user(
                    share_state,
                    failing_share_notification(&profile.name, DOWNLOAD_FAILURES_BEFORE_NOTICE, &e),
                );
            }
        }
        ClaimedFetch::Rejected(e) => {
            log::warn!("Fetch (doorbell) for id {share_id} rejected, not retrying: {e}");
            share_state.share_download_failures.lock().remove(share_id);
            notify_user(share_state, rejected_share_notification(&profile.name, &e));
        }
    }
}

/// Catch up on pending shares after an SSE reconnect.
///
/// ### Description
/// The server does not replay doorbell events for shares that arrived while the
/// connection was down, so the catch-up enumerates the device's pending share
/// ids with the non-consuming `POST /api/v2/begin` (Fulgurant exposes no
/// standalone listing endpoint) and routes each through
/// `fetch_single_share_into`, which claims each id before downloading it so
/// shares already queued, awaiting acknowledgement, or quarantined are skipped.
///
/// ### Arguments
/// - `profile`: The server profile to fetch from
/// - `token_state`: Arc to the per-profile token state manager
/// - `http_agent`: Shared HTTP agent for connection pooling
/// - `share_state`: Per-profile queue, ack set, and server-advertised max file size
pub(super) fn fetch_pending_shares_into(
    profile: &ServerProfile,
    token_state: &Arc<TokenStateManager>,
    http_agent: &Arc<ureq::Agent>,
    share_state: &SseShareState,
) {
    match list_pending_share_ids(profile, token_state, http_agent) {
        Ok(share_ids) => {
            share_state
                .share_download_failures
                .lock()
                .retain(|id, _| share_ids.contains(id));
            if share_ids.is_empty() {
                log::debug!("Fetch (reconnect): no pending shares");
                return;
            }
            let count = share_ids.len();
            for share_id in &share_ids {
                fetch_single_share_into(profile, token_state, http_agent, share_state, share_id);
            }
            log::info!("Fetch (reconnect): processed {count} pending share id(s)");
        }
        Err(e) => {
            log::warn!("Fetch (reconnect) failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DOWNLOAD_FAILURES_BEFORE_NOTICE, SseEvent, SseShareState, fetch_single_share_into,
        share_payload_exceeds_limit, signal_queued_shares,
    };
    use crate::fulgur::sync::share::test_support::{
        SHARE_ID, make_http_agent, make_server_profile, make_share, make_sync_state,
        make_token_state, share_response,
    };
    use crate::test_support::{http_response, serve_responses};
    use futures::channel::mpsc::unbounded;
    use parking_lot::Mutex;
    use std::sync::{Arc, atomic::Ordering};

    /// Ring the doorbell for a share whose encrypted payload has a given size.
    ///
    /// ### Arguments
    /// - `payload_len`: The length of the encrypted payload the server sends
    /// - `server_max_file_size`: The limit the server advertised
    ///
    /// ### Returns
    /// - `(SseShareState, usize)`: The share queues after the fetch, and the
    ///   number of notifications sent to the user
    fn ring_doorbell(payload_len: usize, server_max_file_size: u64) -> (SseShareState, usize) {
        let mut share = make_share(SHARE_ID);
        share.content = "a".repeat(payload_len);
        let (base, server) = serve_responses(vec![share_response(&share)]);
        let (notification_tx, mut notification_rx) = unbounded();
        let mut share_state = SseShareState::from_sync_state(&make_sync_state());
        share_state.notification_tx = notification_tx;
        share_state
            .max_file_size_bytes
            .store(server_max_file_size, Ordering::Release);
        fetch_single_share_into(
            &make_server_profile(base),
            &make_token_state(),
            &Arc::new(make_http_agent()),
            &share_state,
            SHARE_ID,
        );
        server.join().expect("server");
        let notifications = std::iter::from_fn(|| notification_rx.try_recv().ok()).count();
        (share_state, notifications)
    }

    #[test]
    fn a_doorbell_queues_the_share_and_claims_it() {
        let (share_state, notifications) = ring_doorbell(10, 1024);
        assert_eq!(share_state.pending_shared_files.lock()[0].id, SHARE_ID);
        assert!(share_state.pending_ack_share_ids.lock().contains(SHARE_ID));
        assert_eq!(notifications, 0);
    }

    #[test]
    fn a_doorbell_for_a_payload_above_twice_the_limit_queues_nothing() {
        let (share_state, _) = ring_doorbell(2 * 1024 + 1, 1024);
        assert!(share_state.pending_shared_files.lock().is_empty());
        assert!(share_state.pending_ack_share_ids.lock().contains(SHARE_ID));
    }

    #[test]
    fn a_doorbell_for_a_response_over_the_download_cap_is_reported_once() {
        let (share_state, notifications) = ring_doorbell(8 * 1024, 1024);
        assert!(share_state.pending_shared_files.lock().is_empty());
        assert!(
            share_state.pending_ack_share_ids.lock().contains(SHARE_ID),
            "a rejected share must never be downloaded again"
        );
        assert_eq!(notifications, 1);
    }

    #[test]
    fn a_share_that_keeps_failing_is_reported_once_and_still_retried() {
        let attempts = DOWNLOAD_FAILURES_BEFORE_NOTICE + 2;
        let mut responses =
            vec![http_response("503 Service Unavailable", &[], ""); attempts as usize];
        responses.push(share_response(&make_share(SHARE_ID)));
        let (base, server) = serve_responses(responses);
        let (notification_tx, mut notification_rx) = unbounded();
        let mut share_state = SseShareState::from_sync_state(&make_sync_state());
        share_state.notification_tx = notification_tx;
        let profile = make_server_profile(base);
        let token_state = make_token_state();
        let http_agent = Arc::new(make_http_agent());
        let ring =
            || fetch_single_share_into(&profile, &token_state, &http_agent, &share_state, SHARE_ID);

        let mut notified_at = Vec::new();
        for attempt in 1..=attempts {
            ring();
            if notification_rx.try_recv().is_ok() {
                notified_at.push(attempt);
            }
        }
        ring();

        server.join().expect("server");
        assert_eq!(notified_at, [DOWNLOAD_FAILURES_BEFORE_NOTICE]);
        assert_eq!(share_state.pending_shared_files.lock().len(), 1);
        assert!(share_state.share_download_failures.lock().is_empty());
    }

    #[test]
    fn queued_shares_wake_the_share_delivery() {
        let pending = Mutex::new(vec![make_share("caught-up")]);
        let (event_tx, mut event_rx) = unbounded();
        signal_queued_shares(&pending, &event_tx);
        assert!(matches!(
            event_rx.try_recv(),
            Ok(SseEvent::ShareQueueChanged)
        ));
    }

    #[test]
    fn an_empty_queue_sends_no_wake() {
        let pending = Mutex::new(Vec::new());
        let (event_tx, mut event_rx) = unbounded();
        signal_queued_shares(&pending, &event_tx);
        assert!(event_rx.try_recv().is_err(), "no event may be queued");
    }

    #[test]
    fn unlimited_server_never_drops() {
        assert!(!share_payload_exceeds_limit(usize::MAX, u64::MAX));
    }

    #[test]
    fn payload_within_twice_the_limit_is_kept() {
        let server_max = 1024;
        assert!(!share_payload_exceeds_limit(2 * 1024, server_max));
    }

    #[test]
    fn payload_above_twice_the_limit_is_dropped() {
        let server_max = 1024;
        assert!(share_payload_exceeds_limit(2 * 1024 + 1, server_max));
    }
}
