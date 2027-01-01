use crate::fulgur::{Fulgur, PendingSaveCloseAction, i18n::ts};
use gpui_kit::component::{WindowExt, button::ButtonVariant};
use gpui_kit::{Context, ParentElement, Styled, Window, WindowId, div, px};

impl Fulgur {
    /// Show confirmation dialog for unsaved changes
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    /// - `on_confirm`: Callback executed when user confirms closing
    pub fn show_unsaved_changes_dialog<F>(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_confirm: F,
    ) where
        F: Fn(&mut Fulgur, &mut Window, &mut Context<Fulgur>) + 'static + Clone,
    {
        let entity = cx.entity().clone();
        window.open_alert_dialog(cx, move |modal, _, _| {
            let entity_ok = entity.clone();
            let on_confirm_clone = on_confirm.clone();
            modal
                .title(
                    div()
                        .text_size(px(16.))
                        .child(ts!("dialog.unsaved_changes.title")),
                )
                .keyboard(true)
                .show_cancel(true)
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    let on_confirm_inner = on_confirm_clone.clone();
                    entity_ok.update(cx, |_this, cx| {
                        cx.defer_in(window, move |this, window, cx| {
                            on_confirm_inner(this, window, cx);
                            if !window.has_active_dialog(cx) {
                                this.focus_active_tab(window, cx);
                            }
                        });
                    });
                    true
                })
                .on_cancel(move |_, _window, _cx| true)
                .child(
                    div()
                        .text_size(px(14.))
                        .child(ts!("dialog.unsaved_changes.body")),
                )
                .close_button(false)
        });
    }

    /// Quit the application once every window's saves, large-file
    /// warnings and the optional exit confirmation are resolved.
    ///
    /// ### Arguments
    /// - `window`: The window to quit the application in
    /// - `cx`: The application context
    pub fn quit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.request_application_quit(self.window_id, cx);
    }

    /// Start the application close plan, or queue it until no window has a
    /// save in flight, prompting if that takes too long.
    ///
    /// ### Arguments
    /// - `initiator`: Window whose quit request leads the close plan
    /// - `cx`: The application context
    pub(crate) fn request_application_quit(&mut self, initiator: WindowId, cx: &mut Context<Self>) {
        if self.defer_quit_for_pending_saves(initiator, cx) {
            Self::start_quit_save_wait(PendingSaveCloseAction::Quit { initiator }, cx);
            return;
        }
        Self::start_application_close_plan(initiator, cx);
    }
}
