//! Writes the preview's task checkbox clicks back into the source buffer.

use super::MarkdownPreviewSource;
use crate::fulgur::editor_tab::replace_editor_range;
use gpui_kit::base::text::TaskToggleEvent;
use gpui_kit::{App, Window};
use std::ops::Range;

impl MarkdownPreviewSource {
    /// Tell whether the preview's task checkboxes may edit the source buffer.
    ///
    /// ### Returns
    /// - `true`: The source tab is open and its buffer accepts user edits
    /// - `false`: The source tab is gone, read-only, a log view, or still
    ///   waiting for its remote content
    pub fn accepts_task_toggles(&self, cx: &App) -> bool {
        self.source_tab.upgrade().is_some_and(|source_tab| {
            source_tab
                .read(cx)
                .as_editor()
                .is_some_and(|editor_tab| !editor_tab.blocks_user_edits())
        })
    }

    /// Check or uncheck the task whose preview checkbox was clicked.
    ///
    /// ### Arguments
    /// - `event`: The toggle reported by the preview's `TextView`
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The task marker was rewritten in the source buffer
    /// - `false`: Nothing was edited (see [`Self::set_task_checked`])
    pub fn toggle_task(&self, event: &TaskToggleEvent, window: &mut Window, cx: &mut App) -> bool {
        self.set_task_checked(event.marker_range(), event.checked(), window, cx)
    }

    /// Rewrite a task's `[ ]` / `[x]` marker in the source buffer.
    ///
    /// ### Arguments
    /// - `marker_range`: The marker's byte range in the preview text, which
    ///   is also its range in the source buffer
    /// - `checked`: The checked state the task should now have
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The marker was rewritten
    /// - `false`: Nothing was edited: the source is locked or gone, or the
    ///   buffer does not hold the opposite marker at that position
    pub(super) fn set_task_checked(
        &self,
        marker_range: Range<usize>,
        checked: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !self.accepts_task_toggles(cx) {
            log::debug!("Ignoring a preview task toggle: the source buffer is locked");
            return false;
        }
        let Some(content) = self
            .source_tab
            .upgrade()
            .and_then(|source_tab| Some(source_tab.read(cx).as_editor()?.content.clone()))
        else {
            return false;
        };
        content.update(cx, |state, cx| {
            if !state.is_editable() {
                return false;
            }
            let text = state.text();
            // ropey's `try_slice` panics instead of failing on an end past the
            // buffer, so a preview that lags a shortened buffer is caught here.
            if marker_range.end > text.len() {
                return false;
            }
            let Some(current) = text
                .try_slice(marker_range.clone())
                .ok()
                .map(|marker| marker.to_string())
            else {
                return false;
            };
            let Some(replacement) = toggled_task_marker(&current, checked) else {
                log::warn!(
                    "Ignoring a preview task toggle: the buffer holds {current:?} at its marker"
                );
                return false;
            };
            let selection = state.selected_range();
            let reversed = state.is_selection_reversed();
            replace_editor_range(state, marker_range, replacement, window, cx);
            // Same-length replacement, so the old selection offsets still hold.
            state.set_selected_range_with_direction(selection, reversed, cx);
            true
        })
    }
}

/// Pick the marker that gives a task item the requested checked state.
///
/// ### Arguments
/// - `current`: The bytes the buffer holds where the item's marker should be
/// - `checked`: The checked state the item should now have
///
/// ### Returns
/// - `Some(&str)`: `"[x]"` or `"[ ]"`, to replace `current` with
/// - `None`: `current` is not a task marker, or already has that state, so
///   the preview the click came from no longer matches the buffer
fn toggled_task_marker(current: &str, checked: bool) -> Option<&'static str> {
    let was_checked = match current {
        "[ ]" => false,
        "[x]" | "[X]" => true,
        _ => return None,
    };
    (was_checked != checked).then_some(if checked { "[x]" } else { "[ ]" })
}

#[cfg(test)]
mod marker_tests {
    use super::toggled_task_marker;

    #[test]
    fn toggled_task_marker_flips_only_the_opposite_state() {
        assert_eq!(toggled_task_marker("[ ]", true), Some("[x]"));
        assert_eq!(toggled_task_marker("[x]", false), Some("[ ]"));
        assert_eq!(toggled_task_marker("[X]", false), Some("[ ]"));
        assert_eq!(toggled_task_marker("[x]", true), None);
        assert_eq!(toggled_task_marker("[ ]", false), None);
        assert_eq!(toggled_task_marker("- [", true), None);
    }
}
