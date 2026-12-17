use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, PathPromptOptions, SharedString, Window};
use std::{fs, path::Path};

use crate::fulgur::i18n::ts;
use crate::fulgur::{
    Fulgur,
    ui::{
        dialogs::replace_theme::show_replace_theme_dialog,
        themes::{themes_directory_path, validate_theme_json},
    },
    utils::atomic_write::atomic_write_file,
};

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
fn push_theme_error(message: SharedString, window: &mut Window, cx: &mut App) {
    window.push_notification((NotificationType::Error, message), cx);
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
        push_theme_error(ts!("notification.theme.invalid_file_type"), window, cx);
        return;
    }
    let Some(os_file_name) = source.file_name() else {
        push_theme_error(ts!("notification.theme.invalid_path"), window, cx);
        return;
    };
    let file_name = SharedString::from(os_file_name.to_string_lossy().into_owned());
    let json = match fs::read_to_string(source) {
        Ok(json) => json,
        Err(e) => {
            log::error!("Failed to read theme file {}: {e}", source.display());
            push_theme_error(
                ts!(
                    "notification.theme.read_failed",
                    name = file_name,
                    error = e
                ),
                window,
                cx,
            );
            return;
        }
    };
    if let Err(e) = validate_theme_json(&json) {
        log::warn!("Rejected invalid theme file {}: {e}", source.display());
        push_theme_error(
            ts!(
                "notification.theme.invalid_theme",
                name = file_name,
                error = e
            ),
            window,
            cx,
        );
        return;
    }
    let destination = themes_dir.join(os_file_name);
    match theme_destination(source, &destination) {
        ThemeDestination::Free => install_theme_file(&file_name, &destination, &json, window, cx),
        ThemeDestination::SameFile => window.push_notification(
            ts!("notification.theme.already_installed", name = file_name),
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
                    ts!("notification.theme.added", name = file_name),
                ),
                cx,
            );
        }
        Err(e) => {
            log::error!("Failed to write theme file {}: {e}", destination.display());
            push_theme_error(ts!("notification.theme.add_failed", error = e), window, cx);
        }
    }
}

impl Fulgur {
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
            prompt: Some(ts!("sheet.select_theme.file_prompt")),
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
                            ts!("notification.theme.directory_failed", error = e),
                            window,
                            cx,
                        );
                    }
                })
                .ok()
        })
        .detach();
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {

    use super::{ThemeDestination, import_theme_file, theme_destination};

    use crate::test_support::{dispatch_dialog_action, has_active_dialog};
    use gpui_kit::TestAppContext;
    use gpui_kit::VisualTestContext;
    use gpui_kit::base::actions::{Cancel, Confirm};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    use crate::test_support::setup_fulgur_with_root as setup_fulgur;
    use core::prelude::v1::test;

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
