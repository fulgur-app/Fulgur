//! Debug-only performance HUD (frame time, FPS, CPU, GPU and memory), compiled in with
//! the `fps-hud` Cargo feature and toggled per window.

use crate::fulgur::Fulgur;
use gpui_kit::{Anchor, Context, IntoElement, Window};

impl Fulgur {
    /// Show or hide this window's performance HUD.
    ///
    /// ### Arguments
    /// - `_window`: The window the HUD belongs to
    /// - `cx`: The application context
    pub fn toggle_fps_hud(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.fps_hud_visible = !self.fps_hud_visible;
        cx.notify();
    }

    /// Render this window's performance HUD when it is shown.
    ///
    /// The HUD positions itself absolutely, so its parent must be `relative()`. It is
    /// anchored bottom right, over the status bar, to leave the tab strip usable.
    ///
    /// ### Arguments
    /// - `window`: The window the HUD measures
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(impl IntoElement)`: The HUD overlay
    /// - `None`: The HUD is hidden, which also stops its frame sampling
    pub(crate) fn render_fps_hud(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.fps_hud_visible
            .then(|| gpui_fps::fps_monitor(window, cx).anchor(Anchor::BottomRight))
    }
}
