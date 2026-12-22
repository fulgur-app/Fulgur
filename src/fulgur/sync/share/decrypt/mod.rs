mod outcome;
mod retry;

use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::AppNotification;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share;
use crate::fulgur::sync::share::acknowledge::acknowledge_downloaded_shares;
use crate::fulgur::utils::crypto_helper::{self, load_private_key_from_keychain};
use crate::fulgur::utils::drop_guard::DropGuard;
use fulgur_common::api::shares::SharedFileResponse;
use gpui_kit::component::notification::NotificationType;
use outcome::{DecryptionOutcome, share_received_message};
use retry::{MAX_DECRYPT_ATTEMPTS, any_share_due, backoff_delay, defer_batch_for_key_retry};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Instant;

pub use retry::{ShareRetryState, earliest_retry_deadline};

/// A shared file that has been decrypted and decompressed into plaintext,
/// ready for the render loop to open as a new tab.
pub struct DecryptedShare {
    pub file_name: String,
    pub content: String,
    /// Sender, date and size of the share, shown on its tab until it is saved.
    pub origin: share::ShareOrigin,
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
