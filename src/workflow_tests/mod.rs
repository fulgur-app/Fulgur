//! Workflow tests: user journeys that cross features, driven through input only.

mod chosen_language;
mod csv_table;
mod edit_save_restore;
mod external_conflict;
mod find_replace;
mod line_endings;
mod markdown_preview;
mod unsaved_close;

use crate::fulgur::ui::menus::OpenFile;
use crate::test_support::{UiDriver, write_with_mtime};
use std::path::{Path, PathBuf};

/// Modification time given to the files a workflow starts from, in seconds since the Unix epoch.
const INITIAL_MTIME: u64 = 1_700_000_000;

/// Write a file the workflow starts from, with a pinned modification time.
///
/// ### Arguments
/// - `dir`: The directory to create the file in
/// - `name`: The file name
/// - `text`: The file content
///
/// ### Returns
/// - `PathBuf`: The canonical path of the written file
fn existing_file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir
        .canonicalize()
        .expect("canonicalize temp directory")
        .join(name);
    write_with_mtime(&path, text, INITIAL_MTIME);
    path
}

/// Open a file the way a user does: the Open shortcut, then the file picked in the prompt.
///
/// ### Arguments
/// - `ui`: The driver of the window to open the file in
/// - `path`: The file to open
fn open_through_prompt(ui: &mut UiDriver, path: &Path) {
    ui.press_action(&OpenFile);
    ui.answer_open_prompt(&[path]);
    assert_eq!(
        ui.active_file_path().as_deref(),
        Some(path),
        "the opened file must become the active tab"
    );
}
