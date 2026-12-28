use crate::fulgur::i18n::ts;
use crate::fulgur::{
    settings::ServerProfile,
    shared_state::AppNotification,
    sync::{
        access_token::{TokenStateManager, with_valid_token},
        synchronization::{
            SHARE_STALL_TIMEOUT, SynchronizationError, handle_ureq_error,
            max_http_single_share_response_bytes, share_transfer_timeout,
        },
    },
    utils::sanitize::sanitize_filename,
};
use fulgur_common::api::shares::SharedFileResponse;
use gpui_kit::component::notification::NotificationType;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;

/// Longest share id accepted from the server; Fulgurant issues 36-character UUIDs.
const MAX_SHARE_ID_LEN: usize = 64;

/// Outcome of fetching a share through the profile's claim set.
pub enum ClaimedFetch {
    /// The id was already claimed: the share is queued, being decrypted,
    /// awaiting its acknowledgement, quarantined, or rejected. Nothing was downloaded.
    AlreadyClaimed,
    /// The share was downloaded and its id stays claimed.
    Fetched(SharedFileResponse),
    /// The download failed and the claim was released so a later pass can retry.
    Failed(SynchronizationError),
    /// The download failed in a way no retry can fix; the id stays claimed so
    /// later passes never download it again.
    Rejected(SynchronizationError),
}

/// Decide whether a share download failure would repeat on every retry.
///
/// ### Arguments
/// - `error`: The error returned by the share download
///
/// ### Returns
/// - `true`: The share body is too large or malformed, so retrying is pointless
/// - `false`: The failure may be transient (network, authentication, server error)
fn is_permanent_fetch_failure(error: &SynchronizationError) -> bool {
    matches!(
        error,
        SynchronizationError::ShareTooLarge { .. } | SynchronizationError::InvalidResponse(_)
    )
}

/// Check that a server-supplied share id is safe to place in a URL path segment.
///
/// ### Arguments
/// - `id`: The share id announced by the server
///
/// ### Returns
/// - `true`: The id is 1 to `MAX_SHARE_ID_LEN` ASCII letters, digits, `-` or `_`
/// - `false`: The id is empty, too long, or holds a character that could alter
///   the request path, query or fragment
fn is_valid_share_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_SHARE_ID_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Build the URL of a share, refusing ids that do not match the expected format.
///
/// ### Arguments
/// - `server_url`: The profile's server base URL
/// - `id`: The share id announced by the server
///
/// ### Errors
/// - Returns `SynchronizationError::InvalidResponse` if `id` is not a valid share id.
///
/// ### Returns
/// - `Ok(String)`: The `/api/v2/shares/{id}` URL on the server
/// - `Err(SynchronizationError)`: The server announced a malformed share id
fn share_url(server_url: &str, id: &str) -> Result<String, SynchronizationError> {
    if !is_valid_share_id(id) {
        log::error!("Refusing malformed share id announced by the server: {id:?}");
        return Err(SynchronizationError::InvalidResponse(
            "The server announced a malformed share id".to_string(),
        ));
    }
    Ok(format!("{server_url}/api/v2/shares/{id}"))
}

/// Claim a share id, then download the share unless it was already claimed.
///
/// ### Arguments
/// - `claimed_ids`: The profile's set of claimed share ids
/// - `share_id`: The share id to claim and fetch
/// - `fetch`: Downloads the share once the id is claimed
///
/// ### Returns
/// - `ClaimedFetch::AlreadyClaimed`: The id was claimed before; `fetch` was not called
/// - `ClaimedFetch::Fetched`: The downloaded share, its id left claimed
/// - `ClaimedFetch::Failed`: A transient download error, the claim released
/// - `ClaimedFetch::Rejected`: A permanent download error, the id left claimed
#[allow(clippy::implicit_hasher)]
pub fn fetch_unclaimed_share(
    claimed_ids: &Mutex<HashSet<String>>,
    share_id: &str,
    fetch: impl FnOnce() -> Result<SharedFileResponse, SynchronizationError>,
) -> ClaimedFetch {
    if !claimed_ids.lock().insert(share_id.to_owned()) {
        return ClaimedFetch::AlreadyClaimed;
    }
    match fetch() {
        Ok(share) => ClaimedFetch::Fetched(share),
        Err(e) if is_permanent_fetch_failure(&e) => ClaimedFetch::Rejected(e),
        Err(e) => {
            claimed_ids.lock().remove(share_id);
            ClaimedFetch::Failed(e)
        }
    }
}

/// Build the notification telling the user a share was rejected for good.
///
/// ### Arguments
/// - `profile_name`: The human-readable profile name used in the message
/// - `error`: The permanent download error
///
/// ### Returns
/// - `AppNotification`: An error notification for the background channel
#[must_use]
pub fn rejected_share_notification(
    profile_name: &str,
    error: &SynchronizationError,
) -> AppNotification {
    AppNotification::background(
        NotificationType::Error,
        ts!(
            "notification.share.rejected",
            name = profile_name,
            error = error.user_message()
        ),
    )
}

