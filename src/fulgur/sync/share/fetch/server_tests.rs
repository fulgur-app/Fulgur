use super::{acknowledge_share_download, fetch_share_by_id};
use crate::fulgur::sync::share::test_support::{
    CACHED_TOKEN, SHARE_ID, make_http_agent, make_server_profile, make_share, make_token_state,
    share_response,
};
use crate::fulgur::sync::synchronization::{
    SynchronizationError, max_http_single_share_response_bytes,
};
use crate::fulgur::utils::http_agent::new_http_agent;
use crate::test_support::{ReceivedRequest, http_response, serve_responses, serve_slowly};
use fulgur_common::api::shares::SharedFileResponse;
use std::time::Duration;

/// Fetch `SHARE_ID` from a server giving one answer.
///
/// ### Arguments
/// - `response`: The raw HTTP response of the server
/// - `server_max_file_size`: The limit the server advertised
///
/// ### Returns
/// - `(Result<SharedFileResponse, SynchronizationError>, ReceivedRequest)`: The
///   outcome of the fetch, and the request the server received
fn fetch(
    response: String,
    server_max_file_size: u64,
) -> (
    Result<SharedFileResponse, SynchronizationError>,
    ReceivedRequest,
) {
    let (base, server) = serve_responses(vec![response]);
    let result = fetch_share_by_id(
        &make_server_profile(base),
        &make_token_state(),
        &make_http_agent(),
        SHARE_ID,
        server_max_file_size,
    );
    (result, server.join().expect("server").remove(0))
}

/// Acknowledge `SHARE_ID` to a server giving one answer.
///
/// ### Arguments
/// - `status`: The status line of the answer
///
/// ### Returns
/// - `Ok(())`: The share counts as acknowledged
/// - `Err(SynchronizationError)`: The acknowledgement failed
fn acknowledge(status: &str) -> Result<(), SynchronizationError> {
    let (base, server) = serve_responses(vec![http_response(status, &[], "")]);
    let result = acknowledge_share_download(
        &make_server_profile(base),
        &make_token_state(),
        &make_http_agent(),
        SHARE_ID,
    );
    server.join().expect("server");
    result
}

#[test]
fn a_fetched_share_keeps_its_content_and_loses_its_path() {
    let mut sent = make_share(SHARE_ID);
    sent.file_name = "../../.ssh/config".to_string();
    sent.content = "encrypted".to_string();
    let (result, request) = fetch(share_response(&sent), u64::MAX);
    let share = result.expect("share");
    assert_eq!(share.content, "encrypted");
    assert_eq!(share.file_name, "config");
    assert!(request.is(&format!("GET /api/v2/shares/{SHARE_ID}")));
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {CACHED_TOKEN}").as_str())
    );
}

#[test]
fn a_share_slower_than_the_agent_timeout_is_still_downloaded() {
    let agent_timeout = Duration::from_millis(500);
    let mut sent = make_share(SHARE_ID);
    sent.content = "a".repeat(64 * 1024);
    let (base, server) = serve_slowly(share_response(&sent), 6, agent_timeout / 2);
    let result = fetch_share_by_id(
        &make_server_profile(base),
        &make_token_state(),
        &new_http_agent(None, Some(agent_timeout)),
        SHARE_ID,
        u64::MAX,
    );
    assert_eq!(result.expect("share").content, sent.content);
    server.join().expect("server");
}

#[test]
fn a_share_answered_under_another_id_is_refused() {
    let (result, _) = fetch(share_response(&make_share("another-share")), u64::MAX);
    assert!(matches!(
        result,
        Err(SynchronizationError::InvalidResponse(_))
    ));
}

#[test]
fn a_share_over_the_download_cap_is_refused() {
    let server_max_file_size = 1024;
    let cap = max_http_single_share_response_bytes(server_max_file_size);
    let mut sent = make_share(SHARE_ID);
    sent.content = "a".repeat(usize::try_from(cap).expect("small cap"));
    let (result, _) = fetch(share_response(&sent), server_max_file_size);
    assert!(matches!(
        result,
        Err(SynchronizationError::ShareTooLarge { limit_bytes }) if limit_bytes == cap
    ));
}

#[test]
fn a_share_that_is_gone_is_reported_as_a_server_error() {
    let (result, _) = fetch(http_response("404 Not Found", &[], ""), u64::MAX);
    assert!(matches!(
        result,
        Err(SynchronizationError::ServerError(404))
    ));
}

#[test]
fn a_share_the_server_no_longer_has_counts_as_acknowledged() {
    assert!(acknowledge("204 No Content").is_ok());
    assert!(acknowledge("404 Not Found").is_ok());
}

#[test]
fn a_server_failure_does_not_count_as_acknowledged() {
    assert!(matches!(
        acknowledge("500 Internal Server Error"),
        Err(SynchronizationError::ServerError(500))
    ));
}
