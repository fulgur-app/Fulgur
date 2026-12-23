use super::WORD_COUNT_DEBOUNCE;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::{Fulgur, shared_state::SharedAppState};
use crate::test_support::setup_fulgur;
use gpui_kit::component::input::InputEvent;
use gpui_kit::{BorrowAppContext, Entity, TestAppContext, VisualTestContext};
use std::time::Duration;

/// Replace the text of a tab's buffer as a user edit would, emitting `Change`.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `index`: The position of the editor tab to edit
/// - `text`: The new buffer text
/// - `visual_cx`: The visual test context of the window
fn edit_tab(fulgur: &Entity<Fulgur>, index: usize, text: &str, visual_cx: &mut VisualTestContext) {
    let text = text.to_string();
    visual_cx.update(|window, cx| {
        let content = fulgur.read(cx).tabs[index]
            .read(cx)
            .as_editor()
            .expect("expected an editor tab")
            .content
            .clone();
        content.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
    });
}

/// Read the word count of a tab.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `index`: The position of the editor tab to read
/// - `visual_cx`: The visual test context of the window
///
/// ### Returns
/// - `Option<usize>`: The tab's last delivered count
fn word_count_of(
    fulgur: &Entity<Fulgur>,
    index: usize,
    visual_cx: &mut VisualTestContext,
) -> Option<usize> {
    visual_cx.update(|_window, cx| {
        fulgur.read(cx).tabs[index]
            .read(cx)
            .as_editor()
            .expect("expected an editor tab")
            .word_count()
    })
}

/// Let the clock run for `elapsed`, then run every task that became ready.
///
/// ### Arguments
/// - `elapsed`: How long the simulated clock advances
/// - `visual_cx`: The visual test context of the window
fn advance(elapsed: Duration, visual_cx: &mut VisualTestContext) {
    visual_cx.background_executor.advance_clock(elapsed);
    visual_cx.run_until_parked();
}

/// Change the `show_word_count` setting and apply it to the window's tabs, as
/// the settings page does.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `enabled`: The new setting
/// - `visual_cx`: The visual test context of the window
fn set_word_count_setting(
    fulgur: &Entity<Fulgur>,
    enabled: bool,
    visual_cx: &mut VisualTestContext,
) {
    visual_cx.update(|window, cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.settings.editor_settings.show_word_count = enabled;
        });
        fulgur.update(cx, |this, cx| {
            this.settings.editor_settings.show_word_count = enabled;
            this.apply_editor_settings_to_tabs(window, cx);
        });
    });
    visual_cx.run_until_parked();
}

#[gpui_kit::test]
fn counting_stays_off_by_default_even_after_edits(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    edit_tab(&fulgur, 0, "one two three", &mut visual_cx);
    advance(WORD_COUNT_DEBOUNCE * 2, &mut visual_cx);
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), None);
}

#[gpui_kit::test]
fn toggling_counts_the_active_tab_only(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    edit_tab(&fulgur, 0, "alpha beta", &mut visual_cx);
    visual_cx.update(|window, cx| fulgur.update(cx, |this, cx| this.new_tab(window, cx)));
    edit_tab(&fulgur, 1, "one two three", &mut visual_cx);

    visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
    visual_cx.run_until_parked();

    assert_eq!(word_count_of(&fulgur, 1, &mut visual_cx), Some(3));
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), None);

    visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
    visual_cx.run_until_parked();
    assert_eq!(word_count_of(&fulgur, 1, &mut visual_cx), None);
}

#[gpui_kit::test]
fn switching_to_csv_recounts_with_cells_split_at_the_delimiter(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    edit_tab(&fulgur, 0, "T001,Oak,4.9,39.0,69", &mut visual_cx);
    visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
    visual_cx.run_until_parked();
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), Some(3));

    visual_cx.update(|_window, cx| {
        let tab_entity = fulgur.read(cx).tabs[0].clone();
        tab_entity.update(cx, |tab, cx| {
            tab.choose_language(cx, SupportedLanguage::Csv);
        });
    });
    visual_cx.run_until_parked();

    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), Some(5));
}

#[gpui_kit::test]
fn a_burst_of_edits_is_counted_once_typing_pauses(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    edit_tab(&fulgur, 0, "one two", &mut visual_cx);
    visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
    visual_cx.run_until_parked();
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), Some(2));

    let half_pause = WORD_COUNT_DEBOUNCE / 2;
    edit_tab(&fulgur, 0, "one two three", &mut visual_cx);
    advance(half_pause, &mut visual_cx);
    edit_tab(&fulgur, 0, "one two three four", &mut visual_cx);
    advance(half_pause, &mut visual_cx);
    assert_eq!(
        word_count_of(&fulgur, 0, &mut visual_cx),
        Some(2),
        "each edit restarts the pause, and the previous count stays shown meanwhile"
    );

    advance(WORD_COUNT_DEBOUNCE, &mut visual_cx);
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), Some(4));
}

#[gpui_kit::test]
fn the_setting_drives_tabs_without_their_own_choice(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    edit_tab(&fulgur, 0, "alpha beta", &mut visual_cx);
    visual_cx.update(|window, cx| fulgur.update(cx, |this, cx| this.new_tab(window, cx)));
    edit_tab(&fulgur, 1, "one two three", &mut visual_cx);
    // Tab 1 is active: switch it off for itself while the setting is still off.
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.toggle_word_count(cx);
            this.toggle_word_count(cx);
        });
    });

    set_word_count_setting(&fulgur, true, &mut visual_cx);
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), Some(2));
    assert_eq!(
        word_count_of(&fulgur, 1, &mut visual_cx),
        None,
        "a tab switched off for itself ignores the setting"
    );

    set_word_count_setting(&fulgur, false, &mut visual_cx);
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), None);
}

#[gpui_kit::test]
fn large_files_never_count(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    edit_tab(&fulgur, 0, "one two", &mut visual_cx);
    visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
    visual_cx.run_until_parked();
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), Some(2));

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor_tab, cx| {
                editor_tab.enter_large_file_mode(window, cx);
            });
        });
    });
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), None);

    edit_tab(&fulgur, 0, "one two three", &mut visual_cx);
    advance(WORD_COUNT_DEBOUNCE * 2, &mut visual_cx);
    visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
    visual_cx.run_until_parked();
    assert_eq!(word_count_of(&fulgur, 0, &mut visual_cx), None);
}

#[gpui_kit::test]
fn a_window_transfer_carries_the_tab_choice(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let choice = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.toggle_word_count(cx);
            let tab_id = this.tabs[0].read(cx).id();
            this.extract_tab_transfer_data(tab_id, cx)
                .expect("expected transfer data")
                .word_count_choice
        })
    });
    assert_eq!(choice, Some(true));
}
