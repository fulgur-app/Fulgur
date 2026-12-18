//! Headless interaction tests for the multi-cursor commands.

use crate::fulgur::ui::menus::{
    AddNextOccurrence, SelectAllOccurrences, SplitSelectionIntoLines, ToggleCommandPalette,
};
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

/// Three lines repeating `foo`, twice as a whole word and once inside `food`.
const REPEATED_WORDS: &str = "foo bar\nfood foo\nbaz";

/// Open a window whose focused editor holds `THREE_LINES` with the caret at `caret`.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `caret`: The byte offset to place the single caret at
///
/// ### Returns
/// - `UiDriver`: The driver of the window, with the default key bindings bound
fn setup_editor(cx: &mut TestAppContext, caret: usize) -> UiDriver {
    setup_editor_with(cx, THREE_LINES, caret..caret)
}

/// Open a window whose focused editor holds `text` with `selection` selected.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `text`: The buffer content
/// - `selection`: The byte range of the single selection
///
/// ### Returns
/// - `UiDriver`: The driver of the window, with the default key bindings bound
fn setup_editor_with(
    cx: &mut TestAppContext,
    text: &str,
    selection: std::ops::Range<usize>,
) -> UiDriver {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur, visual_cx);
    let editor = ui.active_editor();
    ui.cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_value(text, window, cx);
            editor.set_selected_range(selection, cx);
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

#[gpui_kit::test]
fn test_add_next_occurrence_shortcut_grows_the_caret_then_adds_whole_word_matches(
    cx: &mut TestAppContext,
) {
    let mut ui = setup_editor_with(cx, REPEATED_WORDS, 1..1);

    ui.press_action(&AddNextOccurrence);
    ui.press_action(&AddNextOccurrence);
    ui.type_text("X");

    assert_eq!(
        ui.active_text(),
        "X bar\nfood X\nbaz",
        "the first press selects the word, the second adds its next whole-word match"
    );
}

#[gpui_kit::test]
fn test_select_all_occurrences_shortcut_selects_every_match_of_the_selection(
    cx: &mut TestAppContext,
) {
    let mut ui = setup_editor_with(cx, REPEATED_WORDS, 13..15);

    ui.press_action(&SelectAllOccurrences);
    ui.type_text("X");

    assert_eq!(
        ui.active_text(),
        "Xo bar\nXod Xo\nbaz",
        "a selection inside a word matches inside other words too"
    );
}

#[gpui_kit::test]
fn test_select_all_occurrences_edit_is_undone_in_one_step(cx: &mut TestAppContext) {
    let mut ui = setup_editor_with(cx, REPEATED_WORDS, 1..1);
    ui.press_action(&SelectAllOccurrences);
    ui.type_text("X");
    assert_eq!(ui.active_text(), "X bar\nfood X\nbaz");

    ui.press_action(&Undo);

    assert_eq!(ui.active_text(), REPEATED_WORDS);
}

#[gpui_kit::test]
fn test_split_selection_into_lines_shortcut_types_at_every_line_end(cx: &mut TestAppContext) {
    let mut ui = setup_editor_with(cx, THREE_LINES, 1..THREE_LINES.len());

    ui.press_action(&SplitSelectionIntoLines);
    ui.type_text("!");

    assert_eq!(ui.active_text(), "aaa!\nbbb!\nccc!");
}

#[gpui_kit::test]
fn test_command_palette_select_all_occurrences_reaches_the_editor(cx: &mut TestAppContext) {
    let mut ui = setup_editor_with(cx, REPEATED_WORDS, 1..1);

    ui.press_action(&ToggleCommandPalette);
    ui.type_text("select all occurrences");
    ui.press("enter");

    assert!(
        ui.editor_focused(),
        "running a selection command from the palette must hand focus back to the editor"
    );
    ui.type_text("X");
    assert_eq!(ui.active_text(), "X bar\nfood X\nbaz");
}
