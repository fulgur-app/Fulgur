use crate::fulgur::{
    Fulgur,
    tab::{Tab, TabId},
    ui::tabs::editor_tab::{EditorTab, TabTransferData},
    window_manager::WindowManager,
};
use gpui_kit::{App, Context, Window, WindowId};

impl Fulgur {
    /// Extract all transferable state from an editor tab identified by `tab_id`.
    ///
    /// ### Arguments
    /// - `tab_id`: The unique ID of the tab to snapshot
    /// - `cx`: The application context (read-only)
    ///
    /// ### Returns
    /// - `Some(TabTransferData)`: Snapshot of all transferable tab state
    /// - `None`: If `tab_id` does not refer to an existing editor tab
    pub fn extract_tab_transfer_data(&self, tab_id: TabId, cx: &App) -> Option<TabTransferData> {
        let tab = self
            .tabs
            .iter()
            .map(|t| t.read(cx))
            .find(|t| t.id() == tab_id)?;
        let editor = tab.as_editor()?;
        let content_state = editor.content.read(cx);
        Some(TabTransferData {
            title: editor.title.clone(),
            content: content_state.text().to_string(),
            location: editor.location.clone(),
            modified: editor.modified,
            original_content_hash: editor.original_content_hash,
            original_content_len: editor.original_content_len,
            saved_baseline_known: editor.saved_baseline_known,
            encoding: editor.encoding.clone(),
            line_ending: editor.line_ending,
            saved_line_ending: editor.saved_line_ending,
            lossy_decode: editor.lossy_decode,
            language: editor.language,
            language_override: editor.language_override,
            soft_wrap_override: editor.soft_wrap_override,
            show_markdown_toolbar: editor.show_markdown_toolbar,
            show_markdown_preview: editor.show_markdown_preview,
            file_size_bytes: editor.file_size_bytes,
            file_last_modified: editor.file_last_modified,
            file_missing: editor.file_missing,
            remote_baseline: editor.remote_baseline.clone(),
            selections: content_state.selections(),
            csv_view_mode: editor.csv_view_mode,
            csv_delimiter: editor.csv_delimiter,
            color_tag: editor.color_tag,
            log_view: editor.log_view,
            read_only: editor.read_only,
            awaiting_content: editor.awaiting_content,
            search: editor
                .search_bar
                .as_ref()
                .map(|tab_bar| tab_bar.bar.read(cx).snapshot(cx)),
            color_picker: editor
                .color_picker_bar
                .as_ref()
                .map(|tab_bar| tab_bar.bar.read(cx).snapshot()),
            word_count_choice: editor.word_count_choice(),
        })
    }

    /// Send an editor tab to another open window.
    ///
    /// Called from the render loop when `pending_tab_transfer` is set. Creates
    /// the `EditorTab`, starts file-watching if applicable, activates the new
    /// tab through `activate_tab`, restores its search bar without moving the
    /// caret and its color picker bar, then persists state.
    ///
    /// ### Arguments
    /// - `tab_id`: The editor tab to send
    /// - `target`: The window receiving the tab
    /// - `cx`: The context of the window the tab leaves
    pub(crate) fn send_tab_to_window(
        &self,
        tab_id: TabId,
        target: WindowId,
        cx: &mut Context<Self>,
    ) {
        let source = self.window_id;
        cx.defer(move |cx| Self::move_tab_between_windows(tab_id, source, target, cx));
    }

    /// Move an editor tab from one window to another in a single step.
    ///
    /// ### Arguments
    /// - `tab_id`: The editor tab to move
    /// - `source`: The window the tab leaves
    /// - `target`: The window receiving the tab, brought to the front
    /// - `cx`: The application context
    pub(crate) fn move_tab_between_windows(
        tab_id: TabId,
        source: WindowId,
        target: WindowId,
        cx: &mut App,
    ) {
        let Some((source_handle, source_fulgur)) = WindowManager::resolve_window(source, cx) else {
            log::warn!("Cannot move tab {tab_id:?}: its window {source:?} is closed");
            return;
        };
        let Some((target_handle, target_fulgur)) = WindowManager::resolve_window(target, cx) else {
            log::warn!("Cannot move tab {tab_id:?}: the target window {target:?} is closed");
            return;
        };
        let Some(data) = source_fulgur.read(cx).extract_tab_transfer_data(tab_id, cx) else {
            log::warn!("Cannot move tab {tab_id:?}: it is no longer an open editor tab");
            return;
        };
        let received = target_handle.update(cx, |_, window, cx| {
            target_fulgur.update(cx, |fulgur, cx| {
                fulgur.receive_transferred_tab(data, window, cx);
            });
            window.activate_window();
        });
        if let Err(e) = received {
            log::error!("Failed to move tab {tab_id:?} to window {target:?}: {e}");
            return;
        }
        let released = source_handle.update(cx, |_, window, cx| {
            source_fulgur.update(cx, |fulgur, cx| {
                fulgur.release_sent_tab(tab_id, window, cx);
            });
        });
        if let Err(e) = released {
            log::error!("Failed to remove moved tab {tab_id:?} from window {source:?}: {e}");
        }
    }

    /// Create a tab in this window from the state of a tab leaving another one.
    ///
    /// ### Arguments
    /// - `data`: The state captured by `extract_tab_transfer_data`
    /// - `window`: The target window context
    /// - `cx`: The application context
    pub(crate) fn receive_transferred_tab(
        &mut self,
        mut data: TabTransferData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.allocate_tab_id();
        let search = data.search.take();
        let color_picker = data.color_picker.take();
        let local_path = data.location.local_path().cloned();
        let tab = EditorTab::from_transfer(id, data, window, cx, &self.settings.editor_settings);
        self.tabs.push(Tab::Editor(tab).into_entity(cx));
        if let Some(path) = local_path {
            self.watch_file(&path);
        }
        // Also turns tailing on for a log view tab, through `resume_log_view`.
        self.activate_tab(id, window, cx);
        if let Some(snapshot) = search
            && let Some(bar) = self.ensure_search_bar(id, window, cx)
        {
            bar.update(cx, |bar, cx| bar.restore(snapshot, window, cx));
        }
        if let Some(snapshot) = color_picker
            && let Some(bar) = self.ensure_color_picker_bar(id, window, cx)
        {
            bar.update(cx, |bar, cx| bar.restore(snapshot, window, cx));
        }
        self.save_state_async(cx, window);
    }

    /// Remove a tab that another window now holds.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab that was sent
    /// - `window`: The source window context
    /// - `cx`: The application context
    pub(crate) fn release_sent_tab(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remove_tab_by_id(tab_id, window, cx);
        if self.tabs.is_empty() {
            self.finish_window_close(window, cx);
            return;
        }
        self.save_state_async(cx, window);
    }
}
