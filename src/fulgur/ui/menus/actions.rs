use crate::fulgur::ui::tabs::editor_tab::WhitespaceCleanup;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::Action;
use gpui_kit::{WindowId, actions};
use std::path::PathBuf;

actions!(
    fulgur,
    [
        NoneAction,
        About,
        Quit,
        CloseWindow,
        NewFile,
        NewWindow,
        OpenFile,
        OpenPath,
        OpenRemote,
        SaveFileAs,
        SaveFile,
        CloseFile,
        CloseAllFiles,
        FindInFile,
        FindAndReplace,
        SearchNext,
        SearchPrevious,
        SettingsTab,
        GetTheme,
        NextTab,
        PreviousTab,
        JumpToLine,
        ClearRecentFiles,
        SelectTheme,
        CheckForUpdates,
        PrintFile,
        ToggleColorPicker,
        ToggleCommandPalette,
        ToggleWordCount,
        ViewLog,
        OpenConfigFolder,
        ShowRemoteUrlHistory,
        GoToParentFolder,
        FoldAll,
        UnfoldAll,
        ToggleFold,
        AddNextOccurrence,
        SelectAllOccurrences,
        SplitSelectionIntoLines,
    ]
);

#[cfg(feature = "fps-hud")]
actions!(fulgur, [ToggleFpsHud]);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct OpenRecentFile(pub PathBuf);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct DockActivateTab(pub PathBuf);

/// Activate a tab without a file (untitled editor, settings, preview) from the dock menu
#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct DockActivateTabById {
    /// The window holding the tab
    pub window_id: WindowId,
    /// The tab to activate, unique within its window
    pub tab_id: TabId,
}

/// Fold the blocks at one nesting level of the active editor (1 is the outermost)
#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct FoldAtLevel(pub usize);

/// Clean up the whitespace of the active editor's buffer
#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct CleanWhitespace(pub WhitespaceCleanup);
