use std::rc::Rc;

use gpui_kit::component::{WindowExt, button::ButtonVariant, dialog::DialogButtonProps, v_flex};
use gpui_kit::{App, ParentElement, SharedString, Styled, Window, div, px};

/// Ask for confirmation before an imported theme replaces a theme file with the same name.
///
/// ### Arguments
/// - `file_name`: The theme file name shown in the confirmation message
/// - `on_replace`: Writes the imported theme over the existing file once confirmed
/// - `window`: The window to show the dialog in
/// - `cx`: The application context
pub fn show_replace_theme_dialog(
    file_name: SharedString,
    on_replace: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let on_replace = Rc::new(on_replace);
    window.open_alert_dialog(cx, move |modal, _, _| {
        let on_replace = on_replace.clone();
        modal
            .title(div().text_size(px(16.)).child("Replace Theme"))
            .keyboard(true)
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .cancel_text("Cancel")
                    .cancel_variant(ButtonVariant::Secondary)
                    .ok_text("Replace")
                    .ok_variant(ButtonVariant::Danger),
            )
            .close_button(false)
            .child(
                v_flex()
                    .gap_2()
                    .child(format!("A theme file named '{file_name}' already exists."))
                    .child("Replacing it discards its current content, including your edits."),
            )
            .on_ok(move |_, window, cx| {
                on_replace(window, cx);
                true
            })
            .on_cancel(|_, _, _| true)
    });
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::base::actions::{Cancel, Confirm};
    use gpui_kit::{TestAppContext, VisualTestContext};

    use super::show_replace_theme_dialog;
    use crate::test_support::{dispatch_dialog_action, has_active_dialog, setup_fulgur_with_root};

    /// Open the replace dialog with a callback that records whether it ran.
    ///
    /// ### Arguments
    /// - `visual_cx`: The visual test context of the window showing the dialog
    ///
    /// ### Returns
    /// - `Rc<Cell<bool>>`: Set to `true` once the replace callback runs
    fn request_theme_replacement(visual_cx: &mut VisualTestContext) -> Rc<Cell<bool>> {
        let replaced = Rc::new(Cell::new(false));
        let replaced_flag = replaced.clone();
        visual_cx.update(|window, cx| {
            show_replace_theme_dialog(
                "custom.json".into(),
                move |_, _| replaced_flag.set(true),
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();
        replaced
    }

    #[gpui_kit::test]
    fn test_replace_theme_waits_for_confirmation(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let replaced = request_theme_replacement(&mut visual_cx);

        assert!(has_active_dialog(&mut visual_cx));
        assert!(!replaced.get());
    }

    #[gpui_kit::test]
    fn test_replace_theme_cancel_skips_replacement(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let replaced = request_theme_replacement(&mut visual_cx);

        dispatch_dialog_action(&mut visual_cx, Cancel);

        assert!(!has_active_dialog(&mut visual_cx));
        assert!(!replaced.get());
    }

    #[gpui_kit::test]
    fn test_replace_theme_confirm_runs_replacement(cx: &mut TestAppContext) {
        let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let replaced = request_theme_replacement(&mut visual_cx);

        dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

        assert!(!has_active_dialog(&mut visual_cx));
        assert!(replaced.get());
    }
}
