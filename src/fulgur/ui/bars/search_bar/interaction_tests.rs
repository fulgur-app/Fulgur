//! Headless interaction tests for the search and replace bar.

use super::SearchBar;
use super::per_tab_tests::painted_matches;
use crate::fulgur::ui::components_utils::SEARCH_BAR_HEIGHT;
use crate::fulgur::ui::menus::{SearchNext, SearchPrevious};
use crate::fulgur::ui::motion::SURFACE_DURATION;
use crate::test_support::{bind_default_keys, open_fulgur_with_root, press_action_in};
use gpui_kit::component::input::{EditorState, Paste};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{ClipboardItem, Entity, Focusable, TestAppContext, VisualTestContext, point, px};
use std::ops::Range;

/// Open a window with the search bar visible over an editor holding `content`.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `content`: The text to place in the active editor before searching
///
/// ### Returns
/// - `(Entity<SearchBar>, Entity<EditorState>, VisualTestContext)`: The window's search bar, the
///   active editor's content and the visual test context
fn setup_visible_search(
    cx: &mut TestAppContext,
    content: &str,
) -> (Entity<SearchBar>, Entity<EditorState>, VisualTestContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    let (search_bar, editor) = visual_cx.update(|window, cx| {
        let editor = fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected an active editor tab")
            .content
            .clone();
        editor.update(cx, |editor, cx| {
            editor.set_value(content, window, cx);
        });
        fulgur.update(cx, |this, cx| this.find_in_file(window, cx));
        let search_bar = fulgur
            .read(cx)
            .active_search_bar(cx)
            .expect("Find must create the active tab's bar");
        (search_bar, editor)
    });
    visual_cx.run_until_parked();
    (search_bar, editor, visual_cx)
}

/// Read how many matches the bar currently holds.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `usize`: The number of matches from the last search
fn match_count(search_bar: &Entity<SearchBar>, visual_cx: &mut VisualTestContext) -> usize {
    visual_cx.update(|_window, cx| search_bar.read(cx).search_matches.len())
}

#[gpui_kit::test]
fn test_typing_in_the_search_input_runs_the_search(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo baz foo");

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
        window.input("foo", cx);
    });
    visual_cx.run_until_parked();

    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        3,
        "typing a query must run the search without any extra action"
    );
    let value = visual_cx.update(|_window, cx| {
        search_bar
            .read(cx)
            .search_input
            .read(cx)
            .value()
            .to_string()
    });
    assert_eq!(value, "foo");
}

#[gpui_kit::test]
fn test_clicking_next_and_previous_cycles_through_matches(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo baz foo");

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
        window.input("foo", cx);
    });
    visual_cx.run_until_parked();

    let current = |visual_cx: &mut VisualTestContext| {
        visual_cx.update(|_window, cx| search_bar.read(cx).current_match_index)
    };
    let first = current(&mut visual_cx);

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-next-button", cx);
    });
    visual_cx.run_until_parked();
    let after_next = current(&mut visual_cx);
    assert_ne!(
        after_next, first,
        "Next must move the current match forward"
    );

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-previous-button", cx);
    });
    visual_cx.run_until_parked();
    assert_eq!(
        current(&mut visual_cx),
        first,
        "Previous must undo what Next did"
    );
}

#[gpui_kit::test]
fn test_clicking_match_case_reruns_the_search(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "Hello hello HELLO");

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
        window.input("hello", cx);
    });
    visual_cx.run_until_parked();
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        3,
        "a case insensitive search must match every casing"
    );

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("match-case-button", cx);
    });
    visual_cx.run_until_parked();

    assert!(
        visual_cx.update(|_window, cx| search_bar.read(cx).match_case),
        "clicking the toggle must flip match_case"
    );
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        1,
        "the toggle must re-run the search, not just record the flag"
    );
}

