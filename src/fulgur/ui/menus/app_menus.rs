use super::actions::{
    About, AddNextOccurrence, CheckForUpdates, CleanWhitespace, ClearRecentFiles, CloseAllFiles,
    CloseFile, CloseWindow, FindAndReplace, FindInFile, FoldAll, FoldAtLevel, GetTheme, JumpToLine,
    NewFile, NewWindow, NextTab, NoneAction, OpenConfigFolder, OpenFile, OpenPath, OpenRecentFile,
    OpenRemote, PreviousTab, PrintFile, Quit, SaveFile, SaveFileAs, SelectAllOccurrences,
    SelectTheme, SettingsTab, SplitSelectionIntoLines, ToggleColorPicker, ToggleCommandPalette,
    ToggleFold, ToggleWordCount, UnfoldAll, ViewLog,
};
use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::{MAX_FOLD_LEVEL, WhitespaceCleanup};
use crate::fulgur::i18n::{active_locale, ts};
use crate::fulgur::shared_state::SharedAppState;
use gpui_kit::base::input::{AddCursorAbove, AddCursorBelow};
#[cfg(not(target_os = "macos"))]
use gpui_kit::component::GlobalState;
use gpui_kit::{App, Menu, MenuItem};
use std::path::PathBuf;

/// Build the menus for the Fulgur instance
///
/// ### Arguments
/// - `recent_files`: The list of recent files to display, most recent first
/// - `update_available`: Whether an update check found a newer release
///
/// ### Returns
/// - `Vec<Menu>`: The menus for the Fulgur instance
pub fn build_menus(recent_files: &[PathBuf], update_available: bool) -> Vec<Menu> {
    let recent_files_items = if recent_files.is_empty() {
        vec![MenuItem::action(
            ts!("menu.file.no_recent_files"),
            NoneAction,
        )]
    } else {
        let mut items: Vec<MenuItem> = recent_files
            .iter()
            .map(|file| MenuItem::action(file.display().to_string(), OpenRecentFile(file.clone())))
            .collect();
        items.push(MenuItem::Separator);
        items.push(MenuItem::action(
            ts!("menu.file.clear_recent_files"),
            ClearRecentFiles,
        ));
        items
    };
    vec![
        Menu {
            name: "Fulgur".into(),
            disabled: false,
            items: vec![
                MenuItem::action(ts!("menu.app.about"), About),
                if update_available {
                    MenuItem::action(ts!("menu.app.update_available"), CheckForUpdates)
                } else {
                    MenuItem::action(ts!("menu.app.check_updates"), CheckForUpdates)
                },
                MenuItem::Separator,
                MenuItem::action(ts!("menu.app.settings"), SettingsTab),
                MenuItem::action(ts!("menu.app.select_theme"), SelectTheme),
                MenuItem::action(ts!("menu.app.get_themes"), GetTheme),
                MenuItem::Separator,
                MenuItem::action(ts!("menu.app.quit"), Quit),
            ],
        },
        Menu {
            name: ts!("menu.file.title"),
            disabled: false,
            items: vec![
                MenuItem::action(ts!("menu.file.new"), NewFile),
                MenuItem::action(ts!("menu.file.new_window"), NewWindow),
                MenuItem::action(ts!("menu.file.open"), OpenFile),
                MenuItem::action(ts!("menu.file.open_path"), OpenPath),
                MenuItem::action(ts!("menu.file.open_remote"), OpenRemote),
                MenuItem::Submenu(Menu {
                    name: ts!("menu.file.recent_files"),
                    disabled: false,
                    items: recent_files_items,
                }),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.file.save"), SaveFile),
                MenuItem::action(ts!("menu.file.save_as"), SaveFileAs),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.file.print"), PrintFile),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.file.close_file"), CloseFile),
                MenuItem::action(ts!("menu.file.close_all_files"), CloseAllFiles),
                MenuItem::action(ts!("menu.file.close_window"), CloseWindow),
            ],
        },
        Menu {
            name: ts!("menu.edit.title"),
            disabled: false,
            items: vec![
                MenuItem::action(ts!("menu.edit.undo"), gpui_kit::component::input::Undo),
                MenuItem::action(ts!("menu.edit.redo"), gpui_kit::component::input::Redo),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.edit.cut"), gpui_kit::component::input::Cut),
                MenuItem::action(ts!("menu.edit.copy"), gpui_kit::component::input::Copy),
                MenuItem::action(ts!("menu.edit.paste"), gpui_kit::component::input::Paste),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.edit.add_cursor_above"), AddCursorAbove),
                MenuItem::action(ts!("menu.edit.add_cursor_below"), AddCursorBelow),
                MenuItem::action(ts!("menu.edit.add_next_occurrence"), AddNextOccurrence),
                MenuItem::action(
                    ts!("menu.edit.select_all_occurrences"),
                    SelectAllOccurrences,
                ),
                MenuItem::action(
                    ts!("menu.edit.split_selection_into_lines"),
                    SplitSelectionIntoLines,
                ),
                MenuItem::separator(),
                folding_submenu(),
                format_submenu(),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.edit.find"), FindInFile),
                MenuItem::action(ts!("menu.edit.find_and_replace"), FindAndReplace),
            ],
        },
        Menu {
            name: ts!("menu.view.title"),
            disabled: false,
            items: vec![
                MenuItem::action(ts!("menu.view.command_palette"), ToggleCommandPalette),
                MenuItem::action(ts!("menu.view.color_picker"), ToggleColorPicker),
                MenuItem::action(ts!("menu.view.word_count"), ToggleWordCount),
                MenuItem::separator(),
                MenuItem::action(ts!("menu.view.view_log"), ViewLog),
                MenuItem::action(ts!("menu.view.open_config_folder"), OpenConfigFolder),
                // macOS appends "Enter Full Screen" to the View menu, other platforms add nothing
                #[cfg(target_os = "macos")]
                MenuItem::separator(),
            ],
        },
        Menu {
            name: ts!("menu.go.title"),
            disabled: false,
            items: vec![
                MenuItem::action(ts!("menu.go.next_tab"), NextTab),
                MenuItem::action(ts!("menu.go.previous_tab"), PreviousTab),
                MenuItem::Separator,
                MenuItem::action(ts!("menu.go.jump_to_line"), JumpToLine),
            ],
        },
    ]
}

