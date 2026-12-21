use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share::ShareAckLedger;
use crate::fulgur::sync::synchronization::SynchronizationStatus;
use futures::channel::mpsc::unbounded;
use std::sync::Arc;

/// Build a connected sync state with an empty ack ledger and a notification channel
/// that has no receiver.
///
/// ### Returns
/// - `SyncState`: A fresh state for a test to seed.
pub(super) fn make_sync_state() -> SyncState {
    let (notification_tx, _notification_rx) = unbounded();
    SyncState::new(
        SynchronizationStatus::Connected,
        notification_tx,
        Arc::new(ShareAckLedger::default()),
    )
}
