use super::test_helpers::preview_source;
use super::{MarkdownPreviewSource, large_file_placeholder};
use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::{TabLocation, replace_editor_text};
use crate::fulgur::shared_state::SharedAppState;
use crate::fulgur::tab::Tab;
use crate::test_support::setup_fulgur;
use gpui_kit::{BorrowAppContext, Entity, TestAppContext, VisualTestContext};
use std::ops::Range;
use std::path::PathBuf;

/// Bind a preview source to the active editor tab of a fresh window.
fn preview_of_active_tab(
    cx: &mut TestAppContext,
) -> (
    Entity<Tab>,
    Entity<MarkdownPreviewSource>,
    Entity<Fulgur>,
    VisualTestContext,
) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let (tab, preview) = visual_cx.update(|_window, cx| {
        let tab = fulgur.read(cx).tabs.last().expect("expected a tab").clone();
        let preview =
            MarkdownPreviewSource::for_editor_tab(&tab, cx).expect("expected an editor tab");
        (tab, preview)
    });
    (tab, preview, fulgur, visual_cx)
}

/// Replace the whole text of the tab's buffer the way reloads do.
fn replace_buffer(tab: &Entity<Tab>, text: &str, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| {
        let content = tab
            .read(cx)
            .as_editor()
            .expect("editor tab")
            .content
            .clone();
        content.update(cx, |state, cx| replace_editor_text(state, text, window, cx));
    });
    visual_cx.run_until_parked();
}

/// Read back the whole text of the tab's buffer.
fn buffer_text(tab: &Entity<Tab>, visual_cx: &mut VisualTestContext) -> String {
    visual_cx.update(|_window, cx| {
        tab.read(cx)
            .as_editor()
            .expect("editor tab")
            .content
            .read(cx)
            .text()
            .to_string()
    })
}

/// Ask the preview to set a task's checked state, as a checkbox click does.
fn set_task_checked(
    preview: &Entity<MarkdownPreviewSource>,
    marker_range: Range<usize>,
    checked: bool,
    visual_cx: &mut VisualTestContext,
) -> bool {
    let toggled = visual_cx.update(|window, cx| {
        preview.update(cx, |preview, cx| {
            preview.set_task_checked(marker_range, checked, window, cx)
        })
    });
    visual_cx.run_until_parked();
    toggled
}

#[gpui_kit::test]
fn task_toggles_rewrite_the_marker_in_the_source(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "- [ ] Open\n- [x] Done\n", &mut visual_cx);

    assert!(set_task_checked(&preview, 2..5, true, &mut visual_cx));
    assert!(set_task_checked(&preview, 13..16, false, &mut visual_cx));

    let expected = "- [x] Open\n- [ ] Done\n";
    assert_eq!(buffer_text(&tab, &mut visual_cx), expected);
    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        expected,
        "the edit emits a change, so the preview follows it"
    );
}

#[gpui_kit::test]
fn task_toggles_keep_the_editor_selection(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "- [ ] Open\nmore text\n", &mut visual_cx);
    let content = visual_cx.update(|_window, cx| {
        tab.read(cx)
            .as_editor()
            .expect("editor tab")
            .content
            .clone()
    });
    visual_cx.update(|_window, cx| {
        content.update(cx, |state, cx| state.set_selected_range(11..15, cx));
    });

    assert!(set_task_checked(&preview, 2..5, true, &mut visual_cx));

    assert_eq!(
        visual_cx.update(|_window, cx| content.read(cx).selected_range()),
        11..15
    );
}

#[gpui_kit::test]
fn task_toggles_map_directly_past_local_images(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    let dir = std::env::temp_dir().join("fulgur_preview_task_docs");
    visual_cx.update(|_window, cx| {
        tab.update(cx, |tab, cx| {
            if let Some(editor_tab) = tab.as_editor_mut() {
                editor_tab.location = TabLocation::Local(dir.join("notes.md"));
            }
            cx.notify();
        });
    });
    let source = "![logo](logo.png)\n\n- [ ] Task\n";
    replace_buffer(&tab, source, &mut visual_cx);
    let preview_text = preview_source(&preview, &mut visual_cx);
    assert_eq!(
        preview_text, source,
        "image paths are resolved at render, not in the text"
    );
    let marker = preview_text.find("[ ]").expect("expected a task marker");

    assert!(set_task_checked(
        &preview,
        marker..marker + 3,
        true,
        &mut visual_cx
    ));

    assert_eq!(
        buffer_text(&tab, &mut visual_cx),
        "![logo](logo.png)\n\n- [x] Task\n"
    );
}