/// Build the notification telling the user a share keeps failing to download.
///
/// ### Arguments
/// - `profile_name`: The human-readable profile name used in the message
/// - `attempts`: The number of failed downloads so far
/// - `error`: The error of the last download
///
/// ### Returns
/// - `AppNotification`: A warning notification for the background channel
#[must_use]
pub fn failing_share_notification(
    profile_name: &str,
    attempts: u32,
    error: &SynchronizationError,
) -> AppNotification {
    AppNotification::background(
        NotificationType::Warning,
        ts!(
            "notification.share.download_failing",
            name = profile_name,
            attempts = attempts,
            error = error.user_message()
        ),
    )
}

/// Fetch a single available share by ID without consuming it.
///
/// ### Arguments
/// - `profile`: The server profile to fetch from
/// - `token_state`: Per-profile token state manager
/// - `http_agent`: Shared HTTP agent for connection pooling
/// - `id`: The share identifier announced by the begin response or a doorbell event
/// - `server_max_file_size`: The server-advertised max file size, or `u64::MAX`,
///   used to size the response body cap and the time budget
///
/// ### Errors
/// - Returns a `SynchronizationError` if the profile has no server URL, `id` is
///   malformed, the authentication token cannot be obtained, the HTTP request
///   fails, the share is missing, or the response is invalid, too large, or
///   carries another share id.
///
/// ### Returns
/// - `Ok(SharedFileResponse)`: The share content, left intact server-side, with
///   `file_name` sanitized against path traversal and control characters
/// - `Err(SynchronizationError)`: If the id is malformed, the request failed,
///   the share is gone, the response was invalid or for another share, or it
///   exceeded the cap (`ShareTooLarge`)
pub fn fetch_share_by_id(
    profile: &ServerProfile,
    token_state: &Arc<TokenStateManager>,
    http_agent: &ureq::Agent,
    id: &str,
    server_max_file_size: u64,
) -> Result<SharedFileResponse, SynchronizationError> {
    let Some(server_url) = profile.server_url.clone() else {
        return Err(SynchronizationError::ServerUrlMissing);
    };
    let url = share_url(&server_url, id)?;
    let max_response_bytes = max_http_single_share_response_bytes(server_max_file_size);
    let mut response = with_valid_token(profile, token_state, http_agent, |token| {
        http_agent
            .get(&url)
            .config()
            .timeout_global(Some(share_transfer_timeout(max_response_bytes)))
            .timeout_resolve(Some(SHARE_STALL_TIMEOUT))
            .timeout_per_read(Some(SHARE_STALL_TIMEOUT))
            .build()
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| handle_ureq_error(e, "Failed to fetch share by id"))
    })?;
    let body = response
        .body_mut()
        .with_config()
        .limit(max_response_bytes)
        .read_to_string()
        .map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(limit_bytes) => {
                log::error!("Share response body for id {id} exceeds {limit_bytes} bytes");
                SynchronizationError::ShareTooLarge { limit_bytes }
            }
            e => handle_ureq_error(
                e,
                &format!("Failed to read share response body for id {id}"),
            ),
        })?;
    let mut share = serde_json::from_str::<SharedFileResponse>(&body).map_err(|e| {
        log::error!("Failed to parse share response body for id {id}: {e}");
        SynchronizationError::InvalidResponse(e.to_string())
    })?;
    if share.id != id {
        log::error!(
            "Share response for id {id} carries id {:?}; refusing it",
            share.id
        );
        return Err(SynchronizationError::InvalidResponse(
            "The server returned a different share than the one requested".to_string(),
        ));
    }
    share.file_name = sanitize_filename(&share.file_name);
    Ok(share)
}

/// Acknowledge a successful download of a share, consuming it server-side.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against
/// - `token_state`: Per-profile token state manager
/// - `http_agent`: Shared HTTP agent for connection pooling
/// - `id`: The share identifier to acknowledge
///
/// ### Errors
/// - Returns a `SynchronizationError` if the profile has no server URL, `id` is
///   malformed, the authentication token cannot be obtained, or the HTTP request
///   fails with a status other than 204 or 404.
///
/// ### Returns
/// - `Ok(())`: The share was acknowledged, or was already gone (404)
/// - `Err(SynchronizationError)`: If the request failed
pub fn acknowledge_share_download(
    profile: &ServerProfile,
    token_state: &Arc<TokenStateManager>,
    http_agent: &ureq::Agent,
    id: &str,
) -> Result<(), SynchronizationError> {
    let Some(server_url) = profile.server_url.clone() else {
        return Err(SynchronizationError::ServerUrlMissing);
    };
    let ack_url = format!("{}/successful", share_url(&server_url, id)?);
    with_valid_token(profile, token_state, http_agent, |token| {
        match http_agent
            .post(&ack_url)
            .header("Authorization", &format!("Bearer {token}"))
            .send("")
        {
            Ok(_) => {
                log::debug!("Acknowledged successful download of share {id}");
                Ok(())
            }
            Err(ureq::Error::StatusCode(404)) => {
                log::debug!(
                    "Share {id} no longer available to acknowledge (404); treating as already consumed"
                );
                Ok(())
            }
            Err(e) => Err(handle_ureq_error(e, "Failed to acknowledge share download")),
        }
    })
}

