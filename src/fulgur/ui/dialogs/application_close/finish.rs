use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, ParentElement, Styled, Window, div, px};

use super::{ClosePlan, CloseScope};
use crate::fulgur::window_manager::WindowManager;
use crate::fulgur::{Fulgur, i18n::ts};

impl Fulgur {
    /// Complete a close plan after a clean revalidation: confirm or quit the
    /// application, or close the initiating window.
    ///
    /// ### Arguments
    /// - `plan`: Completed warning decisions and confirmation state
    /// - `cx`: The application context
    pub(super) fn finish_close_plan(plan: ClosePlan, cx: &mut App) {
        let manager = cx.global::<WindowManager>();
        let handles = cx.windows();
        let Some((entity, handle)) =
            Self::close_plan_window_ids(&plan, cx)
                .into_iter()
                .find_map(|window_id| {
                    let entity = manager.get_window(window_id)?.upgrade()?;
                    let handle = handles
                        .iter()
                        .find(|handle| handle.window_id() == window_id)?;
                    Some((entity, *handle))
                })
        else {
            return;
        };
        let _ = handle.update(cx, |_, window, cx| {
            entity.update(cx, |this, cx| match plan.scope {
                CloseScope::Application => {
                    if this.settings.app_settings.confirm_exit
                        && !plan.exit_confirmed
                        && !this.save_failed_once
                    {
                        Self::show_application_quit_confirmation(plan, window, cx);
                    } else {
                        this.persist_and_quit_application(window, cx);
                    }
                }
                CloseScope::Window => this.finish_window_close(window, cx),
            });
        });
    }

    /// Show the generic quit confirmation while retaining preflight decisions.
    ///
    /// ### Arguments
    /// - `plan`: Completed warning decisions to revalidate after confirmation
    /// - `window`: The initiating window
    /// - `cx`: The application context
    fn show_application_quit_confirmation(plan: ClosePlan, window: &mut Window, cx: &mut App) {
        window.open_alert_dialog(cx, move |modal, _, _| {
            let plan = plan.clone();
            modal
                .title(div().text_size(px(16.)).child(ts!("dialog.quit.title")))
                .keyboard(true)
                .show_cancel(true)
                .on_ok(move |_, _window, cx| {
                    let mut plan = plan.clone();
                    plan.exit_confirmed = true;
                    cx.defer(move |cx| Self::drive_close_plan(plan, cx));
                    true
                })
                .on_cancel(move |_, _window, _cx| true)
                .child(div().text_size(px(14.)).child(ts!("dialog.quit.body")))
                .close_button(false)
        });
    }

    /// Persist the fully revalidated application state and quit.
    ///
    /// ### Arguments
    /// - `window`: The window supplying current bounds and notifications
    /// - `cx`: The application context
    fn persist_and_quit_application(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_close_after_state_save(CloseScope::Application, window, cx) {
            // Defer quitting until the enclosing window and Fulgur entity
            // update leases are released so `on_app_quit` handlers cannot
            // double-borrow this window or entity.
            cx.defer(|cx| cx.quit());
        }
    }

    /// Attempt to persist the session and decide whether a close may continue.
    ///
    /// A failure blocks only the first attempt, so repeating the close forces
    /// it; a successful save clears that escape again.
    ///
    /// ### Arguments
    /// - `scope`: Whether the application quits or only this window closes
    /// - `window`: The window supplying current bounds and notifications
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: State was saved, or the user repeated the close after a failure
    /// - `false`: The first save failure must block the close and notify the user
    pub(crate) fn can_close_after_state_save(
        &mut self,
        scope: CloseScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Another window may have closed while warnings were open; the last
        // window keeps its session so it is restored on the next launch.
        let keeps_this_window =
            scope == CloseScope::Application || cx.global::<WindowManager>().window_count() <= 1;
        let save_result = if keeps_this_window {
            self.save_state(cx, window)
        } else {
            self.save_state_without_this_window(cx)
        };
        let Err(e) = save_result else {
            self.save_failed_once = false;
            return true;
        };
        let event = match scope {
            CloseScope::Application => "quit",
            CloseScope::Window => "window close",
        };
        log::error!("Failed to save app state on {event}: {e}");
        if self.save_failed_once {
            log::warn!("Save failed again, allowing a forced {event}");
            return true;
        }
        self.save_failed_once = true;
        let message = match scope {
            CloseScope::Application => ts!("notification.close_save_failed.quit", error = e),
            CloseScope::Window => ts!("notification.close_save_failed.window", error = e),
        };
        window.push_notification((NotificationType::Error, message), cx);
        false
    }
}