/// Build the Folding submenu of the Edit menu, acting on the active editor
///
/// ### Returns
/// - `MenuItem`: The submenu with the toggle, fold all, unfold all and per-level commands
fn folding_submenu() -> MenuItem {
    let mut items = vec![
        MenuItem::action(ts!("menu.folding.toggle"), ToggleFold),
        MenuItem::action(ts!("menu.folding.fold_all"), FoldAll),
        MenuItem::action(ts!("menu.folding.unfold_all"), UnfoldAll),
        MenuItem::separator(),
    ];
    items.extend((1..=MAX_FOLD_LEVEL).map(|level| {
        MenuItem::action(
            ts!("menu.folding.fold_level", level = level),
            FoldAtLevel(level),
        )
    }));
    MenuItem::Submenu(Menu {
        name: ts!("menu.folding.title"),
        disabled: false,
        items,
    })
}

/// Build the Format submenu of the Edit menu, acting on the active editor
///
/// ### Returns
/// - `MenuItem`: The submenu with the whitespace cleanup commands
fn format_submenu() -> MenuItem {
    MenuItem::Submenu(Menu {
        name: ts!("menu.format.title"),
        disabled: false,
        items: vec![
            MenuItem::action(
                ts!("menu.format.trim_trailing_whitespace"),
                CleanWhitespace(WhitespaceCleanup::TrimTrailing),
            ),
            MenuItem::action(
                ts!("menu.format.ensure_final_newline"),
                CleanWhitespace(WhitespaceCleanup::EnsureFinalNewline),
            ),
            MenuItem::separator(),
            MenuItem::action(
                ts!("menu.format.convert_indentation_to_spaces"),
                CleanWhitespace(WhitespaceCleanup::IndentWithSpaces),
            ),
            MenuItem::action(
                ts!("menu.format.convert_indentation_to_tabs"),
                CleanWhitespace(WhitespaceCleanup::IndentWithTabs),
            ),
        ],
    })
}

/// Inputs of the application menus, compared between rebuilds
#[derive(PartialEq, Eq)]
struct AppMenuInputs {
    /// Recent file paths, most recent first
    recent_files: Vec<PathBuf>,
    /// Whether an update check found a newer release
    update_available: bool,
    /// Active user interface language, so a language switch relabels the menus
    locale: String,
}

impl AppMenuInputs {
    /// Read the menu inputs from the shared application state.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `AppMenuInputs`: The current recent files, update state and language
    fn current(cx: &App) -> Self {
        let shared = cx.global::<SharedAppState>();
        Self {
            recent_files: shared.settings.get_recent_files(),
            update_available: shared.available_update.is_some(),
            locale: active_locale(),
        }
    }
}

impl Fulgur {
    /// Register the app-scope observer that rebuilds the application menus when their inputs change.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn register_app_menus_observer(cx: &mut App) {
        let mut last_inputs = AppMenuInputs::current(cx);
        cx.observe_global::<SharedAppState>(move |cx| {
            let inputs = AppMenuInputs::current(cx);
            if last_inputs == inputs {
                return;
            }
            rebuild_app_menus(&inputs, cx);
            last_inputs = inputs;
        })
        .detach();
    }
}

