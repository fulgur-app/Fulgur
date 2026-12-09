use gpui_kit::component::{
    ActiveTheme, Sizable, ThemeMode, ThemeRegistry, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    notification::NotificationType,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    App, Context, Div, Entity, InteractiveElement, ParentElement, PathPromptOptions, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};
use parking_lot::Mutex;
use std::{fs, path::Path, sync::Arc};

use crate::fulgur::{
    Fulgur,
    ui::{
        dialogs::replace_theme::show_replace_theme_dialog,
        themes::{themes_directory_path, validate_theme_json},
    },
    utils::atomic_write::atomic_write_file,
};

/// Make a select theme item.
///
/// ### Parameters:
/// - `entity`: The Fulgur entity handle.
/// - `theme_name`: The theme name represented by this item.
/// - `is_current_theme`: Whether this item matches the currently selected theme.
/// - `current_theme_shared`: Shared current-theme value for sheet highlighting.
/// - `cx`: The application context.
///
/// ### Returns:
/// `Stateful<Div>`: Represents one clickable theme row.
fn make_select_theme_item(
    entity: Entity<Fulgur>,
    theme_name: String,
    is_current_theme: bool,
    current_theme_shared: Arc<Mutex<String>>,
    cx: &mut App,
) -> Stateful<Div> {
    let id = SharedString::from(format!("Select_{theme_name}"));
    h_flex()
        .id(id)
        .cursor_pointer()
        .justify_between()
        .my_2()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().p_2().text_sm().child(theme_name.clone()))
        .when(is_current_theme, |this| this.bg(cx.theme().muted))
        .on_click(move |_this, _window, cx| {
            let selected_theme_name = theme_name.clone();
            let should_refresh = entity.update(cx, |fulgur, cx| {
                fulgur.switch_active_theme_from_sheet(
                    cx,
                    selected_theme_name.as_str(),
                    &current_theme_shared,
                )
            });
            if should_refresh {
                cx.refresh_windows();
            }
        })
        .hover(|this| this.bg(cx.theme().muted))
}

/// Check whether a theme is the currently active theme.
///
/// ### Parameters:
/// - `theme_name`: The theme name to evaluate.
/// - `current_theme`: The currently active theme name.
///
/// ### Returns:
/// `true` when both theme names match, otherwise `false`.
fn is_current_theme(theme_name: &str, current_theme: &str) -> bool {
    theme_name == current_theme
}

/// Make the select-theme list.
///
/// ### Parameters:
/// - `entity`: The Fulgur entity handle.
/// - `themes`: The list of available theme names.
/// - `current_theme`: The currently active theme.
/// - `current_theme_shared`: Shared current-theme value for sheet highlighting.
/// - `cx`: The application context.
///
/// ### Returns:
/// `Div`: Represents the rendered theme list.
fn make_select_theme_list(
    entity: &Entity<Fulgur>,
    themes: &[String],
    current_theme: String,
    current_theme_shared: Arc<Mutex<String>>,
    cx: &mut App,
) -> Div {
    let entity = entity.clone();
    div().rounded_md().children(
        themes
            .iter()
            .map(move |theme| {
                make_select_theme_item(
                    entity.clone(),
                    theme.clone(),
                    is_current_theme(theme, &current_theme),
                    current_theme_shared.clone(),
                    cx,
                )
            })
            .collect::<Vec<Stateful<Div>>>(),
    )
}

/// Where an imported theme file lands in the themes directory.
#[derive(Debug, PartialEq, Eq)]
enum ThemeDestination {
    /// No entry uses the file name yet
    Free,
    /// Another file already uses the file name
    Taken,
    /// The picked file is the one already in the themes directory
    SameFile,
}

/// Find out whether an imported theme file would replace an existing entry.
///
/// ### Arguments
/// - `source`: The picked theme file
/// - `destination`: Its path in the themes directory
///
/// ### Returns
/// - `ThemeDestination`: `Free` when nothing exists at `destination` (not even a dangling
///   symlink), `SameFile` when both paths resolve to the same file, `Taken` otherwise
fn theme_destination(source: &Path, destination: &Path) -> ThemeDestination {
    if fs::symlink_metadata(destination).is_err() {
        return ThemeDestination::Free;
    }
    match (fs::canonicalize(source), fs::canonicalize(destination)) {
        (Ok(source), Ok(destination)) if source == destination => ThemeDestination::SameFile,
        _ => ThemeDestination::Taken,
    }
}

