//! Headless interaction tests for the markdown toolbar's layout and close button.

use crate::fulgur::Fulgur;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::test_support::{open_rendered_window, setup_test_globals_with};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Entity, TestAppContext, VisualTestContext, px, size};

/// Element id of the toolbar's close button.
const CLOSE_BUTTON: &str = "close-markdown-toolbar-button";

/// Element id of the status bar button that toggles the toolbar.
const TOOLBAR_TOGGLE: &str = "status-toolbar";

/// Open a rendered window whose active tab is a Markdown editor showing its toolbar.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The Fulgur entity and the visual test context
fn open_markdown_tab_with_toolbar(cx: &mut TestAppContext) -> (Entity<Fulgur>, VisualTestContext) {
    setup_test_globals_with(cx, |settings| {
        settings
            .editor_settings
            .markdown_settings
            .show_markdown_toolbar = true;
    });
    let (fulgur, _handle, mut visual_cx) = open_rendered_window(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.force_language(cx, SupportedLanguage::Markdown);
            });
            cx.notify();
        });
    });
    visual_cx.run_until_parked();
    (fulgur, visual_cx)
}

/// Click an element after rendering a fresh frame, then let the result settle.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
/// - `id`: The element id to click
fn click(visual_cx: &mut VisualTestContext, id: &'static str) {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    visual_cx.run_until_parked();
}

/// Assert that the close button ends exactly at the right edge of the window.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
fn assert_close_button_at_right_edge(visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(CLOSE_BUTTON).bounds().right(),
            window.viewport_size().width
        );
    });
}

#[gpui_kit::test]
fn test_toolbar_spans_the_window_width(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = open_markdown_tab_with_toolbar(cx);

    assert_close_button_at_right_edge(&mut visual_cx);
}

#[gpui_kit::test]
fn test_close_button_stays_reachable_in_a_narrow_window(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = open_markdown_tab_with_toolbar(cx);
    visual_cx.simulate_resize(size(px(400.0), px(600.0)));

    assert_close_button_at_right_edge(&mut visual_cx);
    click(&mut visual_cx, CLOSE_BUTTON);

    assert!(!visual_cx.update(|_window, cx| fulgur.read(cx).markdown_toolbar_visible(cx)));
}

#[gpui_kit::test]
fn test_closed_toolbar_reopens_from_the_status_bar(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = open_markdown_tab_with_toolbar(cx);

    click(&mut visual_cx, CLOSE_BUTTON);
    assert!(!visual_cx.update(|_window, cx| fulgur.read(cx).markdown_toolbar_visible(cx)));

    click(&mut visual_cx, TOOLBAR_TOGGLE);
    assert!(visual_cx.update(|_window, cx| fulgur.read(cx).markdown_toolbar_visible(cx)));
}
