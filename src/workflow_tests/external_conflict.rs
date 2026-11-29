//! Saving over a file that changed on disk since it was opened.

use super::{INITIAL_MTIME, existing_file, open_through_prompt};
use crate::fulgur::ui::menus::SaveFile;
use crate::test_support::{UiDriver, launch_session, write_with_mtime};
use gpui_kit::TestAppContext;
use std::fs;
use std::path::{Path, PathBuf};

/// Content another program writes to the file while Fulgur has it open.
const EXTERNAL_TEXT: &str = "written elsewhere";

/// Open a file, edit it, change it on disk behind Fulgur's back, then try to save.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `dir`: The directory to create the file and the session in
///
/// ### Returns
/// - `(UiDriver, PathBuf)`: The driver, showing the save conflict dialog, and the file path
fn save_after_external_change(cx: &mut TestAppContext, dir: &Path) -> (UiDriver, PathBuf) {
    let file = existing_file(dir, "shared.txt", "original");
    let mut ui = launch_session(cx, dir);
    open_through_prompt(&mut ui, &file);
    ui.type_text("local ");
    write_with_mtime(&file, EXTERNAL_TEXT, INITIAL_MTIME + 60);

    ui.press_action(&SaveFile);
    assert!(ui.has_dialog(), "saving over a newer file must ask first");
    assert_eq!(
        fs::read_to_string(&file).expect("read file"),
        EXTERNAL_TEXT,
        "nothing is written before the user decides"
    );
    (ui, file)
}

#[gpui_kit::test]
fn test_save_conflict_overwrite_writes_the_buffer(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let (mut ui, file) = save_after_external_change(cx, dir.path());

    ui.click("save-conflict-overwrite");

    assert!(!ui.has_dialog());
    assert_eq!(
        fs::read_to_string(&file).expect("read file"),
        "local original"
    );
    assert!(!ui.active_modified());
}

#[gpui_kit::test]
fn test_save_conflict_load_from_file_replaces_the_buffer(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let (mut ui, file) = save_after_external_change(cx, dir.path());

    ui.click("save-conflict-load-from-file");

    assert!(!ui.has_dialog());
    assert_eq!(ui.active_text(), EXTERNAL_TEXT);
    assert!(!ui.active_modified());
    assert_eq!(fs::read_to_string(&file).expect("read file"), EXTERNAL_TEXT);
}
