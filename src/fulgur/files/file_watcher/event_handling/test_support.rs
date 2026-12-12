use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::TabLocation;
use crate::fulgur::files::file_watcher::FileWatchEvent;
use gpui_kit::{Entity, VisualTestContext};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Create a file on disk so a scheduled check sees it as modified rather than deleted.
///
/// ### Arguments
/// - `dir`: The temporary directory holding the file
/// - `file_name`: The file name inside `dir`
///
/// ### Returns
/// - `PathBuf`: The path of the created file
pub(super) fn existing_file(dir: &TempDir, file_name: &str) -> PathBuf {
    let path = dir.path().join(file_name);
    std::fs::write(&path, "content-from-disk").expect("failed to write test file");
    path
}

/// Point the first tab at a path with locally modified, unsaved content.
///
/// ### Arguments
/// - `fulgur`: The Fulgur entity under test
/// - `visual_cx`: The visual test context driving the window
/// - `path`: The file backing the tab
pub(super) fn open_dirty_active_tab(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    path: &Path,
) {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.to_path_buf());
                        editor_tab.modified = true;
                        editor_tab.content.update(cx, |input_state, cx| {
                            input_state.set_value("local-edits", window, cx);
                        });
                    }
                });
            this.active_tab_id = this.tabs.first().map(|t| t.read(cx).id());
        });
    });
}

/// Deliver a watch event to the window.
///
/// ### Arguments
/// - `fulgur`: The Fulgur entity under test
/// - `visual_cx`: The visual test context driving the window
/// - `event`: The file watch event to deliver
pub(super) fn deliver(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    event: FileWatchEvent,
) {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.handle_file_watch_event(event, window, cx);
        });
    });
}

/// Read the first tab's buffer text.
///
/// ### Arguments
/// - `fulgur`: The Fulgur entity under test
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `String`: The buffer text, empty if the first tab is not an editor
pub(super) fn first_tab_text(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) -> String {
    visual_cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .tabs
            .first()
            .and_then(|t| t.read(cx).as_editor())
            .map_or_default(|editor_tab| editor_tab.content.read(cx).text().to_string())
    })
}
