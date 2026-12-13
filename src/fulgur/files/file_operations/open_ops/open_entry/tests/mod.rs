use crate::fulgur::Fulgur;
use gpui_kit::{Entity, VisualTestContext};
use std::path::Path;

mod existing_tabs;
mod outcomes;
mod scratch_reuse;

/// Open a local path through `do_open_file` and wait for the background read to land.
///
/// ### Arguments
/// - `fulgur`: The window's Fulgur entity
/// - `visual_cx`: The window's visual test context
/// - `path`: The path to open
#[cfg(feature = "gpui-test-support")]
pub(super) fn open_and_settle(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    path: &Path,
) {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.do_open_file(window, cx, path.to_path_buf());
        });
    });
    visual_cx.run_until_parked();
}

/// Snapshot the tab list as `(tab count, whether every tab is still untitled)`.
///
/// ### Arguments
/// - `fulgur`: The window's Fulgur entity
/// - `visual_cx`: The window's visual test context
///
/// ### Returns
/// - `(usize, bool)`: The tab count, and `true` when no editor tab points at a file
#[cfg(feature = "gpui-test-support")]
pub(super) fn tab_snapshot(
    fulgur: &Entity<Fulgur>,
    visual_cx: &VisualTestContext,
) -> (usize, bool) {
    fulgur.read_with(visual_cx, |this, cx| {
        let all_untitled = this.tabs.iter().all(|tab| {
            tab.read(cx)
                .as_editor()
                .is_none_or(|editor| editor.location.is_untitled())
        });
        (this.tabs.len(), all_untitled)
    })
}
