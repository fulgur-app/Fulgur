//! The command palette catalogue.

mod presentation;

use super::layout::PaletteContext;
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::i18n::ts;
use crate::fulgur::ui::tabs::editor_tab::WhitespaceCleanup;
use gpui_kit::SharedString;

pub use presentation::KeybindingHint;

/// A titled section of the command palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaletteGroup {
    File,
    Edit,
    Search,
    View,
    Tabs,
    Application,
}

impl PaletteGroup {
    /// Every group, in the order the palette renders them.
    pub const ALL: [Self; 6] = [
        Self::File,
        Self::Edit,
        Self::Search,
        Self::View,
        Self::Tabs,
        Self::Application,
    ];

    /// Get the heading rendered above this group's commands.
    ///
    /// ### Returns
    /// - `SharedString`: The group heading, in the active language
    pub fn label(self) -> SharedString {
        match self {
            Self::File => ts!("palette.group.file"),
            Self::Edit => ts!("palette.group.edit"),
            Self::Search => ts!("palette.group.search"),
            Self::View => ts!("palette.group.view"),
            Self::Tabs => ts!("palette.group.tabs"),
            Self::Application => ts!("palette.group.application"),
        }
    }
}

/// A single command offered by the command palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaletteCommand {
    NewFile,
    NewWindow,
    OpenFile,
    OpenFromPath,
    OpenRemoteFile,
    SaveFile,
    SaveFileAs,
    PrintFile,
    ShareFile,
    CloseFile,
    CloseAllFiles,
    CloseWindow,
    ClearRecentFiles,
    ClearRemoteHistory,
    Quit,
    AddCursorAbove,
    AddCursorBelow,
    AddNextOccurrence,
    SelectAllOccurrences,
    SplitSelectionIntoLines,
    ToggleFold,
    FoldAll,
    UnfoldAll,
    /// Fold the blocks at one nesting level, from 1 to `MAX_FOLD_LEVEL`.
    FoldAtLevel(usize),
    ConvertLineEndingsToLf,
    ConvertLineEndingsToCrlf,
    TrimTrailingWhitespace,
    EnsureFinalNewline,
    ConvertIndentationToSpaces,
    ConvertIndentationToTabs,
    FindInFile,
    FindAndReplace,
    JumpToLine,
    SelectLanguage,
    ToggleMarkdownPreview,
    ToggleMarkdownToolbar,
    ToggleCsvView,
    ToggleLogView,
    ToggleColorPicker,
    ToggleWordCount,
    ToggleSoftWrap,
    /// Show or hide the debug performance HUD, only built with the `fps-hud` feature.
    #[cfg(feature = "fps-hud")]
    ToggleFpsHud,
    ViewLog,
    OpenConfigFolder,
    SelectTheme,
    GetMoreThemes,
    NextTab,
    PreviousTab,
    RenameActiveTab,
    DuplicateActiveTab,
    CopyActiveTabPath,
    ShowActiveTabInFileManager,
    CloseTabsToLeft,
    CloseTabsToRight,
    CloseOtherTabs,
    OpenSettings,
    CheckForUpdates,
    About,
}

