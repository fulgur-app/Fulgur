use crate::fulgur::{
    editor_tab::TabLocation,
    files::file_operations::test_helpers::{setup_fulgur, setup_fulgur_with_root, temp_test_path},
    sync::ssh::url::{RemoteSpec, format_remote_url},
};
use gpui_kit::TestAppContext;
use std::path::PathBuf;
use tempfile::TempDir;

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_focuses_existing_tab_when_already_open(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let path = temp_test_path("fulgur_already_open_test.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .last()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.clone());
                    }
                });
            let count_before = this.tabs.len();
            this.do_open_file(window, cx, path.clone());
            assert_eq!(
                this.tabs.len(),
                count_before,
                "no new tab should be created for an already-open file"
            );
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_does_not_reload_modified_existing_tab_without_confirmation(
    cx: &mut TestAppContext,
) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("already_open_modified.txt");
    std::fs::write(&path, "content on disk").expect("failed to write disk version");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.clone());
                        editor_tab.content.update(cx, |input_state, cx| {
                            input_state.set_value("local unsaved edits", window, cx);
                        });
                        editor_tab.set_original_content_from_str("content on disk");
                        editor_tab.modified = true;
                    }
                });

            this.do_open_file(window, cx, path.clone());

            let editor_tab = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert_eq!(
                editor_tab.content.read(cx).text(),
                "local unsaved edits",
                "re-opening a modified tab should keep local edits until user confirms reload"
            );
            assert!(
                editor_tab.modified,
                "re-opening a modified tab should keep the modified flag set"
            );
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_second_open_during_first_read_focuses_instead_of_duplicating(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("opened_twice.txt");
    std::fs::write(&path, "content").expect("failed to write file");
    let canonical = std::fs::canonicalize(&path).expect("failed to canonicalize file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.do_open_file(window, cx, path.clone());
            this.do_open_file(window, cx, path.clone());
        });
    });
    visual_cx.run_until_parked();

    let backing_tabs = fulgur.read_with(&visual_cx, |this, cx| {
        this.tabs
            .iter()
            .filter(|tab| tab.read(cx).has_file_path(&canonical))
            .count()
    });
    assert_eq!(
        backing_tabs, 1,
        "two opens racing the same read must leave a single tab for the file"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_recent_file_focuses_existing_remote_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let spec = RemoteSpec {
        host: "example.com".to_string(),
        port: 22,
        user: Some("alice".to_string()),
        path: "/tmp/notes.md".to_string(),
        password_in_url: None,
    };
    let remote_recent = PathBuf::from(format_remote_url(&spec));

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Remote(spec.clone());
                    }
                });
            this.new_tab(window, cx);
            let tab_count_before = this.tabs.len();
            this.do_open_recent_file(window, cx, remote_recent.clone());
            assert_eq!(
                this.tabs.len(),
                tab_count_before,
                "remote recent should focus existing tab instead of creating a duplicate"
            );
            assert_eq!(this.active_tab_index(cx), Some(0));
        });
    });
}
