#[cfg(feature = "gpui-test-support")]
use super::{MarkdownFormat, MarkdownToolbar};
#[cfg(feature = "gpui-test-support")]
use crate::fulgur::ui::bars::markdown_line_marker::LineMarker;

#[cfg(feature = "gpui-test-support")]
use crate::fulgur::Fulgur;
#[cfg(feature = "gpui-test-support")]
use core::prelude::v1::test;
#[cfg(feature = "gpui-test-support")]
use gpui_kit::component::input::{EditorState, Position};
#[cfg(feature = "gpui-test-support")]
use gpui_kit::{App, Entity, TestAppContext, VisualTestContext};

#[cfg(feature = "gpui-test-support")]
use std::ops::Range;

/// Window root that avoids `gpui_kit::component::Root`, whose macOS accessibility hook panics on
/// gpui's `TestWindow`. The toolbar reads the active editor through its `WeakEntity<Fulgur>`
/// and needs nothing that `Root` provides, so these tests can run on every platform.
#[cfg(feature = "gpui-test-support")]
#[cfg(feature = "gpui-test-support")]
use crate::test_support::setup_fulgur;

/// Set up a `Fulgur` window and return its markdown toolbar entity.
#[cfg(feature = "gpui-test-support")]
fn setup_toolbar(
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, Entity<MarkdownToolbar>, VisualTestContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let toolbar = visual_cx.update(|_window, cx| fulgur.read(cx).markdown_toolbar.clone());
    (fulgur, toolbar, visual_cx)
}

/// Load `text` into the active editor, select `selection`, then bold it through the toolbar
///
/// ### Arguments
/// - `cx`: The test application context
/// - `text`: The buffer contents to load into the active editor
/// - `selection`: The range to select, as UTF-8 byte offsets into `text`
///
/// ### Returns
/// - `(String, String)`: The text the editor reports as selected, and the resulting buffer
#[cfg(feature = "gpui-test-support")]
fn bold_byte_selection(
    cx: &mut TestAppContext,
    text: &str,
    selection: Range<usize>,
) -> (String, String) {
    let (fulgur, toolbar, mut visual_cx) = setup_toolbar(cx);

    visual_cx.update(|window, cx| {
        fulgur
            .update(cx, |this, cx| {
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.content.update(cx, |content, cx| {
                        content.set_value(text.to_string(), window, cx);
                        content.set_selected_range(selection, cx);
                    });
                })
            })
            .expect("expected active editor tab");

        let selected =
            active_content_text(&fulgur, cx, |content| content.selected_value().to_string());

        toolbar.update(cx, |bar, cx| {
            bar.insert_or_surround("**", "**", window, cx);
        });

        let result = active_content_text(&fulgur, cx, |content| content.text().to_string());
        (selected, result)
    })
}

/// Read a string out of the active editor tab's content entity
///
/// ### Arguments
/// - `fulgur`: The window entity owning the tabs
/// - `cx`: The application context
/// - `read`: Extracts the wanted string from the content entity
///
/// ### Returns
/// - `String`: Whatever `read` extracted
#[cfg(feature = "gpui-test-support")]
fn active_content_text(
    fulgur: &Entity<Fulgur>,
    cx: &App,
    read: impl FnOnce(&EditorState) -> String,
) -> String {
    read(
        fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected active editor tab")
            .content
            .read(cx),
    )
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_insert_or_surround_wraps_selected_text(cx: &mut TestAppContext) {
    let (selected, text) = bold_byte_selection(cx, "hello", 0..5);

    assert_eq!(selected, "hello");
    assert_eq!(text, "**hello**");
}

/// A selection sitting after an accented character must be wrapped as-is. The input handler
/// reports selections in UTF-16 code units while the rope is indexed in UTF-8 bytes, and
/// slicing the rope with the UTF-16 range used to wrap an earlier stretch of the document:
/// here it produced `héllo ** worl**` because bytes `6..11` spell `" worl"`.
#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_insert_or_surround_wraps_selection_after_accented_character(cx: &mut TestAppContext) {
    let (selected, text) = bold_byte_selection(cx, "héllo world", 7..12);

    assert_eq!(selected, "world");
    assert_eq!(text, "héllo **world**");
}

/// Same divergence as the accented case, but wider: an emoji outside the basic multilingual
/// plane is 4 UTF-8 bytes against 2 UTF-16 code units, so the stale range started inside the
/// emoji rather than merely early. A fix counting characters rather than code units would
/// still fail here.
#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_insert_or_surround_wraps_selection_after_emoji(cx: &mut TestAppContext) {
    let (selected, text) = bold_byte_selection(cx, "🚀 launch", 5..11);

    assert_eq!(selected, "launch");
    assert_eq!(text, "🚀 **launch**");
}

/// The selection itself may hold multi-byte characters without being truncated
#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_insert_or_surround_wraps_multibyte_selection(cx: &mut TestAppContext) {
    let (selected, text) = bold_byte_selection(cx, "dis élève ok", 4..11);

    assert_eq!(selected, "élève");
    assert_eq!(text, "dis **élève** ok");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_insert_or_surround_inserts_at_cursor_when_no_selection(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_toolbar(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.content.update(cx, |content, cx| {
                    content.set_value("hello", window, cx);
                    content.set_cursor_position(
                        Position {
                            line: 0,
                            character: 5,
                        },
                        window,
                        cx,
                    );
                });
            })
            .expect("expected active editor tab");
        });

        toolbar.update(cx, |bar, cx| {
            bar.insert_or_surround("[", "](https://)", window, cx);
        });

        let text = fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected active editor tab")
            .content
            .read(cx)
            .text()
            .to_string();
        assert_eq!(text, "hello[](https://)");
    });
}

/// The list button must prefix every selected line, not only the first, and keep the
/// same text selected so a second action applies to the same lines
#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_apply_format_prefixes_every_selected_line(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_toolbar(cx);

    visual_cx.update(|window, cx| {
        fulgur
            .update(cx, |this, cx| {
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.content.update(cx, |content, cx| {
                        content.set_value("intro\none\ntwo", window, cx);
                        content.set_selected_range(8..11, cx);
                    });
                })
            })
            .expect("expected active editor tab");

        toolbar.update(cx, |bar, cx| {
            bar.apply_format(MarkdownFormat::LineMarker(LineMarker::Bullet), window, cx);
        });

        let text = active_content_text(&fulgur, cx, |content| content.text().to_string());
        let selected =
            active_content_text(&fulgur, cx, |content| content.selected_value().to_string());
        assert_eq!(text, "intro\n- one\n- two");
        assert_eq!(selected, "e\n- t");
    });
}
