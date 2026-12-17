use std::path::PathBuf;

use crate::fulgur::i18n::ts;
use gpui_kit::component::{
    WindowExt, button::ButtonVariant, dialog::DialogButtonProps, notification::NotificationType,
    v_flex,
};
use gpui_kit::{App, ParentElement, SharedString, Styled, Window, div, px};

/// Ask for confirmation before permanently deleting a user theme file.
///
/// ### Arguments
/// - `theme_name`: The theme name shown in the confirmation message
/// - `theme_path`: The theme file to delete on confirmation
/// - `window`: The window to show the dialog in
/// - `cx`: The application context
pub fn show_delete_theme_dialog(
    theme_name: SharedString,
    theme_path: PathBuf,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_alert_dialog(cx, move |modal, _, _| {
        let theme_path = theme_path.clone();
        let theme_name_for_error = theme_name.clone();
        modal
            .title(
                div()
                    .text_size(px(16.))
                    .child(ts!("dialog.delete_theme.title")),
            )
            .keyboard(true)
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .cancel_text(ts!("common.cancel"))
                    .cancel_variant(ButtonVariant::Secondary)
                    .ok_text(ts!("common.delete"))
                    .ok_variant(ButtonVariant::Danger),
            )
            .close_button(false)
            .child(
                v_flex()
                    .gap_2()
                    .child(ts!("dialog.delete_theme.question", name = theme_name))
                    .child(ts!("dialog.delete_theme.warning")),
            )
            .on_ok(move |_, window, cx| {
                match std::fs::remove_file(&theme_path) {
                    Ok(()) => log::info!("Deleted theme file: {}", theme_path.display()),
                    Err(e) => {
                        log::error!("Failed to delete theme file {}: {e}", theme_path.display());
                        window.push_notification(
                            (
                                NotificationType::Error,
                                ts!(
                                    "notification.theme.delete_failed",
                                    name = theme_name_for_error,
                                    error = e
                                ),
                            ),
                            cx,
                        );
                    }
                }
                true
            })
            .on_cancel(|_, _, _| true)
    });
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use std::path::Path;

    use gpui_kit::base::actions::{Cancel, Confirm};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use tempfile::TempDir;

    use super::show_delete_theme_dialog;
    use crate::test_support::{dispatch_dialog_action, has_active_dialog, setup_fulgur_with_root};

    /// Write a theme file into a fresh temp dir and ask to delete it.
    ///
    /// ### Arguments
    /// - `visual_cx`: The visual test context of the window showing the dialog
    ///
    /// ### Returns
    /// - `TempDir`: The temp dir holding the theme file, kept alive by the caller
    fn request_theme_deletion(visual_cx: &mut VisualTestContext) -> TempDir {
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = theme_file(&dir);
        std::fs::write(&path, "{}").expect("failed to write theme file");
        visual_cx.update(|window, cx| {
            show_delete_theme_dialog("Custom".into(), path, window, cx);
        });
        visual_cx.run_until_parked();
        dir
    }

    /// The theme file path inside a temp dir.
    ///
    /// ### Arguments
    /// - `dir`: The temp dir holding the theme file
    ///
    /// ### Returns
    /// - `PathBuf`: The theme file path
    fn theme_file(dir: &TempDir) -> std::path::PathBuf {
        Path::new(dir.path()).join("custom.json")
    }

    #[gpui_kit::test]
    fn test_delete_theme_waits_for_confirmation(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = request_theme_deletion(&mut visual_cx);

        assert!(has_active_dialog(&mut visual_cx));
        assert!(
            theme_file(&dir).exists(),
            "the theme must stay on disk while the dialog is open"
        );
    }

    #[gpui_kit::test]
    fn test_delete_theme_cancel_keeps_file(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = request_theme_deletion(&mut visual_cx);

        dispatch_dialog_action(&mut visual_cx, Cancel);

        assert!(!has_active_dialog(&mut visual_cx));
        assert!(theme_file(&dir).exists());
    }

    #[gpui_kit::test]
    fn test_delete_theme_confirm_removes_file(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = request_theme_deletion(&mut visual_cx);

        dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

        assert!(!has_active_dialog(&mut visual_cx));
        assert!(!theme_file(&dir).exists());
    }
}
