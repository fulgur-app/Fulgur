use super::DiskChangePolicy;
use crate::fulgur::Fulgur;
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::sync::ssh::{
    save_queue::RemoteSavePermit,
    session::HostKeyDecision,
    sftp::{RemoteBaseline, RemoteDirectoryEntry, RemoteFileVersion},
    url::{RemoteSpec, format_host_for_url},
};
use crate::fulgur::ui::tabs::editor_tab::ContentRevision;
use crate::fulgur::ui::tabs::tab::TabId;
use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

/// Time the user has to answer a host-key or credential prompt. It bounds only the wait
/// for the answer: the connection and each SFTP call are bounded by the session timeouts.
pub const SSH_USER_PROMPT_TIMEOUT_SECS: u64 = 60;
pub const SSH_USER_PROMPT_TIMEOUT: Duration = Duration::from_secs(SSH_USER_PROMPT_TIMEOUT_SECS);
pub const SSH_CONNECTION_TIMEOUT_LABEL: &str = "SSH connection timed out";
pub const SSH_SAVE_TIMEOUT_LABEL: &str = "SSH save timed out";

/// Result of a successfully loaded remote file, delivered by the SSH background thread.
pub struct RemoteFileResult {
    pub spec: RemoteSpec,
    /// The buffer text, in the form `LineEnding::normalize` produces
    pub content: String,
    pub encoding: String,
    /// The line-ending style the file is written back with
    pub line_ending: LineEnding,
    pub lossy: bool,
    pub file_size: usize,
    /// Version of the file the content was read from, `None` when unknown.
    pub version: Option<RemoteFileVersion>,
}

/// Data required to open a remote browsing dialog when the requested path is not a file.
#[derive(Clone)]
pub struct RemoteBrowseResult {
    pub directory_spec: RemoteSpec,
    pub entries: Vec<RemoteDirectoryEntry>,
    pub notice: Option<String>,
}

/// Successful outcomes of a remote open attempt.
pub enum RemoteOpenResult {
    File(RemoteFileResult),
    Browse(RemoteBrowseResult),
    /// The remote file looks binary and was not loaded.
    Binary(RemoteSpec),
}

/// Existing-tab state that must remain unchanged during a remote reload.
#[derive(Clone)]
pub(crate) struct RemoteReloadGuard {
    pub content_revision: ContentRevision,
    pub source_url: String,
}

/// A queued remote-open outcome consumed by `Fulgur::process_pending_remote_files`.
pub struct PendingRemoteOpenOutcome {
    pub target_tab_id: Option<TabId>,
    pub target_request_id: Option<u64>,
    pub(crate) target_reload_guard: Option<RemoteReloadGuard>,
    /// Remote history URL to record if the requested location opens as asked,
    /// `None` when the open did not come from the Open Remote File dialog.
    pub history_url: Option<String>,
    pub result: Result<RemoteOpenResult, String>,
}

/// Inputs required to execute a remote open in the SSH worker thread.
pub struct RemoteOpenTaskParams {
    pub spec: RemoteSpec,
    pub target_tab_id: Option<TabId>,
    pub target_request_id: Option<u64>,
    pub(crate) target_reload_guard: Option<RemoteReloadGuard>,
    /// Remote history URL to record if the requested location opens as asked,
    /// `None` when the open did not come from the Open Remote File dialog.
    pub history_url: Option<String>,
}

/// Longest time a worker waiting for a prompt answer goes without checking for cancellation.
const PROMPT_CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Flags that end a worker's wait for a prompt answer early, or record why it ended.
#[derive(Clone, Copy)]
pub struct PromptWaitFlags<'a> {
    /// Set by the wait when it elapsed without an answer
    pub timed_out: &'a AtomicBool,
    /// Set when the user cancels the operation; the wait then stops without an answer
    pub cancelled: &'a AtomicBool,
}

/// Wait for the user to answer a prompt posted by an SSH worker thread.
///
/// ### Arguments
/// - `answer_rx`: Receiver the prompt dialog delivers its answer on
/// - `flags`: Cancellation flag checked while waiting, and timeout flag set on expiry
///
/// ### Returns
/// - `Some(T)`: The user's answer
/// - `None`: The dialog closed without answering, the operation was cancelled, or
///   `SSH_USER_PROMPT_TIMEOUT` elapsed
pub fn wait_for_user_answer<T>(answer_rx: &Receiver<T>, flags: PromptWaitFlags) -> Option<T> {
    wait_for_user_answer_within(answer_rx, flags, SSH_USER_PROMPT_TIMEOUT)
}