#[gpui_kit::test]
fn test_clicking_match_whole_word_reruns_the_search(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "test testing tested test");

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
        window.input("test", cx);
    });
    visual_cx.run_until_parked();
    assert_eq!(match_count(&search_bar, &mut visual_cx), 4);

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("match-whole-word-button", cx);
    });
    visual_cx.run_until_parked();

    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        2,
        "whole word must drop the substring matches"
    );
}

#[gpui_kit::test]
fn test_clicking_replace_all_rewrites_the_editor(cx: &mut TestAppContext) {
    let (_search_bar, editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo baz foo");

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
        window.input("foo", cx);
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("replace-input", cx);
        window.input("qux", cx);
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("replace-all-button", cx);
    });
    visual_cx.run_until_parked();

    let text = visual_cx.update(|_window, cx| editor.read(cx).value().to_string());
    assert_eq!(text, "qux bar qux baz qux");
}

#[gpui_kit::test]
fn test_clicking_close_hides_the_search_bar(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo");

    assert!(
        visual_cx.update(|_window, cx| search_bar.read(cx).is_visible()),
        "the bar must start visible"
    );

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("close-search-button", cx);
    });
    visual_cx.run_until_parked();

    assert!(
        !visual_cx.update(|_window, cx| search_bar.read(cx).is_visible()),
        "clicking close must hide the bar"
    );
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("search-input").is_none(),
            "the hidden bar must leave the render tree"
        );
    });
}

#[gpui_kit::test]
fn test_the_collapsing_search_bar_leaves_the_tree_once_its_motion_ends(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo");

    visual_cx.update(|window, cx| {
        cx.set_reduce_motion(false);
        window.render_frame(cx);
        window.click("close-search-button", cx);
    });
    visual_cx.run_until_parked();

    assert!(
        !visual_cx.update(|_window, cx| search_bar.read(cx).is_visible()),
        "clicking close must hide the bar"
    );

    cx.executor().advance_clock(SURFACE_DURATION / 2);
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("search-input").is_some(),
            "the bar must stay mounted while it collapses"
        );
    });

    cx.executor().advance_clock(SURFACE_DURATION);
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("search-input").is_none(),
            "the bar must leave the render tree once the collapse ends"
        );
    });
}

/// Type `query` into the search input, leaving the caret there.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
/// - `query`: The text to type
fn type_query(visual_cx: &mut VisualTestContext, query: &str) {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
        window.input(query, cx);
    });
    visual_cx.run_until_parked();
}

/// Read the index of the current match.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `Some(usize)`: The index of the current match
/// - `None`: No match is current
fn current_match(
    search_bar: &Entity<SearchBar>,
    visual_cx: &mut VisualTestContext,
) -> Option<usize> {
    visual_cx.update(|_window, cx| search_bar.read(cx).current_match_index)
}

/// Whether the search input holds keyboard focus.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `bool`: True if the search input is focused
fn search_input_is_focused(
    search_bar: &Entity<SearchBar>,
    visual_cx: &mut VisualTestContext,
) -> bool {
    visual_cx.update(|window, cx| {
        search_bar
            .read(cx)
            .search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    })
}

#[gpui_kit::test]
fn test_enter_and_shift_enter_step_through_matches_from_the_search_input(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo baz foo");
    type_query(&mut visual_cx, "foo");
    let first = current_match(&search_bar, &mut visual_cx).expect("expected a current match");

    visual_cx.simulate_keystrokes("enter");
    visual_cx.run_until_parked();
    assert_eq!(
        current_match(&search_bar, &mut visual_cx),
        Some((first + 1) % 3),
        "Enter must move to the next match"
    );
    assert!(
        search_input_is_focused(&search_bar, &mut visual_cx),
        "Enter must keep the caret in the search input so a second Enter keeps navigating"
    );

    visual_cx.simulate_keystrokes("enter");
    visual_cx.run_until_parked();
    assert_eq!(
        current_match(&search_bar, &mut visual_cx),
        Some((first + 2) % 3),
        "a second Enter must keep navigating, not type into the document"
    );

    visual_cx.simulate_keystrokes("shift-enter");
    visual_cx.run_until_parked();
    assert_eq!(
        current_match(&search_bar, &mut visual_cx),
        Some((first + 1) % 3),
        "Shift-Enter must move to the previous match"
    );
    assert!(search_input_is_focused(&search_bar, &mut visual_cx));
    assert_eq!(
        visual_cx.update(|_window, cx| editor.read(cx).value().to_string()),
        "foo bar foo baz foo",
        "navigating with Enter must never type into the document"
    );
}