/// Rebuild the application menus, and reload every window's `AppMenuBar` on non-macOS platforms.
///
/// ### Arguments
/// - `inputs`: The recent files and update state to show
/// - `cx`: The application context
fn rebuild_app_menus(inputs: &AppMenuInputs, cx: &mut App) {
    cx.set_menus(build_menus(&inputs.recent_files, inputs.update_available));
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(owned_menus) = cx.get_menus() {
            GlobalState::global_mut(cx).set_app_menus(owned_menus);
        }
        let windows = cx
            .global::<crate::fulgur::window_manager::WindowManager>()
            .get_all_windows();
        for fulgur in windows.into_iter().filter_map(|weak| weak.upgrade()) {
            fulgur.update(cx, |this: &mut Fulgur, cx| {
                this.title_bar.update(
                    cx,
                    crate::fulgur::ui::bars::titlebar::CustomTitleBar::reload_app_menu_bar,
                );
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::build_menus;
    use crate::fulgur::editor_tab::{MAX_FOLD_LEVEL, WhitespaceCleanup};
    use crate::fulgur::i18n::ts;
    use crate::fulgur::ui::menus::{
        AddNextOccurrence, CleanWhitespace, CloseWindow, FindAndReplace, FindInFile, FoldAll,
        FoldAtLevel, OpenConfigFolder, SelectAllOccurrences, SplitSelectionIntoLines, ToggleFold,
        UnfoldAll, ViewLog,
    };
    use core::prelude::v1::test;
    use gpui_kit::base::input::{AddCursorAbove, AddCursorBelow};
    use gpui_kit::{Action, MenuItem, SharedString};

    fn menu_exposes(menu_name: &SharedString, action: &dyn Action) -> bool {
        build_menus(&[], false)
            .iter()
            .filter(|menu| menu.name == *menu_name)
            .flat_map(|menu| menu.items.iter())
            .any(|item| match item {
                MenuItem::Action { action: bound, .. } => bound.partial_eq(action),
                _ => false,
            })
    }

    fn edit_submenu_exposes(submenu_name: &SharedString, action: &dyn Action) -> bool {
        build_menus(&[], false)
            .iter()
            .filter(|menu| menu.name == ts!("menu.edit.title"))
            .flat_map(|menu| menu.items.iter())
            .filter_map(|item| match item {
                MenuItem::Submenu(submenu) if submenu.name == *submenu_name => Some(&submenu.items),
                _ => None,
            })
            .flatten()
            .any(|item| match item {
                MenuItem::Action { action: bound, .. } => bound.partial_eq(action),
                _ => false,
            })
    }

    #[test]
    fn test_edit_menu_exposes_multi_cursor_actions() {
        assert!(menu_exposes(&ts!("menu.edit.title"), &AddCursorAbove));
        assert!(menu_exposes(&ts!("menu.edit.title"), &AddCursorBelow));
        assert!(menu_exposes(&ts!("menu.edit.title"), &AddNextOccurrence));
        assert!(menu_exposes(&ts!("menu.edit.title"), &SelectAllOccurrences));
        assert!(menu_exposes(
            &ts!("menu.edit.title"),
            &SplitSelectionIntoLines
        ));
    }

    #[test]
    fn test_edit_menu_folding_submenu_exposes_every_fold_command() {
        let exposes =
            |action: &dyn Action| edit_submenu_exposes(&ts!("menu.folding.title"), action);

        assert!(exposes(&ToggleFold));
        assert!(exposes(&FoldAll));
        assert!(exposes(&UnfoldAll));
        for level in 1..=MAX_FOLD_LEVEL {
            assert!(
                exposes(&FoldAtLevel(level)),
                "Fold Level {level} is missing"
            );
        }
    }

    #[test]
    fn test_edit_menu_format_submenu_exposes_every_whitespace_cleanup() {
        for cleanup in [
            WhitespaceCleanup::TrimTrailing,
            WhitespaceCleanup::EnsureFinalNewline,
            WhitespaceCleanup::IndentWithSpaces,
            WhitespaceCleanup::IndentWithTabs,
        ] {
            assert!(
                edit_submenu_exposes(&ts!("menu.format.title"), &CleanWhitespace(cleanup)),
                "{cleanup:?} is missing"
            );
        }
    }

    #[test]
    fn test_edit_menu_exposes_find_and_find_and_replace_separately() {
        assert!(menu_exposes(&ts!("menu.edit.title"), &FindInFile));
        assert!(menu_exposes(&ts!("menu.edit.title"), &FindAndReplace));
    }

    #[test]
    fn test_view_menu_exposes_view_log() {
        assert!(menu_exposes(&ts!("menu.view.title"), &ViewLog));
    }

    #[test]
    fn test_view_menu_exposes_open_config_folder() {
        assert!(menu_exposes(&ts!("menu.view.title"), &OpenConfigFolder));
    }

    #[test]
    fn test_view_menu_ends_with_a_separator_only_on_macos() {
        let menus = build_menus(&[], false);
        let view_menu = menus
            .iter()
            .find(|menu| menu.name == ts!("menu.view.title"))
            .expect("View menu should exist");
        let ends_with_separator = matches!(view_menu.items.last(), Some(MenuItem::Separator));
        assert_eq!(ends_with_separator, cfg!(target_os = "macos"));
    }

    #[test]
    fn test_close_window_lives_in_the_file_menu_only() {
        assert!(menu_exposes(&ts!("menu.file.title"), &CloseWindow));
        assert!(!menu_exposes(&SharedString::from("Fulgur"), &CloseWindow));
    }
}
