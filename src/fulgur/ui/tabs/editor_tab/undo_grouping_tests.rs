//! Headless tests for how typing pauses split undo steps.
//!
//! The undo manager measures pauses with the wall clock, not the gpui test
//! clock, so the pause test really sleeps past `UNDO_GROUP_INTERVAL`.

use super::UNDO_GROUP_INTERVAL;
use crate::test_support::{UiDriver, open_fulgur_with_root};
use gpui_kit::component::input::Undo;
use gpui_kit::{Focusable, TestAppContext};
use std::time::Duration;

/// Margin added to `UNDO_GROUP_INTERVAL` so the pause is unambiguously longer.
const PAUSE_MARGIN: Duration = Duration::from_millis(100);

/// Open a window whose active editor is empty and focused.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `UiDriver`: The driver of the window, with the default key bindings bound
fn setup_empty_editor(cx: &mut TestAppContext) -> UiDriver {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur, visual_cx);
    let editor = ui.active_editor();
    ui.cx.update(|window, cx| {
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    ui.cx.run_until_parked();
    assert_eq!(ui.active_text(), "", "the new tab must start empty");
    ui
}

#[gpui_kit::test]
fn test_continuous_typing_undoes_in_one_step(cx: &mut TestAppContext) {
    let mut ui = setup_empty_editor(cx);
    ui.type_text("a");
    ui.type_text("b");

    ui.press_action(&Undo);

    assert_eq!(
        ui.active_text(),
        "",
        "keystrokes without a pause must share one undo step"
    );
}

#[gpui_kit::test]
fn test_typing_after_a_pause_starts_a_new_undo_step(cx: &mut TestAppContext) {
    let mut ui = setup_empty_editor(cx);
    ui.type_text("a");
    std::thread::sleep(UNDO_GROUP_INTERVAL + PAUSE_MARGIN);
    ui.type_text("b");

    ui.press_action(&Undo);

    assert_eq!(
        ui.active_text(),
        "a",
        "one undo must only revert the text typed after the pause"
    );
}