#[cfg(test)]
mod server_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fulgur::sync::share::test_support::make_share as share;
    use std::cell::Cell;

    #[test]
    fn an_already_claimed_share_is_not_downloaded_again() {
        let claimed = Mutex::new(HashSet::from(["a".to_string()]));
        let fetch_calls = Cell::new(0);
        let outcome = fetch_unclaimed_share(&claimed, "a", || {
            fetch_calls.set(fetch_calls.get() + 1);
            Ok(share("a"))
        });
        assert!(matches!(outcome, ClaimedFetch::AlreadyClaimed));
        assert_eq!(fetch_calls.get(), 0);
    }

    #[test]
    fn a_downloaded_share_stays_claimed() {
        let claimed = Mutex::new(HashSet::new());
        let outcome = fetch_unclaimed_share(&claimed, "a", || Ok(share("a")));
        assert!(matches!(outcome, ClaimedFetch::Fetched(ref s) if s.id == "a"));
        assert!(claimed.lock().contains("a"));
    }

    #[test]
    fn a_failed_download_releases_the_claim_for_a_later_pass() {
        let claimed = Mutex::new(HashSet::new());
        let outcome = fetch_unclaimed_share(&claimed, "a", || {
            Err(SynchronizationError::Other("network down".to_string()))
        });
        assert!(matches!(outcome, ClaimedFetch::Failed(_)));
        assert!(!claimed.lock().contains("a"));
    }

    #[test]
    fn an_oversized_share_is_rejected_and_never_downloaded_again() {
        let claimed = Mutex::new(HashSet::new());
        let fetch_calls = Cell::new(0);
        let oversized = || {
            fetch_calls.set(fetch_calls.get() + 1);
            Err(SynchronizationError::ShareTooLarge { limit_bytes: 1024 })
        };

        let first = fetch_unclaimed_share(&claimed, "a", oversized);
        let reconnect = fetch_unclaimed_share(&claimed, "a", oversized);

        assert!(matches!(first, ClaimedFetch::Rejected(_)));
        assert!(matches!(reconnect, ClaimedFetch::AlreadyClaimed));
        assert_eq!(fetch_calls.get(), 1);
    }

    #[test]
    fn a_malformed_share_is_rejected_and_stays_claimed() {
        let claimed = Mutex::new(HashSet::new());
        let outcome = fetch_unclaimed_share(&claimed, "a", || {
            Err(SynchronizationError::InvalidResponse(
                "missing field".to_string(),
            ))
        });
        assert!(matches!(outcome, ClaimedFetch::Rejected(_)));
        assert!(claimed.lock().contains("a"));
    }

    #[test]
    fn a_uuid_share_id_is_valid() {
        assert!(is_valid_share_id("0f8e4c1a-9b2d-4e6f-8a1b-3c5d7e9f0a2b"));
        assert!(is_valid_share_id("share_01"));
    }

    #[test]
    fn a_share_id_that_could_alter_the_url_is_invalid() {
        for id in [
            "",
            "../devices",
            "a/b",
            "a?token=x",
            "a#frag",
            "a%2F",
            "a.b",
            "a b",
            "a\nb",
        ] {
            assert!(!is_valid_share_id(id), "{id:?} must be refused");
        }
        assert!(!is_valid_share_id(&"a".repeat(MAX_SHARE_ID_LEN + 1)));
        assert!(is_valid_share_id(&"a".repeat(MAX_SHARE_ID_LEN)));
    }

    #[test]
    fn a_malformed_share_id_never_becomes_a_url() {
        let error = share_url("https://sync.example", "../devices").unwrap_err();
        assert!(matches!(error, SynchronizationError::InvalidResponse(_)));
        assert!(is_permanent_fetch_failure(&error));
        assert_eq!(
            share_url("https://sync.example", "abc-123").unwrap(),
            "https://sync.example/api/v2/shares/abc-123"
        );
    }

    #[test]
    fn a_rejected_share_notification_names_the_profile_and_the_cause() {
        let notification = rejected_share_notification(
            "Work",
            &SynchronizationError::ShareTooLarge {
                limit_bytes: 2048 * 1024,
            },
        );
        assert!(matches!(
            notification.notification_type,
            NotificationType::Error
        ));
        assert_eq!(
            notification.message.as_ref(),
            "Work: Could not download a shared file (Shared file exceeds the 2048 KB download limit). It will not be retried."
        );
    }
}
