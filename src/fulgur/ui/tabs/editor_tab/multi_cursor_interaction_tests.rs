//! Headless interaction tests for the multi-cursor commands.

use crate::fulgur::ui::menus::ToggleCommandPalette;
use crate::test_support::{UiDriver, open_fulgur_with_root};
use gpui_kit::component::input::Undo;
use gpui_kit::{Focusable, TestAppContext};

/// Three lines whose starts sit at byte offsets 0, 4 and 8.
const THREE_LINES: &str = "aaa\nbbb\nccc";

/// Byte offset of the start of the last line of `THREE_LINES`.
const LAST_LINE_START: usize = 8;

/// gpui-component registers its multi-cursor actions without exporting their types.
const ADD_CURSOR_ABOVE: &str = "input::AddCursorAbove";
const ADD_CURSOR_BELOW: &str = "input::AddCursorBelow";

/// Open a window whose focused editor holds `THREE_LINES` with the caret at `caret`.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `caret`: The byte offset to place the single caret at
///
/// ### Returns
/// - `UiDriver`: The driver of the window, with the default key bindings bound
fn setup_editor(cx: &mut TestAppContext, caret: usize) -> UiDriver {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur, visual_cx);
    let editor = ui.active_editor();
    ui.cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_value(THREE_LINES, window, cx);
            editor.set_selected_range(caret..caret, cx);
        });
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    ui.cx.run_until_parked();
    ui
}

#[gpui_kit::test]
fn test_add_cursor_below_shortcut_types_on_every_caret(cx: &mut TestAppContext) {
    let mut ui = setup_editor(cx, 0);

    ui.press_action_named(ADD_CURSOR_BELOW);
    ui.press_action_named(ADD_CURSOR_BELOW);
    ui.type_text("X");

    assert_eq!(
        ui.active_text(),
        "Xaaa\nXbbb\nXccc",
        "typing must land at the original caret and at both added ones"
    );
}

#[gpui_kit::test]
fn test_add_cursor_above_shortcut_types_on_every_caret(cx: &mut TestAppContext) {
    let mut ui = setup_editor(cx, LAST_LINE_START);

    ui.press_action_named(ADD_CURSOR_ABOVE);
    ui.press_action_named(ADD_CURSOR_ABOVE);
    ui.type_text("X");

    assert_eq!(ui.active_text(), "Xaaa\nXbbb\nXccc");
}

#[gpui_kit::test]
fn test_undo_reverts_a_multi_cursor_edit_in_one_step(cx: &mut TestAppContext) {
    let mut ui = setup_editor(cx, 0);
    ui.press_action_named(ADD_CURSOR_BELOW);
    ui.press_action_named(ADD_CURSOR_BELOW);
    ui.type_text("X");

    ui.press_action(&Undo);

    assert_eq!(
        ui.active_text(),
        THREE_LINES,
        "one undo must revert the insertion at every caret"
    );
}

#[gpui_kit::test]
fn test_command_palette_add_cursor_below_reaches_the_editor(cx: &mut TestAppContext) {
    let mut ui = setup_editor(cx, 0);

    ui.press_action(&ToggleCommandPalette);
    ui.type_text("add cursor below");
    ui.press("enter");

    assert!(
        ui.editor_focused(),
        "running an editor command from the palette must hand focus back to the editor"
    );
    ui.type_text("X");
    assert_eq!(
        ui.active_text(),
        "Xaaa\nXbbb\nccc",
        "the palette command must add a caret on the next line"
    );
}

#[gpui_kit::test]
fn test_command_palette_add_cursor_above_reaches_the_editor(cx: &mut TestAppContext) {
    let mut ui = setup_editor(cx, LAST_LINE_START);

    ui.press_action(&ToggleCommandPalette);
    ui.type_text("add cursor above");
    ui.press("enter");
    ui.type_text("X");

    assert_eq!(ui.active_text(), "aaa\nXbbb\nXccc");
}
