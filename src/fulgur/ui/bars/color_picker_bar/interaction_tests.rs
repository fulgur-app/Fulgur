//! Headless interaction tests for the color picker bar inputs.

use super::ColorPickerBar;
use crate::test_support::{UiDriver, setup_fulgur_with_root};
use gpui_kit::component::input::InputState;
use gpui_kit::{Entity, Focusable, Hsla, TestAppContext};

/// Open an active window with the color picker bar visible.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<ColorPickerBar>, UiDriver)`: The window's color picker bar and its driver
fn open_bar(cx: &mut TestAppContext) -> (Entity<ColorPickerBar>, UiDriver) {
    let (fulgur, visual_cx) = setup_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur.clone(), visual_cx);
    let bar = ui.cx.update(|window, cx| {
        window.activate_window();
        fulgur.update(cx, |this, cx| {
            this.toggle_color_picker(window, cx);
            this.active_color_picker_bar(cx)
                .expect("the bar was just shown")
        })
    });
    ui.cx.run_until_parked();
    (bar, ui)
}

/// Give the keyboard focus to one of the bar's inputs, so the previous one is blurred.
///
/// ### Arguments
/// - `ui`: The window's driver
/// - `input`: The input to focus
fn focus(ui: &mut UiDriver, input: &Entity<InputState>) {
    ui.cx.update(|window, cx| {
        let handle = input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    ui.press("end");
}

/// Replace the text of an input by typing, without leaving it.
///
/// ### Arguments
/// - `ui`: The window's driver
/// - `input`: The input to type in
/// - `text`: The text to type
fn retype(ui: &mut UiDriver, input: &Entity<InputState>, text: &str) {
    focus(ui, input);
    let length = ui
        .cx
        .update(|_window, cx| input.read(cx).value().chars().count());
    ui.press(&vec!["backspace"; length].join(" "));
    ui.type_text(text);
}

/// Read the three texts of the bar, its committed color and the picker's color.
///
/// ### Arguments
/// - `ui`: The window's driver
/// - `bar`: The color picker bar
///
/// ### Returns
/// - `([String; 3], Hsla, Option<Hsla>)`: The hex, `OkLCH` and HSLA texts, the committed color and
///   the color shown by the picker
fn snapshot(ui: &mut UiDriver, bar: &Entity<ColorPickerBar>) -> ([String; 3], Hsla, Option<Hsla>) {
    ui.cx.update(|_window, cx| {
        let bar = bar.read(cx);
        let texts = [&bar.hex_input, &bar.oklch_input, &bar.hsla_input]
            .map(|input| input.read(cx).value().to_string());
        (texts, bar.color, bar.color_picker_state.read(cx).value())
    })
}

/// Commit a hex color, visit every input without a lasting edit and check that nothing changed.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `hex`: The hex color to commit first
/// - `visit`: What the user does in each input before leaving it
fn assert_visits_keep_the_color(cx: &mut TestAppContext, hex: &str, visit: fn(&mut UiDriver)) {
    let (bar, mut ui) = open_bar(cx);
    let (hex_input, oklch_input, hsla_input) = ui.cx.update(|_window, cx| {
        let bar = bar.read(cx);
        (
            bar.hex_input.clone(),
            bar.oklch_input.clone(),
            bar.hsla_input.clone(),
        )
    });
    retype(&mut ui, &hex_input, hex);
    ui.press("enter");
    let committed = snapshot(&mut ui, &bar);
    assert_eq!(committed.0[0], hex);
    assert_eq!(committed.2, Some(committed.1));

    for input in [&hsla_input, &oklch_input, &hex_input, &hsla_input] {
        focus(&mut ui, input);
        visit(&mut ui);
    }
    focus(&mut ui, &hex_input);

    assert_eq!(snapshot(&mut ui, &bar), committed);
}

#[gpui_kit::test]
fn test_focus_and_blur_leave_the_color_unchanged(cx: &mut TestAppContext) {
    assert_visits_keep_the_color(cx, "#3B82F6", |_| {});
}

#[gpui_kit::test]
fn test_focus_and_blur_keep_a_translucent_color(cx: &mut TestAppContext) {
    assert_visits_keep_the_color(cx, "#3B82F680", |_| {});
}

#[gpui_kit::test]
fn test_enter_on_an_unchanged_input_leaves_the_color_unchanged(cx: &mut TestAppContext) {
    assert_visits_keep_the_color(cx, "#3B82F6", |ui| ui.press("enter"));
}

#[gpui_kit::test]
fn test_an_edit_taken_back_leaves_the_color_unchanged(cx: &mut TestAppContext) {
    assert_visits_keep_the_color(cx, "#3B82F6", |ui| {
        ui.type_text("0");
        ui.press("backspace");
    });
}

#[gpui_kit::test]
fn test_leaving_an_edited_input_applies_its_color(cx: &mut TestAppContext) {
    let (bar, mut ui) = open_bar(cx);
    let (hex_input, hsla_input) = ui.cx.update(|_window, cx| {
        let bar = bar.read(cx);
        (bar.hex_input.clone(), bar.hsla_input.clone())
    });

    retype(&mut ui, &hsla_input, "hsla(0, 100%, 50%, 0.50)");
    focus(&mut ui, &hex_input);

    let ([hex, oklch, _], color, picked) = snapshot(&mut ui, &bar);
    assert_eq!(hex, "#FF000080");
    assert_eq!(oklch, "oklch(0.628 0.2577 29.2 / 0.50)");
    assert_eq!(picked, Some(color));
}
