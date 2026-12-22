use crate::fulgur::state::persistence::{
    DeviceKeyPins, RemoteHistory, UnacknowledgedShares, WindowsState,
};
use parking_lot::Mutex;
use std::sync::mpsc;

/// The answer to a caller waiting for its asynchronous snapshot to be written.
///
/// Dropped unanswered when the snapshot can no longer be written.
pub struct SaveReceipt(mpsc::Receiver<Result<(), String>>);

impl SaveReceipt {
    /// Block until the snapshot, or a newer one that replaced it, is written.
    ///
    /// ### Errors
    /// - Returns an error if the write failed, did not reach durable storage, or
    ///   if the writer thread exited before writing.
    ///
    /// ### Returns
    /// - `Ok(())`: The database holds the snapshot or a newer one
    /// - `Err(anyhow::Error)`: Nothing guarantees the snapshot is on disk
    pub fn wait(self) -> anyhow::Result<()> {
        self.0
            .recv()
            .map_err(|_| anyhow::anyhow!("state writer thread exited before the write"))?
            .map_err(|e| anyhow::anyhow!("session state write failed: {e}"))
    }
}

/// A snapshot waiting to be written, with the callers waiting for it.
pub(super) struct PendingSnapshot {
    pub(super) state: WindowsState,
    receipts: Vec<mpsc::Sender<Result<(), String>>>,
}

impl PendingSnapshot {
    /// Tell every waiting caller how the write that covers its snapshot ended.
    ///
    /// ### Arguments
    /// - `result`: The outcome of writing this snapshot or a newer one.
    pub(super) fn answer_receipts(self, result: &anyhow::Result<()>) {
        for receipt in self.receipts {
            let answer = result.as_ref().copied().map_err(ToString::to_string);
            if receipt.send(answer).is_err() {
                log::debug!("Nobody waits for this save receipt anymore");
            }
        }
    }
}

/// Coalescing hand-off for asynchronous snapshots, remote histories, device key
/// pins and unacknowledged shares.
///
/// Only the newest snapshot matters, since each one describes the whole session,
/// so a burst collapses into a single write instead of queueing one snapshot per
/// request. The remote history follows the same rule in its own slot, so a
/// window snapshot never overwrites a history waiting to be written. Device
/// key pins and unacknowledged shares get their own slots under the same rule.
#[derive(Default)]
pub(super) struct SnapshotMailbox {
    pending: Mutex<Option<PendingSnapshot>>,
    remote_history: Mutex<Option<RemoteHistory>>,
    device_key_pins: Mutex<Option<DeviceKeyPins>>,
    unacknowledged_shares: Mutex<Option<UnacknowledgedShares>>,
}

impl SnapshotMailbox {
    /// Store a snapshot, replacing any snapshot already waiting.
    ///
    /// The receipts of a replaced snapshot move to the new one, which is newer.
    ///
    /// ### Arguments
    /// - `state`: The snapshot to hand to the writer thread.
    pub(super) fn put(&self, state: WindowsState) {
        self.replace_pending(state, None);
    }

    /// Store a snapshot like `put`, and report when it is written.
    ///
    /// ### Arguments
    /// - `state`: The snapshot to hand to the writer thread.
    ///
    /// ### Returns
    /// - `SaveReceipt`: Answered once this snapshot or a newer one is written
    pub(super) fn put_with_receipt(&self, state: WindowsState) -> SaveReceipt {
        let (receipt_tx, receipt_rx) = mpsc::channel();
        self.replace_pending(state, Some(receipt_tx));
        SaveReceipt(receipt_rx)
    }

    /// Swap the waiting snapshot, carrying the receipts of the replaced one over.
    ///
    /// ### Arguments
    /// - `state`: The new snapshot.
    /// - `receipt`: The new snapshot's own receipt, when its caller wants one.
    fn replace_pending(
        &self,
        state: WindowsState,
        receipt: Option<mpsc::Sender<Result<(), String>>>,
    ) {
        let mut pending = self.pending.lock();
        let mut receipts = pending
            .take()
            .map_or_else(Vec::new, |replaced| replaced.receipts);
        receipts.extend(receipt);
        *pending = Some(PendingSnapshot { state, receipts });
    }

    /// Take the waiting snapshot, leaving the mailbox empty.
    ///
    /// ### Returns
    /// - `Some(PendingSnapshot)`: The snapshot that was waiting, with its receipts
    /// - `None`: The mailbox was empty
    pub(super) fn take(&self) -> Option<PendingSnapshot> {
        self.pending.lock().take()
    }

    /// Report whether a snapshot is waiting.
    ///
    /// ### Returns
    /// - `bool`: `true` when the mailbox holds a snapshot to write
    pub(super) fn has_pending(&self) -> bool {
        self.pending.lock().is_some()
    }

    /// Store a remote history, replacing any history already waiting.
    ///
    /// ### Arguments
    /// - `history`: The history to hand to the writer thread.
    pub(super) fn put_remote_history(&self, history: RemoteHistory) {
        *self.remote_history.lock() = Some(history);
    }

    /// Take the waiting remote history, leaving its slot empty.
    ///
    /// ### Returns
    /// - `Some(RemoteHistory)`: The history that was waiting
    /// - `None`: No history was waiting
    pub(super) fn take_remote_history(&self) -> Option<RemoteHistory> {
        self.remote_history.lock().take()
    }

    /// Store device key pins, replacing any pins already waiting.
    ///
    /// ### Arguments
    /// - `pins`: The pins to hand to the writer thread.
    pub(super) fn put_device_key_pins(&self, pins: DeviceKeyPins) {
        *self.device_key_pins.lock() = Some(pins);
    }

    /// Take the waiting device key pins, leaving their slot empty.
    ///
    /// ### Returns
    /// - `Some(DeviceKeyPins)`: The pins that were waiting
    /// - `None`: No pins were waiting
    pub(super) fn take_device_key_pins(&self) -> Option<DeviceKeyPins> {
        self.device_key_pins.lock().take()
    }

    /// Store unacknowledged shares, replacing any set already waiting.
    ///
    /// ### Arguments
    /// - `shares`: The shares to hand to the writer thread.
    pub(super) fn put_unacknowledged_shares(&self, shares: UnacknowledgedShares) {
        *self.unacknowledged_shares.lock() = Some(shares);
    }

    /// Take the waiting unacknowledged shares, leaving their slot empty.
    ///
    /// ### Returns
    /// - `Some(UnacknowledgedShares)`: The shares that were waiting
    /// - `None`: No shares were waiting
    pub(super) fn take_unacknowledged_shares(&self) -> Option<UnacknowledgedShares> {
        self.unacknowledged_shares.lock().take()
    }
}
