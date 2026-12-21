use crate::fulgur::shared_state::SyncState;
use fulgur_common::api::shares::SharedFileResponse;
use std::time::{Duration, Instant};

/// Maximum per-share decryption attempts before the share is quarantined.
pub(super) const MAX_DECRYPT_ATTEMPTS: u32 = 5;

/// Base delay for the exponential decryption-retry backoff (doubles per attempt).
const DECRYPT_RETRY_BASE_DELAY: Duration = Duration::from_secs(2);

/// Fixed retry delay applied when the private key cannot be loaded from the  keychain.
const KEY_RETRY_DELAY: Duration = Duration::from_secs(5);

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
pub(super) fn backoff_delay(attempts: u32) -> Duration {
    DECRYPT_RETRY_BASE_DELAY.saturating_mul(1u32 << (attempts.saturating_sub(1)).min(16))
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
pub(super) fn any_share_due(sync_state: &SyncState, now: Instant) -> bool {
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

/// Push every share's next retry out by `KEY_RETRY_DELAY` after a keychain
/// failure, without counting a decryption attempt.
///
/// ### Arguments
/// - `sync_state`: The shared sync state holding the retry bookkeeping.
/// - `shared_files`: The batch of shares deferred by the keychain failure.
pub(super) fn defer_batch_for_key_retry(
    sync_state: &SyncState,
    shared_files: &[SharedFileResponse],
) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fulgur::sync::share::test_support::make_sync_state;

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
}