/// Wait at most `timeout` for the user to answer a prompt posted by an SSH worker thread.
///
/// ### Arguments
/// - `answer_rx`: Receiver the prompt dialog delivers its answer on
/// - `flags`: Cancellation flag checked while waiting, and timeout flag set on expiry
/// - `timeout`: Longest time to wait for the answer
///
/// ### Returns
/// - `Some(T)`: The user's answer
/// - `None`: The dialog closed without answering, the operation was cancelled, or
///   `timeout` elapsed
fn wait_for_user_answer_within<T>(
    answer_rx: &Receiver<T>,
    flags: PromptWaitFlags,
    timeout: Duration,
) -> Option<T> {
    let deadline = Instant::now() + timeout;
    loop {
        if flags.cancelled.load(Ordering::Acquire) {
            return None;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            flags.timed_out.store(true, Ordering::Release);
            return None;
        }
        match answer_rx.recv_timeout(remaining.min(PROMPT_CANCEL_POLL_INTERVAL)) {
            Ok(answer) => return Some(answer),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Wait for a host-key trust decision with a bounded timeout.
///
/// ### Arguments
/// - `decision_rx`: Receiver used by the host-key dialog to deliver `Accept` or `Reject`
/// - `flags`: Cancellation flag checked while waiting, and timeout flag set on expiry
///
/// ### Returns
/// - `HostKeyDecision::Accept`: The user accepted the presented host key
/// - `HostKeyDecision::Reject`: The user rejected the key, the channel closed, the
///   operation was cancelled, or the timeout elapsed
pub fn wait_for_host_key_decision(
    decision_rx: &Receiver<HostKeyDecision>,
    flags: PromptWaitFlags,
) -> HostKeyDecision {
    wait_for_user_answer(decision_rx, flags).unwrap_or(HostKeyDecision::Reject)
}

/// Build a "Verb to user@host:port" label for progress notifications.
///
/// ### Arguments
/// - `prefix`: Verb prefix ending with a space, e.g. `"Connecting to "`.
/// - `host`: Remote host or IP; IPv6 literals are bracketed so the port stays unambiguous.
/// - `port`: SSH port.
/// - `user`: Username; an empty string omits the `user@` prefix.
///
/// ### Returns
/// - `String`: Composed label.
pub fn format_remote_endpoint_label(prefix: &str, host: &str, port: u16, user: &str) -> String {
    let host = format_host_for_url(host);
    if user.is_empty() {
        format!("{prefix}{host}:{port}")
    } else {
        format!("{prefix}{user}@{host}:{port}")
    }
}

/// Work run on the UI thread once a local or remote save has succeeded.
pub type SaveContinuation =
    Rc<dyn Fn(&mut Fulgur, &mut gpui_kit::Window, &mut gpui_kit::Context<Fulgur>)>;

/// A remote save requested from the UI thread.
pub struct RemoteSaveRequest {
    /// Stable editor-tab id used to apply completion updates
    pub tab_id: TabId,
    /// Remote file specification for the tab
    pub spec: RemoteSpec,
    /// Snapshot of editor text, used to reset the modified baseline
    pub contents: RemoteSavedContent,
    /// The encoded file contents to write to the remote host
    pub bytes: Vec<u8>,
    /// What the save does if the file changed on the server
    pub(crate) disk_change_policy: DiskChangePolicy,
    /// Runs after a successful save; dropped unrun when the save fails or is superseded
    pub on_saved: Option<SaveContinuation>,
}

/// The editor text a remote save sends, and the line-ending style it is
/// written with, which become the tab's saved baseline once the write succeeds.
pub struct RemoteSavedContent {
    /// The buffer text of the snapshot
    pub text: String,
    /// The line-ending style the bytes were written with
    pub line_ending: LineEnding,
}

/// Inputs required to execute a remote save in the SSH worker thread.
pub struct RemoteSaveTaskParams {
    pub tab_id: TabId,
    pub request_id: u64,
    pub spec: RemoteSpec,
    pub saved_content: Arc<RemoteSavedContent>,
    pub saved_bytes: Arc<Vec<u8>>,
    /// What the save does if the file changed on the server
    pub(crate) disk_change_policy: DiskChangePolicy,
    /// Version of the remote file the tab's buffer is based on
    pub baseline: RemoteBaseline,
    pub remote_save_permit: RemoteSavePermit,
    /// Runs after a successful save; dropped unrun when the save fails or is superseded
    pub on_saved: Option<SaveContinuation>,
}

#[cfg(test)]
mod tests {
    use super::{
        PromptWaitFlags, format_remote_endpoint_label, wait_for_host_key_decision,
        wait_for_user_answer, wait_for_user_answer_within,
    };
    use crate::fulgur::sync::ssh::session::HostKeyDecision;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
        time::{Duration, Instant},
    };

    /// Timeout and cancellation flags of one wait, both initially clear.
    #[derive(Default)]
    struct WaitFlags {
        timed_out: AtomicBool,
        cancelled: AtomicBool,
    }

    impl WaitFlags {
        /// Borrow the flags in the form the wait helpers take.
        ///
        /// ### Returns
        /// - `PromptWaitFlags`: Views of both flags
        fn view(&self) -> PromptWaitFlags<'_> {
            PromptWaitFlags {
                timed_out: &self.timed_out,
                cancelled: &self.cancelled,
            }
        }
    }

    #[test]
    fn test_wait_for_user_answer_returns_delivered_answer() {
        let (answer_tx, answer_rx) = mpsc::channel();
        let flags = WaitFlags::default();
        answer_tx.send(42).expect("receiver is alive");

        assert_eq!(wait_for_user_answer(&answer_rx, flags.view()), Some(42));
        assert!(!flags.timed_out.load(Ordering::Acquire));
    }

    #[test]
    fn test_wait_for_user_answer_returns_none_when_sender_dropped() {
        let (answer_tx, answer_rx) = mpsc::channel::<u32>();
        let flags = WaitFlags::default();
        drop(answer_tx);

        assert_eq!(wait_for_user_answer(&answer_rx, flags.view()), None);
        assert!(
            !flags.timed_out.load(Ordering::Acquire),
            "a closed dialog is not a timeout"
        );
    }

    #[test]
    fn test_wait_for_user_answer_sets_timed_out_flag_when_unanswered() {
        let (_answer_tx, answer_rx) = mpsc::channel::<u32>();
        let flags = WaitFlags::default();

        let answer =
            wait_for_user_answer_within(&answer_rx, flags.view(), Duration::from_millis(10));

        assert_eq!(answer, None);
        assert!(flags.timed_out.load(Ordering::Acquire));
    }

    #[test]
    fn test_wait_for_user_answer_stops_soon_after_cancel() {
        let (_answer_tx, answer_rx) = mpsc::channel::<u32>();
        let flags = Arc::new(WaitFlags::default());
        let flags_for_canceller = Arc::clone(&flags);
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            flags_for_canceller.cancelled.store(true, Ordering::Release);
        });

        let started = Instant::now();
        let answer = wait_for_user_answer_within(&answer_rx, flags.view(), Duration::from_secs(30));

        canceller.join().expect("canceller thread panicked");
        assert_eq!(answer, None);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "a cancelled wait must not run until the prompt timeout"
        );
        assert!(
            !flags.timed_out.load(Ordering::Acquire),
            "a cancelled wait is not a timeout"
        );
    }

    #[test]
    fn test_wait_for_user_answer_ignores_answer_after_cancel() {
        let (answer_tx, answer_rx) = mpsc::channel();
        let flags = WaitFlags::default();
        answer_tx.send(42).expect("receiver is alive");
        flags.cancelled.store(true, Ordering::Release);

        assert_eq!(wait_for_user_answer(&answer_rx, flags.view()), None);
    }

    #[test]
    fn test_wait_for_host_key_decision_returns_delivered_decision() {
        let (decision_tx, decision_rx) = mpsc::channel();
        let flags = WaitFlags::default();
        decision_tx
            .send(HostKeyDecision::Accept)
            .expect("receiver is alive");

        assert!(matches!(
            wait_for_host_key_decision(&decision_rx, flags.view()),
            HostKeyDecision::Accept
        ));
        assert!(!flags.timed_out.load(Ordering::Acquire));
    }

    #[test]
    fn test_wait_for_host_key_decision_rejects_when_sender_dropped() {
        let (decision_tx, decision_rx) = mpsc::channel();
        let flags = WaitFlags::default();
        drop(decision_tx);

        assert!(matches!(
            wait_for_host_key_decision(&decision_rx, flags.view()),
            HostKeyDecision::Reject
        ));
        assert!(!flags.timed_out.load(Ordering::Acquire));
    }

    #[test]
    fn test_wait_for_host_key_decision_rejects_accept_after_cancel() {
        let (decision_tx, decision_rx) = mpsc::channel();
        let flags = WaitFlags::default();
        decision_tx
            .send(HostKeyDecision::Accept)
            .expect("receiver is alive");
        flags.cancelled.store(true, Ordering::Release);

        assert!(matches!(
            wait_for_host_key_decision(&decision_rx, flags.view()),
            HostKeyDecision::Reject
        ));
    }

    #[test]
    fn test_format_remote_endpoint_label_cases() {
        let cases = [
            (
                "Connecting to ",
                "example.com",
                22,
                "alice",
                "Connecting to alice@example.com:22",
            ),
            (
                "Connecting to ",
                "example.com",
                2222,
                "alice",
                "Connecting to alice@example.com:2222",
            ),
            (
                "Saving to ",
                "example.com",
                22,
                "",
                "Saving to example.com:22",
            ),
            ("", "10.0.0.1", 22, "bob", "bob@10.0.0.1:22"),
            (
                "Connecting to ",
                "::1",
                2222,
                "alice",
                "Connecting to alice@[::1]:2222",
            ),
            ("Connecting to ", "[::1]", 22, "", "Connecting to [::1]:22"),
        ];

        for (prefix, host, port, user, expected) in cases {
            assert_eq!(
                format_remote_endpoint_label(prefix, host, port, user),
                expected,
                "prefix={prefix:?} host={host:?} port={port} user={user:?}"
            );
        }
    }
}