impl PaletteCommand {
    /// Every command in the catalogue, in the order the palette renders them.
    ///
    /// Grouping is derived from [`Self::group`], so a command added here lands in its
    /// group automatically and cannot go missing from the palette.
    pub const ALL: [Self; 63 + cfg!(feature = "fps-hud") as usize] = [
        Self::NewFile,
        Self::NewWindow,
        Self::OpenFile,
        Self::OpenFromPath,
        Self::OpenRemoteFile,
        Self::SaveFile,
        Self::SaveFileAs,
        Self::PrintFile,
        Self::ShareFile,
        Self::CloseFile,
        Self::CloseAllFiles,
        Self::CloseWindow,
        Self::ClearRecentFiles,
        Self::ClearRemoteHistory,
        Self::Quit,
        Self::AddCursorAbove,
        Self::AddCursorBelow,
        Self::AddNextOccurrence,
        Self::SelectAllOccurrences,
        Self::SplitSelectionIntoLines,
        Self::ToggleFold,
        Self::FoldAll,
        Self::UnfoldAll,
        Self::FoldAtLevel(1),
        Self::FoldAtLevel(2),
        Self::FoldAtLevel(3),
        Self::FoldAtLevel(4),
        Self::FoldAtLevel(5),
        Self::FoldAtLevel(6),
        Self::FoldAtLevel(7),
        Self::ConvertLineEndingsToLf,
        Self::ConvertLineEndingsToCrlf,
        Self::TrimTrailingWhitespace,
        Self::EnsureFinalNewline,
        Self::ConvertIndentationToSpaces,
        Self::ConvertIndentationToTabs,
        Self::FindInFile,
        Self::FindAndReplace,
        Self::JumpToLine,
        Self::SelectLanguage,
        Self::ToggleMarkdownPreview,
        Self::ToggleMarkdownToolbar,
        Self::ToggleCsvView,
        Self::ToggleLogView,
        Self::ToggleColorPicker,
        Self::ToggleWordCount,
        Self::ToggleSoftWrap,
        #[cfg(feature = "fps-hud")]
        Self::ToggleFpsHud,
        Self::ViewLog,
        Self::OpenConfigFolder,
        Self::SelectTheme,
        Self::GetMoreThemes,
        Self::NextTab,
        Self::PreviousTab,
        Self::RenameActiveTab,
        Self::DuplicateActiveTab,
        Self::CopyActiveTabPath,
        Self::ShowActiveTabInFileManager,
        Self::CloseTabsToLeft,
        Self::CloseTabsToRight,
        Self::CloseOtherTabs,
        Self::OpenSettings,
        Self::CheckForUpdates,
        Self::About,
    ];

    /// Get the group this command is listed under.
    ///
    /// ### Returns
    /// - `PaletteGroup`: The owning group
    pub const fn group(self) -> PaletteGroup {
        match self {
            Self::NewFile
            | Self::NewWindow
            | Self::OpenFile
            | Self::OpenFromPath
            | Self::OpenRemoteFile
            | Self::SaveFile
            | Self::SaveFileAs
            | Self::PrintFile
            | Self::ShareFile
            | Self::CloseFile
            | Self::CloseAllFiles
            | Self::CloseWindow
            | Self::ClearRecentFiles
            | Self::ClearRemoteHistory
            | Self::Quit => PaletteGroup::File,
            Self::AddCursorAbove
            | Self::AddCursorBelow
            | Self::AddNextOccurrence
            | Self::SelectAllOccurrences
            | Self::SplitSelectionIntoLines
            | Self::ToggleFold
            | Self::FoldAll
            | Self::UnfoldAll
            | Self::FoldAtLevel(_)
            | Self::ConvertLineEndingsToLf
            | Self::ConvertLineEndingsToCrlf
            | Self::TrimTrailingWhitespace
            | Self::EnsureFinalNewline
            | Self::ConvertIndentationToSpaces
            | Self::ConvertIndentationToTabs => PaletteGroup::Edit,
            Self::FindInFile | Self::FindAndReplace | Self::JumpToLine => PaletteGroup::Search,
            Self::SelectLanguage
            | Self::ToggleMarkdownPreview
            | Self::ToggleMarkdownToolbar
            | Self::ToggleCsvView
            | Self::ToggleLogView
            | Self::ToggleColorPicker
            | Self::ToggleWordCount
            | Self::ToggleSoftWrap
            | Self::ViewLog
            | Self::OpenConfigFolder
            | Self::SelectTheme
            | Self::GetMoreThemes => PaletteGroup::View,
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => PaletteGroup::View,
            Self::NextTab
            | Self::PreviousTab
            | Self::RenameActiveTab
            | Self::DuplicateActiveTab
            | Self::CopyActiveTabPath
            | Self::ShowActiveTabInFileManager
            | Self::CloseTabsToLeft
            | Self::CloseTabsToRight
            | Self::CloseOtherTabs => PaletteGroup::Tabs,
            Self::OpenSettings | Self::CheckForUpdates | Self::About => PaletteGroup::Application,
        }
    }

