use crate::fulgur::{
    Fulgur,
    tab::{Tab, TabId},
    ui::tabs::editor_tab::{EditorTab, TabTransferData},
};
use gpui_kit::{App, Context, Window};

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
            word_count_choice: editor.word_count_choice(),
        })
    }

    /// Create a tab in this window from a deferred transfer payload.
    ///
    /// Called from the render loop when `pending_tab_transfer` is set. Creates
    /// the `EditorTab`, starts file-watching if applicable, activates the new
    /// tab through `activate_tab`, restores its search bar without moving the
    /// caret, then persists state.
    ///
    /// ### Arguments
    /// - `window`: The target window context
    /// - `cx`: The application context
    pub fn handle_pending_tab_transfer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut data) = self.pending_tab_transfer.take() {
            let id = self.allocate_tab_id();
            let search = data.search.take();
            let local_path = data.location.local_path().cloned();
            let selections = data.selections.clone();
            let tab =
                EditorTab::from_transfer(id, data, window, cx, &self.settings.editor_settings);
            self.tabs.push(Tab::Editor(tab).into_entity(cx));
            self.pending_transfer_scroll = Some(selections);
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
            self.save_state_async(cx, window);
        }
    }

    /// Restore the transferred tab's selections again, now that it has a layout.
    ///
    /// Called from the render loop one frame after `handle_pending_tab_transfer`,
    /// ensuring the `EditorState` has gone through layout so the scroll that
    /// comes with setting the active selection can compute pixel offsets. The
    /// field is set by `handle_pending_tab_transfer` and consumed here on the
    /// following render cycle.
    ///
    /// ### Arguments
    /// - `window`: The target window context
    /// - `cx`: The application context
    pub fn handle_pending_transfer_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selections) = self.pending_transfer_scroll.take()
            && let Some(content) = self
                .get_active_editor_tab(cx)
                .map(|editor_tab| editor_tab.content.clone())
        {
            content.update(cx, |state, cx| {
                state.set_selections(selections, cx);
                state.focus(window, cx);
            });
        }
    }

    /// Remove a tab that was sent to another window.
    ///
    /// Called from the render loop when `pending_tab_removal` is set. Uses
    /// `remove_tab_by_id` so focus management, file-unwatching, and linked
    /// markdown-preview cleanup all happen correctly. If the removed tab was
    /// the last one in this window, the window itself is closed through the
    /// window-close lifecycle, which drops it from the session and the
    /// `WindowManager`.
    ///
    /// ### Arguments
    /// - `window`: The source window context
    /// - `cx`: The application context
    pub fn handle_pending_tab_removal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab_id) = self.pending_tab_removal.take() {
            self.remove_tab_by_id(tab_id, window, cx);
            if self.tabs.is_empty() {
                self.finish_window_close(window, cx);
                return;
            }
            self.save_state_async(cx, window);
        }
    }
}