#[gpui_kit::test]
fn test_escape_in_the_search_input_closes_the_bar_and_refocuses_the_editor(
    cx: &mut TestAppContext,
) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo");
    type_query(&mut visual_cx, "foo");

    visual_cx.simulate_keystrokes("escape");
    visual_cx.run_until_parked();

    assert!(
        !visual_cx.update(|_window, cx| search_bar.read(cx).is_visible()),
        "Escape must close the bar"
    );
    assert!(
        visual_cx.update(|window, cx| editor.read(cx).focus_handle(cx).is_focused(window)),
        "closing the bar must hand focus back to the editor"
    );
}

#[gpui_kit::test]
fn test_escape_in_the_replace_input_closes_the_bar(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo");
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("replace-input", cx);
    });
    visual_cx.run_until_parked();

    visual_cx.simulate_keystrokes("escape");
    visual_cx.run_until_parked();

    assert!(
        !visual_cx.update(|_window, cx| search_bar.read(cx).is_visible()),
        "Escape from the replace input must close the bar too"
    );
}

#[gpui_kit::test]
fn test_find_next_and_previous_shortcuts_step_through_matches_from_the_editor(
    cx: &mut TestAppContext,
) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo baz foo");
    visual_cx.update(|_window, cx| bind_default_keys(cx));
    type_query(&mut visual_cx, "foo");
    let first = current_match(&search_bar, &mut visual_cx).expect("expected a current match");
    visual_cx.update(|window, cx| {
        let editor_focus = editor.read(cx).focus_handle(cx);
        window.focus(&editor_focus, cx);
    });
    visual_cx.run_until_parked();

    press_action_in(&mut visual_cx, &SearchNext);
    assert_eq!(
        current_match(&search_bar, &mut visual_cx),
        Some((first + 1) % 3),
        "the find-next shortcut must move to the next match"
    );
    assert!(
        visual_cx.update(|window, cx| editor.read(cx).focus_handle(cx).is_focused(window)),
        "stepping from the editor must leave focus in the editor"
    );

    press_action_in(&mut visual_cx, &SearchPrevious);
    assert_eq!(
        current_match(&search_bar, &mut visual_cx),
        Some(first),
        "the find-previous shortcut must move back"
    );
}

/// Type `text` into whatever element holds keyboard focus.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
/// - `text`: The text to type
fn type_into_focused(visual_cx: &mut VisualTestContext, text: &str) {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.input(text, cx);
    });
    visual_cx.run_until_parked();
}

/// Read the search input's current text.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `String`: The query held by the search input
fn search_query(search_bar: &Entity<SearchBar>, visual_cx: &mut VisualTestContext) -> String {
    visual_cx.update(|_window, cx| {
        search_bar
            .read(cx)
            .search_input
            .read(cx)
            .value()
            .to_string()
    })
}

#[gpui_kit::test]
fn test_reopening_with_a_remembered_query_keeps_focus_in_the_search_input(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "foo bar foo baz foo");
    type_query(&mut visual_cx, "foo");
    visual_cx.simulate_keystrokes("escape");
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        search_bar.update(cx, |bar, cx| bar.toggle(window, cx));
    });
    visual_cx.run_until_parked();
    assert!(
        current_match(&search_bar, &mut visual_cx).is_some(),
        "the remembered query must find matches on reopen"
    );
    assert!(
        search_input_is_focused(&search_bar, &mut visual_cx),
        "reopening must leave the caret in the search input even when the search moves the editor caret"
    );

    type_into_focused(&mut visual_cx, "d");
    assert_eq!(search_query(&search_bar, &mut visual_cx), "food");
    assert_eq!(
        visual_cx.update(|_window, cx| editor.read(cx).value().to_string()),
        "foo bar foo baz foo",
        "typing after reopening must never reach the document"
    );
}

