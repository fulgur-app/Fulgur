use crate::fulgur::{
    Fulgur,
    tab::{Tab, TabId},
    ui::tabs::{
        editor_tab::{EditorTab, FromDuplicateParams, TabTitle},
        settings_tab::SettingsTab,
    },
};
use gpui_kit::component::select::{SearchableVec, SelectEvent};
use gpui_kit::{App, Context, SharedString, Window};

impl Fulgur {
    /// Create a new tab
    ///
    /// ### Arguments
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    pub fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.push_untitled_tab(window, cx);
        self.activate_tab(id, window, cx);
        self.save_state_async(cx, window);
    }

    /// Append a new empty untitled editor tab without activating it
    ///
    /// ### Arguments
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `TabId`: The id of the appended tab
    pub(super) fn push_untitled_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let id = self.allocate_tab_id();
        let tab = Tab::Editor(EditorTab::new(
            id,
            TabTitle::Untitled,
            window,
            cx,
            &self.settings.editor_settings,
        ));
        self.tabs.push(tab.into_entity(cx));
        id
    }

    /// Return the trailing empty scratch tab, appending one when the last tab is not
    ///
    /// The tab is not activated, so callers that run before the first render can
    /// select it themselves.
    ///
    /// ### Arguments
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `TabId`: The id of the reused or appended scratch tab
    pub(crate) fn trailing_scratch_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        match self.reusable_scratch_tab_id(cx) {
            Some(id) => id,
            None => self.push_untitled_tab(window, cx),
        }
    }

    /// Return the id of the last tab when it is an empty, unsaved scratch buffer
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(TabId)`: The id of the reusable last editor tab.
    /// - `None`: If the last tab is missing, not an editor, has a file, a name or a color, or has non-whitespace content.
    pub(super) fn reusable_scratch_tab_id(&self, cx: &App) -> Option<TabId> {
        let Tab::Editor(editor) = self.tabs.last()?.read(cx) else {
            return None;
        };
        editor.is_pristine_scratch(cx).then_some(editor.id)
    }

    /// Place a freshly built editor tab, reusing a trailing empty scratch tab
    ///
    /// ### Arguments
    /// - `tab`: The editor tab to place
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `usize`: The index where the tab was placed.
    pub fn place_editor_tab_reusing_scratch(
        &mut self,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if let Some(scratch_id) = self.reusable_scratch_tab_id(cx) {
            self.remove_tab_by_id(scratch_id, window, cx);
        }
        let id = tab.id();
        self.tabs.push(tab.into_entity(cx));
        self.activate_tab(id, window, cx);
        self.tabs.len() - 1
    }

    /// Open settings in a new tab or switch to existing settings tab
    ///
    /// ### Arguments
    /// - `window`: The window to open settings in
    /// - `cx`: The application context
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|t| matches!(t.read(cx), Tab::Settings(_)))
        {
            self.set_active_tab(index, window, cx);
        } else {
            let id = self.allocate_tab_id();
            let tab = SettingsTab::new(id, &self.settings.editor_settings.font_family, window, cx);
            let font_select_subscription = cx.subscribe(
                &tab.font_family_select,
                |this: &mut Self,
                 _,
                 ev: &SelectEvent<SearchableVec<SharedString>>,
                 cx: &mut Context<Self>| {
                    if let SelectEvent::Confirm(Some(value)) = ev {
                        this.settings.editor_settings.font_family = value.to_string();
                        let _ = this.update_and_propagate_settings(cx);
                    }
                },
            );
            self.font_select_subscription = Some(font_select_subscription);
            let settings_tab = Tab::Settings(tab);
            self.tabs.push(settings_tab.into_entity(cx));
            self.activate_tab(id, window, cx);
            self.save_state_async(cx, window);
        }
    }

    /// Duplicate a tab and insert it immediately to the right of the original
    ///
    /// The duplicate is an editor tab with the same content, language, encoding, and soft wrap choice, but no
    /// file path (it is treated as unsaved). Only editor tabs can be duplicated; calling this
    /// with the index of a non-editor tab is a no-op.
    ///
    /// ### Arguments
    /// - `index`: The index of the tab to duplicate
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn duplicate_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Editor(editor_tab)) = self.tabs.get(index).map(|tab| tab.read(cx)) else {
            return;
        };
        let current_content = editor_tab.content.read(cx).text().to_string();
        let language = editor_tab.language;
        let language_override = editor_tab.language_override;
        let soft_wrap_override = editor_tab.soft_wrap_override;
        let title = editor_tab.title.clone();
        let encoding = editor_tab.encoding.clone();
        let line_ending = editor_tab.line_ending;
        let lossy_decode = editor_tab.lossy_decode;
        let read_only = editor_tab.read_only;
        let settings = self.settings.editor_settings.clone();
        let id = self.allocate_tab_id();
        let mut new_tab = EditorTab::from_duplicate(
            FromDuplicateParams {
                id,
                title,
                current_content,
                encoding,
                line_ending,
                lossy_decode,
                language,
                language_override,
                soft_wrap_override,
            },
            window,
            cx,
            &settings,
        );
        if read_only {
            new_tab.make_read_only(cx);
        }
        let insert_pos = index + 1;
        self.tabs
            .insert(insert_pos, Tab::Editor(new_tab).into_entity(cx));
        self.activate_tab(id, window, cx);
        self.save_state_async(cx, window);
    }
}
