//! The command palette catalogue.

use super::layout::PaletteContext;
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::i18n::ts;
#[cfg(feature = "fps-hud")]
use crate::fulgur::ui::menus::ToggleFpsHud;
use crate::fulgur::ui::{
    icons::CustomIcon,
    menus::{
        About, AddNextOccurrence, CheckForUpdates, ClearRecentFiles, CloseAllFiles, CloseFile,
        CloseWindow, FindAndReplace, FindInFile, FoldAll, FoldAtLevel, GetTheme, JumpToLine,
        KEY_CONTEXT_FULGUR, KEY_CONTEXT_INPUT, NewFile, NewWindow, NextTab, OpenConfigFolder,
        OpenFile, OpenPath, OpenRemote, PreviousTab, PrintFile, Quit, SaveFile, SaveFileAs,
        SelectAllOccurrences, SelectTheme, SettingsTab, SplitSelectionIntoLines, ToggleColorPicker,
        ToggleFold, UnfoldAll, ViewLog,
    },
};
use gpui_kit::base::input::{AddCursorAbove, AddCursorBelow};
use gpui_kit::{Action, SharedString};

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

/// The keybinding hint rendered at the end of a palette row.
pub struct KeybindingHint {
    /// The action whose bound keystroke is displayed.
    pub action: Box<dyn Action>,
    /// The key context the action's binding is registered in.
    pub context: &'static str,
}

impl KeybindingHint {
    /// Build a hint for an action bound in the application key context.
    ///
    /// ### Arguments
    /// - `action`: The action whose bound keystroke to display
    ///
    /// ### Returns
    /// - `Self`: The hint, resolved against the Fulgur key context
    fn fulgur(action: impl Action) -> Self {
        Self {
            action: Box::new(action),
            context: KEY_CONTEXT_FULGUR,
        }
    }

