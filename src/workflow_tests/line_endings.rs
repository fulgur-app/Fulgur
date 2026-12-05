//! Editing and converting files whose lines end with CRLF.

use super::{existing_file, open_through_prompt};
use crate::fulgur::ui::menus::SaveFile;
use crate::test_support::launch_session;
use gpui_kit::TestAppContext;
use std::fs;

#[gpui_kit::test]
fn test_lines_typed_into_a_crlf_file_are_saved_as_crlf(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = existing_file(dir.path(), "build.bat", "@echo off\r\n:start\r\n");
    let mut ui = launch_session(cx, dir.path());
    open_through_prompt(&mut ui, &file);
    assert_eq!(
        ui.active_text(),
        "@echo off\n:start\n",
        "the buffer must not hold the carriage returns"
    );

    ui.press("end");
    ui.type_text(" x");
    ui.press("enter");
    ui.type_text("goto start");
    ui.press_action(&SaveFile);

    assert_eq!(
        fs::read(&file).expect("read saved file"),
        b"@echo off x\r\ngoto start\r\n:start\r\n",
        "every line, typed or not, must end with CRLF and the caret must stay before the CR"
    );
    assert!(!ui.active_modified(), "Save must leave the tab clean");
}

#[gpui_kit::test]
fn test_line_ending_conversion_is_tracked_and_survives_a_relaunch(
    cx: &mut TestAppContext,
    cx_relaunch: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = existing_file(dir.path(), "notes.txt", "a\nb\n");
    let mut ui = launch_session(cx, dir.path());
    open_through_prompt(&mut ui, &file);

    ui.click("status-line-ending");
    assert!(
        ui.active_modified(),
        "converting to CRLF must mark the tab modified"
    );
    ui.click("status-line-ending");
    assert!(
        !ui.active_modified(),
        "converting back to the saved style must leave the tab clean"
    );
    ui.click("status-line-ending");
    assert_eq!(
        ui.active_text(),
        "a\nb\n",
        "a style switch keeps the buffer"
    );
    cx.quit();

    let mut ui = launch_session(cx_relaunch, dir.path());
    assert_eq!(ui.active_file_path(), Some(file.clone()));
    assert!(
        ui.active_modified(),
        "the unsaved conversion must be restored as a change"
    );
    ui.press_action(&SaveFile);
    assert_eq!(fs::read(&file).expect("read saved file"), b"a\r\nb\r\n");
    assert!(!ui.active_modified(), "Save must leave the tab clean");
}
