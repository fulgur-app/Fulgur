use super::{open_and_settle, tab_snapshot};
use crate::fulgur::files::file_operations::test_helpers::{
    notification_count, setup_fulgur, setup_fulgur_with_root,
};
use gpui_kit::TestAppContext;
use tempfile::TempDir;

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_refuses_binary_file_with_a_notice(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("image.dat");
    std::fs::write(&path, b"PNG\0\x01\x02binary").expect("failed to write binary file");

    let tabs_before = tab_snapshot(&fulgur, &visual_cx);
    let notifications_before = notification_count(&mut visual_cx);
    open_and_settle(&fulgur, &mut visual_cx, &path);

    assert_eq!(
        tab_snapshot(&fulgur, &visual_cx),
        tabs_before,
        "a binary file must neither add a tab nor replace the scratch tab"
    );
    assert_eq!(
        notification_count(&mut visual_cx),
        notifications_before + 1,
        "refusing a binary file must push the binary notice"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_opens_and_saves_utf16_file_with_bom(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("export.reg");
    let original: Vec<u8> = std::iter::once(0xFEFF)
        .chain("caf\u{E9}\n".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, &original).expect("failed to write UTF-16 file");

    open_and_settle(&fulgur, &mut visual_cx, &path);

    let (encoding, content) = fulgur.read_with(&visual_cx, |this, cx| {
        let editor_tab = this
            .get_active_editor_tab(cx)
            .expect("a UTF-16 file must open in an editor tab");
        (
            editor_tab.encoding.clone(),
            editor_tab.content.read(cx).text().to_string(),
        )
    });
    assert_eq!(encoding, "UTF-16LE");
    assert_eq!(content, "caf\u{E9}\n");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.save_file(window, cx));
    });
    visual_cx.run_until_parked();

    let saved = std::fs::read(&path).expect("file should exist after save");
    assert_eq!(saved, original, "saving must keep UTF-16LE and its BOM");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_creates_no_tab_when_read_fails(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("does_not_exist.txt");

    let tabs_before = tab_snapshot(&fulgur, &visual_cx);
    let notifications_before = notification_count(&mut visual_cx);
    open_and_settle(&fulgur, &mut visual_cx, &path);

    assert_eq!(
        tab_snapshot(&fulgur, &visual_cx),
        tabs_before,
        "an unreadable path must neither add a tab nor replace the scratch tab"
    );
    assert_eq!(
        notification_count(&mut visual_cx),
        notifications_before + 1,
        "a failed read must tell the user why nothing opened"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_opens_log_file_in_log_view(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("app.log");
    std::fs::write(&path, "INFO started\nWARN slow\n").expect("failed to write log file");

    open_and_settle(&fulgur, &mut visual_cx, &path);

    let log_view = fulgur.read_with(&visual_cx, |this, cx| {
        this.get_active_editor_tab(cx)
            .expect("expected an active editor tab")
            .log_view
    });
    assert!(log_view, "a .log file must open directly in log view");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_do_open_file_adds_canonical_path_to_recent_files(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("recent.txt");
    std::fs::write(&path, "hello").expect("failed to write file");
    let canonical_path = std::fs::canonicalize(&path).expect("failed to canonicalize path");

    open_and_settle(&fulgur, &mut visual_cx, &path);

    let (recent_files, log_view) = fulgur.read_with(&visual_cx, |this, cx| {
        (
            this.settings.get_recent_files(),
            this.get_active_editor_tab(cx)
                .expect("expected an active editor tab")
                .log_view,
        )
    });
    assert_eq!(
        recent_files.first(),
        Some(&canonical_path),
        "a successful open must put the canonical path first in recent files"
    );
    assert!(!log_view, "a plain text file must not open in log view");
}