#[gpui_kit::test]
fn test_option_toggles_and_next_button_keep_focus_in_the_search_input(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "Foo bar foo baz foo");
    type_query(&mut visual_cx, "foo");

    for button in [
        "match-case-button",
        "match-whole-word-button",
        "search-next-button",
    ] {
        visual_cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(button, cx);
        });
        visual_cx.run_until_parked();
        assert!(
            current_match(&search_bar, &mut visual_cx).is_some(),
            "{button} must leave a current match"
        );
        assert!(
            search_input_is_focused(&search_bar, &mut visual_cx),
            "{button} must not hand focus to the editor"
        );
    }

    type_into_focused(&mut visual_cx, "d");
    assert_eq!(search_query(&search_bar, &mut visual_cx), "food");
    assert_eq!(
        visual_cx.update(|_window, cx| editor.read(cx).value().to_string()),
        "Foo bar foo baz foo",
        "typing after the clicks must never reach the document"
    );
}

/// Type `text` into the editor at byte offset `offset`, leaving focus in the editor.
///
/// ### Arguments
/// - `editor`: The editor content to type into
/// - `offset`: The byte offset the caret is placed at before typing
/// - `text`: The text to type
/// - `visual_cx`: The visual test context driving the window
fn type_into_editor_at(
    editor: &Entity<EditorState>,
    offset: usize,
    text: &str,
    visual_cx: &mut VisualTestContext,
) {
    visual_cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(offset..offset, cx);
        });
        let editor_focus = editor.read(cx).focus_handle(cx);
        window.focus(&editor_focus, cx);
    });
    visual_cx.run_until_parked();
    type_into_focused(visual_cx, text);
}

/// Click the next-match button.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
fn click_next(visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-next-button", cx);
    });
    visual_cx.run_until_parked();
}

/// Read the start offsets of every match the bar currently holds.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `Vec<usize>`: The byte offset each match starts at
fn match_starts(search_bar: &Entity<SearchBar>, visual_cx: &mut VisualTestContext) -> Vec<usize> {
    visual_cx.update(|_window, cx| {
        search_bar
            .read(cx)
            .search_matches
            .iter()
            .map(|search_match| search_match.start)
            .collect()
    })
}

/// Read the editor's caret offset.
///
/// ### Arguments
/// - `editor`: The editor content under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `usize`: The caret's byte offset
fn editor_cursor(editor: &Entity<EditorState>, visual_cx: &mut VisualTestContext) -> usize {
    visual_cx.update(|_window, cx| editor.read(cx).cursor())
}

#[gpui_kit::test]
fn test_editing_the_buffer_rescans_the_matches_without_moving_the_caret(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "bar foo baz foo");
    type_query(&mut visual_cx, "foo");
    assert_eq!(match_starts(&search_bar, &mut visual_cx), vec![4, 12]);

    type_into_editor_at(&editor, 0, "foo ", &mut visual_cx);
    assert_eq!(
        match_starts(&search_bar, &mut visual_cx),
        vec![0, 8, 16],
        "an edit must shift the existing matches and find the new one"
    );
    assert_eq!(
        editor_cursor(&editor, &mut visual_cx),
        4,
        "rescanning after an edit must leave the caret where the user typed"
    );
    assert_eq!(
        current_match(&search_bar, &mut visual_cx),
        Some(1),
        "the current match must be the first one after the caret"
    );

    click_next(&mut visual_cx);
    assert_eq!(current_match(&search_bar, &mut visual_cx), Some(2));
    assert_eq!(
        editor_cursor(&editor, &mut visual_cx),
        16,
        "Next must land on the shifted match, not on a stale offset"
    );
}

