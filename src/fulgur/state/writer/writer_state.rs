use super::mailbox::SnapshotMailbox;
use super::write_health::{Announcement, WriteHealth, WriteTarget};
use crate::fulgur::state::db::StateDb;
use crate::fulgur::state::persistence::WindowsState;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Writer-thread bookkeeping for throttling writes.
pub(super) struct WriterState {
    throttle: Duration,
    mailbox: Arc<SnapshotMailbox>,
    db: Option<StateDb>,
    last_write_at: Option<Instant>,
    health: Arc<WriteHealth>,
    durable: bool,
}

impl WriterState {
    /// Create the bookkeeping for a writer thread.
    ///
    /// ### Arguments
    /// - `throttle`: Minimum delay between two consecutive asynchronous writes.
    /// - `mailbox`: Shared mailbox asynchronous snapshots are handed through.
    /// - `db`: The state database, absent when none could be opened.
    /// - `health`: Shared record the outcome of each durable write is reported to.
    ///
    /// ### Returns
    /// - `Self`: Bookkeeping with no write history.
    pub(super) fn new(
        throttle: Duration,
        mailbox: Arc<SnapshotMailbox>,
        db: Option<StateDb>,
        health: Arc<WriteHealth>,
    ) -> Self {
        let durable = db.as_ref().is_some_and(|db| db.fallback_error().is_none());
        Self {
            throttle,
            mailbox,
            db,
            last_write_at: None,
            health,
            durable,
        }
    }

    /// Report the outcome of a write to the shared health record.
    ///
    /// ### Arguments
    /// - `target`: What the write was persisting.
    /// - `result`: The outcome of the write.
    /// - `announcement`: Whether a new failure is announced by the writer.
    fn report<T>(
        &self,
        target: WriteTarget,
        result: &anyhow::Result<T>,
        announcement: Announcement,
    ) {
        if !self.durable {
            return;
        }
        match result {
            Ok(_) => self.health.record_success(target),
            Err(error) => self.health.record_failure(target, error, announcement),
        }
    }

    /// Persist a snapshot and record when the write happened.
    ///
    /// ### Arguments
    /// - `state`: The snapshot to persist.
    ///
    /// ### Errors
    /// - Returns an error if no database is available or if the rows cannot be
    ///   written.
    ///
    /// ### Returns
    /// - `Ok(())`: The database reflects the snapshot.
    /// - `Err(anyhow::Error)`: The snapshot could not be persisted.
    fn write(&mut self, state: &WindowsState) -> anyhow::Result<()> {
        let result = self.apply(state);
        self.last_write_at = Some(Instant::now());
        result
    }

