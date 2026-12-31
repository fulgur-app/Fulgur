//! Headless tests of the accessibility press action advertised by the window's bars.

use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::ui::tabs::editor_tab::EditorTab;
use crate::test_support::{
    accessible_actions_of_role, open_rendered_window, setup_test_globals_with,
};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt;

/// Assert that every button of a window can be pressed by assistive technology.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `expected`: Ids of status bar buttons that must be shown, so the check covers them
/// - `language`: The language of the active tab
/// - `prepare`: Puts the active editor tab in the state that shows those buttons
fn assert_every_button_is_pressable(
    cx: &mut TestAppContext,
    expected: &[&'static str],
    language: SupportedLanguage,
    prepare: impl FnOnce(&mut EditorTab),
) {
    setup_test_globals_with(cx, |settings| {
        settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated = true;
        settings.editor_settings.show_word_count = true;
    });
    let (fulgur, _handle, mut visual_cx) = open_rendered_window(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.force_language(cx, language);
                prepare(editor);
                cx.notify();
            });
            cx.notify();
        });
    });
    visual_cx.run_until_parked();

    let buttons = accessible_actions_of_role(&mut visual_cx, "Button");
    visual_cx.update(|window, _cx| {
        for id in expected {
            assert!(!window.find_all(*id).is_empty(), "{id} must be shown");
        }
    });
    // The sync button has no test id, hence the extra one.
    assert!(
        buttons.len() > expected.len(),
        "the buttons must be exposed"
    );
    for actions in buttons {
        assert!(
            actions.iter().any(|action| action == "Click"),
            "a button must advertise the accessibility press, got {actions:?}"
        );
    }
}

#[gpui_kit::test]
fn test_buttons_of_a_markdown_tab_advertise_the_accessibility_press(cx: &mut TestAppContext) {
    assert_every_button_is_pressable(
        cx,
        &[
            "status-jump-to-line",
            "status-language",
            "status-line-ending",
            "status-word-count",
            "status-soft-wrap",
            "status-color-picker",
            "status-preview",
            "status-toolbar",
        ],
        SupportedLanguage::Markdown,
        |_| {},
    );
}

#[gpui_kit::test]
fn test_buttons_of_a_csv_tab_advertise_the_accessibility_press(cx: &mut TestAppContext) {
    assert_every_button_is_pressable(cx, &["status-csv-view"], SupportedLanguage::Csv, |_| {});
}

#[gpui_kit::test]
fn test_buttons_of_a_log_tab_advertise_the_accessibility_press(cx: &mut TestAppContext) {
    assert_every_button_is_pressable(
        cx,
        &["status-log-follow"],
        SupportedLanguage::Plain,
        |editor| editor.log_view = true,
    );
}
