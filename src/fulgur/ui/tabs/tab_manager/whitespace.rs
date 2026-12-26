use crate::fulgur::{Fulgur, editor_tab::WhitespaceCleanup, ui::menus::CleanWhitespace};
use gpui_kit::{Context, Window};

impl Fulgur {
    /// Clean up the whitespace of the active tab's buffer.
    ///
    /// ### Arguments
    /// - `cleanup`: The cleanup to apply
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn clean_active_tab_whitespace(
        &mut self,
        cleanup: WhitespaceCleanup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_active_editor_tab(cx, |editor_tab, cx| {
            editor_tab.clean_whitespace(cleanup, window, cx);
        });
    }

    /// Handle a whitespace cleanup action on the active editor.
    ///
    /// ### Arguments
    /// - `action`: The action carrying the cleanup to apply
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn on_clean_whitespace(
        &mut self,
        action: &CleanWhitespace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clean_active_tab_whitespace(action.0, window, cx);
    }
}
