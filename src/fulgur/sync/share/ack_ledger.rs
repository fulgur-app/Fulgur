use crate::fulgur::state::{StateWriter, UnacknowledgedShares};
use parking_lot::Mutex;
use std::sync::{Arc, Weak};

/// App-wide record of the shares open in tabs and saved in the session whose
/// download acknowledgement is still owed, persisted so a relaunch acknowledges
/// them instead of delivering them a second time.
///
/// Shared by every profile's `SyncState` and updated from the acknowledgement,
/// decryption and SSE worker threads. Each change hands the whole set to the state writer
/// while the lock is held, so concurrent changes reach the writer in order.
/// The writer is held weakly: `SharedAppState` owns it, and a worker thread
/// must never be the one that drops it.
#[derive(Default)]
pub struct ShareAckLedger {
    shares: Mutex<UnacknowledgedShares>,
    writer: Weak<StateWriter>,
}

impl ShareAckLedger {
    /// Create a ledger seeded with the persisted shares.
    ///
    /// ### Arguments
    /// - `shares`: The unacknowledged shares read from the state database
    /// - `writer`: The state writer each change is handed to
    ///
    /// ### Returns
    /// - `Self`: The ledger
    #[must_use]
    pub fn new(shares: UnacknowledgedShares, writer: &Arc<StateWriter>) -> Self {
        Self {
            shares: Mutex::new(shares),
            writer: Arc::downgrade(writer),
        }
    }

    /// The unacknowledged share ids of one sync profile.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares are listed
    ///
    /// ### Returns
    /// - `Vec<String>`: The profile's share ids
    #[must_use]
    pub fn share_ids(&self, profile_id: &str) -> Vec<String> {
        self.shares.lock().share_ids(profile_id)
    }

    /// Remember a share whose acknowledgement is owed, and persist it.
    ///
    /// Only for a share whose tab is saved in the session: a recorded share is
    /// never delivered again.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the share was received through
    /// - `share_id`: The share id
    pub fn record(&self, profile_id: &str, share_id: &str) {
        self.change(|shares| shares.insert(profile_id, share_id));
    }

    /// Forget an acknowledged share, and persist the change.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the share was received through
    /// - `share_id`: The share id
    pub fn clear(&self, profile_id: &str, share_id: &str) {
        self.change(|shares| shares.remove(profile_id, share_id));
    }

    /// Forget the shares of a profile that its server no longer announces, and
    /// persist the change.
    ///
    /// ### Description
    /// A share missing from a complete begin response expired, was deleted, or
    /// was already acknowledged: the server will never deliver it again, so it
    /// needs no acknowledgement.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares are checked
    /// - `announced`: Every share id the begin response announced
    ///
    /// ### Returns
    /// - `Vec<String>`: The forgotten share ids
    pub fn forget_unannounced(&self, profile_id: &str, announced: &[String]) -> Vec<String> {
        let mut forgotten = Vec::new();
        self.change(|shares| {
            forgotten = shares.forget_unannounced(profile_id, announced);
            !forgotten.is_empty()
        });
        forgotten
    }

    /// Forget every share of a deleted profile, and persist the change.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares are dropped
    pub fn forget_profile(&self, profile_id: &str) {
        self.change(|shares| shares.forget_profile(profile_id));
    }

    /// Apply a change and hand the result to the state writer when it changed anything.
    ///
    /// ### Arguments
    /// - `change`: Mutates the set and reports whether it changed
    fn change(&self, change: impl FnOnce(&mut UnacknowledgedShares) -> bool) {
        let mut shares = self.shares.lock();
        if !change(&mut shares) {
            return;
        }
        match self.writer.upgrade() {
            Some(writer) => writer.save_unacknowledged_shares(shares.clone()),
            None => log::debug!("No state writer; unacknowledged shares kept in memory only"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ShareAckLedger;
    use crate::fulgur::state::{StateDb, StateWriter, UnacknowledgedShares};
    use futures::channel::mpsc::unbounded;
    use std::sync::Arc;

    #[test]
    fn changes_reach_the_database_and_survive_a_relaunch() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("state.db");
        {
            let db = StateDb::open(&path).expect("open database");
            let (notification_tx, _notification_rx) = unbounded();
            let writer = Arc::new(StateWriter::new(Some(db), notification_tx));
            let ledger = ShareAckLedger::new(UnacknowledgedShares::default(), &writer);
            ledger.record("home", "a");
            ledger.record("home", "b");
            ledger.clear("home", "a");
            drop(ledger);
            drop(writer);
        }
        let reopened = StateDb::open(&path).expect("reopen database");
        let persisted = reopened
            .load_unacknowledged_shares()
            .expect("load unacknowledged shares");
        assert_eq!(persisted.share_ids("home"), ["b"]);
    }

    #[test]
    fn a_ledger_without_a_writer_still_tracks_shares() {
        let ledger = ShareAckLedger::default();
        ledger.record("home", "a");
        ledger.record("work", "b");
        assert_eq!(ledger.share_ids("home"), ["a"]);
        ledger.forget_profile("home");
        assert_eq!(ledger.share_ids("home"), Vec::<String>::new());
        assert_eq!(ledger.share_ids("work"), ["b"]);
    }
}
