use crate::fulgur::i18n::{tp, ts};
use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::AppNotification;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share;
use crate::fulgur::ui::components_utils::format_local_datetime;
use crate::fulgur::utils::crypto_helper::{self, load_private_key_from_keychain};
use crate::fulgur::utils::drop_guard::DropGuard;
use fulgur_common::api::shares::SharedFileResponse;
use gpui_kit::component::notification::NotificationType;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

/// Maximum per-share decryption attempts before the share is quarantined.
const MAX_DECRYPT_ATTEMPTS: u32 = 5;

/// Base delay for the exponential decryption-retry backoff (doubles per attempt).
const DECRYPT_RETRY_BASE_DELAY: Duration = Duration::from_secs(2);

/// Fixed retry delay applied when the private key cannot be loaded from the  keychain.
const KEY_RETRY_DELAY: Duration = Duration::from_secs(5);

/// A shared file that has been decrypted and decompressed into plaintext,
/// ready for the render loop to open as a new tab.
pub struct DecryptedShare {
    pub file_name: String,
    pub content: String,
    /// Sender, date and size of the share, shown on its tab until it is saved.
    pub origin: share::ShareOrigin,
}

/// Retry bookkeeping for a pending share that failed to decode.
pub struct ShareRetryState {
    /// Number of failed decryption attempts so far.
    pub attempts: u32,
    /// Earliest time the next decryption attempt may run.
    pub next_retry_at: Instant,
}

/// Compute the exponential backoff delay for a given failed-attempt count.
///
/// ### Arguments
/// - `attempts`: The number of failed decryption attempts so far (at least 1).
///
/// ### Returns
/// - `Duration`: `DECRYPT_RETRY_BASE_DELAY * 2^(attempts - 1)`.
fn backoff_delay(attempts: u32) -> Duration {
    DECRYPT_RETRY_BASE_DELAY.saturating_mul(1u32 << (attempts.saturating_sub(1)).min(16))
}

