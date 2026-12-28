use crate::fulgur::files::file_operations::test_helpers::setup_fulgur;
use crate::fulgur::ui::tabs::{
    color_tag::ColorTag,
    editor_tab::{EditorTab, TabTitle},
};
use gpui_kit::TestAppContext;
use gpui_kit::component::input::InputEvent;
use tempfile::TempDir;

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_reuses_empty_scratch_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("open_new_tab.rs");
    std::fs::write(&path, "fn main() {}").expect("failed to write file");

    // The default tab created on Fulgur::new is an empty, unsaved scratch buffer.
    let count_before = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.do_open_file(window, cx, path.clone());
        });
    });
    visual_cx.run_until_parked();

    let count_after = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    assert_eq!(
        count_after, count_before,
        "opening a file should reuse the empty scratch tab instead of adding one"
    );

    let tab_path = fulgur.read_with(&visual_cx, |this, cx| {
        this.tabs
            .last()
            .and_then(|t| t.read(cx).as_editor())
            .and_then(|e| e.file_path().cloned())
    });
    // Canonicalize both sides since macOS may resolve /var/ -> /private/var/
    let canonical_expected = std::fs::canonicalize(&path).unwrap_or(path.clone());
    let canonical_actual = tab_path
        .as_ref()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .unwrap_or_else(|| tab_path.clone().unwrap_or_default());
    assert_eq!(canonical_actual, canonical_expected);
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_does_not_reuse_tab_with_content(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("keep_scratch.rs");
    std::fs::write(&path, "fn main() {}").expect("failed to write file");

    // Type into the default scratch tab so it is no longer empty.
    let editor_content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });
    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("some work in progress", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    let count_before = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.do_open_file(window, cx, path.clone());
        });
    });
    visual_cx.run_until_parked();

    let count_after = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    assert_eq!(
        count_after,
        count_before + 1,
        "a tab with unsaved content must not be reused; a new tab should open"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_reuses_whitespace_only_scratch_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("reuse_blank.rs");
    std::fs::write(&path, "fn main() {}").expect("failed to write file");

    // Fill the default scratch tab with whitespace only; it should still be reused.
    let editor_content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });
    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("  \n\t\n", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    let count_before = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.do_open_file(window, cx, path.clone());
        });
    });
    visual_cx.run_until_parked();

    let count_after = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    assert_eq!(
        count_after, count_before,
        "a whitespace-only scratch tab should be reused instead of adding a tab"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_reuses_only_the_last_tab_position(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("reuse_last_position.rs");
    std::fs::write(&path, "fn main() {}").expect("failed to write file");

    // Two blank scratch tabs: only the last one in position should be replaced,
    // leaving the earlier blank tab untouched.
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
        });
    });

    let count_before = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    let first_tab_id = fulgur.read_with(&visual_cx, |this, cx| this.tabs[0].read(cx).id());

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.do_open_file(window, cx, path.clone());
        });
    });
    visual_cx.run_until_parked();

    let count_after = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    assert_eq!(
        count_after, count_before,
        "the trailing scratch tab should be reused, keeping the tab count stable"
    );

    let (first_id_after, first_is_blank, last_has_path) =
        fulgur.read_with(&visual_cx, |this, cx| {
            let first_blank = this.tabs[0]
                .read(cx)
                .as_editor()
                .is_some_and(|e| e.location.is_untitled() && e.content.read(cx).text().len() == 0);
            let last_path = this
                .tabs
                .last()
                .and_then(|t| t.read(cx).as_editor())
                .and_then(|e| e.file_path().cloned())
                .is_some();
            (this.tabs[0].read(cx).id(), first_blank, last_path)
        });
    assert_eq!(
        first_id_after, first_tab_id,
        "the earlier blank tab must be preserved, not the one replaced"
    );
    assert!(
        first_is_blank,
        "the earlier blank scratch tab must remain blank"
    );
    assert!(last_has_path, "the opened file must land in the last tab");
}

/// Customize the empty default tab, open a file, and check that the tab is kept
///
/// ### Arguments
/// - `cx`: The test application context
/// - `customize`: The change applied to the default tab before the file is opened
#[cfg(feature = "gpui-test-support")]
fn assert_customized_empty_tab_is_kept(
    cx: &mut TestAppContext,
    customize: impl FnOnce(&mut EditorTab),
) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("keep_customized.rs");
    std::fs::write(&path, "fn main() {}").expect("failed to write file");

    let customized_tab_id = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_id = this.tabs[0].update(cx, |tab, _| {
                let editor = tab.as_editor_mut().expect("expected editor tab");
                customize(editor);
                editor.id
            });
            this.do_open_file(window, cx, path);
            tab_id
        })
    });
    visual_cx.run_until_parked();

    fulgur.read_with(&visual_cx, |this, cx| {
        assert_eq!(this.tabs.len(), 2, "the file must open in a new tab");
        assert_eq!(this.tabs[0].read(cx).id(), customized_tab_id);
        assert!(
            this.tabs[1]
                .read(cx)
                .as_editor()
                .is_some_and(|editor| editor.file_path().is_some()),
            "the opened file must land in the last tab"
        );
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_keeps_a_renamed_empty_tab(cx: &mut TestAppContext) {
    assert_customized_empty_tab_is_kept(cx, |editor| {
        editor.title = TabTitle::named("Groceries");
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_keeps_a_colored_empty_tab(cx: &mut TestAppContext) {
    assert_customized_empty_tab_is_kept(cx, |editor| {
        editor.color_tag = Some(ColorTag::Red);
    });
}