/// Build a buffer large enough to be rescanned through the debounce, with `foo` at its end.
///
/// ### Returns
/// - `String`: The buffer content
fn large_buffer_ending_in_foo() -> String {
    let filler = "x\n".repeat(super::actions::MAX_IMMEDIATE_RESCAN_BYTES / 2 + 1);
    format!("bar\n{filler}foo")
}

/// Let the debounce period pass so a waiting rescan runs.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
fn run_pending_rescan(visual_cx: &mut VisualTestContext) {
    visual_cx
        .background_executor
        .advance_clock(super::actions::RESCAN_DEBOUNCE);
    visual_cx.run_until_parked();
}

#[gpui_kit::test]
fn test_large_buffer_query_changes_rescan_after_the_debounce(cx: &mut TestAppContext) {
    let content = large_buffer_ending_in_foo();
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, &content);
    let caret_before = editor_cursor(&editor, &mut visual_cx);

    type_query(&mut visual_cx, "foo");
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        0,
        "a large buffer must not be scanned on every query keystroke"
    );
    assert_eq!(editor_cursor(&editor, &mut visual_cx), caret_before);

    run_pending_rescan(&mut visual_cx);
    assert_eq!(match_count(&search_bar, &mut visual_cx), 1);
    assert_eq!(
        editor_cursor(&editor, &mut visual_cx),
        content.len() - "foo".len(),
        "a settled query must bring the caret to its match, like an immediate search"
    );
}

#[gpui_kit::test]
fn test_each_query_keystroke_restarts_the_large_buffer_debounce(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) =
        setup_visible_search(cx, &large_buffer_ending_in_foo());
    let most_of_the_debounce = super::actions::RESCAN_DEBOUNCE * 2 / 3;

    type_query(&mut visual_cx, "fo");
    visual_cx
        .background_executor
        .advance_clock(most_of_the_debounce);
    type_into_focused(&mut visual_cx, "o");
    visual_cx
        .background_executor
        .advance_clock(most_of_the_debounce);
    visual_cx.run_until_parked();
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        0,
        "a keystroke inside the quiet period must push the scan back"
    );

    run_pending_rescan(&mut visual_cx);
    assert_eq!(match_count(&search_bar, &mut visual_cx), 1);
}

#[gpui_kit::test]
fn test_clearing_the_query_on_a_large_buffer_takes_effect_immediately(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) =
        setup_visible_search(cx, &large_buffer_ending_in_foo());
    type_query(&mut visual_cx, "foo");
    run_pending_rescan(&mut visual_cx);
    assert_eq!(match_count(&search_bar, &mut visual_cx), 1);

    visual_cx.update(|window, cx| {
        search_bar.update(cx, |bar, cx| {
            bar.search_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            bar.on_query_changed(cx);
        });
    });

    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        0,
        "an empty query scans nothing, so it has no reason to wait"
    );
    let painted = visual_cx.update(|_window, cx| {
        let bar = search_bar.read(cx);
        let decorations = bar
            .match_decorations
            .as_ref()
            .expect("expected painted decorations");
        decorations.all.get_ranges(cx).len() + decorations.current.get_ranges(cx).len()
    });
    assert_eq!(painted, 0, "the stale highlights must go with the query");
}

#[gpui_kit::test]
fn test_stepping_flushes_a_pending_large_buffer_query_rescan(cx: &mut TestAppContext) {
    let content = large_buffer_ending_in_foo();
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, &content);

    type_query(&mut visual_cx, "foo");
    assert_eq!(match_count(&search_bar, &mut visual_cx), 0);

    click_next(&mut visual_cx);
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        1,
        "stepping right after typing must search the new query, not wait for the debounce"
    );
    assert_eq!(
        editor_cursor(&editor, &mut visual_cx),
        content.len() - "foo".len()
    );
}

