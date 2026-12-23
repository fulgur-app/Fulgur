//! The prompt shown when a window close or an application quit waits too long for saves.

use super::{ClosePlan, CloseScope};
use crate::fulgur::{Fulgur, PendingSaveCloseAction, i18n::ts, window_manager::WindowManager};
use futures::channel::oneshot;
use gpui_kit::component::{
    WindowExt,
    button::{Button, ButtonVariant, ButtonVariants},
    dialog::DialogId,
    h_flex, v_flex,
};
use gpui_kit::{
    App, ClickEvent, Context, InteractiveElement, ParentElement, SharedString, Styled, Window,
    WindowId, div, px,
};
use std::time::Duration;

/// Time a close waits for saves before the user is offered a way out.
const SAVE_WAIT_PROMPT_DELAY: Duration = Duration::from_secs(2);

/// A close waiting for saves, held by the window that prompts about it.
///
/// Dropping it ends the wait: the prompt never opens, or closes if it is open.
pub(crate) struct SaveWait {
    /// The close that is waiting
    pub(crate) action: PendingSaveCloseAction,
    /// Dropped with the wait, which wakes the prompt task
    _alive: oneshot::Sender<()>,
}

/// The user's answer to a close that waits for saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveWaitChoice {
    /// Abandon the close and let the saves continue.
    Cancel,
    /// Close now, interrupting or abandoning the saves.
    CloseAnyway,
}

impl Fulgur {
    /// Prompt about a queued application quit if its saves take too long.
    ///
    /// ### Arguments
    /// - `action`: The queued quit
    /// - `cx`: The application context
    pub(crate) fn start_quit_save_wait(action: PendingSaveCloseAction, cx: &mut App) {
        let PendingSaveCloseAction::Quit { initiator } = action else {
            return;
        };
        cx.defer(move |cx| {
            let Some((handle, entity)) = WindowManager::resolve_window(initiator, cx) else {
                return;
            };
            handle
                .update(cx, |_, window, cx| {
                    entity.update(cx, |this, cx| this.start_save_wait(action, window, cx));
                })
                .ok();
        });
    }

    /// Prompt in this window about a queued close if its saves take too long.
    ///
    /// Repeating the same close while it waits does not restart the delay.
    ///
    /// ### Arguments
    /// - `action`: The queued close
    /// - `window`: The window showing the prompt
    /// - `cx`: The application context
    pub(crate) fn start_save_wait(
        &mut self,
        action: PendingSaveCloseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.awaits_saves_for(action) {
            return;
        }
        let (alive, mut ended) = oneshot::channel();
        self.save_wait = Some(SaveWait {
            action,
            _alive: alive,
        });
        cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(SAVE_WAIT_PROMPT_DELAY).await;
            if ended.try_recv().is_err() {
                return;
            }
            let Ok(dialog) = view.update_in(cx, |this, window, cx| {
                this.show_save_wait_dialog(action, window, cx)
            }) else {
                return;
            };
            ended.await.ok();
            cx.update(|window, cx| window.close_dialog_by_id(dialog, cx))
                .ok();
        })
        .detach();
    }

    /// Whether this window holds the wait of a queued close.
    ///
    /// ### Arguments
    /// - `action`: The queued close
    ///
    /// ### Returns
    /// - `true`: The close is still waiting and this window prompts about it
    /// - `false`: This window prompts about no close, or about another one
    fn awaits_saves_for(&self, action: PendingSaveCloseAction) -> bool {
        self.save_wait
            .as_ref()
            .is_some_and(|wait| wait.action == action)
    }

    /// Show which saves a close is waiting for, and offer to abandon or force it.
    ///
    /// ### Arguments
    /// - `action`: The queued close
    /// - `window`: The window showing the dialog
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `DialogId`: The id that closes the dialog once the wait ends
    fn show_save_wait_dialog(
        &self,
        action: PendingSaveCloseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DialogId {
        let entity = cx.entity();
        let files: Vec<SharedString> = self
            .saves_awaited_by(action, cx)
            .into_iter()
            .map(SharedString::from)
            .collect();
        window.open_alert_dialog(cx, move |modal, _, _| {
            let cancel_on_key = || {
                let entity = entity.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        this.resolve_save_wait(SaveWaitChoice::Cancel, action, window, cx);
                    });
                    true
                }
            };
            let make_button = |id: &'static str, label: SharedString, variant, choice| {
                let entity = entity.clone();
                Button::new(id)
                    .label(label)
                    .with_variant(variant)
                    .debug_selector(move || id.to_string())
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        entity.update(cx, |this, cx| {
                            this.resolve_save_wait(choice, action, window, cx);
                        });
                    })
            };
            let close_label = match action {
                PendingSaveCloseAction::Quit { .. } => ts!("dialog.save_wait.quit_anyway"),
                PendingSaveCloseAction::Window => ts!("dialog.save_wait.close_anyway"),
            };
            modal
                .title(
                    div()
                        .text_size(px(16.))
                        .child(ts!("dialog.save_wait.title")),
                )
                .keyboard(true)
                .close_button(false)
                .child(
                    v_flex()
                        .gap_2()
                        .text_size(px(14.))
                        .child(ts!("dialog.save_wait.body"))
                        .children(files.iter().cloned().map(|file| div().child(file)))
                        .child(ts!("dialog.save_wait.warning")),
                )
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(make_button(
                            "save-wait-cancel",
                            ts!("common.cancel"),
                            ButtonVariant::Secondary,
                            SaveWaitChoice::Cancel,
                        ))
                        .child(make_button(
                            "save-wait-close-anyway",
                            close_label,
                            ButtonVariant::Danger,
                            SaveWaitChoice::CloseAnyway,
                        )),
                )
                // Neither key may interrupt a write.
                .on_ok(cancel_on_key())
                .on_cancel(cancel_on_key())
        })
    }

    /// Apply the answer to a save wait prompt, unless the wait ended meanwhile.
    ///
    /// ### Arguments
    /// - `choice`: Whether to abandon the close or force it
    /// - `action`: The close the prompt was about
    /// - `window`: The window showing the prompt
    /// - `cx`: The application context
    fn resolve_save_wait(
        &mut self,
        choice: SaveWaitChoice,
        action: PendingSaveCloseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.awaits_saves_for(action) {
            return;
        }
        let files = self.saves_awaited_by(action, cx);
        self.clear_deferred_close(action, cx);
        if choice == SaveWaitChoice::Cancel {
            return;
        }
        log::warn!("Closing without waiting for unfinished saves: {files:?}");
        match action {
            PendingSaveCloseAction::Quit { initiator } => {
                Self::start_confirmed_application_close_plan(initiator, cx);
            }
            PendingSaveCloseAction::Window => self.close_window_despite_saves(window, cx),
        }
    }

    /// Start an application close plan the user already confirmed, which waits for no save.
    ///
    /// ### Arguments
    /// - `initiator`: Window whose quit request leads the plan
    /// - `cx`: The application context
    pub(crate) fn start_confirmed_application_close_plan(initiator: WindowId, cx: &mut App) {
        let mut plan = ClosePlan::new(initiator, CloseScope::Application);
        plan.exit_confirmed = true;
        cx.defer(move |cx| Self::drive_close_plan(plan, cx));
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