/// Show an error notification about a theme import.
///
/// ### Arguments
/// - `message`: The error message
/// - `window`: The window showing the notification
/// - `cx`: The application context
fn push_theme_error(message: String, window: &mut Window, cx: &mut App) {
    window.push_notification((NotificationType::Error, SharedString::from(message)), cx);
}

/// Import a picked theme file into the themes directory.
///
/// ### Arguments
/// - `source`: The picked theme file
/// - `themes_dir`: The themes directory
/// - `window`: The window showing notifications and the replace confirmation
/// - `cx`: The application context
fn import_theme_file(source: &Path, themes_dir: &Path, window: &mut Window, cx: &mut App) {
    if source.extension().and_then(|s| s.to_str()) != Some("json") {
        push_theme_error(
            "Invalid file type. Please select a JSON theme file.".to_string(),
            window,
            cx,
        );
        return;
    }
    let Some(os_file_name) = source.file_name() else {
        push_theme_error("Invalid theme file path.".to_string(), window, cx);
        return;
    };
    let file_name = SharedString::from(os_file_name.to_string_lossy().into_owned());
    let json = match fs::read_to_string(source) {
        Ok(json) => json,
        Err(e) => {
            log::error!("Failed to read theme file {}: {e}", source.display());
            push_theme_error(
                format!("Failed to read theme '{file_name}': {e}"),
                window,
                cx,
            );
            return;
        }
    };
    if let Err(e) = validate_theme_json(&json) {
        log::warn!("Rejected invalid theme file {}: {e}", source.display());
        push_theme_error(
            format!("'{file_name}' is not a valid theme file: {e}"),
            window,
            cx,
        );
        return;
    }
    let destination = themes_dir.join(os_file_name);
    match theme_destination(source, &destination) {
        ThemeDestination::Free => install_theme_file(&file_name, &destination, &json, window, cx),
        ThemeDestination::SameFile => window.push_notification(
            SharedString::from(format!("Theme '{file_name}' is already installed.")),
            cx,
        ),
        ThemeDestination::Taken => {
            let dialog_file_name = file_name.clone();
            show_replace_theme_dialog(
                dialog_file_name,
                move |window, cx| install_theme_file(&file_name, &destination, &json, window, cx),
                window,
                cx,
            );
        }
    }
}

/// Write a validated theme file into the themes directory and report the outcome.
///
/// ### Arguments
/// - `file_name`: The theme file name shown in notifications
/// - `destination`: The theme file path in the themes directory
/// - `json`: The validated theme file content
/// - `window`: The window showing the notification
/// - `cx`: The application context
fn install_theme_file(
    file_name: &SharedString,
    destination: &Path,
    json: &str,
    window: &mut Window,
    cx: &mut App,
) {
    match atomic_write_file(destination, json.as_bytes()) {
        Ok(_) => {
            log::info!("Theme file written to: {}", destination.display());
            window.push_notification(
                (
                    NotificationType::Success,
                    SharedString::from(format!("Theme '{file_name}' added successfully!")),
                ),
                cx,
            );
        }
        Err(e) => {
            log::error!("Failed to write theme file {}: {e}", destination.display());
            push_theme_error(format!("Failed to add theme: {e}"), window, cx);
        }
    }
}