#[gpui_kit::test]
fn test_large_buffer_edits_rescan_after_the_debounce(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) =
        setup_visible_search(cx, &large_buffer_ending_in_foo());
    type_query(&mut visual_cx, "foo");
    run_pending_rescan(&mut visual_cx);
    assert_eq!(match_count(&search_bar, &mut visual_cx), 1);

    type_into_editor_at(&editor, 0, "foo", &mut visual_cx);
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        1,
        "a large buffer must not be rescanned on every keystroke"
    );

    run_pending_rescan(&mut visual_cx);
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        2,
        "the rescan must run once the edits settle"
    );
}

#[gpui_kit::test]
fn test_stepping_flushes_a_pending_large_buffer_rescan(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) =
        setup_visible_search(cx, &large_buffer_ending_in_foo());
    type_query(&mut visual_cx, "foo");
    run_pending_rescan(&mut visual_cx);

    type_into_editor_at(&editor, 0, "foo", &mut visual_cx);
    click_next(&mut visual_cx);
    let starts = match_starts(&search_bar, &mut visual_cx);
    assert_eq!(
        starts.len(),
        2,
        "stepping must rescan before moving instead of using stale matches"
    );
    let current = current_match(&search_bar, &mut visual_cx).expect("expected a current match");
    assert_eq!(editor_cursor(&editor, &mut visual_cx), starts[current]);
}

/// Append text at the end of the editor the way a log tail poll does.
///
/// ### Arguments
/// - `editor`: The editor content under test
/// - `text`: The text to append
/// - `visual_cx`: The visual test context driving the window
fn append_like_a_log_tail(
    editor: &Entity<EditorState>,
    text: &str,
    visual_cx: &mut VisualTestContext,
) {
    visual_cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.set_selected_range(end..end, cx);
            editor.insert(text.to_string(), window, cx);
        });
    });
    visual_cx.run_until_parked();
}

/// Read the matches and highlights the bar holds, then those a full rescan computes.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `(Vec<Range<usize>>, Vec<Range<usize>>)`: The held match ranges, then the full rescan's
/// - `(Vec<Range<usize>>, Vec<Range<usize>>)`: The painted ranges, then the full rescan's
#[allow(clippy::type_complexity)]
fn held_and_rescanned(
    search_bar: &Entity<SearchBar>,
    visual_cx: &mut VisualTestContext,
) -> (
    (Vec<Range<usize>>, Vec<Range<usize>>),
    (Vec<Range<usize>>, Vec<Range<usize>>),
) {
    let match_ranges = |visual_cx: &mut VisualTestContext| {
        visual_cx.update(|_window, cx| {
            search_bar
                .read(cx)
                .search_matches
                .iter()
                .map(|search_match| search_match.start..search_match.end)
                .collect::<Vec<_>>()
        })
    };
    let held = match_ranges(visual_cx);
    let painted = painted_matches(search_bar, visual_cx);
    visual_cx.update(|_window, cx| search_bar.update(cx, SearchBar::rescan_matches));
    let rescanned = match_ranges(visual_cx);
    let repainted = painted_matches(search_bar, visual_cx);
    ((held, rescanned), (painted, repainted))
}

#[gpui_kit::test]
fn test_a_large_buffer_append_is_scanned_at_once_without_a_full_rescan(cx: &mut TestAppContext) {
    let content = large_buffer_ending_in_foo();
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, &content);
    type_query(&mut visual_cx, "foo");
    run_pending_rescan(&mut visual_cx);
    assert_eq!(
        match_starts(&search_bar, &mut visual_cx),
        vec![content.len() - 3]
    );

    append_like_a_log_tail(&editor, "\nfoo bar\nfoo\n", &mut visual_cx);

    let pending = visual_cx.update(|_window, cx| search_bar.read(cx).pending_rescan.is_some());
    assert!(
        !pending,
        "an append must not wait for a whole-buffer rescan"
    );
    assert_eq!(
        match_starts(&search_bar, &mut visual_cx),
        vec![content.len() - 3, content.len() + 1, content.len() + 9],
        "the existing match must be kept and the appended ones added at once"
    );
    let ((held, rescanned), (painted, repainted)) = held_and_rescanned(&search_bar, &mut visual_cx);
    assert_eq!(held, rescanned);
    assert_eq!(painted, repainted, "every appended match must be painted");
}

