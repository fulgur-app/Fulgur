//! Edit, save, quit and relaunch.

use crate::fulgur::ui::menus::{NewFile, PreviousTab, SaveFile, SaveFileAs};
use crate::test_support::launch_session;
use gpui_kit::TestAppContext;
use std::fs;

#[gpui_kit::test]
fn test_saved_file_and_unsaved_draft_survive_a_relaunch(
    cx: &mut TestAppContext,
    cx_relaunch: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = dir
        .path()
        .canonicalize()
        .expect("canonicalize temp directory")
        .join("notes.txt");
    let mut ui = launch_session(cx, dir.path());

    ui.type_text("hello");
    ui.press_action(&SaveFileAs);
    ui.answer_save_prompt(&file);
    assert_eq!(fs::read_to_string(&file).expect("read saved file"), "hello");
    assert_eq!(ui.active_file_path(), Some(file.clone()));
    assert!(!ui.active_modified(), "Save As must leave the tab clean");

    ui.type_text(" world");
    assert!(ui.active_modified(), "typing must mark the tab modified");
    ui.press_action(&SaveFile);
    assert_eq!(
        fs::read_to_string(&file).expect("read saved file"),
        "hello world"
    );
    assert!(!ui.active_modified(), "Save must leave the tab clean");

    ui.press_action(&NewFile);
    ui.type_text("draft");
    cx.quit();

    let mut ui = launch_session(cx_relaunch, dir.path());
    let titles = ui.tab_titles();
    assert_eq!(titles.len(), 2, "both tabs must be restored: {titles:?}");
    assert_eq!(titles[0], "notes.txt");
    assert_eq!(
        ui.active_tab_index(),
        Some(1),
        "the draft was active at quit"
    );
    assert_eq!(ui.active_text(), "draft");
    assert!(ui.active_modified(), "the restored draft is still unsaved");

    ui.press_action(&PreviousTab);
    assert_eq!(ui.active_file_path(), Some(file));
    assert_eq!(ui.active_text(), "hello world");
    assert!(!ui.active_modified(), "the saved file is restored clean");
}
