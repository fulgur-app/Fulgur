use super::super::remote_types::RemoteSavedContent;
use crate::fulgur::i18n::ts;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{
    Fulgur,
    editor_tab::TabLocation,
    sync::ssh::sftp::{RemoteConflict, RemoteWriteOutcome},
    ui::dialogs::save_conflict::ConflictedFile,
};
use gpui_kit::component::{WindowExt, notification::NotificationType};

impl Fulgur {
    /// Apply a completed remote-save result on the UI thread.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable editor-tab id associated with the save request
    /// - `request_id`: Monotonic save request token used to ignore stale completions
    /// - `saved_content`: Snapshot that was sent to the remote host, with its line-ending style
    /// - `result`: Save outcome from the worker task
    /// - `window`: The window used to report a failure or a conflict
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the file was written and the tab's baseline was updated
    pub(super) fn handle_remote_save_result(
        &mut self,
        tab_id: TabId,
        request_id: u64,
        saved_content: &RemoteSavedContent,
        result: Result<RemoteWriteOutcome, String>,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> bool {
        if self.latest_remote_save_request_by_tab.get(&tab_id).copied() != Some(request_id) {
            return false;
        }
        self.latest_remote_save_request_by_tab.remove(&tab_id);

        match result {
            Ok(RemoteWriteOutcome::Written(version)) => {
                let updated = self
                    .update_editor_tab(tab_id, cx, |editor_tab, cx| {
                        // Keep async save semantics correct: if content changed after dispatch,
                        // this remains dirty because baseline is set to the persisted snapshot.
                        editor_tab
                            .set_saved_baseline(&saved_content.text, saved_content.line_ending);
                        editor_tab.modified = false;
                        editor_tab.modified = editor_tab.content_differs_from_original(cx);
                        editor_tab.file_size_bytes = version.size;
                        editor_tab.record_disk_version(version.modified());
                        cx.notify();
                    })
                    .is_some();
                if updated {
                    self.inflight_content_loads.remove(&tab_id);
                    cx.notify();
                    crate::fulgur::state::schedule_session_autosave(cx);
                }
                updated
            }
            Ok(RemoteWriteOutcome::Refused(conflict)) => {
                self.cancel_close_after_failed_save(tab_id, cx);
                self.report_remote_save_conflict(tab_id, conflict, window, cx);
                false
            }
            Err(msg) => {
                self.cancel_close_after_failed_save(tab_id, cx);
                window.push_notification(
                    (
                        NotificationType::Error,
                        ts!("notification.remote.save_failed", error = msg),
                    ),
                    cx,
                );
                false
            }
        }
    }

    /// Stop tracking a remote save whose worker ended, then continue the close work
    /// that was waiting for it.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable editor-tab id associated with the save request
    /// - `request_id`: The save request whose worker ended, whatever its outcome
    /// - `window`: The window that started the save
    /// - `cx`: The application context
    pub(super) fn finish_remote_save_worker(
        &mut self,
        tab_id: TabId,
        request_id: u64,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        self.inflight_remote_saves.remove(&request_id);
        self.resume_after_save(tab_id, window, cx);
    }

    /// Ask the user how to resolve a remote save refused because of the version the
    /// server holds.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable id of the tab whose save was refused
    /// - `conflict`: Why the save was refused
    /// - `window`: The window owning the tab
    /// - `cx`: The application context
    fn report_remote_save_conflict(
        &mut self,
        tab_id: TabId,
        conflict: RemoteConflict,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let location = self
            .tab_entity_of(tab_id, cx)
            .and_then(|tab| Some(tab.read(cx).as_editor()?.location.clone()));
        let Some(TabLocation::Remote(spec)) = location else {
            return;
        };
        log::warn!(
            "Not saving {} on {}: {}",
            spec.path,
            spec.host,
            match conflict {
                RemoteConflict::Changed => "it changed since it was last loaded or saved",
                RemoteConflict::UnknownBaseline => "the version the edits are based on is unknown",
            }
        );
        self.show_save_conflict_dialog(
            ConflictedFile::Remote { spec, conflict },
            tab_id,
            window,
            cx,
        );
    }
}
