use crate::fulgur::{
    Fulgur,
    settings::EditorSettings,
    state::schedule_session_autosave,
    ui::tabs::{
        editor_tab::{EditorTab, TabTitle, WORD_COUNT_DEBOUNCE},
        markdown_preview_tab::MarkdownPreviewTab,
        settings_tab::SettingsTab,
    },
};
use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::{App, AppContext, Context, Entity, SharedString, Window};
use std::path::Path;
use std::time::Duration;

/// Stable identifier of a tab, unique within a window for the process lifetime
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

impl std::fmt::Display for TabId {
    /// Format the tab ID as its raw numeric value
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TabId {
    /// Return the identifier that follows this one
    ///
    /// ### Returns
    /// - `TabId`: The next sequential tab identifier
    #[must_use]
    pub fn next(self) -> TabId {
        TabId(self.0 + 1)
    }
}

/// Enum representing different types of tabs
#[allow(clippy::large_enum_variant)]
pub enum Tab {
    Editor(EditorTab),
    Settings(SettingsTab),
    MarkdownPreview(MarkdownPreviewTab),
}

impl Tab {
    /// Get the tab ID
    ///
    /// ### Returns
    /// - `TabId`: The ID of the tab
    pub fn id(&self) -> TabId {
        match self {
            Tab::Editor(tab) => tab.id,
            Tab::Settings(tab) => tab.id,
            Tab::MarkdownPreview(tab) => tab.id,
        }
    }

    /// Get the tab title
    ///
    /// ### Arguments
    /// - `cx`: The application context, used to read a preview's source tab
    ///
    /// ### Returns
    /// - `SharedString`: The title of the tab
    pub fn title(&self, cx: &App) -> SharedString {
        match self {
            Tab::Editor(tab) => tab.title.display(),
            Tab::Settings(_) => SettingsTab::title(),
            Tab::MarkdownPreview(tab) => tab.title(cx),
        }
    }

    /// Check if the tab has been modified
    ///
    /// ### Returns
    /// - `True`: If the tab has been modified, `False` otherwise
    pub fn is_modified(&self) -> bool {
        match self {
            Tab::Editor(tab) => tab.modified,
            Tab::Settings(_) | Tab::MarkdownPreview(_) => false,
        }
    }

    /// Get the editor tab if this is an editor tab
    ///
    /// ### Returns
    /// - `Some(&EditorTab)`: The editor tab if this is an editor tab
    /// - `None`: If this is not an editor tab
    pub fn as_editor(&self) -> Option<&EditorTab> {
        match self {
            Tab::Editor(tab) => Some(tab),
            _ => None,
        }
    }

    /// Check whether this is an editor tab backed by the given file path
    ///
    /// ### Arguments
    /// - `path`: The file path to compare against
    ///
    /// ### Returns
    /// - `true`: If this is an editor tab whose file path equals `path`
    /// - `false`: Otherwise, including untitled, remote and non-editor tabs
    pub fn has_file_path(&self, path: &Path) -> bool {
        self.as_editor()
            .and_then(EditorTab::file_path)
            .is_some_and(|tab_path| tab_path == path)
    }

    /// Get the Markdown preview tab if this is a preview tab
    ///
    /// ### Returns
    /// - `Some(&MarkdownPreviewTab)`: The preview tab if this is a preview tab
    /// - `None`: If this is not a preview tab
    pub fn as_markdown_preview(&self) -> Option<&MarkdownPreviewTab> {
        match self {
            Tab::MarkdownPreview(tab) => Some(tab),
            _ => None,
        }
    }

    /// Get the editor tab mutably if this is an editor tab
    ///
    /// ### Returns
    /// - `Some(&mut EditorTab)`: The editor tab mutably if this is an editor tab
    /// - `None`: If this is not an editor tab
    pub fn as_editor_mut(&mut self) -> Option<&mut EditorTab> {
        match self {
            Tab::Editor(tab) => Some(tab),
            _ => None,
        }
    }

