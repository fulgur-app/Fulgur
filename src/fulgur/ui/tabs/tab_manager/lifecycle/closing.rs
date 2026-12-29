use crate::fulgur::{
    Fulgur,
    tab::{Tab, TabId},
};
use gpui_kit::{Context, Window};

impl Fulgur {
    /// Close a tab
    ///
    /// ### Arguments
    /// - `tab_id`: The ID of the tab to close
    /// - `window`: The window to close the tab in
    /// - `cx`: The application context
    pub fn close_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t.read(cx).id() == tab_id) {
            return;
        }
        if self.defer_tab_close_for_pending_save(tab_id) {
            return;
        }

        if self.check_tab_modified(tab_id, cx) {
            self.show_unsaved_changes_dialog(window, cx, move |this, window, cx| {
                this.close_single_tab(tab_id, window, cx);
                this.save_state_async(cx, window);
            });
        } else {
            self.close_single_tab(tab_id, window, cx);
            self.focus_active_tab(window, cx);
            self.save_state_async(cx, window);
        }
    }

    /// Close the currently active tab
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab_id) = self.active_tab_id {
            self.close_tab(tab_id, window, cx);
        }
    }

    /// Re-anchor the active tab after a removal and manage the focus
    ///
    /// ### Arguments
    /// - `window`: The window to close the tab in
    /// - `cx`: The application context
    /// - `pos`: The position the removed tab occupied before removal
    pub fn close_tab_manage_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        pos: usize,
    ) {
        if self.tabs.is_empty() {
            self.active_tab_id = None;
        } else if self.active_tab_index(cx).is_none() {
            let fallback = pos.min(self.tabs.len() - 1);
            if let Some(fallback_id) = self.tabs.get(fallback).map(|t| t.read(cx).id()) {
                self.activate_fallback_tab(fallback_id, window, cx);
            }
        }

        self.focus_active_tab(window, cx);
    }

    /// Close all tabs
    ///
    /// ### Arguments
    /// - `window`: The window to close all tabs in
    /// - `cx`: The application context
    pub fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let spared_blank_id = self.blank_tab_spared_by_bulk_close(cx);
        let tab_ids: Vec<TabId> = self
            .tabs
            .iter()
            .map(|t| t.read(cx).id())
            .filter(|id| Some(*id) != spared_blank_id)
            .collect();
        for tab_id in tab_ids {
            if !self.tabs.iter().any(|t| t.read(cx).id() == tab_id) {
                continue;
            }
            if self.defer_tab_close_for_pending_save(tab_id) {
                continue;
            }
            if self.check_tab_modified(tab_id, cx) {
                if let Some(pos) = self.tab_index_of(tab_id, cx) {
                    self.set_active_tab(pos, window, cx);
                }
                self.show_unsaved_changes_dialog(window, cx, move |this, window, cx| {
                    this.remove_closed_tab(tab_id, window, cx);
                    if this.tabs.is_empty() {
                        this.active_tab_id = None;
                        this.save_state_async(cx, window);
                        cx.notify();
                    } else {
                        this.close_all_tabs(window, cx);
                    }
                });
                return;
            }
            self.remove_closed_tab(tab_id, window, cx);
        }
        if self.tabs.is_empty() {
            self.active_tab_id = None;
        }
        self.save_state_async(cx, window);
        cx.notify();
    }

    /// Close all tabs to the left of the specified index
    ///
    /// ### Arguments
    /// - `index`: The index of the tab (tabs to the left will be closed)
    /// - `window`: The window to close tabs in
    /// - `cx`: The application context
    pub fn close_tabs_to_left(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index == 0 || index >= self.tabs.len() {
            return;
        }
        let keep_id = self.tabs[index].read(cx).id();
        let spared_source_id = self.preview_source_id(keep_id, cx);
        let tab_ids: Vec<TabId> = self.tabs[0..index]
            .iter()
            .map(|t| t.read(cx).id())
            .filter(|id| Some(*id) != spared_source_id)
            .collect();
        for tab_id in tab_ids {
            if !self.tabs.iter().any(|t| t.read(cx).id() == tab_id) {
                continue;
            }
            if self.defer_tab_close_for_pending_save(tab_id) {
                continue;
            }
            if self.check_tab_modified(tab_id, cx) {
                if let Some(pos) = self.tab_index_of(tab_id, cx) {
                    self.set_active_tab(pos, window, cx);
                }
                self.show_unsaved_changes_dialog(window, cx, move |this, window, cx| {
                    this.remove_closed_tab(tab_id, window, cx);
                    if let Some(boundary_index) = this.tab_index_of(keep_id, cx)
                        && boundary_index > 0
                    {
                        this.close_tabs_to_left(boundary_index, window, cx);
                        return;
                    }
                    this.save_state_async(cx, window);
                    cx.notify();
                });
                return;
            }
            self.remove_closed_tab(tab_id, window, cx);
        }
        self.save_state_async(cx, window);
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    /// Close all tabs to the right of the specified index
    ///
    /// ### Arguments
    /// - `index`: The index of the tab (tabs to the right will be closed)
    /// - `window`: The window to close tabs in
    /// - `cx`: The application context
    pub fn close_tabs_to_right(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index + 1 >= self.tabs.len() {
            return;
        }
        let keep_id = self.tabs[index].read(cx).id();
        let spared_source_id = self.preview_source_id(keep_id, cx);
        let spared_blank_id = self.blank_tab_spared_by_bulk_close(cx);
        let tab_ids: Vec<TabId> = self.tabs[(index + 1)..]
            .iter()
            .map(|t| t.read(cx).id())
            .filter(|id| Some(*id) != spared_source_id)
            .filter(|id| Some(*id) != spared_blank_id)
            .collect();
        for tab_id in tab_ids {
            if !self.tabs.iter().any(|t| t.read(cx).id() == tab_id) {
                continue;
            }
            if self.defer_tab_close_for_pending_save(tab_id) {
                continue;
            }
            if self.check_tab_modified(tab_id, cx) {
                if let Some(pos) = self.tab_index_of(tab_id, cx) {
                    self.set_active_tab(pos, window, cx);
                }
                self.show_unsaved_changes_dialog(window, cx, move |this, window, cx| {
                    this.remove_closed_tab(tab_id, window, cx);
                    if let Some(boundary_index) = this.tab_index_of(keep_id, cx)
                        && boundary_index + 1 < this.tabs.len()
                    {
                        this.close_tabs_to_right(boundary_index, window, cx);
                        return;
                    }
                    this.save_state_async(cx, window);
                    cx.notify();
                });
                return;
            }
            self.remove_closed_tab(tab_id, window, cx);
        }
        self.save_state_async(cx, window);
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    /// Close all tabs except the specified one, which becomes the active tab
    ///
    /// ### Arguments
    /// - `keep_id`: The ID of the tab to keep open
    /// - `window`: The window to close tabs in
    /// - `cx`: The application context
    pub fn close_other_tabs(
        &mut self,
        keep_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.len() <= 1 || self.tab_index_of(keep_id, cx).is_none() {
            return;
        }
        let spared_source_id = self.preview_source_id(keep_id, cx);
        let spared_blank_id = self.blank_tab_spared_by_bulk_close(cx);
        let tab_ids: Vec<TabId> = self
            .tabs
            .iter()
            .map(|t| t.read(cx).id())
            .filter(|id| *id != keep_id && Some(*id) != spared_source_id)
            .filter(|id| Some(*id) != spared_blank_id)
            .collect();
        for tab_id in tab_ids {
            if !self.tabs.iter().any(|t| t.read(cx).id() == tab_id) {
                continue;
            }
            if self.defer_tab_close_for_pending_save(tab_id) {
                continue;
            }
            if self.check_tab_modified(tab_id, cx) {
                if let Some(pos) = self.tab_index_of(tab_id, cx) {
                    self.set_active_tab(pos, window, cx);
                }
                self.show_unsaved_changes_dialog(window, cx, move |this, window, cx| {
                    this.remove_closed_tab(tab_id, window, cx);
                    if this.tab_index_of(keep_id, cx).is_some() {
                        this.close_other_tabs(keep_id, window, cx);
                        return;
                    }
                    this.save_state_async(cx, window);
                    cx.notify();
                });
                return;
            }
            self.remove_closed_tab(tab_id, window, cx);
        }
        if let Some(keep_index) = self.tab_index_of(keep_id, cx) {
            self.set_active_tab(keep_index, window, cx);
        }
        self.save_state_async(cx, window);
        cx.notify();
    }

    /// Return the trailing blank tab a bulk close leaves open
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(TabId)`: The trailing blank tab to leave open
    /// - `None`: If the setting is off, or the last tab is not blank
    fn blank_tab_spared_by_bulk_close(&self, cx: &gpui_kit::App) -> Option<TabId> {
        self.settings
            .app_settings
            .new_tab_on_close
            .then(|| self.reusable_scratch_tab_id(cx))
            .flatten()
    }

    /// Remove the one tab the user closed, focusing the new tab this may open
    ///
    /// ### Description
    /// The new tab only takes the focus over from a closed active tab, so closing a
    /// background tab leaves the user where they are.
    ///
    /// ### Arguments
    /// - `tab_id`: The ID of the tab to remove
    /// - `window`: The window context
    /// - `cx`: The application context
    fn close_single_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let previous_active_id = self.active_tab_id;
        let opened_id = self.remove_closed_tab(tab_id, window, cx);
        // Looked up after the removal, which also closes the preview linked to an editor.
        let closed_active_tab =
            previous_active_id.is_some_and(|id| self.tab_index_of(id, cx).is_none());
        if closed_active_tab && let Some(opened_id) = opened_id {
            self.activate_tab(opened_id, window, cx);
        }
    }

    /// Remove a tab the user closed, opening a new one if the settings ask for it
    ///
    /// ### Description
    /// The new tab is appended in the background, unless no other tab is left. Closing a
    /// blank tab never opens a replacement, unless the user renamed or colored it.
    /// Removals the user did not ask for (transfers, failed loads, scratch reuse) must call
    /// `remove_tab_by_id` instead.
    ///
    /// ### Arguments
    /// - `tab_id`: The ID of the tab to remove
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(TabId)`: The id of the new tab this opened
    /// - `None`: If no new tab was opened
    fn remove_closed_tab(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        self.tab_index_of(tab_id, cx)?;
        let was_pristine = self
            .editor_tab(tab_id, cx)
            .is_some_and(|editor| editor.is_pristine_scratch(cx));
        self.remove_tab_by_id(tab_id, window, cx);
        if was_pristine
            || !self.settings.app_settings.new_tab_on_close
            || self.reusable_scratch_tab_id(cx).is_some()
        {
            return None;
        }
        let opened_id = self.push_untitled_tab(window, cx);
        if self.active_tab_id.is_none() {
            self.activate_tab(opened_id, window, cx);
        }
        cx.notify();
        Some(opened_id)
    }

    /// Find the source editor of a Markdown preview tab
    ///
    /// ### Arguments
    /// - `tab_id`: The ID of the candidate preview tab
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(TabId)`: The source editor of the preview tab `tab_id`
    /// - `None`: If `tab_id` is not an open Markdown preview tab
    fn preview_source_id(&self, tab_id: TabId, cx: &gpui_kit::App) -> Option<TabId> {
        self.tabs
            .iter()
            .map(|t| t.read(cx))
            .find(|t| t.id() == tab_id)?
            .as_markdown_preview()
            .map(|preview| preview.source_tab_id)
    }

    /// Check if a tab has unsaved modifications
    ///
    /// ### Arguments
    /// - `tab_id`: The ID of the tab to check
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `True`: If the tab has unsaved changes, `False` otherwise
    fn check_tab_modified(&self, tab_id: TabId, cx: &gpui_kit::App) -> bool {
        if let Some(Tab::Editor(editor_tab)) = self
            .tabs
            .iter()
            .map(|t| t.read(cx))
            .find(|t| t.id() == tab_id)
        {
            return editor_tab.modified;
        }
        false
    }

    /// Remove a tab by ID and manage focus
    ///
    /// ### Arguments
    /// - `tab_id`: The ID of the tab to remove
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn remove_tab_by_id(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pos) = self.tab_index_of(tab_id, cx) {
            let removed_tab = self.tabs[pos].read(cx);
            let path_to_unwatch = match removed_tab {
                Tab::Editor(editor_tab) => editor_tab.file_path().cloned(),
                _ => None,
            };
            let linked_preview_id = if matches!(removed_tab, Tab::Editor(_)) {
                self.tabs.iter().map(|t| t.read(cx)).find_map(|t| match t {
                    Tab::MarkdownPreview(p) if p.source_tab_id == tab_id => Some(p.id),
                    _ => None,
                })
            } else {
                None
            };
            // Dropping the entity releases the tab's content subscription and
            // the rest of its owned state with it.
            self.tabs.remove(pos);
            self.close_tab_manage_focus(window, cx, pos);
            self.inflight_content_loads.remove(&tab_id);
            self.latest_remote_open_request_by_tab.remove(&tab_id);
            self.latest_remote_save_request_by_tab.remove(&tab_id);
            self.clear_log_tail(tab_id);
            if let Some(path) = path_to_unwatch {
                self.release_file_watch(&path, cx);
            }
            if let Some(preview_id) = linked_preview_id
                && let Some(preview_pos) = self.tab_index_of(preview_id, cx)
            {
                self.tabs.remove(preview_pos);
                self.close_tab_manage_focus(window, cx, preview_pos);
            }
            cx.notify();
        }
    }
}