#[gpui_kit::test]
fn test_appends_match_a_full_rescan_across_the_old_end(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "foo xfo");
    type_query(&mut visual_cx, "foo");
    visual_cx.update(|_window, cx| {
        search_bar.update(cx, |bar, cx| {
            bar.match_whole_word = true;
            bar.rescan_matches(cx);
        });
    });

    for appended in ["o foo", "bar", " FO", "\u{130}O foo", "\n"] {
        append_like_a_log_tail(&editor, appended, &mut visual_cx);
        let ((held, rescanned), (painted, repainted)) =
            held_and_rescanned(&search_bar, &mut visual_cx);
        assert_eq!(
            held, rescanned,
            "appending {appended:?} must match a full rescan"
        );
        assert_eq!(
            painted, repainted,
            "appending {appended:?} must repaint like a full rescan"
        );
    }
    let final_text = visual_cx.update(|_window, cx| editor.read(cx).value().to_string());
    assert_eq!(final_text, "foo xfoo foobar FO\u{130}O foo\n");
    assert_eq!(
        match_starts(&search_bar, &mut visual_cx),
        vec![0, final_text.len() - 4],
        "a match losing its word end to an append must be dropped"
    );
}

/// Click a field of the bar and paste text into it.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
/// - `field`: The element id of the field
/// - `text`: The clipboard text to paste
fn paste_into(visual_cx: &mut VisualTestContext, field: &'static str, text: &str) {
    visual_cx.update(|window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        window.render_frame(cx);
        window.click(field, cx);
    });
    visual_cx.run_until_parked();
    press_action_in(visual_cx, &Paste);
}

/// Read the replace input's current text.
///
/// ### Arguments
/// - `search_bar`: The search bar under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `String`: The replacement held by the replace input
fn replacement(search_bar: &Entity<SearchBar>, visual_cx: &mut VisualTestContext) -> String {
    visual_cx.update(|_window, cx| {
        search_bar
            .read(cx)
            .replace_input
            .read(cx)
            .value()
            .to_string()
    })
}

#[gpui_kit::test]
fn test_pasted_tabs_are_searched_and_replaced(cx: &mut TestAppContext) {
    let (search_bar, editor, mut visual_cx) = setup_visible_search(cx, "a\tb ab a\tb");

    paste_into(&mut visual_cx, "search-input", "a\tb");
    assert_eq!(search_query(&search_bar, &mut visual_cx), "a\tb");
    assert_eq!(match_count(&search_bar, &mut visual_cx), 2);

    paste_into(&mut visual_cx, "replace-input", "\t\t");
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("replace-all-button", cx);
    });
    visual_cx.run_until_parked();
    assert_eq!(
        visual_cx.update(|_window, cx| editor.read(cx).value().to_string()),
        "\t\t ab \t\t"
    );
}

#[gpui_kit::test]
fn test_pasted_line_breaks_are_dropped_from_both_fields(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foobar");

    paste_into(&mut visual_cx, "search-input", "foo\r\nbar\n");
    assert_eq!(search_query(&search_bar, &mut visual_cx), "foobar");
    assert_eq!(
        match_count(&search_bar, &mut visual_cx),
        1,
        "a paste without its line breaks must still run the search"
    );

    paste_into(&mut visual_cx, "replace-input", "x\ny");
    assert_eq!(replacement(&search_bar, &mut visual_cx), "xy");
}

