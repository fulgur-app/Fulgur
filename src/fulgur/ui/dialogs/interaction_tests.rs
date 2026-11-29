//! Headless interaction tests for modal dialog focus trapping and dismissal.

use crate::fulgur::ui::menus::ToggleCommandPalette;
use crate::test_support::{UiDriver, fold_from_first_line, open_fulgur_with_root};
use gpui_kit::{Focusable, Modifiers, TestAppContext, point, px};

/// Three lines whose starts sit at byte offsets 0, 4 and 8.
const THREE_LINES: &str = "aaa\nbbb\nccc";

/// Byte offset of the start of the second line of `THREE_LINES`.
const SECOND_LINE_START: usize = 4;

/// Open a window whose focused editor holds `THREE_LINES`, then open Jump to line from the
/// status bar.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `UiDriver`: The driver of the window, showing the Jump to line dialog
fn open_jump_to_line(cx: &mut TestAppContext) -> UiDriver {
    let mut ui = open_focused_three_line_editor(cx);
    ui.click("status-jump-to-line");
    ui
}

/// Open a window whose focused editor holds `THREE_LINES` with the caret at its start.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `UiDriver`: The driver of the window, with the default key bindings bound
fn open_focused_three_line_editor(cx: &mut TestAppContext) -> UiDriver {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur, visual_cx);
    let editor = ui.active_editor();
    ui.cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_value(THREE_LINES, window, cx);
            editor.set_selected_range(0..0, cx);
        });
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    ui.cx.run_until_parked();
    ui
}

/// The text typed into the Jump to line input.
///
/// ### Arguments
/// - `ui`: The driver of the window showing the dialog
///
/// ### Returns
/// - `String`: The input's current value
fn jump_input_value(ui: &mut UiDriver) -> String {
    let fulgur = ui.fulgur.clone();
    ui.cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .jump_to_line_input
            .read(cx)
            .value()
            .to_string()
    })
}

/// The caret offset of the active editor.
///
/// ### Arguments
/// - `ui`: The driver of the window
///
/// ### Returns
/// - `usize`: The byte offset of the caret
fn caret(ui: &mut UiDriver) -> usize {
    let editor = ui.active_editor();
    ui.cx.update(|_window, cx| editor.read(cx).cursor())
}

#[gpui_kit::test]
fn test_status_bar_opens_jump_to_line_with_its_input_focused(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    assert!(ui.has_dialog());
    let fulgur = ui.fulgur.clone();
    let input_focused = ui.cx.update(|window, cx| {
        fulgur
            .read(cx)
            .jump_to_line_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    });
    assert!(input_focused, "the dialog must take keyboard focus");
}

#[gpui_kit::test]
fn test_typing_under_a_dialog_never_reaches_the_editor(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.type_text("2");

    assert_eq!(
        jump_input_value(&mut ui),
        "2",
        "typed text must go to the dialog input"
    );
    assert_eq!(
        ui.active_text(),
        THREE_LINES,
        "the editor under the dialog must not receive keystrokes"
    );
}

#[gpui_kit::test]
fn test_window_shortcuts_stay_inert_under_a_dialog(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.press_editor_shortcut(&ToggleCommandPalette);

    let fulgur = ui.fulgur.clone();
    assert!(
        !ui.cx
            .update(|_window, cx| fulgur.read(cx).command_palette.read(cx).is_open()),
        "a tab-scoped shortcut must not fire while a dialog holds focus"
    );
    assert!(ui.has_dialog());
}

#[gpui_kit::test]
fn test_clicking_the_backdrop_keeps_the_dialog_open(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.cx
        .simulate_click(point(px(5.0), px(5.0)), Modifiers::none());
    ui.cx.run_until_parked();

    assert!(
        ui.has_dialog(),
        "dialogs are dismissed by their buttons or Escape, never by a backdrop click"
    );
}

#[gpui_kit::test]
fn test_enter_jumps_and_hands_focus_back_to_the_editor(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.type_text("2");
    ui.press("enter");

    assert!(!ui.has_dialog(), "Enter must confirm");
    assert!(
        ui.editor_focused(),
        "closing the dialog must return focus to the editor it was opened from"
    );
    assert_eq!(
        caret(&mut ui),
        SECOND_LINE_START,
        "the caret must land at the start of the requested line"
    );
}

#[gpui_kit::test]
fn test_escape_dismisses_without_jumping_and_refocuses_the_editor(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.type_text("2");
    ui.press("escape");

    assert!(!ui.has_dialog(), "Escape must dismiss");
    assert!(ui.editor_focused());
    assert_eq!(
        caret(&mut ui),
        0,
        "a dismissed jump must leave the caret where it was"
    );
}

#[gpui_kit::test]
fn test_jumping_into_a_folded_region_unfolds_it(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let editor = ui.active_editor();
    fold_from_first_line(&editor, 2, &mut ui.cx);
    ui.click("status-jump-to-line");

    ui.type_text("2");
    ui.press("enter");

    let still_folded = ui
        .cx
        .update(|_window, cx| editor.read(cx).display_map().is_folded_at(0));
    assert!(!still_folded, "the fold hiding the target line must open");
    assert_eq!(
        caret(&mut ui),
        SECOND_LINE_START,
        "the caret must land on the requested line, not on the fold boundary"
    );
}
