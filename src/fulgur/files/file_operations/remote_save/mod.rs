use super::{
    DiskChangePolicy,
    remote_ssh_task::{SshTaskContext, SshTaskKind, spawn_ssh_task},
    remote_types::{RemoteSaveRequest, RemoteSaveTaskParams},
};
use crate::fulgur::{
    Fulgur,
    editor_tab::TabLocation,
    sync::ssh::{
        self,
        sftp::{RemoteBaseline, RemoteWriteGuard, RemoteWriteOutcome},
    },
    ui::notifications::progress::CancelCallback,
};
use parking_lot::Mutex;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

mod result;

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "gpui-test-support"))]
mod close_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod conflict_tests;

/// Decide what a save attempt requires of the remote file it is about to replace.
///
/// ### Arguments
/// - `policy`: What the save does if the file changed on the server
/// - `baseline`: Version of the remote file the tab's buffer is based on
/// - `already_verified`: Whether an earlier attempt of the same save found the file
///   unchanged. That attempt may have been interrupted while writing, so a difference
///   from the baseline is then this save's own doing.
///
/// ### Returns
/// - `RemoteWriteGuard`: The guard to write under
fn remote_write_guard(
    policy: DiskChangePolicy,
    baseline: &RemoteBaseline,
    already_verified: bool,
) -> RemoteWriteGuard {
    match policy {
        DiskChangePolicy::Prompt if !already_verified => {
            RemoteWriteGuard::Unchanged(baseline.get())
        }
        DiskChangePolicy::Prompt | DiskChangePolicy::Overwrite => RemoteWriteGuard::Overwrite,
    }
}

impl Fulgur {
    /// Save a remote tab by resolving credentials then spawning an SSH/SFTP worker.
    ///
    /// ### Arguments
    /// - `window`: The window used to spawn dialog and monitoring tasks
    /// - `cx`: The application context
    /// - `request`: The tab, remote location, content snapshot and optional continuation
    pub(crate) fn save_remote_file(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        request: RemoteSaveRequest,
    ) {
        let RemoteSaveRequest {
            tab_id,
            spec,
            contents,
            bytes,
            disk_change_policy,
            on_saved,
        } = request;
        let baseline = self
            .tab_entity_of(tab_id, cx)
            .and_then(|tab| Some(tab.read(cx).as_editor()?.remote_baseline.clone()))
            .unwrap_or_default();
        let remote_save_queue = Arc::clone(&Fulgur::shared_state(cx).remote_save_queue);
        let saved_content = Arc::new(contents);
        let saved_bytes = Arc::new(bytes);

        self.with_resolved_remote_user(window, cx, spec, move |fulgur, spec, window, cx| {
            if let Some(tab_entity) = fulgur.tab_entity_of(tab_id, cx) {
                tab_entity.update(cx, |tab, _| {
                    if let Some(editor_tab) = tab.as_editor_mut()
                        && let TabLocation::Remote(remote_spec) = &mut editor_tab.location
                        && remote_spec.user != spec.user
                    {
                        remote_spec.user.clone_from(&spec.user);
                    }
                });
            }
            let request_id = fulgur.next_remote_request_id;
            fulgur.next_remote_request_id = fulgur.next_remote_request_id.wrapping_add(1);
            fulgur
                .latest_remote_save_request_by_tab
                .insert(tab_id, request_id);
            fulgur
                .inflight_remote_saves
                .insert(request_id, spec.clone());
            let remote_save_permit = remote_save_queue.enqueue(&spec);
            Self::spawn_ssh_save_task(
                window,
                cx,
                RemoteSaveTaskParams {
                    tab_id,
                    request_id,
                    spec,
                    saved_content: Arc::clone(&saved_content),
                    saved_bytes: Arc::clone(&saved_bytes),
                    disk_change_policy,
                    baseline: baseline.clone(),
                    remote_save_permit,
                    on_saved: on_saved.clone(),
                },
            );
        });
    }

