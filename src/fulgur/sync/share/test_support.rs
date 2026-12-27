use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::access_token::TokenStateManager;
use crate::fulgur::sync::share::ShareAckLedger;
use crate::fulgur::sync::synchronization::{
    FULGURANT_VERSION_HEADER, RECOMMENDED_FULGURANT_VERSION, SynchronizationStatus,
};
use crate::fulgur::utils::crypto_helper::save_device_api_key_to_keychain;
use crate::fulgur::utils::http_agent::new_http_agent;
use crate::test_support::http_response;
use fulgur_common::api::shares::SharedFileResponse;
use fulgur_common::api::sync::{AccessTokenResponse, BeginV2Response};
use futures::channel::mpsc::unbounded;
use std::sync::Arc;
use std::time::Duration;

/// A share id the client accepts in request URLs.
pub(in crate::fulgur::sync) const SHARE_ID: &str = "6f1c2b9e-3d4a-4c5b-8e7f-0a1b2c3d4e5f";

/// The token held by the cache of `make_token_state`.
pub(in crate::fulgur::sync) const CACHED_TOKEN: &str = "cached-token";

/// The device key stored for the profiles of `make_server_profile`.
pub(in crate::fulgur::sync) const DEVICE_KEY: &str = "stored-device-key";

/// The email of the profiles of `make_server_profile`.
pub(in crate::fulgur::sync) const EMAIL: &str = "user@example.com";

/// The device name announced by `begin_response`.
pub(in crate::fulgur::sync) const DEVICE_NAME: &str = "Laptop";

/// Build a connected sync state with an empty ack ledger and a notification channel
/// that has no receiver.
///
/// ### Returns
/// - `SyncState`: A fresh state for a test to seed.
pub(in crate::fulgur::sync) fn make_sync_state() -> SyncState {
    let (notification_tx, _notification_rx) = unbounded();
    SyncState::new(
        SynchronizationStatus::Connected,
        notification_tx,
        Arc::new(ShareAckLedger::default()),
    )
}

/// Build an HTTP agent for a server running inside the test.
///
/// ### Returns
/// - `ureq::Agent`: An agent that gives up instead of hanging the test
pub(in crate::fulgur::sync) fn make_http_agent() -> ureq::Agent {
    new_http_agent(None, Some(Duration::from_secs(5)))
}

/// Build a fully configured profile, its device key saved in the test keychain.
///
/// ### Arguments
/// - `server_url`: The base URL of the test server
///
/// ### Returns
/// - `ServerProfile`: A profile able to mint tokens and synchronize
pub(in crate::fulgur::sync) fn make_server_profile(server_url: String) -> ServerProfile {
    let mut profile = ServerProfile::new("Server");
    profile.server_url = Some(server_url);
    profile.email = Some(EMAIL.to_string());
    profile.public_key = Some("public-key".to_string());
    save_device_api_key_to_keychain(&profile.id, Some(DEVICE_KEY)).expect("save the device key");
    profile
}

/// Build a token manager whose cache holds `CACHED_TOKEN`.
///
/// ### Returns
/// - `Arc<TokenStateManager>`: A manager that needs no mint for an hour
pub(in crate::fulgur::sync) fn make_token_state() -> Arc<TokenStateManager> {
    let token_state = Arc::new(TokenStateManager::new());
    token_state.inject_token_for_test(CACHED_TOKEN.to_string(), Duration::from_hours(1));
    token_state
}

/// Build an empty share.
///
/// ### Arguments
/// - `id`: The share id, also used in the file name
///
/// ### Returns
/// - `SharedFileResponse`: A share as the server sends it
pub(in crate::fulgur::sync) fn make_share(id: &str) -> SharedFileResponse {
    SharedFileResponse {
        id: id.to_string(),
        source_device_id: "device".to_string(),
        file_name: format!("{id}.txt"),
        file_size: 0,
        content: String::new(),
        created_at: String::new(),
        expires_at: String::new(),
        source_device_name: None,
    }
}

/// Build the response to `POST /api/token`.
///
/// ### Arguments
/// - `token`: The minted token, valid for an hour
///
/// ### Returns
/// - `String`: The raw HTTP response
pub(in crate::fulgur::sync) fn token_response(token: &str) -> String {
    let body = serde_json::to_string(&AccessTokenResponse {
        access_token: token.to_string(),
        token_type: "Bearer".to_string(),
        expires_in: 3600,
        expires_at: String::new(),
    })
    .expect("serialize the token");
    http_response("200 OK", &[], &body)
}

/// Build the response of a supported server to `POST /api/v2/begin`.
///
/// ### Arguments
/// - `share_ids`: The pending share ids to announce
///
/// ### Returns
/// - `String`: The raw HTTP response
pub(in crate::fulgur::sync) fn begin_response(share_ids: &[&str]) -> String {
    let body = serde_json::to_string(&BeginV2Response {
        device_name: DEVICE_NAME.to_string(),
        share_ids: share_ids.iter().map(ToString::to_string).collect(),
        max_file_size_bytes: Some(1024),
        min_fulgur_version: Some("0.9.0".to_string()),
    })
    .expect("serialize the begin response");
    http_response(
        "200 OK",
        &[(FULGURANT_VERSION_HEADER, RECOMMENDED_FULGURANT_VERSION)],
        &body,
    )
}

/// Build the response to `GET /api/v2/shares/{id}`.
///
/// ### Arguments
/// - `share`: The share to send
///
/// ### Returns
/// - `String`: The raw HTTP response
pub(in crate::fulgur::sync) fn share_response(share: &SharedFileResponse) -> String {
    let body = serde_json::to_string(share).expect("serialize the share");
    http_response("200 OK", &[], &body)
}
