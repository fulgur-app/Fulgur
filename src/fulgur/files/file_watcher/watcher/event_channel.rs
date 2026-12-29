use super::FileWatchEvent;
use futures::channel::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Sending half of the bounded file watch event channel, which remembers when
/// an event did not fit so the consumer can re-check every watched file.
#[derive(Debug, Clone)]
pub(in crate::fulgur::files::file_watcher) struct FileWatchEventSender {
    event_tx: Sender<FileWatchEvent>,
    /// Shared by every clone: an event was dropped since the consumer last looked.
    events_lost: Arc<AtomicBool>,
}

/// Create the bounded channel carrying file watch events
///
/// ### Arguments
/// - `capacity`: The number of events the channel buffers
///
/// ### Returns
/// - `(FileWatchEventSender, Receiver<FileWatchEvent>)`: The sending and receiving halves
pub(super) fn event_channel(capacity: usize) -> (FileWatchEventSender, Receiver<FileWatchEvent>) {
    let (event_tx, event_rx) = channel(capacity);
    let sender = FileWatchEventSender {
        event_tx,
        events_lost: Arc::new(AtomicBool::new(false)),
    };
    (sender, event_rx)
}

impl FileWatchEventSender {
    /// Send a file watch event, recording the loss if the channel is full
    ///
    /// ### Arguments
    /// - `event`: The file watch event to send
    pub(super) fn send(&mut self, event: FileWatchEvent) {
        let Err(e) = self.event_tx.try_send(event) else {
            return;
        };
        if !e.is_full() {
            return;
        }
        if !self.events_lost.swap(true, Ordering::AcqRel) {
            log::warn!(
                "File watch event channel full, dropping events until it drains, first: {:?}",
                e.into_inner()
            );
        }
        // The consumer may have drained the channel before the flag was set. This
        // either wakes it, or fails because an event it has yet to receive is queued.
        let _ = self.event_tx.try_send(FileWatchEvent::Rescan);
    }

    /// Report whether events were dropped since the last call, resetting the record
    ///
    /// ### Returns
    /// - `true`: At least one event was dropped, so every watched file needs a re-check
    /// - `false`: Every event was delivered to the channel
    pub(in crate::fulgur::files::file_watcher) fn take_events_lost(&self) -> bool {
        self.events_lost.swap(false, Ordering::AcqRel)
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::event_channel;
    use crate::fulgur::files::file_watcher::FileWatchEvent;
    use crate::fulgur::files::file_watcher::test_helpers::temp_test_path;

    #[test]
    fn test_full_channel_records_lost_events_once() {
        let (mut event_tx, mut event_rx) = event_channel(1);
        let consumer_tx = event_tx.clone();
        let path = temp_test_path("fulgur_channel_full.txt");
        event_tx.send(FileWatchEvent::Modified(path.clone()));
        assert!(!consumer_tx.take_events_lost());

        for _ in 0..5 {
            event_tx.send(FileWatchEvent::Modified(path.clone()));
        }
        assert!(
            event_rx.try_recv().is_ok(),
            "a full channel must still hold an event that wakes the consumer"
        );
        assert!(
            consumer_tx.take_events_lost(),
            "a loss must be visible from every clone of the sender"
        );
        assert!(!consumer_tx.take_events_lost());
    }
}
