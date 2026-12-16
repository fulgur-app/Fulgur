use super::actions::{
    About, AddNextOccurrence, CheckForUpdates, ClearRecentFiles, CloseAllFiles, CloseFile,
    CloseWindow, FindAndReplace, FindInFile, FoldAll, FoldAtLevel, GetTheme, JumpToLine, NewFile,
    NewWindow, NextTab, NoneAction, OpenConfigFolder, OpenFile, OpenPath, OpenRecentFile,
    OpenRemote, PreviousTab, PrintFile, Quit, SaveFile, SaveFileAs, SelectAllOccurrences,
    SelectTheme, SettingsTab, SplitSelectionIntoLines, ToggleColorPicker, ToggleCommandPalette,
    ToggleFold, UnfoldAll, ViewLog,
};
use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::MAX_FOLD_LEVEL;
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
        vec![MenuItem::action("No recent files", NoneAction)]
    } else {
        let mut items: Vec<MenuItem> = recent_files
            .iter()
            .map(|file| MenuItem::action(file.display().to_string(), OpenRecentFile(file.clone())))
            .collect();
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("Clear recent files", ClearRecentFiles));
        items
    };
    vec![
        Menu {
            name: "Fulgur".into(),
            disabled: false,
            items: vec![
                MenuItem::action("About Fulgur", About),
                if update_available {
                    MenuItem::action("Update available", CheckForUpdates)
                } else {
                    MenuItem::action("Check for updates", CheckForUpdates)
                },
                MenuItem::Separator,
                MenuItem::action("Settings", SettingsTab),
                MenuItem::action("Select theme", SelectTheme),
                MenuItem::action("Get more themes...", GetTheme),
                MenuItem::Separator,
                MenuItem::action("Quit", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            disabled: false,
            items: vec![
                MenuItem::action("New", NewFile),
                MenuItem::action("New Window", NewWindow),
                MenuItem::action("Open...", OpenFile),
                MenuItem::action("Open from path...", OpenPath),
                MenuItem::action("Open remote file...", OpenRemote),
                MenuItem::Submenu(Menu {
                    name: "Recent Files".into(),
                    disabled: false,
                    items: recent_files_items,
                }),
                MenuItem::separator(),
                MenuItem::action("Save", SaveFile),
                MenuItem::action("Save as...", SaveFileAs),
                MenuItem::separator(),
                MenuItem::action("Print...", PrintFile),
                MenuItem::separator(),
                MenuItem::action("Close file", CloseFile),
                MenuItem::action("Close all files", CloseAllFiles),
                MenuItem::action("Close Window", CloseWindow),
            ],
        },
        Menu {
            name: "Edit".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Undo", gpui_kit::component::input::Undo),
                MenuItem::action("Redo", gpui_kit::component::input::Redo),
                MenuItem::separator(),
                MenuItem::action("Cut", gpui_kit::component::input::Cut),
                MenuItem::action("Copy", gpui_kit::component::input::Copy),
                MenuItem::action("Paste", gpui_kit::component::input::Paste),
                MenuItem::separator(),
                MenuItem::action("Add Cursor Above", AddCursorAbove),
                MenuItem::action("Add Cursor Below", AddCursorBelow),
                MenuItem::action("Add Next Occurrence", AddNextOccurrence),
                MenuItem::action("Select All Occurrences", SelectAllOccurrences),
                MenuItem::action("Split Selection into Lines", SplitSelectionIntoLines),
                MenuItem::separator(),
                folding_submenu(),
                MenuItem::separator(),
                MenuItem::action("Find", FindInFile),
                MenuItem::action("Find and Replace", FindAndReplace),
            ],
        },
        Menu {
            name: "View".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Command palette", ToggleCommandPalette),
                MenuItem::action("Color picker", ToggleColorPicker),
                MenuItem::separator(),
                MenuItem::action("View log", ViewLog),
                MenuItem::action("Open config folder", OpenConfigFolder),
                // macOS appends "Enter Full Screen" to the View menu, other platforms add nothing
                #[cfg(target_os = "macos")]
                MenuItem::separator(),
            ],
        },
        Menu {
            name: "Go".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Next Tab", NextTab),
                MenuItem::action("Previous Tab", PreviousTab),
                MenuItem::Separator,
                MenuItem::action("Jump to line", JumpToLine),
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
        MenuItem::action("Toggle Fold", ToggleFold),
        MenuItem::action("Fold All", FoldAll),
        MenuItem::action("Unfold All", UnfoldAll),
        MenuItem::separator(),
    ];
    items.extend(
        (1..=MAX_FOLD_LEVEL)
            .map(|level| MenuItem::action(format!("Fold Level {level}"), FoldAtLevel(level))),
    );
    MenuItem::Submenu(Menu {
        name: "Folding".into(),
        disabled: false,
        items,
    })
}

