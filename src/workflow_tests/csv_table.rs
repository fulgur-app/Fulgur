//! Work with a CSV file shown as a table: window actions stay reachable, and the
//! text/table toggle, Jump to Line, a window transfer and the burger menu all target the
//! view that is shown. A cell edit confirmed after the file was reloaded is refused.

use super::{INITIAL_MTIME, existing_file, open_through_prompt};
use crate::fulgur::Fulgur;
use crate::fulgur::files::file_watcher::FileWatchEvent;
use crate::fulgur::files::file_watcher::test_helpers::settle_file_checks;
use crate::fulgur::ui::menus::{JumpToLine, NextTab, PreviousTab, SaveFile};
use crate::fulgur::ui::tabs::editor_tab::EditorTab;
use crate::test_support::{
    UiDriver, launch_session, notification_count, open_rendered_window,
    register_window_in_global_manager, write_with_mtime,
};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt;

/// Element id of the status bar's CSV text/table toggle.
const CSV_VIEW_TOGGLE: &str = "status-csv-view";

/// Whether the window can dispatch `SaveFile` from the focused element.
///
/// ### Arguments
/// - `ui`: The driver of the window
///
/// ### Returns
/// - `bool`: `true` when the menu bar would show Save as enabled
fn save_available(ui: &mut UiDriver) -> bool {
    ui.cx
        .update(|window, cx| window.is_action_available(&SaveFile, cx))
}

/// Double-click the element rendered with an id.
///
/// ### Arguments
/// - `ui`: The driver of the window
/// - `id`: The element id
fn double_click(ui: &mut UiDriver, id: &'static str) {
    ui.cx.update(|window, cx| {
        window.render_frame(cx);
        window.double_click(id, cx);
    });
    ui.cx.run_until_parked();
}

#[gpui_kit::test]
fn test_window_actions_reach_a_csv_tab_in_table_view(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let notes = existing_file(dir.path(), "notes.txt", "notes\n");
    let data = existing_file(dir.path(), "data.csv", "a,b\n1,2\n");
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &notes);
    open_through_prompt(&mut ui, &data);
    assert!(
        !ui.editor_focused(),
        "a CSV tab in table view must not focus its hidden editor"
    );
    assert!(
        save_available(&mut ui),
        "Save must stay available while the CSV table is shown"
    );

    ui.press_action(&PreviousTab);
    assert_eq!(ui.active_file_path(), Some(notes));
    ui.press_action(&NextTab);
    assert_eq!(ui.active_file_path(), Some(data));
    assert!(save_available(&mut ui));
}

#[gpui_kit::test]
fn test_csv_view_toggle_focuses_the_shown_view(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let data = existing_file(dir.path(), "data.csv", "a,b\n1,2\n");
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &data);
    ui.click(CSV_VIEW_TOGGLE);
    assert!(
        ui.editor_focused(),
        "switching to the text view must focus the editor"
    );

    ui.click(CSV_VIEW_TOGGLE);
    assert!(
        !ui.editor_focused(),
        "switching back to the table must move the focus off the hidden editor"
    );
    assert!(save_available(&mut ui));
}

#[gpui_kit::test]
fn test_jump_to_line_shows_the_line_of_a_csv_table_in_the_text_view(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let rows = "1,2\n".repeat(500);
    let data = existing_file(dir.path(), "data.csv", &format!("a,b\n{rows}"));
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &data);
    ui.press_action(&JumpToLine);
    ui.type_text("400");
    ui.press("enter");

    assert!(!ui.has_dialog());
    assert!(ui.editor_focused(), "the jump must land in the text view");
    assert!(save_available(&mut ui));
    let editor = ui.active_editor();
    let (line, visible_rows) = ui.cx.update(|window, cx| {
        window.render_frame(cx);
        let editor = editor.read(cx);
        (editor.cursor_position().line, editor.visible_row_range())
    });
    assert_eq!(line, 399);
    assert!(
        visible_rows.is_some_and(|rows| rows.contains(&399)),
        "the target line must be on screen"
    );
}