    /// Reconcile the database with a snapshot.
    ///
    /// ### Arguments
    /// - `snapshot`: The snapshot to persist.
    ///
    /// ### Errors
    /// - Returns an error if no database is available or if the rows cannot be
    ///   written.
    ///
    /// ### Returns
    /// - `Ok(())`: The database reflects the snapshot.
    /// - `Err(anyhow::Error)`: The snapshot could not be persisted.
    fn apply(&mut self, snapshot: &WindowsState) -> anyhow::Result<()> {
        let db = self
            .db
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("no state database is available"))?;
        let fallback_error = db.fallback_error().map(str::to_owned);
        let stats = db.apply(snapshot)?;
        if stats.is_empty() {
            log::debug!("State unchanged since the last write, nothing written");
        } else {
            log::debug!(
                "State written ({} window rows, {} tabs inserted, {} tabs updated, {} buffers written, {} tabs removed, {} windows removed)",
                stats.windows_written,
                stats.tabs_inserted,
                stats.tabs_metadata_updated,
                stats.tabs_content_written,
                stats.tabs_deleted,
                stats.windows_deleted
            );
        }
        if let Some(error) = fallback_error {
            return Err(anyhow::anyhow!(
                "{error}; session state was updated only in memory and will be lost when Fulgur exits"
            ));
        }
        Ok(())
    }

    /// Compute the earliest time the mailbox may be flushed.
    ///
    /// ### Returns
    /// - `Some(Instant)`: A snapshot is waiting; the value is when the throttle
    ///   allows writing it, which is in the past when it may be written now.
    /// - `None`: The mailbox is empty, so there is nothing to wait for.
    pub(super) fn mailbox_deadline(&self) -> Option<Instant> {
        if !self.mailbox.has_pending() {
            return None;
        }
        Some(
            self.last_write_at
                .map_or_else(Instant::now, |last| last + self.throttle),
        )
    }

    /// Write the remote history waiting in the mailbox, if any.
    pub(super) fn flush_remote_history(&mut self) {
        let Some(history) = self.mailbox.take_remote_history() else {
            return;
        };
        let Some(db) = self.db.as_mut() else {
            log::error!(
                "State writer failed to save the remote history: no state database is available"
            );
            return;
        };
        let result = db.apply_remote_history(&history);
        match &result {
            Ok(rows) => log::debug!("Remote history written ({rows} rows changed)"),
            Err(e) => log::error!("State writer failed to save the remote history: {e}"),
        }
        self.report(WriteTarget::RemoteHistory, &result, Announcement::Notify);
    }

    /// Write the device key pins waiting in the mailbox, if any.
    pub(super) fn flush_device_key_pins(&mut self) {
        let Some(pins) = self.mailbox.take_device_key_pins() else {
            return;
        };
        let Some(db) = self.db.as_mut() else {
            log::error!(
                "State writer failed to save the device key pins: no state database is available"
            );
            return;
        };
        let result = db.apply_device_key_pins(&pins);
        match &result {
            Ok(rows) => log::debug!("Device key pins written ({rows} rows changed)"),
            Err(e) => log::error!("State writer failed to save the device key pins: {e}"),
        }
        self.report(WriteTarget::DeviceKeyPins, &result, Announcement::Notify);
    }

    /// Write the unacknowledged shares waiting in the mailbox, if any.
    pub(super) fn flush_unacknowledged_shares(&mut self) {
        let Some(shares) = self.mailbox.take_unacknowledged_shares() else {
            return;
        };
        let Some(db) = self.db.as_mut() else {
            log::error!(
                "State writer failed to save the unacknowledged shares: no state database is available"
            );
            return;
        };
        let result = db.apply_unacknowledged_shares(&shares);
        match &result {
            Ok(rows) => log::debug!("Unacknowledged shares written ({rows} rows changed)"),
            Err(e) => log::error!("State writer failed to save the unacknowledged shares: {e}"),
        }
        self.report(
            WriteTarget::UnacknowledgedShares,
            &result,
            Announcement::Notify,
        );
    }

    /// Write the snapshot waiting in the mailbox, ignoring the throttle.
    pub(super) fn flush_mailbox(&mut self) {
        let Some(pending) = self.mailbox.take() else {
            return;
        };
        let result = self.write(&pending.state);
        if let Err(ref e) = result {
            log::error!("State writer failed to save state: {e}");
        }
        self.report(WriteTarget::Session, &result, Announcement::Notify);
        pending.answer_receipts(&result);
    }

    /// Write a snapshot whose caller is waiting for the result.
    ///
    /// ### Arguments
    /// - `state`: The snapshot to persist.
    /// - `reply`: Channel the result is reported on.
    pub(super) fn handle_blocking(
        &mut self,
        state: &WindowsState,
        reply: &mpsc::Sender<anyhow::Result<()>>,
    ) {
        let superseded = self.mailbox.take();
        let result = self.write(state);
        if let Err(ref e) = result {
            log::error!("State writer failed to save state: {e}");
        }
        self.report(WriteTarget::Session, &result, Announcement::CallerReports);
        if let Some(superseded) = superseded {
            superseded.answer_receipts(&result);
        }
        if reply.send(result).is_err() {
            log::warn!("State writer reply channel dropped before result was read");
        }
    }

    /// Flush anything outstanding and leave the database ready for next launch.
    pub(super) fn shut_down(&mut self) {
        self.flush_remote_history();
        self.flush_device_key_pins();
        self.flush_unacknowledged_shares();
        self.flush_mailbox();
        if let Some(db) = self.db.as_ref() {
            db.checkpoint();
        }
    }
}