#[gpui_kit::test]
fn task_toggles_leave_a_read_only_source_untouched(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "- [ ] Open\n", &mut visual_cx);
    visual_cx.update(|_window, cx| {
        tab.update(cx, |tab, cx| {
            tab.as_editor_mut().expect("editor tab").make_read_only(cx);
        });
    });

    assert!(!visual_cx.update(|_window, cx| preview.read(cx).accepts_task_toggles(cx)));
    assert!(!set_task_checked(&preview, 2..5, true, &mut visual_cx));
    assert_eq!(buffer_text(&tab, &mut visual_cx), "- [ ] Open\n");
}

#[gpui_kit::test]
fn task_toggles_ignore_a_stale_marker(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "- [x] Done\n", &mut visual_cx);

    assert!(
        !set_task_checked(&preview, 2..5, true, &mut visual_cx),
        "the task is already checked"
    );
    assert!(
        !set_task_checked(&preview, 0..3, false, &mut visual_cx),
        "the range does not hold a marker"
    );
    assert!(
        !set_task_checked(&preview, 40..43, false, &mut visual_cx),
        "the range is past the end of the buffer"
    );
    assert_eq!(buffer_text(&tab, &mut visual_cx), "- [x] Done\n");
}

#[gpui_kit::test]
fn typing_in_the_source_updates_the_preview(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    visual_cx.update(|window, cx| {
        let content = tab
            .read(cx)
            .as_editor()
            .expect("editor tab")
            .content
            .clone();
        content.update(cx, |state, cx| state.insert("# Typed", window, cx));
    });
    assert_eq!(preview_source(&preview, &mut visual_cx), "# Typed");
}

#[gpui_kit::test]
fn programmatic_replacement_updates_the_preview(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "# Reloaded", &mut visual_cx);
    assert_eq!(preview_source(&preview, &mut visual_cx), "# Reloaded");
}

#[gpui_kit::test]
fn moving_the_source_file_moves_the_image_base_dir(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "![logo](logo.png)", &mut visual_cx);
    assert_eq!(
        visual_cx.update(|_window, cx| preview.read(cx).base_dir().map(PathBuf::from)),
        None
    );

    let dir = std::env::temp_dir().join("fulgur_preview_source_docs");
    visual_cx.update(|_window, cx| {
        tab.update(cx, |tab, cx| {
            if let Some(editor_tab) = tab.as_editor_mut() {
                editor_tab.location = TabLocation::Local(dir.join("notes.md"));
            }
            cx.notify();
        });
    });

    visual_cx.run_until_parked();
    assert_eq!(
        visual_cx.update(|_window, cx| preview.read(cx).base_dir().map(PathBuf::from)),
        Some(dir)
    );
}

/// Flag the tab as a large file, as `EditorTab::enter_large_file_mode` does.
fn mark_large_file(tab: &Entity<Tab>, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|_window, cx| {
        tab.update(cx, |tab, _cx| {
            tab.as_editor_mut().expect("editor tab").large_file = true;
        });
    });
}

#[gpui_kit::test]
fn a_source_entering_large_file_mode_stops_feeding_the_preview(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "# Small", &mut visual_cx);
    assert_eq!(preview_source(&preview, &mut visual_cx), "# Small");

    mark_large_file(&tab, &mut visual_cx);
    replace_buffer(&tab, "# Grown", &mut visual_cx);
    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        large_file_placeholder()
    );

    replace_buffer(&tab, "# Edited", &mut visual_cx);
    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        large_file_placeholder(),
        "later edits must not reach the preview either"
    );
}

#[gpui_kit::test]
fn a_preview_created_for_a_large_file_shows_the_placeholder(cx: &mut TestAppContext) {
    let (tab, _preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "# Large", &mut visual_cx);
    mark_large_file(&tab, &mut visual_cx);

    let preview = visual_cx.update(|_window, cx| {
        MarkdownPreviewSource::for_editor_tab(&tab, cx).expect("expected an editor tab")
    });

    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        large_file_placeholder()
    );
}

#[gpui_kit::test]
fn a_settings_change_pushes_the_large_file_placeholder_again(cx: &mut TestAppContext) {
    let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
    replace_buffer(&tab, "# Small", &mut visual_cx);
    mark_large_file(&tab, &mut visual_cx);
    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        "# Small",
        "nothing was pushed since the tab became large"
    );

    visual_cx.update(|_window, cx| cx.update_global::<SharedAppState, _>(|_, _| {}));

    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        large_file_placeholder(),
        "a language switch notifies the shared state and must reword the placeholder"
    );
}
