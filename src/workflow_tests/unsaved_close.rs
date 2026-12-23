//! Closing tabs with and without unsaved changes.

use super::{existing_file, open_through_prompt};
use crate::fulgur::ui::menus::{CloseFile, NewFile};
use crate::test_support::launch_session;
use gpui_kit::TestAppContext;
use std::fs;

#[gpui_kit::test]
fn test_closing_a_clean_tab_needs_no_confirmation(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let mut ui = launch_session(cx, dir.path());
    ui.press_action(&NewFile);
    assert_eq!(ui.tab_titles().len(), 2);

    ui.press_action(&CloseFile);

    assert!(!ui.has_dialog(), "a clean tab must close without a prompt");
    assert_eq!(ui.tab_titles().len(), 1);
    assert!(ui.editor_focused(), "the remaining tab must take the focus");
}

#[gpui_kit::test]
fn test_closing_a_dirty_tab_asks_and_only_the_ok_button_discards(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = existing_file(dir.path(), "todo.txt", "on disk");
    let mut ui = launch_session(cx, dir.path());
    open_through_prompt(&mut ui, &file);
    let tab_count = ui.tab_titles().len();
    ui.type_text("typed ");

    ui.press_action(&CloseFile);
    assert!(ui.has_dialog(), "closing a dirty tab must ask first");
    ui.press("escape");
    assert!(!ui.has_dialog(), "Escape must cancel the prompt");
    assert_eq!(ui.tab_titles().len(), tab_count, "cancel must keep the tab");
    assert_eq!(ui.active_text(), "typed on disk");
    assert!(ui.active_modified());
    assert!(
        ui.editor_focused(),
        "cancel must give the focus back to the editor"
    );

    ui.press_action(&CloseFile);
    assert!(ui.has_dialog(), "the second close must ask again");
    ui.press("enter");
    assert!(!ui.has_dialog(), "Enter must press the focused button");
    assert_eq!(
        ui.active_text(),
        "typed on disk",
        "the prompt opens on Cancel, so Enter alone must not discard the edits"
    );

    ui.press_action(&CloseFile);
    assert!(ui.has_dialog(), "the third close must ask again");
    ui.press("tab enter");
    assert!(!ui.has_dialog(), "Tab then Enter must press OK");
    assert!(
        !ui.tab_titles().iter().any(|title| title == "todo.txt"),
        "confirming must close the tab"
    );
    assert_eq!(
        fs::read_to_string(&file).expect("read file"),
        "on disk",
        "discarding must not write the file"
    );
}