#[gpui_kit::test]
fn test_cancelling_jump_to_line_keeps_the_csv_table(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let data = existing_file(dir.path(), "data.csv", "a,b\n1,2\n");
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &data);
    ui.press_action(&JumpToLine);
    ui.press("escape");

    assert!(!ui.has_dialog());
    let shows_table = ui.fulgur.read_with(&ui.cx, |fulgur, cx| {
        fulgur
            .get_active_editor_tab(cx)
            .is_some_and(EditorTab::is_in_table_view)
    });
    assert!(shows_table, "cancelling must not leave the table view");
    assert!(save_available(&mut ui));
}

#[gpui_kit::test]
fn test_a_csv_table_sent_to_another_window_is_focused_there(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let data = existing_file(dir.path(), "data.csv", "a,b\n1,2\n");
    let mut source = launch_session(cx, dir.path());
    let (target_fulgur, target_window, target_cx) = open_rendered_window(&mut source.cx);
    let target_id = target_window.window_id();
    register_window_in_global_manager(&mut source.cx, target_id, &target_fulgur);
    let mut target = UiDriver::new(target_fulgur, target_cx);

    open_through_prompt(&mut source, &data);
    let (tab_id, source_id) = source.fulgur.read_with(&source.cx, |fulgur, cx| {
        (
            fulgur.active_tab(cx).expect("active tab").id(),
            fulgur.window_id,
        )
    });
    source.cx.update(|_, cx| {
        cx.defer(move |cx| Fulgur::move_tab_between_windows(tab_id, source_id, target_id, cx));
    });
    source.cx.run_until_parked();

    assert_eq!(target.active_file_path(), Some(data));
    assert!(!target.editor_focused());
    assert!(save_available(&mut target));
}

#[gpui_kit::test]
fn test_confirming_a_cell_edit_after_a_reload_keeps_the_reloaded_content(cx: &mut TestAppContext) {
    const EXTERNAL_TEXT: &str = "a,b\n1,2\n3,4\n";
    let dir = tempfile::tempdir().expect("create temp directory");
    let data = existing_file(dir.path(), "data.csv", "a,b\n1,2\n");
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &data);
    double_click(&mut ui, "csv-td-0-1");
    assert!(ui.has_dialog(), "a double click must open the cell dialog");

    write_with_mtime(&data, EXTERNAL_TEXT, INITIAL_MTIME + 60);
    ui.cx.update(|window, cx| {
        ui.fulgur.update(cx, |fulgur, cx| {
            fulgur.handle_file_watch_event(FileWatchEvent::Modified(data.clone()), window, cx);
        });
    });
    settle_file_checks(&mut ui.cx);
    assert_eq!(ui.active_text(), EXTERNAL_TEXT);
    assert!(ui.has_dialog(), "the reload must leave the dialog open");

    let notifications = notification_count(&mut ui.cx);
    ui.type_text("9");
    ui.press("enter");
    assert!(!ui.has_dialog());
    assert_eq!(
        ui.active_text(),
        EXTERNAL_TEXT,
        "the outdated table must not overwrite the reloaded content"
    );
    assert!(!ui.active_modified());
    assert_eq!(
        notification_count(&mut ui.cx),
        notifications + 1,
        "the user must be told that the edit was refused"
    );

    double_click(&mut ui, "csv-td-1-1");
    ui.type_text("9");
    ui.press("enter");
    assert_eq!(
        ui.active_text(),
        "a,b\n1,2\n39,4\n",
        "the table rebuilt from the reloaded content must stay editable"
    );
}

#[cfg(not(target_os = "macos"))]
#[gpui_kit::test]
fn test_burger_menu_actions_reach_a_csv_tab_in_table_view(cx: &mut TestAppContext) {
    use crate::fulgur::ui::menus::SettingsTab;
    use gpui_kit::component::GlobalState;
    use gpui_kit::{Menu, MenuItem};

    let dir = tempfile::tempdir().expect("create temp directory");
    let data = existing_file(dir.path(), "data.csv", "a,b\n1,2\n");
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &data);
    ui.cx.update(|_, cx| {
        let menu = Menu {
            name: "Test".into(),
            disabled: false,
            items: vec![MenuItem::action("Settings", SettingsTab)],
        };
        GlobalState::global_mut(cx).set_app_menus(vec![menu.owned()]);
    });
    let tab_count = ui.tab_titles().len();
    ui.click("app-menu");
    ui.press("down right enter");

    assert_eq!(
        ui.tab_titles().len(),
        tab_count + 1,
        "the menu action must open the settings tab"
    );
}
