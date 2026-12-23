use super::WorkerEndedCallback;
use crate::fulgur::i18n::ts;
use crate::fulgur::{
    Fulgur,
    sync::ssh::{auth::CredentialRequest, session::HostKeyRequest},
    ui::notifications::progress::ProgressNotification,
};
use gpui_kit::component::{WindowExt, dialog::DialogId};
use parking_lot::Mutex;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

/// Interval at which the monitor task checks for completion and user prompts.
const MONITOR_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Outcome published when the worker thread ends without publishing one, i.e. it panicked.
///
/// ### Returns
/// - `String`: The message shown to the user, in the active language
fn worker_stopped_message() -> String {
    ts!("notification.remote.worker_stopped").to_string()
}

/// State the UI monitor task shares with an SSH worker thread.
pub(super) struct SshWorkerHandles {
    /// The worker thread; once it has finished, a missing outcome means it panicked.
    pub(super) worker: JoinHandle<()>,
    pub(super) pending_host_key: Arc<Mutex<Option<HostKeyRequest>>>,
    pub(super) pending_credential: Arc<Mutex<Option<CredentialRequest>>>,
    /// Completion flag guarding the exactly-once `publish`.
    pub(super) finished: Arc<AtomicBool>,
    /// Set when the user cancels from the progress notification.
    pub(super) cancel_flag: Arc<AtomicBool>,
    /// Operation and endpoint named in the logs.
    pub(super) log_label: String,
    /// Runs once the worker has published its outcome or, after a cancel, has ended.
    pub(super) on_worker_ended: Option<WorkerEndedCallback>,
}