    /// Wrap this tab in its own entity, attaching the content subscription
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Entity<Tab>`: The tab wrapped in a new entity
    pub fn into_entity(self, cx: &mut App) -> Entity<Tab> {
        cx.new(|cx| {
            let mut tab = self;
            tab.attach_content_subscription(cx);
            if let Tab::Editor(editor_tab) = &mut tab {
                editor_tab.refresh_word_count(Duration::ZERO, cx);
            }
            tab
        })
    }

    /// Subscribe to the editor content so the tab keeps its own modified state
    ///
    /// ### Arguments
    /// - `cx`: The tab entity context
    pub fn attach_content_subscription(&mut self, cx: &mut Context<Tab>) {
        let Tab::Editor(editor_tab) = self else {
            return;
        };
        let content = editor_tab.content.clone();
        let subscription = cx.subscribe(&content, |this: &mut Tab, _, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            if let Tab::Editor(editor_tab) = this {
                editor_tab.record_content_change();
                if editor_tab.invalidate_csv_table_on_external_change(cx) {
                    cx.notify();
                }
                // In log view the tail task owns the buffer and advances the
                // saved baseline itself; the user cannot edit a read-only buffer.
                if editor_tab.log_view {
                    return;
                }
                if editor_tab.large_file {
                    if !editor_tab.modified {
                        editor_tab.modified = true;
                        cx.notify();
                    }
                    return;
                }
                editor_tab.refresh_word_count(WORD_COUNT_DEBOUNCE, cx);
                let old_modified = editor_tab.modified;
                editor_tab.check_modified(cx);
                if editor_tab.modified != old_modified {
                    cx.notify();
                }
                if !editor_tab.content_too_large_to_persist(cx) {
                    schedule_session_autosave(cx);
                }
            }
        });
        editor_tab.set_content_subscription(subscription);
    }

    /// Update the editor's display settings
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The tab entity context
    /// - `settings`: The editor settings to apply
    pub fn update_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Tab>,
        settings: &EditorSettings,
    ) {
        let Tab::Editor(editor_tab) = self else {
            return;
        };
        editor_tab.update_settings(window, cx, settings);
        editor_tab.sync_word_count(settings.show_word_count, cx);
    }

    /// Re-detect the language of the editor tab, unless the user picked it
    ///
    /// ### Arguments
    /// - `cx`: The tab entity context
    pub fn update_language(&mut self, cx: &mut Context<Tab>) {
        self.change_language(cx, EditorTab::update_language);
    }

    /// Rename an editor tab and re-detect its language from the new name
    ///
    /// ### Arguments
    /// - `name`: The new name, expected to be already trimmed and non-empty
    /// - `cx`: The tab entity context
    ///
    /// ### Returns
    /// - `bool`: `true` when the tab was renamed, `false` when it is not a renameable editor tab
    pub fn rename_editor(&mut self, name: &str, cx: &mut Context<Tab>) -> bool {
        let Some(editor_tab) = self.as_editor_mut() else {
            return false;
        };
        if !editor_tab.is_renameable() {
            return false;
        }
        editor_tab.rename_to(TabTitle::named(name.to_owned()));
        self.update_language(cx);
        cx.notify();
        true
    }

    /// Apply the language the user picked for the editor tab
    ///
    /// ### Arguments
    /// - `cx`: The tab entity context
    /// - `language`: The picked language
    pub(crate) fn choose_language(
        &mut self,
        cx: &mut Context<Tab>,
        language: crate::fulgur::languages::supported_languages::SupportedLanguage,
    ) {
        self.change_language(cx, |editor_tab, cx| {
            editor_tab.choose_language(cx, language);
        });
    }

    /// Run a language change on the editor tab, then recount its words if the
    /// language is another one
    ///
    /// ### Arguments
    /// - `cx`: The tab entity context
    /// - `change`: The change to run
    fn change_language(
        &mut self,
        cx: &mut Context<Tab>,
        change: impl FnOnce(&mut EditorTab, &mut App),
    ) {
        let Tab::Editor(editor_tab) = self else {
            return;
        };
        let previous = editor_tab.language;
        change(editor_tab, cx);
        if editor_tab.language != previous {
            // CSV tabs split words at their delimiter, so the count may change
            editor_tab.refresh_word_count(Duration::ZERO, cx);
        }
    }
}

impl Fulgur {
    /// Allocate the next unique tab identifier for this window
    ///
    /// ### Returns
    /// - `TabId`: A tab identifier never handed out before in this window
    pub(crate) fn allocate_tab_id(&mut self) -> TabId {
        let id = self.next_tab_id;
        self.next_tab_id = id.next();
        id
    }

    /// Resolve the current position of a tab from its stable identifier
    ///
    /// ### Arguments
    /// - `tab_id`: The identifier of the tab to locate
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(usize)`: The current position of the tab in the tab strip
    /// - `None`: If no tab with this identifier exists
    #[must_use]
    pub fn tab_index_of(&self, tab_id: TabId, cx: &App) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.read(cx).id() == tab_id)
    }

    /// Resolve the current position of the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(usize)`: The current position of the active tab
    /// - `None`: If there is no active tab or it no longer exists
    #[must_use]
    pub fn active_tab_index(&self, cx: &App) -> Option<usize> {
        self.active_tab_id.and_then(|id| self.tab_index_of(id, cx))
    }

    /// Get the entity of a tab from its stable identifier
    ///
    /// ### Arguments
    /// - `tab_id`: The identifier of the tab to locate
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<Tab>)`: A handle to the tab entity
    /// - `None`: If no tab with this identifier exists
    #[must_use]
    pub fn tab_entity_of(&self, tab_id: TabId, cx: &App) -> Option<Entity<Tab>> {
        self.tabs
            .iter()
            .find(|tab| tab.read(cx).id() == tab_id)
            .cloned()
    }

    /// Get the entity of the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<Tab>)`: A handle to the active tab entity
    /// - `None`: If there is no active tab
    #[must_use]
    pub fn active_tab_entity(&self, cx: &App) -> Option<Entity<Tab>> {
        self.active_tab_id.and_then(|id| self.tab_entity_of(id, cx))
    }

    /// Get the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(&Tab)`: The active tab, borrowed from the application context
    /// - `None`: If there is no active tab
    #[must_use]
    pub fn active_tab<'a>(&self, cx: &'a App) -> Option<&'a Tab> {
        let id = self.active_tab_id?;
        self.tabs
            .iter()
            .map(|tab| tab.read(cx))
            .find(|tab| tab.id() == id)
    }

    /// Get the active editor tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(&EditorTab)`: The active editor tab, borrowed from the application context
    /// - `None`: If there is no active editor tab
    #[must_use]
    pub fn get_active_editor_tab<'a>(&self, cx: &'a App) -> Option<&'a EditorTab> {
        self.active_tab(cx).and_then(Tab::as_editor)
    }

    /// Get the content entity of the active editor tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<EditorState>)`: The active editor tab's content
    /// - `None`: If there is no active editor tab
    #[must_use]
    pub fn active_editor_content(&self, cx: &App) -> Option<Entity<EditorState>> {
        self.get_active_editor_tab(cx)
            .map(|editor_tab| editor_tab.content.clone())
    }

    /// Get the content entity of the active editor tab when it accepts user edits
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<EditorState>)`: The active editor tab's content, editable
    /// - `None`: If there is no active editor tab, or its buffer is locked
    #[must_use]
    pub fn active_editable_content(&self, cx: &App) -> Option<Entity<EditorState>> {
        self.active_editor_content(cx)
            .filter(|content| content.read(cx).is_editable())
    }

    /// Borrow an editor tab by its stable identifier
    ///
    /// ### Arguments
    /// - `tab_id`: The identifier of the tab to look up
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(&EditorTab)`: The matching editor tab
    /// - `None`: If no editor tab has that identifier
    #[must_use]
    pub(crate) fn editor_tab<'a>(&self, tab_id: TabId, cx: &'a App) -> Option<&'a EditorTab> {
        self.tabs.iter().find_map(|tab| {
            tab.read(cx)
                .as_editor()
                .filter(|editor| editor.id == tab_id)
        })
    }

    /// Update an editor tab by its stable identifier
    ///
    /// ### Arguments
    /// - `tab_id`: The identifier of the tab to update
    /// - `cx`: The application context
    /// - `f`: Closure applied to the editor tab inside its entity update
    ///
    /// ### Returns
    /// - `Some(R)`: The closure result when the tab exists and is an editor tab
    /// - `None`: If no editor tab with this identifier exists
    pub fn update_editor_tab<R>(
        &self,
        tab_id: TabId,
        cx: &mut App,
        f: impl FnOnce(&mut EditorTab, &mut Context<Tab>) -> R,
    ) -> Option<R> {
        let tab = self.tab_entity_of(tab_id, cx)?;
        tab.update(cx, |tab, cx| {
            tab.as_editor_mut().map(|editor| f(editor, cx))
        })
    }

    /// Update the active editor tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    /// - `f`: Closure applied to the editor tab inside its entity update
    ///
    /// ### Returns
    /// - `Some(R)`: The closure result when the active tab is an editor tab
    /// - `None`: If there is no active editor tab
    pub fn update_active_editor_tab<R>(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut EditorTab, &mut Context<Tab>) -> R,
    ) -> Option<R> {
        let tab_id = self.active_tab_id?;
        self.update_editor_tab(tab_id, cx, f)
    }
}