#[gpui_kit::test]
fn test_enter_and_shift_enter_never_insert_a_line_break(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo foo");
    type_query(&mut visual_cx, "foo");
    paste_into(&mut visual_cx, "replace-input", "x");
    visual_cx.simulate_keystrokes("enter shift-enter");
    visual_cx.run_until_parked();
    assert_eq!(replacement(&search_bar, &mut visual_cx), "x");

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("search-input", cx);
    });
    visual_cx.simulate_keystrokes("enter shift-enter");
    visual_cx.run_until_parked();
    assert_eq!(search_query(&search_bar, &mut visual_cx), "foo");
}

#[gpui_kit::test]
fn test_tab_leaves_the_search_input_without_typing(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo foo");
    type_query(&mut visual_cx, "foo");
    visual_cx.simulate_keystrokes("tab");
    visual_cx.run_until_parked();

    assert_eq!(search_query(&search_bar, &mut visual_cx), "foo");
    assert!(!search_input_is_focused(&search_bar, &mut visual_cx));
}

#[gpui_kit::test]
fn test_a_long_query_stays_on_one_row(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo");
    type_query(&mut visual_cx, &"long query ".repeat(60));

    let height = visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            search_bar
                .read(cx)
                .search_input
                .read(cx)
                .display_map()
                .wrap_row_count(),
            1
        );
        window.find("search-input").bounds().size.height
    });
    assert_eq!(height, SEARCH_BAR_HEIGHT);
}

#[gpui_kit::test]
fn test_clicking_above_the_row_focuses_the_field(cx: &mut TestAppContext) {
    let (search_bar, _editor, mut visual_cx) = setup_visible_search(cx, "foo");
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("replace-input", cx);
    });
    assert!(!search_input_is_focused(&search_bar, &mut visual_cx));

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click_at("search-input", point(px(20.), px(3.)), cx);
    });
    visual_cx.run_until_parked();
    assert!(search_input_is_focused(&search_bar, &mut visual_cx));
}

#[gpui_kit::test]
fn test_opening_a_csv_file_after_a_replace_leaves_the_new_tab_without_a_bar(
    cx: &mut TestAppContext,
) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    let (search_bar, editor) = visual_cx.update(|window, cx| {
        let (search_bar, editor) = super::tests::active_tab_search_bar(&fulgur, window, cx);
        editor.update(cx, |editor, cx| editor.set_value("foo bar foo", window, cx));
        fulgur.update(cx, |this, cx| this.find_in_file(window, cx));
        (search_bar, editor)
    });
    visual_cx.run_until_parked();
    type_query(&mut visual_cx, "foo");
    visual_cx.update(|window, cx| {
        search_bar.update(cx, |bar, cx| {
            bar.replace_input.update(cx, |input, cx| {
                input.set_value("baz", window, cx);
            });
            bar.replace_all(window, cx);
        });
    });
    visual_cx.run_until_parked();
    assert_eq!(match_count(&search_bar, &mut visual_cx), 0);

    let dir = tempfile::TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("data.csv");
    std::fs::write(&path, "name,kind\nfoo,bar\nbaz,foo\n").expect("failed to write file");
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.do_open_file(window, cx, path));
    });
    visual_cx.run_until_parked();

    let (has_csv_table, new_tab_bar) = fulgur.read_with(&visual_cx, |this, cx| {
        let has_csv_table = this
            .get_active_editor_tab(cx)
            .is_some_and(|editor_tab| editor_tab.csv_table.is_some());
        (has_csv_table, this.active_search_bar(cx))
    });
    assert!(has_csv_table, "the CSV file must open in its own tab");
    assert!(
        new_tab_bar.is_none(),
        "the new tab must not inherit a search bar"
    );
    visual_cx.update(|_window, cx| {
        let bar = search_bar.read(cx);
        assert!(bar.is_visible(), "the first tab keeps its bar open");
        assert_eq!(bar.search_input.read(cx).value(), "foo");
        assert_eq!(editor.read(cx).value(), "baz bar baz");
    });
}
