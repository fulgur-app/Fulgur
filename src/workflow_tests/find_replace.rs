//! Find and replace, then save and undo.

use super::{existing_file, open_through_prompt};
use crate::fulgur::ui::menus::{FindAndReplace, SaveFile};
use crate::test_support::launch_session;
use gpui_kit::TestAppContext;
use gpui_kit::component::input::Undo;
use std::fs;

#[gpui_kit::test]
fn test_replace_all_then_save_then_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = existing_file(dir.path(), "greeting.txt", "foo bar foo");
    let mut ui = launch_session(cx, dir.path());
    open_through_prompt(&mut ui, &file);

    ui.press_action(&FindAndReplace);
    assert!(
        ui.is_rendered("replace-all-button"),
        "the replace row must show"
    );
    ui.type_text("baz");
    ui.click("search-input");
    ui.type_text("foo");
    ui.click("replace-all-button");
    assert_eq!(ui.active_text(), "baz bar baz");
    assert!(ui.active_modified());

    ui.press("escape");
    assert!(
        !ui.is_rendered("replace-all-button"),
        "Escape must close the search bar"
    );
    assert!(ui.editor_focused(), "closing the bar must focus the editor");

    ui.press_action(&SaveFile);
    assert_eq!(fs::read_to_string(&file).expect("read file"), "baz bar baz");
    assert!(!ui.active_modified());

    ui.press_action(&Undo);
    assert_eq!(
        ui.active_text(),
        "foo bar foo",
        "one undo reverts the replace all"
    );
    assert!(
        ui.active_modified(),
        "undoing past the save makes the tab dirty"
    );
}
