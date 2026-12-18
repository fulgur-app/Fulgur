//! Work with a CSV file shown as a table: window actions stay reachable, and the
//! text/table toggle moves the focus to the view it shows.

use super::{existing_file, open_through_prompt};
use crate::fulgur::ui::menus::{NextTab, PreviousTab, SaveFile};
use crate::test_support::{UiDriver, launch_session};
use gpui_kit::TestAppContext;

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