/// Inputs of the application menus, compared between rebuilds
#[derive(PartialEq, Eq)]
struct AppMenuInputs {
    /// Recent file paths, most recent first
    recent_files: Vec<PathBuf>,
    /// Whether an update check found a newer release
    update_available: bool,
}

impl AppMenuInputs {
    /// Read the menu inputs from the shared application state.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `AppMenuInputs`: The current recent files and update state
    fn current(cx: &App) -> Self {
        let shared = cx.global::<SharedAppState>();
        Self {
            recent_files: shared.settings.get_recent_files(),
            update_available: shared.available_update.is_some(),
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
    use crate::fulgur::editor_tab::MAX_FOLD_LEVEL;
    use crate::fulgur::ui::menus::{
        AddNextOccurrence, CloseWindow, FindAndReplace, FindInFile, FoldAll, FoldAtLevel,
        OpenConfigFolder, SelectAllOccurrences, SplitSelectionIntoLines, ToggleFold, UnfoldAll,
        ViewLog,
    };
    use core::prelude::v1::test;
    use gpui_kit::base::input::{AddCursorAbove, AddCursorBelow};
    use gpui_kit::{Action, MenuItem};

    fn menu_exposes(menu_name: &str, action: &dyn Action) -> bool {
        build_menus(&[], false)
            .iter()
            .filter(|menu| menu.name == menu_name)
            .flat_map(|menu| menu.items.iter())
            .any(|item| match item {
                MenuItem::Action { action: bound, .. } => bound.partial_eq(action),
                _ => false,
            })
    }

    #[test]
    fn test_edit_menu_exposes_multi_cursor_actions() {
        assert!(menu_exposes("Edit", &AddCursorAbove));
        assert!(menu_exposes("Edit", &AddCursorBelow));
        assert!(menu_exposes("Edit", &AddNextOccurrence));
        assert!(menu_exposes("Edit", &SelectAllOccurrences));
        assert!(menu_exposes("Edit", &SplitSelectionIntoLines));
    }

    #[test]
    fn test_edit_menu_folding_submenu_exposes_every_fold_command() {
        let menus = build_menus(&[], false);
        let folding_items: Vec<&MenuItem> = menus
            .iter()
            .filter(|menu| menu.name == "Edit")
            .flat_map(|menu| menu.items.iter())
            .filter_map(|item| match item {
                MenuItem::Submenu(submenu) if submenu.name == "Folding" => Some(&submenu.items),
                _ => None,
            })
            .flatten()
            .collect();
        let exposes = |action: &dyn Action| {
            folding_items.iter().any(|item| match item {
                MenuItem::Action { action: bound, .. } => bound.partial_eq(action),
                _ => false,
            })
        };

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
    fn test_edit_menu_exposes_find_and_find_and_replace_separately() {
        assert!(menu_exposes("Edit", &FindInFile));
        assert!(menu_exposes("Edit", &FindAndReplace));
    }

    #[test]
    fn test_view_menu_exposes_view_log() {
        assert!(menu_exposes("View", &ViewLog));
    }

    #[test]
    fn test_view_menu_exposes_open_config_folder() {
        assert!(menu_exposes("View", &OpenConfigFolder));
    }

    #[test]
    fn test_view_menu_ends_with_a_separator_only_on_macos() {
        let menus = build_menus(&[], false);
        let view_menu = menus
            .iter()
            .find(|menu| menu.name == "View")
            .expect("View menu should exist");
        let ends_with_separator = matches!(view_menu.items.last(), Some(MenuItem::Separator));
        assert_eq!(ends_with_separator, cfg!(target_os = "macos"));
    }

    #[test]
    fn test_close_window_lives_in_the_file_menu_only() {
        assert!(menu_exposes("File", &CloseWindow));
        assert!(!menu_exposes("Fulgur", &CloseWindow));
    }
}
