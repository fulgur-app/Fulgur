use super::super::SaveContinuation;
use super::super::notices::notice_file_name;
use super::snapshot::SnapshotFingerprint;
use crate::fulgur::editor_tab::EditorTab;
use crate::fulgur::i18n::ts;
use crate::fulgur::sync::ssh::url::format_remote_history_url;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{Fulgur, PendingSaveCloseAction};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, Window, WindowId};
use std::fs::Metadata;
use std::path::PathBuf;

/// Dispatch-time context of a background save, handed back to the completion
/// handler that runs on the UI thread once the write resolves.
pub(super) struct SaveCompletion {
    /// Stable identifier of the editor tab being saved
    pub(super) tab_id: TabId,
    /// Destination path of the write, as requested at dispatch
    pub(super) path: PathBuf,
    /// Runs after a successful write; dropped unrun when the save fails or is refused
    pub(super) on_saved: Option<SaveContinuation>,
}

/// The editor snapshot a save wrote to disk.
#[derive(Debug, Clone, Copy)]
pub(super) struct SavedSnapshot {
    /// Size of the written file content in bytes
    pub(super) byte_len: usize,
    /// Fingerprint and revision of the editor text that was written
    pub(super) fingerprint: SnapshotFingerprint,
}

impl SavedSnapshot {
    /// Make the written snapshot the tab's saved version.
    ///
    /// ### Arguments
    /// - `editor_tab`: The tab that was saved
    /// - `written`: Metadata of the file version the save produced
    /// - `cx`: The application context
    pub(super) fn record_on(&self, editor_tab: &mut EditorTab, written: &Metadata, cx: &App) {
        let SnapshotFingerprint {
            revision,
            content_hash,
            content_len,
            line_ending,
        } = self.fingerprint;
        editor_tab.mark_snapshot_as_saved(content_hash, content_len, revision, line_ending, cx);
        editor_tab.record_file_metadata(self.byte_len, written.modified().ok());
    }
}

impl Fulgur {
    /// Whether a save started from this window is still writing, locally or remotely.
    ///
    /// ### Returns
    /// - `true`: Ending the process now could interrupt a write
    /// - `false`: No save is running
    fn has_pending_saves(&self) -> bool {
        !self.inflight_saves.is_empty() || !self.inflight_remote_saves.is_empty()
    }

    /// Whether a tab still waits for the outcome of one of its saves.
    ///
    /// A cancelled remote save no longer counts, even while its worker winds down: only
    /// closing the process can interrupt that worker, not closing the tab.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab
    ///
    /// ### Returns
    /// - `true`: A local or remote save of the tab has yet to resolve
    /// - `false`: The tab has no pending save
    fn tab_awaits_save(&self, tab_id: TabId) -> bool {
        self.inflight_saves.contains_key(&tab_id)
            || self.latest_remote_save_request_by_tab.contains_key(&tab_id)
    }

