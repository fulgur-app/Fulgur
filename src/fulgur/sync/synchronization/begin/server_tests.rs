use super::{InitialSyncOutcome, initial_synchronization, list_pending_share_ids};
use crate::fulgur::sync::share::MAX_PENDING_SHARES_PER_RESPONSE;
use crate::fulgur::sync::share::test_support::{
    CACHED_TOKEN, DEVICE_NAME, SHARE_ID, begin_response, make_http_agent, make_server_profile,
    make_share, make_token_state, share_response, token_response,
};
use crate::fulgur::sync::synchronization::{
    FULGURANT_VERSION_HEADER, RECOMMENDED_FULGURANT_VERSION, SynchronizationError,
};
use crate::test_support::{ReceivedRequest, http_response, serve_requests, serve_responses};
use fulgur_common::api::sync::InitialSynchronizationPayload;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;

/// List the pending shares of a server giving a fixed sequence of answers.
///
/// ### Arguments
/// - `responses`: The raw HTTP responses of the server
///
/// ### Returns
/// - `(Result<Vec<String>, SynchronizationError>, Vec<ReceivedRequest>)`: The
///   announced ids or the failure, and the requests the server received
fn list(
    responses: Vec<String>,
) -> (
    Result<Vec<String>, SynchronizationError>,
    Vec<ReceivedRequest>,
) {
    let (base, server) = serve_responses(responses);
    let result = list_pending_share_ids(
        &make_server_profile(base),
        &make_token_state(),
        &make_http_agent(),
    );
    (result, server.join().expect("server"))
}

#[test]
fn begin_publishes_the_public_key_and_lists_the_pending_shares() {
    let (result, requests) = list(vec![begin_response(&["a", "b"])]);
    assert_eq!(result.expect("share ids"), ["a", "b"]);
    assert!(requests[0].is("POST /api/v2/begin"));
    assert_eq!(
        requests[0].header("authorization"),
        Some(format!("Bearer {CACHED_TOKEN}").as_str())
    );
    let payload: InitialSynchronizationPayload =
        serde_json::from_str(&requests[0].body).expect("payload");
    assert_eq!(payload.public_key, "public-key");
}

#[test]
fn begin_is_retried_with_a_new_token_when_the_cached_one_is_revoked() {
    let (result, requests) = list(vec![
        http_response("401 Unauthorized", &[], ""),
        token_response("minted"),
        begin_response(&["a"]),
    ]);
    assert_eq!(result.expect("share ids"), ["a"]);
    assert!(requests[1].is("POST /api/token"));
    assert!(requests[2].is("POST /api/v2/begin"));
    assert_eq!(requests[2].header("authorization"), Some("Bearer minted"));
}

#[test]
fn begin_refuses_a_server_that_advertises_no_version() {
    let (result, _) = list(vec![http_response(
        "200 OK",
        &[],
        r#"{"device_name":"Laptop","share_ids":[]}"#,
    )]);
    assert!(matches!(
        result,
        Err(SynchronizationError::ServerTooOld { .. })
    ));
}

#[test]
fn begin_refuses_a_malformed_answer_and_too_many_shares() {
    let (malformed, _) = list(vec![http_response(
        "200 OK",
        &[(FULGURANT_VERSION_HEADER, RECOMMENDED_FULGURANT_VERSION)],
        "not json",
    )]);
    assert!(malformed.is_err());
    let (too_many, _) = list(vec![begin_response(
        &["a"; MAX_PENDING_SHARES_PER_RESPONSE + 1],
    )]);
    assert!(matches!(
        too_many,
        Err(SynchronizationError::InvalidResponse(_))
    ));
}

#[test]
fn the_initial_synchronization_downloads_only_the_shares_it_can_claim() {
    // Shares are downloaded in parallel, so the answers depend on the request.
    let (base, server) = serve_requests(4, |request| {
        if request.is("POST /api/v2/begin") {
            begin_response(&[SHARE_ID, "claimed", "unavailable", "mismatched"])
        } else if request.is(&format!("GET /api/v2/shares/{SHARE_ID}")) {
            share_response(&make_share(SHARE_ID))
        } else if request.is("GET /api/v2/shares/mismatched") {
            share_response(&make_share("another-share"))
        } else {
            http_response("503 Service Unavailable", &[], "")
        }
    });
    let claimed = Arc::new(Mutex::new(HashSet::from(["claimed".to_string()])));

    let InitialSyncOutcome {
        begin,
        min_fulgur_version,
        fulgurant_version,
    } = initial_synchronization(
        &make_server_profile(base),
        &make_token_state(),
        &make_http_agent(),
        &claimed,
    )
    .expect("initial synchronization");

    let requests = server.join().expect("server");
    assert!(
        !requests
            .iter()
            .any(|request| request.is("GET /api/v2/shares/claimed"))
    );
    assert_eq!(begin.device_name, DEVICE_NAME);
    assert_eq!(begin.max_file_size_bytes, Some(1024));
    assert_eq!(min_fulgur_version.as_deref(), Some("0.9.0"));
    assert_eq!(
        fulgurant_version.as_deref(),
        Some(RECOMMENDED_FULGURANT_VERSION)
    );
    assert_eq!(begin.announced_share_ids.len(), 4);
    assert_eq!(begin.shares.len(), 1);
    assert_eq!(begin.shares[0].id, SHARE_ID);
    assert!(matches!(
        begin.rejected_shares.as_slice(),
        [SynchronizationError::InvalidResponse(_)]
    ));
    let claimed = claimed.lock();
    assert!(claimed.contains(SHARE_ID));
    assert!(claimed.contains("mismatched"));
    assert!(
        !claimed.contains("unavailable"),
        "a share that failed for a passing reason must be fetched again later"
    );
}