    /// Check whether this command applies to the window state described by `context`.
    ///
    /// Commands that do not apply are left out of the palette entirely rather than
    /// rendered disabled, so the list only ever offers commands that do something.
    ///
    /// ### Arguments
    /// - `context`: The window state snapshot taken when the palette opened
    ///
    /// ### Returns
    /// - `bool`: Whether the command should be offered
    pub const fn is_available(self, context: &PaletteContext) -> bool {
        match self {
            Self::NewFile
            | Self::NewWindow
            | Self::OpenFile
            | Self::OpenFromPath
            | Self::OpenRemoteFile
            | Self::CloseWindow
            | Self::Quit
            | Self::SelectTheme
            | Self::GetMoreThemes
            | Self::ViewLog
            | Self::OpenConfigFolder
            | Self::OpenSettings
            | Self::CheckForUpdates
            | Self::About => true,
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => true,
            Self::SaveFile
            | Self::SaveFileAs
            | Self::PrintFile
            | Self::FindInFile
            | Self::FindAndReplace
            | Self::JumpToLine
            | Self::DuplicateActiveTab => context.has_editor_tab,
            Self::SelectLanguage => context.has_editor_tab && !context.is_large_file,
            Self::AddCursorAbove
            | Self::AddCursorBelow
            | Self::AddNextOccurrence
            | Self::SelectAllOccurrences
            | Self::SplitSelectionIntoLines => context.has_selectable_text,
            Self::ShareFile => context.has_editor_tab && context.has_active_sync_profile,
            Self::CloseFile | Self::CloseAllFiles => context.tab_count > 0,
            Self::RenameActiveTab => context.is_renameable,
            Self::ClearRecentFiles => context.has_recent_files,
            Self::ClearRemoteHistory => context.has_remote_history,
            Self::ToggleFold | Self::FoldAll | Self::UnfoldAll => context.fold_depth > 0,
            Self::FoldAtLevel(level) => level <= context.fold_depth,
            Self::ConvertLineEndingsToLf => matches!(
                context.convertible_line_ending,
                Some(LineEnding::Crlf | LineEnding::Mixed)
            ),
            Self::ConvertLineEndingsToCrlf => matches!(
                context.convertible_line_ending,
                Some(LineEnding::Lf | LineEnding::Mixed)
            ),
            Self::TrimTrailingWhitespace => context.offers_cleanup(WhitespaceCleanup::TrimTrailing),
            Self::EnsureFinalNewline => {
                context.offers_cleanup(WhitespaceCleanup::EnsureFinalNewline)
            }
            Self::ConvertIndentationToSpaces => {
                context.offers_cleanup(WhitespaceCleanup::IndentWithSpaces)
            }
            Self::ConvertIndentationToTabs => {
                context.offers_cleanup(WhitespaceCleanup::IndentWithTabs)
            }
            Self::ToggleMarkdownPreview => context.is_markdown && !context.is_large_file,
            Self::ToggleMarkdownToolbar => context.is_markdown,
            Self::ToggleCsvView => context.is_csv && !context.is_large_file,
            Self::ToggleLogView => context.log_toggle_available,
            Self::ToggleColorPicker => context.color_picker_available,
            Self::ToggleWordCount => context.word_count_available,
            Self::ToggleSoftWrap => context.soft_wrap_available,
            Self::NextTab | Self::PreviousTab | Self::CloseOtherTabs => context.tab_count > 1,
            Self::CopyActiveTabPath | Self::ShowActiveTabInFileManager => context.has_local_path,
            Self::CloseTabsToLeft => match context.active_tab_index {
                Some(index) => index > 0,
                None => false,
            },
            Self::CloseTabsToRight => match context.active_tab_index {
                Some(index) => index + 1 < context.tab_count,
                None => false,
            },
        }
    }
}
