use super::super::{
    remote_ssh_task::{SshTaskContext, SshTaskKind, spawn_ssh_task},
    remote_types::{
        PendingRemoteOpenOutcome, RemoteOpenResult, RemoteOpenTaskParams, RemoteReloadGuard,
    },
};
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{Fulgur, ui::notifications::progress::CancelCallback};
use parking_lot::Mutex;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

impl Fulgur {
    /// Spawn the blocking SSH connect + file-read task plus a GPUI monitoring task.
    ///
    /// ### Arguments
    /// - `window`: The window context used to spawn the async monitoring task
    /// - `cx`: The application context
    /// - `params`: All data required to run the remote open operation
    pub(super) fn spawn_ssh_open_task(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        params: RemoteOpenTaskParams,
    ) {
        let RemoteOpenTaskParams {
            spec,
            target_tab_id,
            target_request_id,
            target_reload_guard,
            history_url,
        } = params;
        if let Some(tab_id) = target_tab_id {
            self.inflight_content_loads.insert(tab_id);
        }
        let pending_remote_open = Arc::clone(&self.pending_remote_open);
        let notification_tx = Fulgur::shared_state(cx).notification_tx.clone();

        let entity_weak = cx.entity().downgrade();
        let cancel_callback: Option<CancelCallback> = Some(Box::new(move |_window, cx| {
            if let Some(entity) = entity_weak.upgrade() {
                entity.update(cx, |fulgur, _cx| {
                    if let Some(tab_id) = target_tab_id {
                        fulgur.latest_remote_open_request_by_tab.remove(&tab_id);
                        fulgur.inflight_content_loads.remove(&tab_id);
                    }
                });
            }
        }));

        spawn_ssh_task(
            window,
            cx,
            SshTaskContext {
                spec,
                kind: SshTaskKind::Open,
                cancel_callback,
                on_worker_ended: None,
            },
            move |session, spec, _cancelled| {
                if target_tab_id.is_some() {
                    Self::read_remote_file_open_result(session, spec, &spec.path, &notification_tx)
                } else {
                    Self::resolve_remote_open_result(session, spec, &notification_tx)
                }
            },
            move |open_finished, outcome| {
                Self::publish_remote_open_outcome(
                    open_finished,
                    &pending_remote_open,
                    target_tab_id,
                    target_request_id,
                    target_reload_guard.clone(),
                    history_url.clone(),
                    outcome,
                )
            },
            |open_finished| open_finished.load(Ordering::Acquire).then_some(()),
            |_fulgur, (), _window, cx| cx.notify(),
        );
    }

    /// Publish a remote-open outcome exactly once for a single open operation.
    ///
    /// ### Arguments
    /// - `open_finished`: Per-operation completion flag shared by the worker and monitor task.
    /// - `pending_remote`: Queue of remote-open outcomes drained by the render loop.
    /// - `target_tab_id`: Existing tab id for a reload operation, or `None` for new-tab opens.
    /// - `target_request_id`: Monotonic request token used to reject stale completions.
    /// - `target_reload_guard`: Editor revision and source captured before a targeted reload.
    /// - `history_url`: Remote history URL to record if the location opens as asked.
    /// - `outcome`: Success or failure result to enqueue.
    ///
    /// ### Returns
    /// - `true`: The outcome was accepted and enqueued.
    /// - `false`: Another outcome already won the race and this one was ignored.
    pub(super) fn publish_remote_open_outcome(
        open_finished: &AtomicBool,
        pending_remote: &Mutex<Vec<PendingRemoteOpenOutcome>>,
        target_tab_id: Option<TabId>,
        target_request_id: Option<u64>,
        target_reload_guard: Option<RemoteReloadGuard>,
        history_url: Option<String>,
        outcome: Result<RemoteOpenResult, String>,
    ) -> bool {
        if open_finished.swap(true, Ordering::AcqRel) {
            false
        } else {
            pending_remote.lock().push(PendingRemoteOpenOutcome {
                target_tab_id,
                target_request_id,
                target_reload_guard,
                history_url,
                result: outcome,
            });
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::fulgur::files::file_operations::{RemoteFileResult, RemoteOpenResult};
    use crate::fulgur::files::line_ending::LineEnding;
    use crate::fulgur::{Fulgur, sync::ssh::url::RemoteSpec, ui::components_utils::UTF_8};
    use parking_lot::Mutex;
    use std::sync::atomic::AtomicBool;

    fn make_remote_result() -> RemoteOpenResult {
        RemoteOpenResult::File(RemoteFileResult {
            spec: RemoteSpec {
                host: "example.com".to_string(),
                port: 22,
                user: Some("alice".to_string()),
                path: "/tmp/test.txt".to_string(),
                password_in_url: None,
            },
            content: "ok".to_string(),
            encoding: UTF_8.to_string(),
            line_ending: LineEnding::Lf,
            lossy: false,
            file_size: 2,
            version: None,
        })
    }

    #[test]
    fn test_publish_remote_open_outcome_ignores_timeout_after_success() {
        let open_finished = AtomicBool::new(false);
        let pending_remote = Mutex::new(Vec::new());

        let published_success = Fulgur::publish_remote_open_outcome(
            &open_finished,
            &pending_remote,
            None,
            None,
            None,
            None,
            Ok(make_remote_result()),
        );
        let published_timeout = Fulgur::publish_remote_open_outcome(
            &open_finished,
            &pending_remote,
            None,
            None,
            None,
            None,
            Err("SSH connection timed out (60 s)".to_string()),
        );

        assert!(published_success, "first outcome should win");
        assert!(!published_timeout, "timeout must be ignored after success");
        let queue = pending_remote.lock();
        assert_eq!(queue.len(), 1, "only one outcome must be queued");
        assert!(
            queue[0].result.is_ok(),
            "queued outcome should be the success result"
        );
    }

    #[test]
    fn test_publish_remote_open_outcome_ignores_success_after_timeout() {
        let open_finished = AtomicBool::new(false);
        let pending_remote = Mutex::new(Vec::new());

        let published_timeout = Fulgur::publish_remote_open_outcome(
            &open_finished,
            &pending_remote,
            None,
            None,
            None,
            None,
            Err("SSH connection timed out (60 s)".to_string()),
        );
        let published_success = Fulgur::publish_remote_open_outcome(
            &open_finished,
            &pending_remote,
            None,
            None,
            None,
            None,
            Ok(make_remote_result()),
        );

        assert!(published_timeout, "first outcome should win");
        assert!(
            !published_success,
            "late success must be ignored after timeout"
        );
        let queue = pending_remote.lock();
        assert_eq!(queue.len(), 1, "only one outcome must be queued");
        assert!(
            queue[0].result.is_err(),
            "queued outcome should be the timeout result"
        );
    }
}