/// Watch an SSH worker thread until it publishes an outcome, is cancelled, or stops.
///
/// ### Arguments
/// - `window`: The window used to spawn the monitor task and show the prompt dialogs
/// - `cx`: The application context
/// - `progress`: Progress notification, dismissed when the monitor ends
/// - `handles`: State shared with the worker thread
/// - `publish`: Records an outcome exactly once, guarded by the shared completion flag
/// - `poll_completion`: Returns the payload to deliver once the operation has completed
/// - `on_complete`: Applies the delivered payload on the UI thread
pub(super) fn spawn_ssh_monitor<Work, Payload, Publish>(
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<Fulgur>,
    progress: ProgressNotification,
    handles: SshWorkerHandles,
    publish: Arc<Publish>,
    poll_completion: impl Fn(&AtomicBool) -> Option<Payload> + 'static,
    on_complete: impl Fn(&mut Fulgur, Payload, &mut gpui_kit::Window, &mut gpui_kit::Context<Fulgur>)
    + 'static,
) where
    Payload: 'static,
    Publish: Fn(&AtomicBool, Result<Work, String>) -> bool + 'static,
{
    let SshWorkerHandles {
        worker,
        pending_host_key,
        pending_credential,
        finished,
        cancel_flag,
        log_label,
        on_worker_ended,
    } = handles;

    cx.spawn_in(window, async move |view, async_cx| {
        let mut prompt_dialogs: Vec<DialogId> = Vec::new();
        let completion = loop {
            async_cx
                .background_executor()
                .timer(MONITOR_POLL_INTERVAL)
                .await;

            if let Some(payload) = poll_completion(&finished) {
                break Some(payload);
            }
            if cancel_flag.load(Ordering::Acquire) {
                break None;
            }
            if worker.is_finished() {
                // A worker that returns always publishes, so it panicked. The exactly-once
                // guard keeps an outcome it published after the poll above.
                if (*publish)(&finished, Err(worker_stopped_message())) {
                    log::error!("{log_label} failed: SSH worker stopped unexpectedly");
                }
                break poll_completion(&finished);
            }

            let host_key_request = pending_host_key.lock().take();
            let credential_request = pending_credential.lock().take();
            if host_key_request.is_some() || credential_request.is_some() {
                let opened = async_cx
                    .update(|window, cx| {
                        view.update(cx, |fulgur, cx| {
                            let host_key_dialog = host_key_request.map(|request| {
                                fulgur.show_ssh_host_fingerprint_dialog(window, cx, request)
                            });
                            let credential_dialog = credential_request.map(|request| {
                                fulgur.show_ssh_credential_dialog(window, cx, request)
                            });
                            [host_key_dialog, credential_dialog]
                        })
                    })
                    .ok()
                    .and_then(Result::ok);
                prompt_dialogs.extend(opened.into_iter().flatten().flatten());
            }
        };

        let cancelled = completion.is_none();
        async_cx
            .update(|window, cx| {
                // An unanswered prompt no longer reaches the worker once the operation has
                // ended, timed out or been cancelled; answered ones are already closed.
                for dialog in prompt_dialogs {
                    window.close_dialog_by_id(dialog, cx);
                }
                if let Some(payload) = completion {
                    _ = view.update(cx, |fulgur, cx| {
                        on_complete(fulgur, payload, window, cx);
                    });
                }
            })
            .ok();
        drop(progress);

        let Some(on_worker_ended) = on_worker_ended else {
            return;
        };
        // A published outcome means the remote work is over; a cancelled worker may still be
        // writing.
        while cancelled && !worker.is_finished() {
            async_cx
                .background_executor()
                .timer(MONITOR_POLL_INTERVAL)
                .await;
        }
        view.update_in(async_cx, |fulgur, window, cx| {
            on_worker_ended(fulgur, window, cx);
        })
        .ok();
    })
    .detach();
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod gpui_monitor_tests {
    use super::{
        MONITOR_POLL_INTERVAL, SshWorkerHandles, spawn_ssh_monitor, worker_stopped_message,
    };
    use crate::fulgur::{
        Fulgur,
        files::file_operations::{
            remote_types::SSH_USER_PROMPT_TIMEOUT, test_helpers::setup_fulgur_with_root,
        },
        sync::ssh::session::{HostKeyDecision, HostKeyRequest},
        ui::notifications::progress::start_progress,
    };
    use gpui_kit::component::WindowExt;
    use gpui_kit::{Entity, VisualTestContext};
    use parking_lot::Mutex;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread::{self, JoinHandle},
        time::{Duration, Instant},
    };

    /// Save outcome slot shared by the worker's `publish` and the monitor's poll.
    type PendingSave = Arc<Mutex<Option<Result<(), String>>>>;

    /// Host-key request slot shared by the worker and the monitor.
    type PendingHostKey = Arc<Mutex<Option<HostKeyRequest>>>;

    /// What a test observes of a running save monitor.
    struct SaveMonitor {
        /// Filled with the outcome once the monitor delivers it on the UI thread
        delivered: Rc<RefCell<Option<Result<(), String>>>>,
        /// The flag the progress notification sets when the user cancels
        cancel_flag: Arc<AtomicBool>,
        /// Set once the monitor reports that the worker ended
        worker_ended: Rc<Cell<bool>>,
    }

    /// Longest time a test waits on its worker thread.
    const WORKER_DEADLINE: Duration = Duration::from_secs(5);

    /// Watch `worker` with a save monitor and record the outcome it delivers.
    ///
    /// ### Arguments
    /// - `visual_cx`: The visual test context driving the window
    /// - `fulgur`: The window's Fulgur entity
    /// - `worker`: The worker thread to watch
    /// - `finished`: Completion flag shared with the worker
    /// - `pending_save`: Outcome slot shared with the worker
    /// - `pending_host_key`: Host-key request slot shared with the worker
    ///
    /// ### Returns
    /// - `SaveMonitor`: The delivered outcome slot and the monitor's cancel flag
    fn start_save_monitor(
        visual_cx: &mut VisualTestContext,
        fulgur: &Entity<Fulgur>,
        worker: JoinHandle<()>,
        finished: Arc<AtomicBool>,
        pending_save: PendingSave,
        pending_host_key: PendingHostKey,
    ) -> SaveMonitor {
        let delivered = Rc::new(RefCell::new(None));
        let delivered_by_monitor = Rc::clone(&delivered);
        let worker_ended = Rc::new(Cell::new(false));
        let worker_ended_by_monitor = Rc::clone(&worker_ended);
        let pending_save_for_publish = Arc::clone(&pending_save);
        let cancel_flag = visual_cx.update(|window, cx| {
            fulgur.update(cx, |_, cx| {
                let progress = start_progress(window, cx, "Saving".into(), None);
                let cancel_flag = progress.cancel_flag();
                spawn_ssh_monitor(
                    window,
                    cx,
                    progress,
                    SshWorkerHandles {
                        worker,
                        pending_host_key,
                        pending_credential: Arc::default(),
                        finished,
                        cancel_flag: Arc::clone(&cancel_flag),
                        log_label: "Remote save of /tmp/notes.txt".to_string(),
                        on_worker_ended: Some(Box::new(move |_, _, _| {
                            worker_ended_by_monitor.set(true);
                        })),
                    },
                    Arc::new(move |finished: &AtomicBool, outcome: Result<(), String>| {
                        Fulgur::publish_remote_save_outcome(
                            finished,
                            &pending_save_for_publish,
                            outcome,
                        )
                    }),
                    move |_| pending_save.lock().take(),
                    move |_, result, _, _| {
                        *delivered_by_monitor.borrow_mut() = Some(result);
                    },
                );
                cancel_flag
            })
        });
        SaveMonitor {
            delivered,
            cancel_flag,
            worker_ended,
        }
    }

    /// Run one monitor poll and everything it schedules.
    ///
    /// ### Arguments
    /// - `visual_cx`: The visual test context driving the window
    fn run_monitor_poll(visual_cx: &mut VisualTestContext) {
        visual_cx
            .background_executor
            .advance_clock(MONITOR_POLL_INTERVAL);
        visual_cx.run_until_parked();
    }

    /// Whether the window shows a dialog that is not closing.
    ///
    /// ### Arguments
    /// - `visual_cx`: The visual test context driving the window
    ///
    /// ### Returns
    /// - `bool`: `true` when a dialog is open
    fn has_open_dialog(visual_cx: &mut VisualTestContext) -> bool {
        visual_cx.update(WindowExt::has_active_dialog)
    }

    /// Post a host-key prompt in `pending_host_key`, as the worker's host-key callback does.
    ///
    /// ### Arguments
    /// - `pending_host_key`: Host-key request slot read by the monitor
    ///
    /// ### Returns
    /// - `mpsc::Receiver<HostKeyDecision>`: The channel the prompt dialog answers on
    fn post_host_key_prompt(pending_host_key: &PendingHostKey) -> mpsc::Receiver<HostKeyDecision> {
        let (decision_tx, decision_rx) = mpsc::channel();
        *pending_host_key.lock() = Some(HostKeyRequest {
            fingerprint: "SHA256:test".to_string(),
            host: "example.com".to_string(),
            port: 22,
            decision_tx,
        });
        decision_rx
    }

    /// Spawn a worker that publishes a successful save once released.
    ///
    /// ### Arguments
    /// - `finished`: Completion flag shared with the monitor
    /// - `pending_save`: Outcome slot shared with the monitor
    ///
    /// ### Returns
    /// - `(JoinHandle<()>, mpsc::Sender<()>, mpsc::Receiver<()>)`: The worker, the sender
    ///   releasing it, and the receiver signalled once it has published
    fn spawn_releasable_worker(
        finished: &Arc<AtomicBool>,
        pending_save: &PendingSave,
    ) -> (JoinHandle<()>, mpsc::Sender<()>, mpsc::Receiver<()>) {
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (published_tx, published_rx) = mpsc::channel::<()>();
        let finished = Arc::clone(finished);
        let pending_save = Arc::clone(pending_save);
        let worker = thread::spawn(move || {
            release_rx.recv().ok();
            Fulgur::publish_remote_save_outcome(&finished, &pending_save, Ok(()));
            published_tx.send(()).ok();
        });
        (worker, release_tx, published_rx)
    }

    #[gpui_kit::test]
    fn test_ssh_monitor_waits_for_worker_past_prompt_timeout(cx: &mut gpui_kit::TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let finished = Arc::new(AtomicBool::new(false));
        let pending_save = PendingSave::default();
        let (worker, release_tx, published_rx) = spawn_releasable_worker(&finished, &pending_save);
        let monitor = start_save_monitor(
            &mut visual_cx,
            &fulgur,
            worker,
            Arc::clone(&finished),
            pending_save,
            PendingHostKey::default(),
        );

        visual_cx
            .background_executor
            .advance_clock(SSH_USER_PROMPT_TIMEOUT * 2);
        visual_cx.run_until_parked();
        assert!(
            monitor.delivered.borrow().is_none(),
            "a worker still transferring must not be reported as timed out"
        );

        release_tx
            .send(())
            .expect("worker is waiting to be released");
        published_rx
            .recv_timeout(WORKER_DEADLINE)
            .expect("worker published its outcome");
        run_monitor_poll(&mut visual_cx);
        assert_eq!(*monitor.delivered.borrow(), Some(Ok(())));
        assert!(monitor.worker_ended.get());
    }

    #[gpui_kit::test]
    fn test_ssh_monitor_closes_unanswered_prompt_on_cancel(cx: &mut gpui_kit::TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let finished = Arc::new(AtomicBool::new(false));
        let pending_save = PendingSave::default();
        let pending_host_key = PendingHostKey::default();
        let (worker, release_tx, _published_rx) = spawn_releasable_worker(&finished, &pending_save);
        let decision_rx = post_host_key_prompt(&pending_host_key);
        let monitor = start_save_monitor(
            &mut visual_cx,
            &fulgur,
            worker,
            Arc::clone(&finished),
            pending_save,
            pending_host_key,
        );

        run_monitor_poll(&mut visual_cx);
        assert!(
            has_open_dialog(&mut visual_cx),
            "the monitor shows the host-key prompt"
        );

        monitor.cancel_flag.store(true, Ordering::Release);
        run_monitor_poll(&mut visual_cx);
        assert!(
            !has_open_dialog(&mut visual_cx),
            "a cancelled operation must not leave its prompt open"
        );
        assert!(
            matches!(
                decision_rx.try_recv(),
                Err(mpsc::TryRecvError::Disconnected)
            ),
            "closing the prompt must not answer it"
        );
        assert!(monitor.delivered.borrow().is_none());
        release_tx.send(()).ok();
    }

    #[gpui_kit::test]
    fn test_ssh_monitor_reports_a_cancelled_worker_only_once_it_ended(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let finished = Arc::new(AtomicBool::new(false));
        let pending_save = PendingSave::default();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (ended_tx, ended_rx) = mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            release_rx.recv().ok();
            drop(ended_tx);
        });
        let monitor = start_save_monitor(
            &mut visual_cx,
            &fulgur,
            worker,
            finished,
            pending_save,
            PendingHostKey::default(),
        );

        monitor.cancel_flag.store(true, Ordering::Release);
        run_monitor_poll(&mut visual_cx);
        run_monitor_poll(&mut visual_cx);
        assert!(
            !monitor.worker_ended.get(),
            "a cancelled worker may still be writing"
        );

        release_tx
            .send(())
            .expect("worker is waiting to be released");
        assert!(ended_rx.recv_timeout(WORKER_DEADLINE).is_err());
        let deadline = Instant::now() + WORKER_DEADLINE;
        while !monitor.worker_ended.get() {
            assert!(Instant::now() < deadline, "the worker's end went unnoticed");
            thread::sleep(Duration::from_millis(1));
            run_monitor_poll(&mut visual_cx);
        }
        assert!(monitor.delivered.borrow().is_none());
    }

    #[gpui_kit::test]
    fn test_ssh_monitor_closes_unanswered_prompt_on_completion(cx: &mut gpui_kit::TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let finished = Arc::new(AtomicBool::new(false));
        let pending_save = PendingSave::default();
        let pending_host_key = PendingHostKey::default();
        let (worker, release_tx, published_rx) = spawn_releasable_worker(&finished, &pending_save);
        let _decision_rx = post_host_key_prompt(&pending_host_key);
        let monitor = start_save_monitor(
            &mut visual_cx,
            &fulgur,
            worker,
            Arc::clone(&finished),
            pending_save,
            pending_host_key,
        );

        run_monitor_poll(&mut visual_cx);
        assert!(
            has_open_dialog(&mut visual_cx),
            "the monitor shows the host-key prompt"
        );

        // The worker ends with the prompt unanswered, as after a prompt timeout.
        release_tx
            .send(())
            .expect("worker is waiting to be released");
        published_rx
            .recv_timeout(WORKER_DEADLINE)
            .expect("worker published its outcome");
        run_monitor_poll(&mut visual_cx);
        assert!(
            !has_open_dialog(&mut visual_cx),
            "a finished operation must not leave its prompt open"
        );
        assert_eq!(*monitor.delivered.borrow(), Some(Ok(())));
    }

    #[gpui_kit::test]
    fn test_ssh_monitor_reports_worker_that_stopped_without_outcome(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        // Ends without publishing, as a panicking worker does.
        let worker = thread::spawn(|| {});
        let deadline = Instant::now() + WORKER_DEADLINE;
        while !worker.is_finished() {
            assert!(Instant::now() < deadline, "the worker thread never ended");
            thread::sleep(Duration::from_millis(1));
        }
        let monitor = start_save_monitor(
            &mut visual_cx,
            &fulgur,
            worker,
            Arc::new(AtomicBool::new(false)),
            PendingSave::default(),
            PendingHostKey::default(),
        );

        run_monitor_poll(&mut visual_cx);
        assert_eq!(
            *monitor.delivered.borrow(),
            Some(Err(worker_stopped_message()))
        );
    }
}
