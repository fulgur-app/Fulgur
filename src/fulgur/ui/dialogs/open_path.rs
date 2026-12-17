use std::path::PathBuf;

use crate::fulgur::i18n::ts;
use crate::fulgur::ui::dialogs::initial_focus::OpenAlertDialogWithFocus;
use gpui_kit::component::{
    WindowExt, button::ButtonVariant, dialog::DialogButtonProps, notification::NotificationType,
};
use gpui_kit::{
    AppContext, Context, Focusable, ParentElement, SharedString, Styled, Window, div, px,
};

use super::path_browser::{PathBrowser, expand_home};
use crate::fulgur::Fulgur;

/// Validate a raw path string entered by the user for the open-file dialog.
///
/// ### Arguments
/// - `path_str`: The raw path string to validate (may include leading/trailing whitespace
///   and a leading `~`, expanded like the embedded path browser does)
///
/// ### Returns
/// - `Ok(PathBuf)`: the trimmed path, with `~` expanded, when it names an existing file
/// - `Err(SharedString)`: a human-readable error message for any other case
fn validate_open_path(path_str: &str) -> Result<PathBuf, SharedString> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return Err(SharedString::from("Please enter a file path"));
    }
    let path = expand_home(trimmed);
    if !path.exists() {
        return Err(SharedString::from(format!(
            "Path does not exist: {trimmed}"
        )));
    }
    if !path.is_file() {
        return Err(SharedString::from(format!("Path is not a file: {trimmed}")));
    }
    Ok(path)
}

impl Fulgur {
    pub fn show_open_from_path_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().clone();
        let path_browser = cx.new(|cx| PathBrowser::new(window, cx));
        let input = path_browser.read(cx).input().clone();
        let input_clone = input.clone();
        let initial_focus = input.read(cx).focus_handle(cx);
        window.open_alert_dialog_with_focus(initial_focus, cx, move |modal, _window, _cx| {
            let entity_ok = entity.clone();
            let input_ok = input_clone.clone();
            let path_browser = path_browser.clone();
            modal
                .title(
                    div()
                        .text_size(px(16.))
                        .child(ts!("dialog.open_path.title")),
                )
                .keyboard(true)
                .button_props(
                    DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text(ts!("common.cancel"))
                        .cancel_variant(ButtonVariant::Secondary)
                        .ok_text(ts!("common.open"))
                        .ok_variant(ButtonVariant::Primary),
                )
                .close_button(false)
                .child(path_browser)
                .on_ok(move |_, window: &mut Window, cx| {
                    let path_str = input_ok.read(cx).value().to_string();
                    match validate_open_path(&path_str) {
                        Ok(path) => {
                            entity_ok.update(cx, |_, cx| {
                                // Defer so a "File Already Open" prompt opens after this dialog has closed.
                                cx.defer_in(window, move |this, window, cx| {
                                    this.do_open_file(window, cx, path);
                                });
                            });
                            true
                        }
                        Err(msg) => {
                            window.push_notification((NotificationType::Error, msg), cx);
                            false
                        }
                    }
                })
                .on_cancel(|_, _, _| true)
        });
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::validate_open_path;
    use core::prelude::v1::test;
    use tempfile::TempDir;

    fn make_temp_file(dir: &TempDir, name: &str, content: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, content).expect("failed to write temp file");
        path
    }

    // ========== validate_open_path tests ==========

    #[test]
    fn test_validate_open_path_empty_returns_error() {
        assert!(validate_open_path("").is_err());
    }

    #[test]
    fn test_validate_open_path_whitespace_only_returns_error() {
        assert!(validate_open_path("   ").is_err());
    }

    #[test]
    fn test_validate_open_path_nonexistent_path_returns_error() {
        let result = validate_open_path("/definitely_not_a_real_path_abc123/file.txt");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_open_path_directory_returns_error() {
        let dir = TempDir::new().expect("failed to create temp dir");
        let result = validate_open_path(dir.path().to_str().unwrap());
        assert!(result.is_err(), "a directory path should not be accepted");
    }

    #[test]
    fn test_validate_open_path_valid_file_returns_pathbuf() {
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = make_temp_file(&dir, "hello.txt", "hi");
        let result = validate_open_path(path.to_str().unwrap());
        assert!(result.is_ok(), "an existing file path should be accepted");
        assert_eq!(result.unwrap(), path);
    }

    #[test]
    fn test_validate_open_path_trims_whitespace() {
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = make_temp_file(&dir, "trim.txt", "data");
        let padded = format!("  {}  ", path.to_str().unwrap());
        let result = validate_open_path(&padded);
        assert!(
            result.is_ok(),
            "leading/trailing whitespace should be trimmed before validation"
        );
    }

    #[test]
    fn test_validate_open_path_expands_the_home_tilde() {
        let result = validate_open_path(" ~ ");
        let message = result.expect_err("the home folder is not a file");
        assert!(
            message.starts_with("Path is not a file"),
            "`~` must be expanded to the home folder before the existence check, got: {message}"
        );
    }

    // ========== show_open_from_path_dialog smoke test ==========

    #[cfg(feature = "gpui-test-support")]
    use gpui_kit::TestAppContext;

    #[cfg(feature = "gpui-test-support")]
    use crate::test_support::setup_fulgur_with_root as setup_fulgur;

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_show_open_from_path_dialog_does_not_panic(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.show_open_from_path_dialog(window, cx);
            });
        });
        // If we reach this point, the dialog opened without panicking
    }

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_open_path_to_modified_open_file_hands_over_to_reload_prompt(cx: &mut TestAppContext) {
        use crate::fulgur::ui::tabs::editor_tab::TabLocation;
        use crate::test_support::{dispatch_dialog_action, has_active_dialog};
        use gpui_kit::base::actions::Confirm;

        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = make_temp_file(&dir, "already_open.txt", "content on disk")
            .canonicalize()
            .expect("failed to canonicalize temp file");
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.tabs[0].clone().update(cx, |tab, _| {
                    let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                    editor_tab.location = TabLocation::Local(path.clone());
                    editor_tab.modified = true;
                });
                this.show_open_from_path_dialog(window, cx);
            });
        });
        visual_cx.run_until_parked();
        visual_cx.simulate_keystrokes("secondary-a");
        visual_cx.simulate_input(path.to_str().expect("temp path should be UTF-8"));

        dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
        assert!(
            has_active_dialog(&mut visual_cx),
            "the File Already Open prompt must replace the open-path dialog"
        );

        dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
        assert!(
            !has_active_dialog(&mut visual_cx),
            "confirming the reload prompt must leave no dialog behind"
        );
    }
}