/// Build the notification message announcing a successfully received shared file.
///
/// ### Arguments
/// - `file_name`: The name of the received file.
/// - `origin`: The sender and share date of the received file.
///
/// ### Returns
/// - `String`: The message in the active language, e.g. `New file received: notes.txt from
///   MacBook, shared on 2026-09-23 16:05:42`.
fn share_received_message(file_name: &str, origin: &share::ShareOrigin) -> String {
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
struct DecryptionOutcome {
    /// The keychain held no private key entry for the profile.
    key_unavailable: bool,
    /// Loading the private key from the keychain errored.
    key_load_failed: bool,
    /// Number of files that failed to decode this pass.
    decrypt_failures: usize,
    /// Number of files decoded successfully this pass.
    decrypted_count: usize,
    /// Number of files re-queued for a later attempt.
    retry_count: usize,
    /// Number of files dropped after exhausting the decryption attempt cap.
    quarantined_count: usize,
    /// Number of files that decrypted but whose content could not be opened.
    rejected_content_count: usize,
}

/// Stage at which a pending share failed to decode.
enum ShareDecodeError {
    /// Decryption failed. A key change can fix it, so it is retried with backoff.
    Decrypt(anyhow::Error),
    /// The decrypted payload could not be decompressed, exceeded the size cap,
    /// or was not UTF-8.
    Content(anyhow::Error),
}

/// Start a one-shot background decryption pass for a profile when encrypted
/// shares are due for an attempt and no pass is already running.
///
/// Shares in their retry-backoff window do not trigger a pass, so a queue
/// holding only failing shares stays cheap to check on every share delivery.
/// The pass wakes share delivery when it ends, after releasing its in-flight
/// guard, so the next delivery can open its results and start another pass.
///
/// ### Arguments
/// - `profile`: The server profile whose pending shares should be decoded;
///   also used to acknowledge v2 shares once they decrypt successfully.
/// - `sync_state`: The shared sync state holding the queues and guard flag.
/// - `http_agent`: Shared HTTP agent used to acknowledge downloaded v2 shares.
pub fn start_decryption_if_idle(
    profile: &ServerProfile,
    sync_state: &Arc<SyncState>,
    http_agent: &Arc<ureq::Agent>,
) {
    if !any_share_due(sync_state, Instant::now()) {
        return;
    }
    if sync_state
        .decrypt_in_flight
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let profile = profile.clone();
    let sync_state = Arc::clone(sync_state);
    let http_agent = Arc::clone(http_agent);
    thread::spawn(move || {
        let _in_flight = DropGuard::new(|| {
            sync_state.decrypt_in_flight.store(false, Ordering::Release);
            sync_state.wake_share_delivery();
        });
        run_decryption_pass(&profile, &sync_state, &http_agent);
    });
}

/// Check whether at least one pending share is outside its retry-backoff window.
///
/// ### Arguments
/// - `sync_state`: The shared sync state holding the queue and retry bookkeeping.
/// - `now`: The instant to compare retry deadlines against.
///
/// ### Returns
/// - `true`: At least one pending share is due for a decryption attempt.
/// - `false`: The queue is empty or every pending share is backed off.
fn any_share_due(sync_state: &SyncState, now: Instant) -> bool {
    let pending = sync_state.pending_shared_files.lock();
    if pending.is_empty() {
        return false;
    }
    let retry_state = sync_state.share_retry_state.lock();
    pending.iter().any(|share| {
        retry_state
            .get(&share.id)
            .is_none_or(|retry| retry.next_retry_at <= now)
    })
}

/// Find when the earliest backed-off pending share becomes due again.
///
/// ### Arguments
/// - `sync_state`: The shared sync state holding the queue and retry bookkeeping.
/// - `now`: The instant before which a retry deadline counts as pending.
///
/// ### Returns
/// - `Some(Instant)`: The earliest retry deadline still in the future.
/// - `None`: No pending share is waiting for a later retry.
#[must_use]
pub fn earliest_retry_deadline(sync_state: &SyncState, now: Instant) -> Option<Instant> {
    let pending = sync_state.pending_shared_files.lock();
    let retry_state = sync_state.share_retry_state.lock();
    pending
        .iter()
        .filter_map(|share| retry_state.get(&share.id))
        .map(|retry| retry.next_retry_at)
        .filter(|deadline| *deadline > now)
        .min()
}

/// Decode every currently due pending share for a profile on a background thread.
///
/// ### Arguments
/// - `profile`: The server profile whose shares are being decoded; also used to
///   acknowledge v2 shares that decrypt successfully.
/// - `sync_state`: The shared sync state holding the queues and notification slots.
/// - `http_agent`: Shared HTTP agent used to acknowledge downloaded v2 shares.
fn run_decryption_pass(profile: &ServerProfile, sync_state: &SyncState, http_agent: &ureq::Agent) {
    let profile_id = &profile.id;
    let profile_name = profile.name.as_str();
    let server_max_size = sync_state.max_file_size_bytes.load(Ordering::Acquire);
    let now = Instant::now();
    let shared_files: Vec<SharedFileResponse> = {
        let mut pending = sync_state.pending_shared_files.lock();
        let retry_state = sync_state.share_retry_state.lock();
        let (due, deferred): (Vec<_>, Vec<_>) = std::mem::take(&mut *pending)
            .into_iter()
            .partition(|share| {
                retry_state
                    .get(&share.id)
                    .is_none_or(|retry| retry.next_retry_at <= now)
            });
        *pending = deferred;
        due
    };
    if shared_files.is_empty() {
        return;
    }

    let mut retry_queue = Vec::new();
    let mut outcome = DecryptionOutcome::default();
    let mut decrypted_ids: Vec<String> = Vec::new();

    match load_private_key_from_keychain(profile_id) {
        Ok(Some(encryption_key)) => {
            for shared_file in shared_files {
                if server_max_size != u64::MAX
                    && shared_file.content.len() as u64 > server_max_size.saturating_mul(2)
                {
                    log::warn!(
                        "Skipping shared file '{}' from device {}: encrypted payload ({} bytes) exceeds the server max ({} bytes)",
                        shared_file.file_name,
                        shared_file.source_device_id,
                        shared_file.content.len(),
                        server_max_size
                    );
                    continue;
                }

                let decoded =
                    crypto_helper::decrypt_bytes(&shared_file.content, encryption_key.as_str())
                        .map_err(ShareDecodeError::Decrypt)
                        .and_then(|compressed_bytes| {
                            share::decompress_content(&compressed_bytes, server_max_size)
                                .map_err(ShareDecodeError::Content)
                        });

                match decoded {
                    Ok(content) => {
                        let origin = share::ShareOrigin::from_response(&shared_file, &content);
                        let message = share_received_message(&shared_file.file_name, &origin);
                        sync_state
                            .pending_decrypted_files
                            .lock()
                            .push(DecryptedShare {
                                file_name: shared_file.file_name.clone(),
                                content,
                                origin,
                            });
                        sync_state.share_retry_state.lock().remove(&shared_file.id);
                        sync_state
                            .notify(AppNotification::background(NotificationType::Info, message));
                        outcome.decrypted_count += 1;
                        decrypted_ids.push(shared_file.id.clone());
                        log::info!("Decrypted shared file: {}", shared_file.file_name);
                    }
                    Err(ShareDecodeError::Content(e)) => {
                        sync_state.share_retry_state.lock().remove(&shared_file.id);
                        outcome.rejected_content_count += 1;
                        log::warn!(
                            "Rejecting shared file '{}' for profile {profile_id}: it decrypted but its content cannot be opened ({e}). \
                             This does not change on retry, so the share is dropped and will expire server-side.",
                            shared_file.file_name
                        );
                    }
                    Err(ShareDecodeError::Decrypt(e)) => {
                        let attempts = {
                            let mut retry_state = sync_state.share_retry_state.lock();
                            let entry = retry_state.entry(shared_file.id.clone()).or_insert(
                                ShareRetryState {
                                    attempts: 0,
                                    next_retry_at: now,
                                },
                            );
                            entry.attempts += 1;
                            entry.next_retry_at = Instant::now() + backoff_delay(entry.attempts);
                            entry.attempts
                        };
                        if attempts >= MAX_DECRYPT_ATTEMPTS {
                            sync_state.share_retry_state.lock().remove(&shared_file.id);
                            outcome.quarantined_count += 1;
                            log::warn!(
                                "Quarantining shared file '{}' for profile {profile_id}: decryption failed {attempts} time(s), giving up ({e}). \
                                 The share was likely encrypted for a different device and will expire server-side.",
                                shared_file.file_name
                            );
                        } else {
                            outcome.decrypt_failures += 1;
                            log::warn!(
                                "Deferring shared file '{}' for profile {profile_id}: decryption failed ({e}), attempt {attempts} of {MAX_DECRYPT_ATTEMPTS}",
                                shared_file.file_name
                            );
                            retry_queue.push(shared_file);
                        }
                    }
                }
            }
            drop(encryption_key);
        }
        Ok(None) => {
            outcome.key_unavailable = true;
            log::warn!(
                "Deferring {} shared file(s) for profile {profile_id}: encryption key is unavailable",
                shared_files.len()
            );
            defer_batch_for_key_retry(sync_state, &shared_files);
            retry_queue.extend(shared_files);
        }
        Err(e) => {
            outcome.key_load_failed = true;
            log::warn!(
                "Deferring {} shared file(s) for profile {profile_id}: failed to load encryption key from keychain: {e}",
                shared_files.len()
            );
            defer_batch_for_key_retry(sync_state, &shared_files);
            retry_queue.extend(shared_files);
        }
    }

    outcome.retry_count = retry_queue.len();
    if outcome.retry_count > 0 {
        let mut pending = sync_state.pending_shared_files.lock();
        retry_queue.extend(std::mem::take(&mut *pending));
        *pending = retry_queue;
        log::warn!(
            "Re-queued {} shared file(s) for profile {profile_id} for retry",
            outcome.retry_count
        );
    }

    acknowledge_downloaded_shares(profile, sync_state, http_agent, &decrypted_ids);

    outcome.publish_notification(profile_name, sync_state);
}

/// Push every share's next retry out by `KEY_RETRY_DELAY` after a keychain
/// failure, without counting a decryption attempt.
///
/// ### Arguments
/// - `sync_state`: The shared sync state holding the retry bookkeeping.
/// - `shared_files`: The batch of shares deferred by the keychain failure.
fn defer_batch_for_key_retry(sync_state: &SyncState, shared_files: &[SharedFileResponse]) {
    let next_retry_at = Instant::now() + KEY_RETRY_DELAY;
    let mut retry_state = sync_state.share_retry_state.lock();
    for share in shared_files {
        retry_state
            .entry(share.id.clone())
            .and_modify(|retry| retry.next_retry_at = next_retry_at)
            .or_insert(ShareRetryState {
                attempts: 0,
                next_retry_at,
            });
    }
}

/// Acknowledge the v2 shares decrypted in this pass, together with the earlier
/// shares whose acknowledgement failed, consuming them server-side.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
/// - `decrypted_ids`: IDs of shares decrypted successfully in this pass.
fn acknowledge_downloaded_shares(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
    decrypted_ids: &[String],
) {
    let mut ids_to_ack = sync_state.ack_ledger.share_ids(&profile.id);
    {
        let pending_ack = sync_state.pending_ack_share_ids.lock();
        ids_to_ack.extend(
            decrypted_ids
                .iter()
                .filter(|id| pending_ack.contains(*id) && !ids_to_ack.contains(id))
                .cloned()
                .collect::<Vec<_>>(),
        );
    }
    acknowledge_shares(profile, sync_state, http_agent, &ids_to_ack);
}

/// Retry acknowledging the shares of a profile whose earlier acknowledgement failed.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
pub fn retry_unacknowledged_shares(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
) {
    let ids = sync_state.ack_ledger.share_ids(&profile.id);
    if !ids.is_empty() {
        log::info!(
            "Retrying the acknowledgement of {} share(s) for profile {}",
            ids.len(),
            profile.id
        );
    }
    acknowledge_shares(profile, sync_state, http_agent, &ids);
}

/// Acknowledge each share, recording the outcome in the claim set and the ack ledger.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
/// - `ids`: The share ids to acknowledge.
fn acknowledge_shares(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
    ids: &[String],
) {
    for id in ids {
        let result =
            share::acknowledge_share_download(profile, &sync_state.token_state, http_agent, id);
        record_acknowledgement(
            sync_state,
            &profile.id,
            id,
            result.map_err(|e| e.to_string()),
        );
    }
}

/// Record the outcome of one share acknowledgement.
///
/// ### Arguments
/// - `sync_state`: The shared sync state holding the claim set and the ack ledger.
/// - `profile_id`: The profile the share was received through.
/// - `id`: The share id.
/// - `result`: The acknowledgement outcome, with the failure reason on error.
fn record_acknowledgement(
    sync_state: &SyncState,
    profile_id: &str,
    id: &str,
    result: Result<(), String>,
) {
    match result {
        Ok(()) => {
            sync_state.pending_ack_share_ids.lock().remove(id);
            sync_state.ack_ledger.clear(profile_id, id);
        }
        Err(e) => {
            log::warn!(
                "Failed to acknowledge downloaded share {id}: {e}; it stays claimed and the acknowledgement will be retried"
            );
            sync_state
                .pending_ack_share_ids
                .lock()
                .insert(id.to_string());
            sync_state.ack_ledger.record(profile_id, id);
        }
    }
}

impl DecryptionOutcome {
    /// Publish or clear the deduplicated share-receive error notification for this pass.
    ///
    /// ### Arguments
    /// - `profile_name`: The human-readable profile name used in messages.
    /// - `sync_state`: The shared sync state holding the notification slots.
    fn publish_notification(&self, profile_name: &str, sync_state: &SyncState) {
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
    use crate::fulgur::sync::synchronization::SynchronizationStatus;
    use futures::channel::mpsc::unbounded;
    use time::macros::datetime;

    fn make_sync_state() -> SyncState {
        let (notification_tx, _notification_rx) = unbounded();
        SyncState::new(
            SynchronizationStatus::Connected,
            notification_tx,
            Arc::new(share::ShareAckLedger::default()),
        )
    }

    fn make_share(id: &str) -> SharedFileResponse {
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

    fn set_retry(sync_state: &SyncState, id: &str, attempts: u32, next_retry_at: Instant) {
        sync_state.share_retry_state.lock().insert(
            id.to_string(),
            ShareRetryState {
                attempts,
                next_retry_at,
            },
        );
    }

    #[test]
    fn test_backoff_delay_treats_zero_attempts_as_the_base_delay() {
        assert_eq!(backoff_delay(0), DECRYPT_RETRY_BASE_DELAY);
    }

    #[test]
    fn test_backoff_delay_doubles_per_attempt() {
        assert_eq!(backoff_delay(1), DECRYPT_RETRY_BASE_DELAY);
        assert_eq!(backoff_delay(2), DECRYPT_RETRY_BASE_DELAY * 2);
        assert_eq!(backoff_delay(3), DECRYPT_RETRY_BASE_DELAY * 4);
    }

    #[test]
    fn test_backoff_delay_caps_the_exponent_without_overflowing() {
        let capped = DECRYPT_RETRY_BASE_DELAY * (1 << 16);
        assert_eq!(backoff_delay(17), capped);
        assert_eq!(backoff_delay(64), capped);
        assert_eq!(backoff_delay(u32::MAX), capped);
    }

    #[test]
    fn test_any_share_due_is_false_for_an_empty_queue() {
        let sync_state = make_sync_state();
        assert!(!any_share_due(&sync_state, Instant::now()));
    }

    #[test]
    fn test_any_share_due_is_true_for_a_share_without_retry_state() {
        let sync_state = make_sync_state();
        sync_state.pending_shared_files.lock().push(make_share("a"));
        assert!(any_share_due(&sync_state, Instant::now()));
    }

    #[test]
    fn test_any_share_due_is_false_while_every_share_is_backed_off() {
        let sync_state = make_sync_state();
        let now = Instant::now();
        sync_state.pending_shared_files.lock().push(make_share("a"));
        set_retry(&sync_state, "a", 1, now + Duration::from_secs(1));
        assert!(!any_share_due(&sync_state, now));
    }

    #[test]
    fn test_any_share_due_is_true_once_the_retry_deadline_is_reached() {
        let sync_state = make_sync_state();
        let now = Instant::now();
        sync_state.pending_shared_files.lock().push(make_share("a"));
        set_retry(&sync_state, "a", 1, now);
        assert!(any_share_due(&sync_state, now));
    }

    #[test]
    fn test_any_share_due_is_true_when_one_share_among_backed_off_ones_is_due() {
        let sync_state = make_sync_state();
        let past_deadline = Instant::now();
        let now = past_deadline + Duration::from_millis(1);
        sync_state
            .pending_shared_files
            .lock()
            .extend([make_share("a"), make_share("b")]);
        set_retry(&sync_state, "a", 2, now + Duration::from_secs(60));
        set_retry(&sync_state, "b", 1, past_deadline);
        assert!(any_share_due(&sync_state, now));
    }

    #[test]
    fn test_earliest_retry_deadline_is_none_without_backed_off_shares() {
        let sync_state = make_sync_state();
        assert_eq!(earliest_retry_deadline(&sync_state, Instant::now()), None);
        sync_state
            .pending_shared_files
            .lock()
            .push(make_share("fresh"));
        assert_eq!(
            earliest_retry_deadline(&sync_state, Instant::now()),
            None,
            "a share without retry state is due now, not later"
        );
    }

    #[test]
    fn test_earliest_retry_deadline_picks_the_soonest_future_deadline() {
        let sync_state = make_sync_state();
        let now = Instant::now();
        let soon = now + Duration::from_secs(2);
        sync_state.pending_shared_files.lock().extend([
            make_share("late"),
            make_share("soon"),
            make_share("past"),
        ]);
        set_retry(&sync_state, "late", 3, now + Duration::from_secs(8));
        set_retry(&sync_state, "soon", 1, soon);
        set_retry(&sync_state, "past", 2, now);
        assert_eq!(earliest_retry_deadline(&sync_state, now), Some(soon));
    }

    #[test]
    fn test_earliest_retry_deadline_ignores_retry_state_of_shares_no_longer_queued() {
        let sync_state = make_sync_state();
        let now = Instant::now();
        set_retry(&sync_state, "gone", 1, now + Duration::from_secs(2));
        assert_eq!(earliest_retry_deadline(&sync_state, now), None);
    }

    #[test]
    fn test_defer_batch_for_key_retry_keeps_attempts_and_only_moves_the_deadline() {
        let sync_state = make_sync_state();
        let stale_deadline = Instant::now();
        set_retry(&sync_state, "a", 3, stale_deadline);
        let before = Instant::now();
        defer_batch_for_key_retry(&sync_state, &[make_share("a"), make_share("b")]);
        let after = Instant::now();

        let retry_state = sync_state.share_retry_state.lock();
        let existing = retry_state.get("a").expect("existing retry state kept");
        let inserted = retry_state.get("b").expect("retry state inserted");
        assert_eq!(existing.attempts, 3);
        assert_eq!(inserted.attempts, 0);
        for retry in [existing, inserted] {
            assert!(retry.next_retry_at >= before + KEY_RETRY_DELAY);
            assert!(retry.next_retry_at <= after + KEY_RETRY_DELAY);
        }
    }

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

    #[test]
    fn a_failed_acknowledgement_keeps_the_share_claimed_and_records_it() {
        let sync_state = make_sync_state();
        record_acknowledgement(&sync_state, "home", "a", Err("offline".to_string()));
        assert!(sync_state.pending_ack_share_ids.lock().contains("a"));
        assert_eq!(sync_state.ack_ledger.share_ids("home"), ["a"]);
    }

    #[test]
    fn a_successful_acknowledgement_releases_the_claim_and_the_record() {
        let sync_state = make_sync_state();
        record_acknowledgement(&sync_state, "home", "a", Err("offline".to_string()));
        record_acknowledgement(&sync_state, "home", "a", Ok(()));
        assert!(!sync_state.pending_ack_share_ids.lock().contains("a"));
        assert_eq!(
            sync_state.ack_ledger.share_ids("home"),
            Vec::<String>::new()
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