impl Fulgur {
    /// Apply a theme selected from the select-theme sheet.
    ///
    /// ### Parameters:
    /// - `cx`: The Fulgur context.
    /// - `theme_name`: The selected theme name.
    /// - `current_theme_shared`: Shared current-theme value used by the sheet.
    ///
    /// ### Returns:
    /// - `true`: The theme exists and was applied.
    /// - `false`: The theme was not found in the registry.
    fn switch_active_theme_from_sheet(
        &mut self,
        cx: &mut Context<Self>,
        theme_name: &str,
        current_theme_shared: &Arc<Mutex<String>>,
    ) -> bool {
        if let Some(theme_config) = ThemeRegistry::global(cx).themes().get(theme_name).cloned() {
            crate::fulgur::ui::themes::apply_theme_config(&theme_config, cx);
            self.settings.app_settings.theme = theme_name.to_string().into();
            if let Err(error) = self.update_and_propagate_settings(cx) {
                log::error!(
                    "Failed to propagate settings after theme '{theme_name}' selection: {error}"
                );
            }
            *current_theme_shared.lock() = theme_name.to_string();
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Add a theme to the themes directory. Prompt the user for the path to the theme file.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn add_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        let path_future = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select theme".into()),
        });
        cx.spawn_in(window, async move |_view, window| {
            let paths = path_future.await.ok()?.ok()??;
            let theme_path = paths.first()?.clone();
            window
                .update(|window, cx| match themes_directory_path() {
                    Ok(themes_dir) => import_theme_file(&theme_path, &themes_dir, window, cx),
                    Err(e) => {
                        log::error!("Failed to get themes directory: {e}");
                        push_theme_error(
                            format!("Failed to access themes directory: {e}"),
                            window,
                            cx,
                        );
                    }
                })
                .ok()
        })
        .detach();
    }

    /// Open theme selector as a sheet (sliding panel from right side)
    ///
    /// This is an alternative to the dialog-based theme selector
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn select_theme_sheet(&self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let current_theme = self.settings.app_settings.theme.to_string();
        let current_theme_shared = Arc::new(Mutex::new(current_theme.clone()));
        window.open_sheet(cx, move |sheet, _window, cx| {
            let themes = ThemeRegistry::global(cx).sorted_themes();
            let light_themes: Vec<String> = themes
                .iter()
                .filter(|theme| theme.mode == ThemeMode::Light)
                .map(|theme| theme.name.to_string())
                .collect();
            let dark_themes: Vec<String> = themes
                .iter()
                .filter(|theme| theme.mode == ThemeMode::Dark)
                .map(|theme| theme.name.to_string())
                .collect();

            let entity_dark = entity.clone();
            let entity_light = entity.clone();
            let current_theme_shared_dark = current_theme_shared.clone();
            let current_theme_shared_light = current_theme_shared.clone();
            let current_theme_display = current_theme_shared.lock().clone();
            sheet
                .title("Select Theme")
                .size(px(400.))
                .overlay(false)
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_lg().child("Dark themes"))
                        .child(make_select_theme_list(
                            &entity_dark,
                            &dark_themes,
                            current_theme_display.clone(),
                            current_theme_shared_dark,
                            cx,
                        ))
                        .child(div().text_lg().mt_4().child("Light themes"))
                        .child(make_select_theme_list(
                            &entity_light,
                            &light_themes,
                            current_theme_display.clone(),
                            current_theme_shared_light,
                            cx,
                        )),
                )
                .footer({
                    let entity_footer = entity.clone();
                    h_flex()
                        .justify_between()
                        .w_full()
                        .child(
                            Button::new("add-theme-footer")
                                .child("Add new theme...")
                                .small()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    entity_footer.update(cx, |this, cx| {
                                        this.add_theme(window, cx);
                                    });
                                    // Close sheet after opening add theme dialog
                                    // User can reopen to see new theme
                                    //window.close_sheet(cx);
                                }),
                        )
                        .child(
                            Button::new("ok-footer")
                                .child("OK")
                                .small()
                                .primary()
                                .cursor_pointer()
                                .on_click(|_, window, cx| {
                                    window.close_sheet(cx);
                                }),
                        )
                })
        });
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {

    use super::{ThemeDestination, import_theme_file, is_current_theme, theme_destination};

    use crate::test_support::{dispatch_dialog_action, has_active_dialog};
    use gpui_kit::VisualTestContext;
    use gpui_kit::base::actions::{Cancel, Confirm};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    use core::prelude::v1::test;
    #[cfg(feature = "gpui-test-support")]
    use gpui_kit::TestAppContext;
    #[cfg(feature = "gpui-test-support")]
    use gpui_kit::component::ThemeRegistry;
    #[cfg(feature = "gpui-test-support")]
    use parking_lot::Mutex;
    #[cfg(feature = "gpui-test-support")]
    use std::sync::Arc;

    #[test]
    fn test_is_current_theme_matches_expected_value() {
        assert!(is_current_theme("Tokyo Night", "Tokyo Night"));
        assert!(!is_current_theme("Tokyo Night", "Solarized"));
    }

    #[cfg(feature = "gpui-test-support")]
    use crate::test_support::setup_fulgur_with_root as setup_fulgur;

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_switch_active_theme_from_sheet_updates_current_theme(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let current_theme = fulgur.read_with(&visual_cx, |this, _| {
            this.settings.app_settings.theme.to_string()
        });

        let current_theme_for_lookup = current_theme.clone();
        let target_theme = visual_cx.update(|_window, cx| {
            let themes = ThemeRegistry::global(cx).sorted_themes();
            themes
                .iter()
                .map(|theme| theme.name.to_string())
                .find(|name| name != &current_theme_for_lookup)
                .or_else(|| themes.first().map(|theme| theme.name.to_string()))
                .expect("expected at least one registered theme")
        });

        let current_theme_shared = Arc::new(Mutex::new(current_theme.clone()));
        let target_theme_for_apply = target_theme.clone();
        let current_theme_shared_for_apply = current_theme_shared.clone();
        let applied = visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                this.switch_active_theme_from_sheet(
                    cx,
                    target_theme_for_apply.as_str(),
                    &current_theme_shared_for_apply,
                )
            })
        });

        assert!(applied);

        let switched_theme = fulgur.read_with(&visual_cx, |this, _| {
            this.settings.app_settings.theme.to_string()
        });
        assert_eq!(switched_theme, target_theme);
        assert_eq!(*current_theme_shared.lock(), target_theme);
    }

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_switch_active_theme_from_sheet_is_noop_for_unknown_theme(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let initial_theme = fulgur.read_with(&visual_cx, |this, _| {
            this.settings.app_settings.theme.to_string()
        });
        let current_theme_shared = Arc::new(Mutex::new(initial_theme.clone()));
        let current_theme_shared_for_apply = current_theme_shared.clone();

        let applied = visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                this.switch_active_theme_from_sheet(
                    cx,
                    "__missing_theme_for_test__",
                    &current_theme_shared_for_apply,
                )
            })
        });

        assert!(!applied);

        let final_theme = fulgur.read_with(&visual_cx, |this, _| {
            this.settings.app_settings.theme.to_string()
        });
        assert_eq!(final_theme, initial_theme);
        assert_eq!(*current_theme_shared.lock(), initial_theme);
    }

    const VALID_THEME: &str =
        r#"{"name": "Custom", "author": "me", "themes": [{"name": "Custom", "mode": "dark"}]}"#;
    const CUSTOMISED_THEME: &str =
        r#"{"name": "Custom", "author": "me", "themes": [{"name": "Custom", "mode": "light"}]}"#;
    const THEME_FILE_NAME: &str = "custom.json";

    /// Folders standing in for the picked file's location and the themes directory.
    struct ImportDirs {
        source_dir: TempDir,
        themes_dir: TempDir,
    }

    impl ImportDirs {
        /// Create the folders and write the picked theme file.
        ///
        /// ### Arguments
        /// - `source_content`: The content of the picked theme file
        ///
        /// ### Returns
        /// - `ImportDirs`: The folders, removed when dropped
        fn with_source(source_content: &str) -> Self {
            let dirs = Self {
                source_dir: TempDir::new().expect("failed to create source dir"),
                themes_dir: TempDir::new().expect("failed to create themes dir"),
            };
            fs::write(dirs.source(), source_content).expect("failed to write picked theme");
            dirs
        }

        /// The picked theme file.
        ///
        /// ### Returns
        /// - `PathBuf`: The picked theme file path
        fn source(&self) -> PathBuf {
            self.source_dir.path().join(THEME_FILE_NAME)
        }

        /// The theme file path inside the themes directory.
        ///
        /// ### Returns
        /// - `PathBuf`: The installed theme file path
        fn installed(&self) -> PathBuf {
            self.themes_dir.path().join(THEME_FILE_NAME)
        }

        /// Import the picked theme file into the themes directory.
        ///
        /// ### Arguments
        /// - `visual_cx`: The visual test context of the window running the import
        fn import(&self, visual_cx: &mut VisualTestContext) {
            let source = self.source();
            let themes_dir = self.themes_dir.path().to_path_buf();
            visual_cx.update(|window, cx| import_theme_file(&source, &themes_dir, window, cx));
            visual_cx.run_until_parked();
        }
    }

    #[test]
    fn test_theme_destination_classifies_free_taken_and_same_file() {
        let dirs = ImportDirs::with_source(VALID_THEME);
        assert_eq!(
            theme_destination(&dirs.source(), &dirs.installed()),
            ThemeDestination::Free
        );
        assert_eq!(
            theme_destination(&dirs.source(), &dirs.source()),
            ThemeDestination::SameFile
        );
        fs::write(dirs.installed(), CUSTOMISED_THEME).expect("failed to write existing theme");
        assert_eq!(
            theme_destination(&dirs.source(), &dirs.installed()),
            ThemeDestination::Taken
        );
    }

    #[gpui_kit::test]
    fn test_import_theme_installs_a_valid_theme(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur(cx);
        let dirs = ImportDirs::with_source(VALID_THEME);

        dirs.import(&mut visual_cx);

        assert!(!has_active_dialog(&mut visual_cx));
        assert_eq!(
            fs::read_to_string(dirs.installed()).expect("theme should be installed"),
            VALID_THEME
        );
    }

    #[gpui_kit::test]
    fn test_import_theme_rejects_an_invalid_theme(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur(cx);
        let dirs = ImportDirs::with_source(r#"{"name": "Broken"}"#);

        dirs.import(&mut visual_cx);

        assert!(!dirs.installed().exists());
    }

    #[gpui_kit::test]
    fn test_import_theme_asks_before_replacing_and_cancel_keeps_existing(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur(cx);
        let dirs = ImportDirs::with_source(VALID_THEME);
        fs::write(dirs.installed(), CUSTOMISED_THEME).expect("failed to write existing theme");

        dirs.import(&mut visual_cx);
        assert!(has_active_dialog(&mut visual_cx));
        dispatch_dialog_action(&mut visual_cx, Cancel);

        assert!(!has_active_dialog(&mut visual_cx));
        assert_eq!(
            fs::read_to_string(dirs.installed()).expect("existing theme should stay"),
            CUSTOMISED_THEME
        );
    }

    #[gpui_kit::test]
    fn test_import_theme_replaces_existing_once_confirmed(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur(cx);
        let dirs = ImportDirs::with_source(VALID_THEME);
        fs::write(dirs.installed(), CUSTOMISED_THEME).expect("failed to write existing theme");

        dirs.import(&mut visual_cx);
        dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

        assert!(!has_active_dialog(&mut visual_cx));
        assert_eq!(
            fs::read_to_string(dirs.installed()).expect("theme should be replaced"),
            VALID_THEME
        );
    }

    #[gpui_kit::test]
    fn test_import_theme_from_the_themes_directory_keeps_the_file(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur(cx);
        let dirs = ImportDirs::with_source(VALID_THEME);
        fs::write(dirs.installed(), CUSTOMISED_THEME).expect("failed to write existing theme");
        let installed = dirs.installed();
        let themes_dir = dirs.themes_dir.path().to_path_buf();

        visual_cx.update(|window, cx| import_theme_file(&installed, &themes_dir, window, cx));
        visual_cx.run_until_parked();

        assert!(!has_active_dialog(&mut visual_cx));
        assert_eq!(
            fs::read_to_string(dirs.installed()).expect("theme should stay"),
            CUSTOMISED_THEME
        );
    }
}