    /// Spawn a blocking SSH/SFTP save worker with host-key UI monitoring.
    ///
    /// ### Arguments
    /// - `window`: The window context used to spawn the async monitor task
    /// - `cx`: The application context
    /// - `params`: All data required to run the remote save operation
    fn spawn_ssh_save_task(
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        params: RemoteSaveTaskParams,
    ) {
        let RemoteSaveTaskParams {
            tab_id,
            request_id,
            spec,
            saved_content,
            saved_bytes,
            disk_change_policy,
            baseline,
            remote_save_permit,
            on_saved,
        } = params;
        let pending_save_result: Arc<Mutex<Option<Result<RemoteWriteOutcome, String>>>> =
            Arc::new(Mutex::new(None));
        let destination_verified = AtomicBool::new(false);
        let pending_save_for_publish = Arc::clone(&pending_save_result);
        let content_for_thread = Arc::clone(&saved_bytes);

        let entity_weak = cx.entity().downgrade();
        let cancel_callback: Option<CancelCallback> = Some(Box::new(move |_window, cx| {
            if let Some(entity) = entity_weak.upgrade() {
                entity.update(cx, |fulgur, cx| {
                    if fulgur
                        .latest_remote_save_request_by_tab
                        .get(&tab_id)
                        .copied()
                        == Some(request_id)
                    {
                        fulgur.latest_remote_save_request_by_tab.remove(&tab_id);
                        fulgur.cancel_close_after_failed_save(tab_id, cx);
                    }
                });
            }
        }));
        spawn_ssh_task(
            window,
            cx,
            SshTaskContext {
                spec,
                kind: SshTaskKind::Save,
                cancel_callback,
                on_worker_ended: Some(Box::new(move |fulgur, window, cx| {
                    fulgur.finish_remote_save_worker(tab_id, request_id, window, cx);
                })),
            },
            move |session, spec, cancelled| {
                remote_save_permit.wait();
                // A save queued behind a slow one may have been cancelled while it waited.
                if cancelled.load(Ordering::Acquire) {
                    return Err(ssh::error::SshError::Cancelled);
                }
                let guard = remote_write_guard(
                    disk_change_policy,
                    &baseline,
                    destination_verified.load(Ordering::Acquire),
                );
                let outcome = ssh::sftp::write_remote_file(
                    session,
                    &spec.path,
                    content_for_thread.as_slice(),
                    guard,
                    || destination_verified.store(true, Ordering::Release),
                )?;
                if let RemoteWriteOutcome::Written(version) = outcome {
                    baseline.set(Some(version));
                }
                Ok(outcome)
            },
            move |save_finished, outcome| {
                Self::publish_remote_save_outcome(save_finished, &pending_save_for_publish, outcome)
            },
            move |_save_finished| pending_save_result.lock().take(),
            move |fulgur, result, window, cx| {
                let saved = fulgur.handle_remote_save_result(
                    tab_id,
                    request_id,
                    &saved_content,
                    result,
                    window,
                    cx,
                );
                if saved && let Some(on_saved) = &on_saved {
                    on_saved(fulgur, window, cx);
                }
            },
        );
    }

    /// Publish a remote-save outcome exactly once for a single save operation.
    ///
    /// ### Arguments
    /// - `save_finished`: Per-operation completion flag shared by worker and monitor
    /// - `pending_save`: Shared slot consumed by the monitor task
    /// - `outcome`: Save result to publish
    ///
    /// ### Returns
    /// - `true`: The outcome was accepted and stored
    /// - `false`: Another outcome already won the race and this one was ignored
    pub(super) fn publish_remote_save_outcome<Outcome>(
        save_finished: &AtomicBool,
        pending_save: &Mutex<Option<Result<Outcome, String>>>,
        outcome: Result<Outcome, String>,
    ) -> bool {
        if save_finished.swap(true, Ordering::AcqRel) {
            false
        } else {
            *pending_save.lock() = Some(outcome);
            true
        }
    }
}
