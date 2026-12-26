use super::super::DecodedContents;
use super::super::notices::{
    FileAction, binary_file_notice, notice_file_name, read_failure_notice,
};
use super::open_core::{FileReadOutcome, read_and_classify_file};
use crate::fulgur::{
    Fulgur,
    i18n::ts,
    tab::Tab,
    ui::tabs::{editor_tab::TabLocation, tab::TabId},
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{Context, Entity, SharedString, Window};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

impl Fulgur {
    /// Start reading the file of the active tab if it is still a placeholder.
    ///
    /// Does nothing for any other tab, or when that read is already running. A
    /// modified buffer is left alone, because the read would replace its text.
    /// A restored local tab normally starts its read at restore; this covers a
    /// placeholder that reached another window through a tab transfer.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn load_active_tab_pending_content(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let Some(editor_tab) = self.get_active_editor_tab(cx) else {
            return;
        };
        if !editor_tab.awaiting_content
            || editor_tab.modified
            || self.inflight_content_loads.contains(&editor_tab.id)
        {
            return;
        }
        let tab_id = editor_tab.id;
        match editor_tab.location.clone() {
            TabLocation::Remote(spec) => self.ensure_remote_tab_loaded(window, cx, tab_id, spec),
            TabLocation::Local(path) => {
                self.load_placeholder_file_content(tab_id, path, window, cx);
            }
            TabLocation::Untitled | TabLocation::Shared(_) => {}
        }
    }

    /// Refuse to write the active tab while it is a placeholder for a file.
    ///
    /// Its buffer is not the file's content, so a Save would replace the file
    /// with it and a Save As would write an empty copy. The read is started
    /// instead, so that the user can save again once the content has arrived.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The active tab is a placeholder and must not be written
    /// - `false`: The active tab can be saved
    pub(crate) fn refuse_save_of_unloaded_tab(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> bool {
        let is_placeholder = self
            .get_active_editor_tab(cx)
            .is_some_and(|editor_tab| editor_tab.awaiting_content);
        if !is_placeholder {
            return false;
        }
        self.load_active_tab_pending_content(window, cx);
        window.push_notification(
            (
                NotificationType::Warning,
                ts!("notification.remote.not_loaded_yet"),
            ),
            cx,
        );
        true
    }

    /// Start reading the file of a local placeholder tab on the background executor.
    ///
    /// Does nothing when a read for this tab is already running. The tab is
    /// resolved again by id once the read completes, so it may have been closed
    /// or moved to another window in the meantime.
    ///
    /// ### Arguments
    /// - `tab_id`: The placeholder tab waiting for the file
    /// - `path`: The local file to read
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    pub(crate) fn load_placeholder_file_content(
        &mut self,
        tab_id: TabId,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.inflight_content_loads.insert(tab_id) {
            return;
        }
        cx.spawn_in(window, async move |view, window| {
            let read_path = path.clone();
            let (outcome, disk_metadata) = window
                .background_executor()
                .spawn(async move { read_and_classify_file(&read_path) })
                .await;
            window
                .update(|window, cx| {
                    _ = view.update(cx, |this, cx| {
                        this.apply_placeholder_file_read(
                            tab_id,
                            &path,
                            outcome,
                            disk_metadata.as_ref(),
                            window,
                            cx,
                        );
                    });
                })
                .ok();
        })
        .detach();
    }

    /// Fill a placeholder tab with the file read for it, or drop the tab when
    /// the file cannot be shown.
    ///
    /// ### Arguments
    /// - `tab_id`: The placeholder tab the read was started for
    /// - `path`: The file that was read
    /// - `outcome`: The classified result of the read
    /// - `disk_metadata`: The file's metadata taken just before the read
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    fn apply_placeholder_file_read(
        &mut self,
        tab_id: TabId,
        path: &Path,
        outcome: FileReadOutcome,
        disk_metadata: Option<&Metadata>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inflight_content_loads.remove(&tab_id);
        self.file_watch_state.unchecked_restored_files.remove(path);
        let Some(tab_entity) = self.tab_entity_of(tab_id, cx) else {
            return;
        };
        let still_awaiting = tab_entity.read(cx).as_editor().is_some_and(|editor| {
            editor.awaiting_content && editor.file_path().is_some_and(|tab_path| tab_path == path)
        });
        if !still_awaiting {
            return;
        }
        match outcome {
            FileReadOutcome::Decoded(decoded) => {
                self.watch_file(path);
                self.fill_placeholder_tab(&tab_entity, path, decoded, disk_metadata, window, cx);
            }
            FileReadOutcome::Binary => {
                log::warn!("Closing restored tab {}: file looks binary", path.display());
                let notice = binary_file_notice(FileAction::Restore, &notice_file_name(path));
                self.drop_unloadable_placeholder(
                    tab_id,
                    (NotificationType::Warning, notice),
                    window,
                    cx,
                );
            }
            FileReadOutcome::Failed(error) => {
                log::warn!(
                    "Closing restored tab {}: cannot read file: {error}",
                    path.display()
                );
                let notice = read_failure_notice(FileAction::Restore, path, &error);
                self.drop_unloadable_placeholder(
                    tab_id,
                    (NotificationType::Error, notice),
                    window,
                    cx,
                );
            }
        }
    }

    /// Load the decoded file into a placeholder tab and unlock it.
    ///
    /// ### Arguments
    /// - `tab_entity`: The placeholder tab
    /// - `path`: The file that was read
    /// - `decoded`: The decoded file contents
    /// - `disk_metadata`: The file's metadata taken just before the read
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    fn fill_placeholder_tab(
        &mut self,
        tab_entity: &Entity<Tab>,
        path: &Path,
        decoded: DecodedContents,
        disk_metadata: Option<&Metadata>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let disk_modified = disk_metadata.and_then(|metadata| metadata.modified().ok());
        let opens_log_view = tab_entity.update(cx, |tab, cx| {
            tab.load_disk_contents(decoded, disk_modified, window, cx);
            let Some(editor_tab) = tab.as_editor_mut() else {
                return false;
            };
            // The placeholder sniffed its delimiter from an empty buffer.
            editor_tab.sniff_csv_state(cx);
            editor_tab.finish_awaiting_content(cx);
            cx.notify();
            editor_tab.log_view
        });
        let tab_id = tab_entity.read(cx).id();
        if let Some(disk_metadata) = disk_metadata {
            self.record_known_disk_state(path, disk_metadata, window, cx);
        }
        if opens_log_view && self.active_tab_id == Some(tab_id) {
            self.activate_log_view(tab_id, window, cx);
        }
        cx.notify();
    }

    /// Close a placeholder tab whose file cannot be shown, and tell the user why.
    ///
    /// A window left without tabs gets a fresh untitled one, as a restore that
    /// produced no tab does.
    ///
    /// ### Arguments
    /// - `tab_id`: The placeholder tab to close
    /// - `notice`: The notification kind and text explaining the removal
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    fn drop_unloadable_placeholder(
        &mut self,
        tab_id: TabId,
        notice: (NotificationType, SharedString),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = window.focused(cx);
        let active_tab_id = self.active_tab_id;
        self.remove_tab_by_id(tab_id, window, cx);
        if self.tabs.is_empty() {
            self.new_tab(window, cx);
        } else {
            self.save_state_async(cx, window);
        }
        let keeps_focus = self.active_tab_id == active_tab_id
            || window.has_active_dialog(cx)
            || window.has_active_sheet(cx);
        if let Some(focused) = focused.filter(|_| keeps_focus) {
            window.focus(&focused, cx);
        }
        let (kind, text) = notice;
        window.push_notification((kind, text), cx);
    }
}
