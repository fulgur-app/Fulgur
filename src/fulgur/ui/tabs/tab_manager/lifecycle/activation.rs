use crate::fulgur::{
    Fulgur,
    tab::{Tab, TabId},
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, FocusHandle, Window};

impl Fulgur {
    /// Set the active tab by position, running every side effect of a tab switch
    ///
    /// ### Arguments
    /// - `index`: The index of the tab to set as active
    /// - `window`: The window to set the active tab in
    /// - `cx`: The application context
    pub fn set_active_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab_id) = self.tabs.get(index).map(|tab| tab.read(cx).id()) {
            self.activate_tab(tab_id, window, cx);
        }
    }

    /// Make a tab active and run every side effect of a tab switch
    ///
    /// ### Arguments
    /// - `tab_id`: The id of the tab to activate
    /// - `window`: The window to set the active tab in
    /// - `cx`: The application context
    pub fn activate_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_index_of(tab_id, cx).is_none() {
            return;
        }
        self.pending_initial_active_tab = None;
        self.switch_active_tab(tab_id, cx);
        self.run_tab_entry_effects(tab_id, window, cx);
        self.focus_active_tab(window, cx);
    }

    /// Point the active tab at another tab without its entry effects
    ///
    /// ### Arguments
    /// - `tab_id`: The id of the tab becoming active
    /// - `cx`: The application context
    fn switch_active_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if let Some(previous_id) = self.active_tab_id
            && previous_id != tab_id
        {
            self.stop_log_poll_task(previous_id);
        }
        if self.active_tab_id != Some(tab_id) {
            self.reveal_settings_group(tab_id, cx);
        }
        self.active_tab_id = Some(tab_id);
        // Deferred like every other tab bar scroll, so the latest request wins over an
        // older one (such as the restored tab's) still waiting for the bar's layout.
        self.request_tab_scroll(tab_id, cx);
        cx.notify();
    }

    /// Bring a settings tab coming back on screen to the group it was showing
    ///
    /// ### Arguments
    /// - `tab_id`: The id of the tab becoming active, ignored unless it is the settings tab
    /// - `cx`: The application context
    fn reveal_settings_group(&self, tab_id: TabId, cx: &mut App) {
        let settings_tab = self
            .tab_entity_of(tab_id, cx)
            .and_then(|tab| match tab.read(cx) {
                Tab::Settings(settings_tab) => Some(settings_tab.clone()),
                _ => None,
            });
        if let Some(settings_tab) = settings_tab {
            settings_tab.reveal_selected_group(cx);
        }
    }

    /// Run the effects a tab needs when it becomes the active one
    ///
    /// ### Arguments
    /// - `tab_id`: The id of the active tab
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    fn run_tab_entry_effects(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending_conflict_path = self
            .editor_tab(tab_id, cx)
            .and_then(|editor_tab| editor_tab.file_path())
            .filter(|path| {
                self.file_watch_state
                    .pending_conflicts
                    .contains(path.as_path())
            })
            .cloned();
        if let Some(path) = pending_conflict_path {
            self.file_watch_state.pending_conflicts.remove(&path);
            self.show_file_conflict_dialog(&path, tab_id, window, cx);
        }
        self.load_active_tab_pending_content(window, cx);
        // A placeholder log tab turns its log view on once its read lands.
        if self
            .editor_tab(tab_id, cx)
            .is_some_and(|editor_tab| editor_tab.log_view && !editor_tab.awaiting_content)
        {
            self.resume_log_view(tab_id, window, cx);
        }
    }

    /// Re-anchor the active tab on a neighbour after the active tab was removed
    ///
    /// ### Arguments
    /// - `tab_id`: The id of the neighbour taking over
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    pub(super) fn activate_fallback_tab(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_active_tab(tab_id, cx);
        cx.defer_in(window, move |this, window, cx| {
            if this.active_tab_id == Some(tab_id) {
                this.run_tab_entry_effects(tab_id, window, cx);
            }
        });
    }

    /// Resolve the focus handle of the view the active tab shows
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `FocusHandle`: The handle of the active editor tab's shown view, or the window's
    ///   own handle for any other tab
    pub(crate) fn active_view_focus_handle(&self, cx: &App) -> FocusHandle {
        self.get_active_editor_tab(cx).map_or_else(
            || self.focus_handle.clone(),
            |editor_tab| editor_tab.shown_view_focus_handle(cx),
        )
    }

    /// Focus the view the active tab shows, building its CSV table first if needed
    ///
    /// ### Arguments
    /// - `window`: The window to focus the tab in
    /// - `cx`: The application context
    pub fn focus_active_tab(&self, window: &mut Window, cx: &mut App) {
        let csv_table_warning = self.active_tab_entity(cx).and_then(|tab_entity| {
            tab_entity.update(cx, |tab, cx| match tab {
                Tab::Editor(editor_tab) if editor_tab.is_in_table_view() => {
                    editor_tab.ensure_csv_table(window, cx)
                }
                _ => None,
            })
        });
        if let Some(message) = csv_table_warning {
            window.push_notification((NotificationType::Warning, message), cx);
        }
        window.focus(&self.active_view_focus_handle(cx), cx);
    }
}