    /// Build a hint for an action the editor binds under its own key context.
    ///
    /// ### Arguments
    /// - `action`: The action whose bound keystroke to display
    ///
    /// ### Returns
    /// - `Self`: The hint, resolved against the editor key context
    fn editor(action: impl Action) -> Self {
        Self {
            action: Box::new(action),
            context: KEY_CONTEXT_INPUT,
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
    pub const ALL: [Self; 58 + cfg!(feature = "fps-hud") as usize] = [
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
            | Self::ConvertLineEndingsToCrlf => PaletteGroup::Edit,
            Self::FindInFile | Self::FindAndReplace | Self::JumpToLine => PaletteGroup::Search,
            Self::SelectLanguage
            | Self::ToggleMarkdownPreview
            | Self::ToggleMarkdownToolbar
            | Self::ToggleCsvView
            | Self::ToggleLogView
            | Self::ToggleColorPicker
            | Self::ToggleWordCount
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

    /// Get the label shown in the palette, which is also matched against the query.
    ///
    /// ### Returns
    /// - `SharedString`: The command label, in the active language
    pub fn label(self) -> SharedString {
        match self {
            Self::NewFile => ts!("palette.command.new_file.label"),
            Self::NewWindow => ts!("palette.command.new_window.label"),
            Self::OpenFile => ts!("palette.command.open_file.label"),
            Self::OpenFromPath => ts!("palette.command.open_from_path.label"),
            Self::OpenRemoteFile => ts!("palette.command.open_remote_file.label"),
            Self::SaveFile => ts!("palette.command.save_file.label"),
            Self::SaveFileAs => ts!("palette.command.save_file_as.label"),
            Self::PrintFile => ts!("palette.command.print_file.label"),
            Self::ShareFile => ts!("palette.command.share_file.label"),
            Self::CloseFile => ts!("palette.command.close_file.label"),
            Self::CloseAllFiles => ts!("palette.command.close_all_files.label"),
            Self::CloseWindow => ts!("palette.command.close_window.label"),
            Self::ClearRecentFiles => ts!("palette.command.clear_recent_files.label"),
            Self::ClearRemoteHistory => ts!("palette.command.clear_remote_history.label"),
            Self::Quit => ts!("palette.command.quit.label"),
            Self::AddCursorAbove => ts!("palette.command.add_cursor_above.label"),
            Self::AddCursorBelow => ts!("palette.command.add_cursor_below.label"),
            Self::AddNextOccurrence => ts!("palette.command.add_next_occurrence.label"),
            Self::SelectAllOccurrences => ts!("palette.command.select_all_occurrences.label"),
            Self::SplitSelectionIntoLines => {
                ts!("palette.command.split_selection_into_lines.label")
            }
            Self::ToggleFold => ts!("palette.command.toggle_fold.label"),
            Self::FoldAll => ts!("palette.command.fold_all.label"),
            Self::UnfoldAll => ts!("palette.command.unfold_all.label"),
            Self::FoldAtLevel(level) => ts!("palette.command.fold_at_level.label", level = level),
            Self::ConvertLineEndingsToLf => ts!("palette.command.convert_line_endings_to_lf.label"),
            Self::ConvertLineEndingsToCrlf => {
                ts!("palette.command.convert_line_endings_to_crlf.label")
            }
            Self::FindInFile => ts!("palette.command.find_in_file.label"),
            Self::FindAndReplace => ts!("palette.command.find_and_replace.label"),
            Self::JumpToLine => ts!("palette.command.jump_to_line.label"),
            Self::SelectLanguage => ts!("palette.command.select_language.label"),
            Self::ToggleMarkdownPreview => ts!("palette.command.toggle_markdown_preview.label"),
            Self::ToggleMarkdownToolbar => ts!("palette.command.toggle_markdown_toolbar.label"),
            Self::ToggleCsvView => ts!("palette.command.toggle_csv_view.label"),
            Self::ToggleLogView => ts!("palette.command.toggle_log_view.label"),
            Self::ToggleColorPicker => ts!("palette.command.toggle_color_picker.label"),
            Self::ToggleWordCount => ts!("palette.command.toggle_word_count.label"),
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => ts!("palette.command.toggle_fps_hud.label"),
            Self::ViewLog => ts!("palette.command.view_log.label"),
            Self::OpenConfigFolder => ts!("palette.command.open_config_folder.label"),
            Self::SelectTheme => ts!("palette.command.select_theme.label"),
            Self::GetMoreThemes => ts!("palette.command.get_more_themes.label"),
            Self::NextTab => ts!("palette.command.next_tab.label"),
            Self::PreviousTab => ts!("palette.command.previous_tab.label"),
            Self::RenameActiveTab => ts!("palette.command.rename_active_tab.label"),
            Self::DuplicateActiveTab => ts!("palette.command.duplicate_active_tab.label"),
            Self::CopyActiveTabPath => ts!("palette.command.copy_active_tab_path.label"),
            Self::ShowActiveTabInFileManager => {
                ts!("palette.command.show_active_tab_in_file_manager.label")
            }
            Self::CloseTabsToLeft => ts!("palette.command.close_tabs_to_left.label"),
            Self::CloseTabsToRight => ts!("palette.command.close_tabs_to_right.label"),
            Self::CloseOtherTabs => ts!("palette.command.close_other_tabs.label"),
            Self::OpenSettings => ts!("palette.command.open_settings.label"),
            Self::CheckForUpdates => ts!("palette.command.check_for_updates.label"),
            Self::About => ts!("palette.command.about.label"),
        }
    }

    /// Get the extra search terms matched alongside the label.
    ///
    /// ### Returns
    /// - `Vec<String>`: The synonyms a user is likely to type instead of the label
    pub fn keywords(self) -> Vec<String> {
        let keywords = match self {
            Self::NewFile => rust_i18n::t!("palette.command.new_file.keywords"),
            Self::NewWindow => rust_i18n::t!("palette.command.new_window.keywords"),
            Self::OpenFile => rust_i18n::t!("palette.command.open_file.keywords"),
            Self::OpenFromPath => rust_i18n::t!("palette.command.open_from_path.keywords"),
            Self::OpenRemoteFile => rust_i18n::t!("palette.command.open_remote_file.keywords"),
            Self::SaveFile => rust_i18n::t!("palette.command.save_file.keywords"),
            Self::SaveFileAs => rust_i18n::t!("palette.command.save_file_as.keywords"),
            Self::PrintFile => rust_i18n::t!("palette.command.print_file.keywords"),
            Self::ShareFile => rust_i18n::t!("palette.command.share_file.keywords"),
            Self::CloseFile => rust_i18n::t!("palette.command.close_file.keywords"),
            Self::CloseAllFiles => rust_i18n::t!("palette.command.close_all_files.keywords"),
            Self::CloseWindow => rust_i18n::t!("palette.command.close_window.keywords"),
            Self::ClearRecentFiles => rust_i18n::t!("palette.command.clear_recent_files.keywords"),
            Self::ClearRemoteHistory => {
                rust_i18n::t!("palette.command.clear_remote_history.keywords")
            }
            Self::Quit => rust_i18n::t!("palette.command.quit.keywords"),
            Self::AddCursorAbove => rust_i18n::t!("palette.command.add_cursor_above.keywords"),
            Self::AddCursorBelow => rust_i18n::t!("palette.command.add_cursor_below.keywords"),
            Self::AddNextOccurrence => {
                rust_i18n::t!("palette.command.add_next_occurrence.keywords")
            }
            Self::SelectAllOccurrences => {
                rust_i18n::t!("palette.command.select_all_occurrences.keywords")
            }
            Self::SplitSelectionIntoLines => {
                rust_i18n::t!("palette.command.split_selection_into_lines.keywords")
            }
            Self::ToggleFold => rust_i18n::t!("palette.command.toggle_fold.keywords"),
            Self::FoldAll => rust_i18n::t!("palette.command.fold_all.keywords"),
            Self::UnfoldAll => rust_i18n::t!("palette.command.unfold_all.keywords"),
            Self::FoldAtLevel(_) => rust_i18n::t!("palette.command.fold_at_level.keywords"),
            Self::ConvertLineEndingsToLf => {
                rust_i18n::t!("palette.command.convert_line_endings_to_lf.keywords")
            }
            Self::ConvertLineEndingsToCrlf => {
                rust_i18n::t!("palette.command.convert_line_endings_to_crlf.keywords")
            }
            Self::FindInFile => rust_i18n::t!("palette.command.find_in_file.keywords"),
            Self::FindAndReplace => rust_i18n::t!("palette.command.find_and_replace.keywords"),
            Self::JumpToLine => rust_i18n::t!("palette.command.jump_to_line.keywords"),
            Self::SelectLanguage => rust_i18n::t!("palette.command.select_language.keywords"),
            Self::ToggleMarkdownPreview => {
                rust_i18n::t!("palette.command.toggle_markdown_preview.keywords")
            }
            Self::ToggleMarkdownToolbar => {
                rust_i18n::t!("palette.command.toggle_markdown_toolbar.keywords")
            }
            Self::ToggleCsvView => rust_i18n::t!("palette.command.toggle_csv_view.keywords"),
            Self::ToggleLogView => rust_i18n::t!("palette.command.toggle_log_view.keywords"),
            Self::ToggleColorPicker => {
                rust_i18n::t!("palette.command.toggle_color_picker.keywords")
            }
            Self::ToggleWordCount => rust_i18n::t!("palette.command.toggle_word_count.keywords"),
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => rust_i18n::t!("palette.command.toggle_fps_hud.keywords"),
            Self::ViewLog => rust_i18n::t!("palette.command.view_log.keywords"),
            Self::OpenConfigFolder => rust_i18n::t!("palette.command.open_config_folder.keywords"),
            Self::SelectTheme => rust_i18n::t!("palette.command.select_theme.keywords"),
            Self::GetMoreThemes => rust_i18n::t!("palette.command.get_more_themes.keywords"),
            Self::NextTab => rust_i18n::t!("palette.command.next_tab.keywords"),
            Self::PreviousTab => rust_i18n::t!("palette.command.previous_tab.keywords"),
            Self::RenameActiveTab => rust_i18n::t!("palette.command.rename_active_tab.keywords"),
            Self::DuplicateActiveTab => {
                rust_i18n::t!("palette.command.duplicate_active_tab.keywords")
            }
            Self::CopyActiveTabPath => {
                rust_i18n::t!("palette.command.copy_active_tab_path.keywords")
            }
            Self::ShowActiveTabInFileManager => {
                rust_i18n::t!("palette.command.show_active_tab_in_file_manager.keywords")
            }
            Self::CloseTabsToLeft => rust_i18n::t!("palette.command.close_tabs_to_left.keywords"),
            Self::CloseTabsToRight => rust_i18n::t!("palette.command.close_tabs_to_right.keywords"),
            Self::CloseOtherTabs => rust_i18n::t!("palette.command.close_other_tabs.keywords"),
            Self::OpenSettings => rust_i18n::t!("palette.command.open_settings.keywords"),
            Self::CheckForUpdates => rust_i18n::t!("palette.command.check_for_updates.keywords"),
            Self::About => rust_i18n::t!("palette.command.about.keywords"),
        };
        split_keywords(&keywords)
    }

    /// Get the leading icon for this command.
    ///
    /// ### Returns
    /// - `CustomIcon`: The icon rendered at the start of the command's row
    pub const fn icon(self) -> CustomIcon {
        match self {
            Self::NewFile | Self::PrintFile => CustomIcon::File,
            Self::NewWindow | Self::UnfoldAll | Self::AddNextOccurrence => CustomIcon::Plus,
            Self::OpenFile
            | Self::OpenFromPath
            | Self::ShowActiveTabInFileManager
            | Self::OpenConfigFolder => CustomIcon::FolderOpen,
            Self::OpenRemoteFile => CustomIcon::Server,
            Self::SaveFile | Self::SaveFileAs => CustomIcon::Save,
            Self::ShareFile => CustomIcon::Upload,
            Self::CloseFile
            | Self::CloseAllFiles
            | Self::CloseTabsToLeft
            | Self::CloseOtherTabs => CustomIcon::Close,
            Self::ClearRecentFiles | Self::ClearRemoteHistory | Self::FoldAll => CustomIcon::Minus,
            Self::AddCursorAbove => CustomIcon::ChevronUp,
            Self::AddCursorBelow => CustomIcon::ChevronDown,
            Self::SelectAllOccurrences => CustomIcon::Highlighter,
            Self::FoldAtLevel(_) => CustomIcon::ListNumbered,
            Self::CloseWindow | Self::Quit => CustomIcon::WindowClose,
            Self::FindInFile => CustomIcon::Search,
            Self::FindAndReplace
            | Self::ConvertLineEndingsToLf
            | Self::ConvertLineEndingsToCrlf => CustomIcon::Replace,
            Self::JumpToLine
            | Self::ToggleLogView
            | Self::ViewLog
            | Self::SplitSelectionIntoLines => CustomIcon::List,
            Self::SelectLanguage | Self::ToggleFold => CustomIcon::Code,
            Self::ToggleMarkdownPreview => CustomIcon::FileCode,
            Self::ToggleMarkdownToolbar | Self::OpenSettings => CustomIcon::Menu,
            Self::ToggleCsvView => CustomIcon::Table,
            Self::ToggleWordCount => CustomIcon::WholeWord,
            Self::ToggleColorPicker | Self::SelectTheme => CustomIcon::Palette,
            Self::GetMoreThemes => CustomIcon::Globe,
            Self::NextTab | Self::CloseTabsToRight => CustomIcon::ChevronRight,
            Self::PreviousTab => CustomIcon::ChevronLeft,
            Self::RenameActiveTab => CustomIcon::ALargeSmall,
            Self::DuplicateActiveTab | Self::CopyActiveTabPath => CustomIcon::Copy,
            Self::CheckForUpdates => CustomIcon::CircleCheck,
            Self::About => CustomIcon::Info,
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => CustomIcon::Zap,
        }
    }

    /// Get the keybinding hint displayed alongside this command.
    ///
    /// ### Returns
    /// - `Some(KeybindingHint)`: The action to resolve a keystroke from, and its context
    /// - `None`: The command has no dedicated action, so it shows no keybinding hint
    pub fn keybinding_hint(self) -> Option<KeybindingHint> {
        match self {
            Self::NewFile => Some(KeybindingHint::fulgur(NewFile)),
            Self::NewWindow => Some(KeybindingHint::fulgur(NewWindow)),
            Self::OpenFile => Some(KeybindingHint::fulgur(OpenFile)),
            Self::OpenFromPath => Some(KeybindingHint::fulgur(OpenPath)),
            Self::OpenRemoteFile => Some(KeybindingHint::fulgur(OpenRemote)),
            Self::SaveFile => Some(KeybindingHint::fulgur(SaveFile)),
            Self::SaveFileAs => Some(KeybindingHint::fulgur(SaveFileAs)),
            Self::PrintFile => Some(KeybindingHint::fulgur(PrintFile)),
            Self::CloseFile => Some(KeybindingHint::fulgur(CloseFile)),
            Self::CloseAllFiles => Some(KeybindingHint::fulgur(CloseAllFiles)),
            Self::CloseWindow => Some(KeybindingHint::fulgur(CloseWindow)),
            Self::ClearRecentFiles => Some(KeybindingHint::fulgur(ClearRecentFiles)),
            Self::Quit => Some(KeybindingHint::fulgur(Quit)),
            Self::FindInFile => Some(KeybindingHint::fulgur(FindInFile)),
            Self::FindAndReplace => Some(KeybindingHint::fulgur(FindAndReplace)),
            Self::JumpToLine => Some(KeybindingHint::fulgur(JumpToLine)),
            Self::ToggleColorPicker => Some(KeybindingHint::fulgur(ToggleColorPicker)),
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => Some(KeybindingHint::fulgur(ToggleFpsHud)),
            Self::ViewLog => Some(KeybindingHint::fulgur(ViewLog)),
            Self::OpenConfigFolder => Some(KeybindingHint::fulgur(OpenConfigFolder)),
            Self::SelectTheme => Some(KeybindingHint::fulgur(SelectTheme)),
            Self::GetMoreThemes => Some(KeybindingHint::fulgur(GetTheme)),
            Self::NextTab => Some(KeybindingHint::fulgur(NextTab)),
            Self::PreviousTab => Some(KeybindingHint::fulgur(PreviousTab)),
            Self::OpenSettings => Some(KeybindingHint::fulgur(SettingsTab)),
            Self::CheckForUpdates => Some(KeybindingHint::fulgur(CheckForUpdates)),
            Self::About => Some(KeybindingHint::fulgur(About)),
            Self::AddCursorAbove => Some(KeybindingHint::editor(AddCursorAbove)),
            Self::AddCursorBelow => Some(KeybindingHint::editor(AddCursorBelow)),
            Self::AddNextOccurrence => Some(KeybindingHint::fulgur(AddNextOccurrence)),
            Self::SelectAllOccurrences => Some(KeybindingHint::fulgur(SelectAllOccurrences)),
            Self::SplitSelectionIntoLines => Some(KeybindingHint::fulgur(SplitSelectionIntoLines)),
            Self::ToggleFold => Some(KeybindingHint::fulgur(ToggleFold)),
            Self::FoldAll => Some(KeybindingHint::fulgur(FoldAll)),
            Self::UnfoldAll => Some(KeybindingHint::fulgur(UnfoldAll)),
            Self::FoldAtLevel(level) => Some(KeybindingHint::fulgur(FoldAtLevel(level))),
            Self::ShareFile
            | Self::ClearRemoteHistory
            | Self::ConvertLineEndingsToLf
            | Self::ConvertLineEndingsToCrlf
            | Self::SelectLanguage
            | Self::ToggleMarkdownPreview
            | Self::ToggleMarkdownToolbar
            | Self::ToggleCsvView
            | Self::ToggleLogView
            | Self::ToggleWordCount
            | Self::RenameActiveTab
            | Self::DuplicateActiveTab
            | Self::CopyActiveTabPath
            | Self::ShowActiveTabInFileManager
            | Self::CloseTabsToLeft
            | Self::CloseTabsToRight
            | Self::CloseOtherTabs => None,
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
            | Self::SelectLanguage
            | Self::ToggleColorPicker
            | Self::AddCursorAbove
            | Self::AddCursorBelow
            | Self::AddNextOccurrence
            | Self::SelectAllOccurrences
            | Self::SplitSelectionIntoLines
            | Self::DuplicateActiveTab => context.has_editor_tab,
            Self::ShareFile => context.has_editor_tab && context.has_active_sync_profile,
            Self::CloseFile | Self::CloseAllFiles | Self::RenameActiveTab => context.tab_count > 0,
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
            Self::ToggleMarkdownPreview => context.is_markdown && !context.is_large_file,
            Self::ToggleMarkdownToolbar => context.is_markdown,
            Self::ToggleCsvView => context.is_csv && !context.is_large_file,
            Self::ToggleLogView => context.log_toggle_available,
            Self::ToggleWordCount => context.word_count_available,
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

/// Split a comma-separated keyword text into its search terms.
///
/// ### Arguments
/// - `keywords`: The translated keyword text, such as `"create, blank"`
///
/// ### Returns
/// - `Vec<String>`: The trimmed, non-empty terms, in order
fn split_keywords(keywords: &str) -> Vec<String> {
    keywords
        .split(',')
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(str::to_owned)
        .collect()
}
