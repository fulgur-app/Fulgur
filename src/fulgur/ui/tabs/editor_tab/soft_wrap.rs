//! Per-tab soft wrap: a tab follows the `soft_wrap` setting until it is toggled.

use super::EditorTab;
use gpui_kit::{App, Window};

impl EditorTab {
    /// Whether soft wrap can be toggled on this tab: large files never wrap, and
    /// a CSV table shows no text to wrap.
    ///
    /// ### Returns
    /// - `bool`: `true` when the toggle may be shown and used
    pub(crate) fn soft_wrap_available(&self) -> bool {
        !self.large_file && !self.is_in_table_view()
    }

    /// Whether this tab's editor wraps its long lines.
    ///
    /// ### Arguments
    /// - `default_enabled`: The `soft_wrap` setting
    ///
    /// ### Returns
    /// - `bool`: The tab's own choice, or the setting without one. Always `false`
    ///   for a large file
    pub(crate) fn soft_wrap_active(&self, default_enabled: bool) -> bool {
        !self.large_file && self.soft_wrap_override.unwrap_or(default_enabled)
    }

    /// Switch soft wrap on or off for this tab alone, if it can be toggled.
    ///
    /// ### Arguments
    /// - `default_enabled`: The `soft_wrap` setting
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The tab now carries its own choice
    /// - `false`: The tab cannot be toggled, nothing changed
    pub(crate) fn toggle_soft_wrap(
        &mut self,
        default_enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !self.soft_wrap_available() {
            return false;
        }
        let enabled = !self.soft_wrap_active(default_enabled);
        self.soft_wrap_override = Some(enabled);
        self.content.update(cx, |state, cx| {
            state.set_soft_wrap(enabled, window, cx);
        });
        true
    }
}