    /// Name the destinations a queued close is waiting for.
    ///
    /// ### Arguments
    /// - `action`: The queued close; a quit covers every window
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<String>`: Local file names and remote URLs, sorted, without duplicates
    pub(crate) fn saves_awaited_by(&self, action: PendingSaveCloseAction, cx: &App) -> Vec<String> {
        let mut names = self.pending_save_names();
        if matches!(action, PendingSaveCloseAction::Quit { .. }) {
            for (_, other) in self.other_windows(cx) {
                names.extend(other.read(cx).pending_save_names());
            }
        }
        names.sort();
        names.dedup();
        names
    }

    /// Name the destination of every save in flight in this window.
    ///
    /// ### Returns
    /// - `Vec<String>`: Local file names and remote URLs, in no particular order
    fn pending_save_names(&self) -> Vec<String> {
        let local = self
            .inflight_saves
            .values()
            .map(|path| notice_file_name(path));
        let remote = self
            .inflight_remote_saves
            .values()
            .map(format_remote_history_url);
        local.chain(remote).collect()
    }

    /// Defer a tab close until its background save resolves.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab requested for close
    ///
    /// ### Returns
    /// - `true`: A save is pending and the close was queued
    /// - `false`: The tab has no pending save
    pub(crate) fn defer_tab_close_for_pending_save(&mut self, tab_id: TabId) -> bool {
        if !self.tab_awaits_save(tab_id) {
            return false;
        }
        self.pending_save_tab_closes.insert(tab_id);
        true
    }

    /// Defer an application or window close until every save in this
    /// window resolves.
    ///
    /// A pending application quit already covers this window, so a later
    /// window close request does not replace it.
    ///
    /// ### Arguments
    /// - `action`: Close operation to resume after all pending saves succeed
    ///
    /// ### Returns
    /// - `true`: At least one save is pending and the close was queued
    /// - `false`: There are no pending saves
    pub(crate) fn defer_close_for_pending_saves(&mut self, action: PendingSaveCloseAction) -> bool {
        if !self.has_pending_saves() {
            return false;
        }
        self.pending_save_tab_closes.clear();
        if action == PendingSaveCloseAction::Window && self.awaits_saves_before_quit() {
            return true;
        }
        self.pending_save_close_action = Some(action);
        true
    }

    /// Defer an application quit until no window has a save in flight.
    ///
    /// ### Arguments
    /// - `initiator`: Window whose quit request leads the close plan
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: At least one window has a save pending and the quit was queued
    /// - `false`: No window has a pending save
    pub(crate) fn defer_quit_for_pending_saves(
        &mut self,
        initiator: WindowId,
        cx: &mut Context<Self>,
    ) -> bool {
        let action = PendingSaveCloseAction::Quit { initiator };
        let mut deferred = self.defer_close_for_pending_saves(action);
        for (_, other) in self.other_windows(cx) {
            deferred |= other.update(cx, |this, _| this.defer_close_for_pending_saves(action));
        }
        deferred
    }

    /// Whether this window holds a queued application quit waiting for its saves.
    ///
    /// ### Returns
    /// - `true`: An application quit resumes when this window's saves resolve
    /// - `false`: No quit is waiting on this window
    fn awaits_saves_before_quit(&self) -> bool {
        matches!(
            self.pending_save_close_action,
            Some(PendingSaveCloseAction::Quit { .. })
        )
    }

    /// Forget a queued close and dismiss its prompt, in every window it spans.
    ///
    /// ### Arguments
    /// - `action`: The queued close; a quit is forgotten whichever window asked for it
    /// - `cx`: The application context
    pub(crate) fn clear_deferred_close(
        &mut self,
        action: PendingSaveCloseAction,
        cx: &mut Context<Self>,
    ) {
        self.clear_own_deferred_close(action);
        if matches!(action, PendingSaveCloseAction::Quit { .. }) {
            for (_, other) in self.other_windows(cx) {
                other.update(cx, |this, _| this.clear_own_deferred_close(action));
            }
        }
    }

    /// Forget a queued close and dismiss its prompt in this window only.
    ///
    /// ### Arguments
    /// - `action`: The queued close
    fn clear_own_deferred_close(&mut self, action: PendingSaveCloseAction) {
        self.pending_save_close_action
            .take_if(|pending| pending.has_same_scope(action));
        self.save_wait
            .take_if(|wait| wait.action.has_same_scope(action));
    }

    /// Continue close work that was waiting for saves, once a save has ended.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab whose save ended
    /// - `window`: Window containing the completed save
    /// - `cx`: Application context for resuming the deferred close
    pub(crate) fn resume_after_save(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_pending_saves()
            && let Some(action) = self.pending_save_close_action.take()
        {
            self.pending_save_tab_closes.clear();
            match action {
                PendingSaveCloseAction::Quit { initiator } => {
                    let another_window_still_saving = self
                        .other_windows(cx)
                        .iter()
                        .any(|(_, other)| other.read(cx).awaits_saves_before_quit());
                    if !another_window_still_saving {
                        self.clear_deferred_close(action, cx);
                        self.request_application_quit(initiator, cx);
                    }
                }
                PendingSaveCloseAction::Window => {
                    self.clear_deferred_close(action, cx);
                    if self.on_window_close_requested(window, cx) {
                        window.remove_window();
                    }
                }
            }
            return;
        }

        if self.pending_save_tab_closes.remove(&tab_id) {
            self.close_tab(tab_id, window, cx);
        }
    }

    /// Run the work a successful save was dispatched with, if any.
    ///
    /// ### Arguments
    /// - `completion`: Dispatch-time context of the save that succeeded
    /// - `window`: Window containing the completed save
    /// - `cx`: The application context
    pub(super) fn run_on_saved(
        &mut self,
        completion: &SaveCompletion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(on_saved) = &completion.on_saved {
            on_saved(self, window, cx);
        }
    }

    /// Cancel close work whose safety depended on a save that failed or was cancelled.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab whose save did not succeed
    /// - `cx`: The application context
    pub(crate) fn cancel_close_after_failed_save(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.pending_save_tab_closes.remove(&tab_id);
        if let Some(action) = self.pending_save_close_action {
            self.clear_deferred_close(action, cx);
        }
    }

    /// Report a failed background save while preserving the live dirty buffer.
    ///
    /// ### Arguments
    /// - `completion`: Dispatch-time context of the save that failed
    /// - `error`: The write error to report
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(super) fn handle_failed_save(
        completion: &SaveCompletion,
        error: &anyhow::Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::error!("Failed to save file {}: {error}", completion.path.display());
        window.push_notification(
            (
                NotificationType::Error,
                ts!(
                    "notification.save_named_failed",
                    name = notice_file_name(&completion.path),
                    error = error
                ),
            ),
            cx,
        );
        cx.notify();
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use crate::fulgur::ui::tabs::tab::TabId;
    use crate::fulgur::{Fulgur, PendingSaveCloseAction};
    use crate::test_support::{
        has_active_dialog, open_second_registered_window, setup_fulgur_with_root,
    };
    use gpui_kit::{AppContext, Entity, TestAppContext};

    /// Mark the window's last tab as having a background local save in flight.
    ///
    /// ### Arguments
    /// - `fulgur`: The window whose tab is being saved
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `TabId`: The id of the tab with the simulated save
    fn start_simulated_save(fulgur: &Entity<Fulgur>, cx: &mut TestAppContext) -> TabId {
        fulgur.update(cx, |this, cx| {
            let tab_id = this.tabs.last().expect("expected a tab").read(cx).id();
            this.inflight_saves
                .insert(tab_id, std::env::temp_dir().join("simulated-save.txt"));
            tab_id
        })
    }

    /// The close action a window is waiting to run once its saves resolve.
    ///
    /// ### Arguments
    /// - `fulgur`: The window to inspect
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `Some(PendingSaveCloseAction)`: The queued close action
    /// - `None`: No close is waiting on this window
    fn queued_close(
        fulgur: &Entity<Fulgur>,
        cx: &mut TestAppContext,
    ) -> Option<PendingSaveCloseAction> {
        fulgur.read_with(cx, |this, _| this.pending_save_close_action)
    }

    #[gpui_kit::test]
    fn test_quit_waits_for_a_save_in_another_window(cx: &mut TestAppContext) {
        let (first, mut visual_cx) = setup_fulgur_with_root(cx);
        let second = open_second_registered_window(&first, cx);
        let initiator = first.read_with(cx, |this, _| this.window_id);
        let tab_id = start_simulated_save(&second, cx);

        visual_cx.update(|window, cx| first.update(cx, |this, cx| this.quit(window, cx)));
        visual_cx.run_until_parked();

        let queued_quit = Some(PendingSaveCloseAction::Quit { initiator });
        assert_eq!(queued_close(&first, cx), None);
        assert_eq!(queued_close(&second, cx), queued_quit);
        let window_close_deferred = second.update(cx, |this, _| {
            this.defer_close_for_pending_saves(PendingSaveCloseAction::Window)
        });
        assert!(window_close_deferred);
        assert_eq!(
            queued_close(&second, cx),
            queued_quit,
            "a window close must not replace the queued application quit"
        );
        assert!(!has_active_dialog(&mut visual_cx));

        second.update(cx, |this, _| {
            this.inflight_saves.remove(&tab_id);
            this.pending_save_close_action = None;
        });
    }

    #[gpui_kit::test]
    fn test_last_window_to_finish_saving_resumes_the_quit_in_the_initiator(
        cx: &mut TestAppContext,
    ) {
        let (first, mut visual_cx) = setup_fulgur_with_root(cx);
        let second = open_second_registered_window(&first, cx);
        let first_tab = start_simulated_save(&first, cx);
        let second_tab = start_simulated_save(&second, cx);
        visual_cx.update(|window, cx| {
            first.update(cx, |this, cx| {
                this.settings.app_settings.confirm_exit = true;
                this.quit(window, cx);
            });
        });

        visual_cx.update(|window, cx| {
            first.update(cx, |this, cx| {
                this.inflight_saves.remove(&first_tab);
                this.resume_after_save(first_tab, window, cx);
            });
        });
        visual_cx.run_until_parked();
        assert!(
            !has_active_dialog(&mut visual_cx),
            "the quit must keep waiting while the other window is saving"
        );

        let second_handle = cx
            .update(|cx| cx.windows())
            .into_iter()
            .find(|handle| handle.window_id() == second.read_with(cx, |this, _| this.window_id))
            .expect("second window handle");
        cx.update_window(second_handle, |_, window, cx| {
            second.update(cx, |this, cx| {
                this.inflight_saves.remove(&second_tab);
                this.resume_after_save(second_tab, window, cx);
            });
        })
        .expect("second window must be live");
        visual_cx.run_until_parked();

        assert!(
            has_active_dialog(&mut visual_cx),
            "the quit confirmation must open in the window that requested the quit"
        );
    }

    #[gpui_kit::test]
    fn test_failed_save_cancels_the_queued_quit_in_every_window(cx: &mut TestAppContext) {
        let (first, mut visual_cx) = setup_fulgur_with_root(cx);
        let second = open_second_registered_window(&first, cx);
        let first_tab = start_simulated_save(&first, cx);
        let second_tab = start_simulated_save(&second, cx);
        visual_cx.update(|window, cx| first.update(cx, |this, cx| this.quit(window, cx)));

        second.update(cx, |this, cx| {
            this.inflight_saves.remove(&second_tab);
            this.cancel_close_after_failed_save(second_tab, cx);
        });

        assert_eq!(queued_close(&first, cx), None);
        assert_eq!(queued_close(&second, cx), None);
        first.update(cx, |this, _| {
            this.inflight_saves.remove(&first_tab);
        });
    }

    #[gpui_kit::test]
    fn test_quit_without_pending_saves_queues_nothing(cx: &mut TestAppContext) {
        let (first, mut visual_cx) = setup_fulgur_with_root(cx);
        let second = open_second_registered_window(&first, cx);
        let initiator = first.read_with(cx, |this, _| this.window_id);

        let deferred = visual_cx.update(|_, cx| {
            first.update(cx, |this, cx| {
                this.defer_quit_for_pending_saves(initiator, cx)
            })
        });

        assert!(!deferred);
        assert_eq!(queued_close(&first, cx), None);
        assert_eq!(queued_close(&second, cx), None);
    }
}
