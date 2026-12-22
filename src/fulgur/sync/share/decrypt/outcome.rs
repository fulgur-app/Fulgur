use super::retry::MAX_DECRYPT_ATTEMPTS;
use crate::fulgur::i18n::{tp, ts};
use crate::fulgur::shared_state::AppNotification;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share;
use crate::fulgur::ui::components_utils::format_local_datetime;
use gpui_kit::component::notification::NotificationType;

/// Build the notification message announcing a successfully received shared file.
///
/// ### Arguments
/// - `file_name`: The name of the received file.
/// - `origin`: The sender and share date of the received file.
///
/// ### Returns
/// - `String`: The message in the active language, e.g. `New file received: notes.txt from
///   MacBook, shared on 2026-09-23 16:05:42`.
pub(super) fn share_received_message(file_name: &str, origin: &share::ShareOrigin) -> String {
    let shared_on = origin.shared_at.and_then(format_local_datetime);
    let message = match (origin.source_device_name.as_deref(), shared_on) {
        (Some(source), Some(date)) => ts!(
            "notification.share.received.from_on",
            name = file_name,
            source = source,
            date = date
        ),
        (Some(source), None) => ts!(
            "notification.share.received.from",
            name = file_name,
            source = source
        ),
        (None, Some(date)) => ts!(
            "notification.share.received.unknown_source_on",
            name = file_name,
            date = date
        ),
        (None, None) => ts!(
            "notification.share.received.unknown_source",
            name = file_name
        ),
    };
    message.to_string()
}

/// Tallies collected during a single decryption pass, used to decide which
/// deduplicated error notification (if any) to surface to the user.
#[derive(Default)]
pub(super) struct DecryptionOutcome {
    /// The keychain held no private key entry for the profile.
    pub(super) key_unavailable: bool,
    /// Loading the private key from the keychain errored.
    pub(super) key_load_failed: bool,
    /// Number of files that failed to decode this pass.
    pub(super) decrypt_failures: usize,
    /// Number of files decoded successfully this pass.
    pub(super) decrypted_count: usize,
    /// Number of files re-queued for a later attempt.
    pub(super) retry_count: usize,
    /// Number of files dropped after exhausting the decryption attempt cap.
    pub(super) quarantined_count: usize,
    /// Number of files that decrypted but whose content could not be opened.
    pub(super) rejected_content_count: usize,
}

impl DecryptionOutcome {
    /// Publish or clear the deduplicated share-receive error notification for this pass.
    ///
    /// ### Arguments
    /// - `profile_name`: The human-readable profile name used in messages.
    /// - `sync_state`: The shared sync state holding the notification slots.
    pub(super) fn publish_notification(&self, profile_name: &str, sync_state: &SyncState) {
        let error_notification = if self.key_unavailable {
            Some((
                "missing-keychain-private-key",
                ts!("notification.share.key_unavailable", name = profile_name),
            ))
        } else if self.key_load_failed {
            Some((
                "failed-to-load-keychain-private-key",
                ts!("notification.share.key_load_failed", name = profile_name),
            ))
        } else if self.quarantined_count > 0 {
            Some((
                "share-decryption-quarantined",
                tp!(
                    "notification.share.quarantined",
                    self.quarantined_count,
                    name = profile_name,
                    attempts = MAX_DECRYPT_ATTEMPTS
                ),
            ))
        } else if self.rejected_content_count > 0 {
            Some((
                "share-content-rejected",
                tp!(
                    "notification.share.content_rejected",
                    self.rejected_content_count,
                    name = profile_name
                ),
            ))
        } else if self.decrypt_failures > 0 {
            Some((
                "share-decryption-failed",
                tp!(
                    "notification.share.decrypt_failed",
                    self.decrypt_failures,
                    name = profile_name
                ),
            ))
        } else {
            None
        };

        if let Some((signature, message)) = error_notification {
            let mut last_signature = sync_state.last_share_receive_error_signature.lock();
            if last_signature.as_deref() != Some(signature) {
                sync_state.notify(AppNotification::background(
                    NotificationType::Error,
                    message,
                ));
                *last_signature = Some(signature.to_string());
            }
        } else if self.decrypted_count > 0 || self.retry_count == 0 {
            *sync_state.last_share_receive_error_signature.lock() = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fulgur::sync::share::test_support::make_sync_state;
    use time::macros::datetime;

    #[test]
    fn test_rejected_content_reports_its_own_notification_not_a_key_problem() {
        let sync_state = make_sync_state();
        let outcome = DecryptionOutcome {
            rejected_content_count: 1,
            ..DecryptionOutcome::default()
        };
        outcome.publish_notification("Profile", &sync_state);
        assert_eq!(
            sync_state
                .last_share_receive_error_signature
                .lock()
                .as_deref(),
            Some("share-content-rejected")
        );
    }

    fn make_origin(source_device_name: Option<&str>) -> share::ShareOrigin {
        share::ShareOrigin {
            source_device_name: source_device_name.map(str::to_string),
            shared_at: Some(datetime!(2026-09-23 14:05:42 UTC)),
            size_bytes: 0,
        }
    }

    #[test]
    fn test_share_received_message_includes_file_source_and_local_date() {
        let origin = make_origin(Some("MacBook"));
        let shared_on =
            format_local_datetime(datetime!(2026-09-23 14:05:42 UTC)).expect("format share date");
        assert_eq!(
            share_received_message("notes.txt", &origin),
            format!("New file received: notes.txt from MacBook, shared on {shared_on}")
        );
    }

    #[test]
    fn test_share_received_message_falls_back_when_source_name_is_unknown() {
        let origin = make_origin(None);
        assert!(
            share_received_message("notes.txt", &origin)
                .starts_with("New file received: notes.txt from an unknown device, shared on ")
        );
    }

    #[test]
    fn test_share_received_message_omits_missing_date() {
        let origin = share::ShareOrigin {
            shared_at: None,
            ..make_origin(Some("MacBook"))
        };
        assert_eq!(
            share_received_message("notes.txt", &origin),
            "New file received: notes.txt from MacBook"
        );
    }
}
