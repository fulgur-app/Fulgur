use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share::ShareAckLedger;
use crate::fulgur::sync::synchronization::SynchronizationStatus;
use crate::fulgur::utils::http_agent::new_http_agent;
use futures::channel::mpsc::unbounded;
use std::sync::Arc;
use std::time::Duration;

/// A share id the client accepts in request URLs.
pub(super) const SHARE_ID: &str = "6f1c2b9e-3d4a-4c5b-8e7f-0a1b2c3d4e5f";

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

/// Build an HTTP agent for a server running inside the test.
///
/// ### Returns
/// - `ureq::Agent`: An agent that gives up instead of hanging the test
pub(super) fn make_http_agent() -> ureq::Agent {
    new_http_agent(None, Some(Duration::from_secs(5)))
}
