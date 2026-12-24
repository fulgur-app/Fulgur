use super::{
    WindowManager,
    mount::{fulgur_window_options, mount_fulgur_window},
};
use crate::fulgur::WindowInit;
use crate::fulgur::i18n::ts;
use crate::fulgur::shared_state::{AppNotification, SharedAppState};
use crate::fulgur::ui::dialogs::application_close::CloseScope;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{Fulgur, PendingSaveCloseAction};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::{App, AsyncApp, Context, DisplayId, Entity, SharedString, Window, WindowBounds};

impl Fulgur {
    /// Run the guarded window-close lifecycle for an in-app close action.
    ///
    /// ### Arguments
    /// - `window`: The window requested to close
    /// - `cx`: The application context
    pub(crate) fn request_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_window_close_requested(window, cx) {
            window.remove_window();
        }
    }

    /// Handle window close request
    ///
    /// ### Description
    /// - If this is the last window: treat as quit, through the application
    ///   close plan when an exit confirmation or a large-file warning is due,
    ///   otherwise save state and let the window close, which quits the app
    /// - If multiple windows exist: confirm unsaved tabs and tabs too large to persist,
    ///   then save state without this window and close it
    ///
    /// ### Arguments
    /// - `window`: The window being closed
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: Allow window to close
    /// - `false`: Prevent window from closing (e.g., waiting for user confirmation)
    pub fn on_window_close_requested(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.defer_close_for_pending_saves(PendingSaveCloseAction::Window) {
            if self.pending_save_close_action == Some(PendingSaveCloseAction::Window) {
                self.start_save_wait(PendingSaveCloseAction::Window, window, cx);
            }
            return false;
        }
        let window_count = cx.global::<WindowManager>().window_count();
        if window_count == 1 {
            if self.settings.app_settings.confirm_exit
                || !self.large_unpersistable_tabs(cx).is_empty()
            {
                self.quit(window, cx);
                return false;
            }
            return self.save_and_unregister_window(window, cx);
        }
        self.close_non_last_window(window, cx)
    }

    /// Close this window without waiting for its saves in flight, as the user asked.
    ///
    /// ### Arguments
    /// - `window`: The window being closed
    /// - `cx`: The application context
    pub(crate) fn close_window_despite_saves(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<WindowManager>().window_count() <= 1 {
            Self::start_confirmed_application_close_plan(self.window_id, cx);
        } else if self.close_non_last_window(window, cx) {
            window.remove_window();
        }
    }

    /// Close this window while others stay open, once its unsaved tabs are confirmed.
    ///
    /// ### Arguments
    /// - `window`: The window being closed
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: Allow window to close
    /// - `false`: The close waits for a user confirmation, or the session save failed
    fn close_non_last_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A closed non-last window cannot be reopened, so its persisted buffers
        // would be lost; confirm each one like closing the tab would.
        if self.settings.app_settings.persist_unsaved_buffers {
            let unsaved = self.tabs_needing_window_close_prompt(cx);
            if !unsaved.is_empty() {
                self.drive_window_close_unsaved_prompts(unsaved, window, cx);
                return false;
            }
        }
        // Buffers too large to persist would be lost, so warn about each before closing.
        if !self.large_unpersistable_tabs(cx).is_empty() {
            self.start_close_plan(CloseScope::Window, cx);
            return false;
        }
        log::debug!(
            "Closing window {:?} ({} windows remaining)",
            self.window_id,
            cx.global::<WindowManager>().window_count() - 1
        );
        self.save_and_unregister_window(window, cx)
    }

    /// Finish closing this window programmatically after close warnings.
    ///
    /// ### Arguments
    /// - `window`: The window being closed
    /// - `cx`: The application context
    pub(crate) fn finish_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_and_unregister_window(window, cx) {
            window.remove_window();
        }
    }

    /// Persist the session for a closing window, then drop the window from the manager.
    ///
    /// ### Arguments
    /// - `window`: The window being closed
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The window may close
    /// - `false`: The first session save failure blocks the close
    fn save_and_unregister_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.can_close_after_state_save(CloseScope::Window, window, cx) {
            return false;
        }
        WindowManager::unregister_and_notify_remaining(self.window_id, cx);
        true
    }

    /// Whether a tab's unsaved changes need confirming before this window closes.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab to check
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the tab is a modified editor tab without a large-file warning
    fn tab_needs_window_close_prompt(&self, tab_id: TabId, cx: &App) -> bool {
        self.tab_entity_of(tab_id, cx)
            .and_then(|tab| {
                let tab = tab.read(cx);
                let editor_tab = tab.as_editor()?;
                Some(
                    editor_tab.modified
                        && !self.editor_needs_large_file_close_warning(editor_tab, cx),
                )
            })
            .unwrap_or(false)
    }

    /// Collect the tabs whose unsaved changes need confirming before this window closes.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<TabId>`: The ids of the tabs to confirm, in tab order
    fn tabs_needing_window_close_prompt(&self, cx: &App) -> Vec<TabId> {
        self.tabs
            .iter()
            .map(|tab| tab.read(cx).id())
            .filter(|tab_id| self.tab_needs_window_close_prompt(*tab_id, cx))
            .collect()
    }

    /// Confirm each unsaved tab in turn, then continue closing this window.
    ///
    /// ### Arguments
    /// - `remaining`: The tabs still to confirm, in order
    /// - `window`: The window being closed
    /// - `cx`: The application context
    fn drive_window_close_unsaved_prompts(
        &mut self,
        remaining: Vec<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut queue = remaining
            .into_iter()
            .skip_while(|tab_id| !self.tab_needs_window_close_prompt(*tab_id, cx));
        let Some(tab_id) = queue.next() else {
            self.start_close_plan(CloseScope::Window, cx);
            return;
        };
        let rest: Vec<TabId> = queue.collect();
        if let Some(index) = self.tab_index_of(tab_id, cx) {
            self.set_active_tab(index, window, cx);
        }
        self.show_unsaved_changes_dialog(window, cx, move |this, window, cx| {
            this.drive_window_close_unsaved_prompts(rest.clone(), window, cx);
        });
    }

    /// Open a new Fulgur window (completely empty)
    ///
    /// ### Arguments
    /// - `cx` - The context for the application
    pub fn open_new_window(&self, cx: &mut Context<Self>) {
        spawn_new_window(WindowInit::Empty, |_, _| {}, cx);
    }

    /// Move an editor tab into a new window.
    ///
    /// ### Arguments
    /// - `tab_id`: The editor tab to move
    /// - `cx`: The context of the window the tab leaves
    pub fn move_tab_to_new_window(&self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.editor_tab(tab_id, cx).is_none() {
            return;
        }
        let source = self.window_id;
        spawn_new_window(
            WindowInit::AwaitTabTransfer,
            move |view, cx| {
                // Deferred past the window builder: activating a tab may need the `Root`.
                let target = view.read(cx).window_id;
                cx.defer(move |cx| Self::move_tab_between_windows(tab_id, source, target, cx));
            },
            cx,
        );
    }
}

/// Word the notification for a startup window that failed to open.
///
/// ### Arguments
/// - `window_index`: The index of the window in the restored session
/// - `restoring`: Whether the window was restoring saved tabs, which stay saved for the next launch
/// - `error`: Why the window could not be opened
///
/// ### Returns
/// - `SharedString`: The message in the active language
#[must_use]
pub fn startup_window_failure_message(
    window_index: usize,
    restoring: bool,
    error: &anyhow::Error,
) -> SharedString {
    if restoring {
        ts!(
            "notification.window.restore_failed",
            number = window_index + 1,
            error = error
        )
    } else {
        ts!("notification.window.open_failed", error = error)
    }
}

/// Open a new Fulgur window in the background, reporting a failure to the log and the user.
///
/// ### Arguments
/// - `init`: How the new window populates its tabs
/// - `on_registered`: Runs with the new window's `Fulgur` once it is registered; never runs
///   when the window fails to open
/// - `cx`: The context of the window requesting the new one
fn spawn_new_window(
    init: WindowInit,
    on_registered: impl FnOnce(&Entity<Fulgur>, &mut App) + 'static,
    cx: &mut Context<Fulgur>,
) {
    cx.to_async()
        .spawn(async move |cx| {
            if let Err(error) = open_registered_window(init, None, on_registered, cx).await {
                log::error!("Failed to open a new window: {error}");
                cx.update(|cx| {
                    cx.global::<SharedAppState>()
                        .notify(AppNotification::foreground(
                            NotificationType::Error,
                            ts!("notification.window.new_failed", error = error),
                        ));
                });
            }
        })
        .detach();
}

/// Open a Fulgur window, register it with the `WindowManager` and activate it.
///
/// Once the window is mounted, share delivery runs for every profile, so shares
/// decrypted while no window was open are opened in it.
///
/// ### Arguments
/// - `init`: How the new window populates its tabs
/// - `placement`: The bounds and display of a restored window; `None` lets the platform
///   place the window
/// - `on_registered`: Runs with the new window's `Fulgur` once it is registered
/// - `cx`: The async application context
///
/// ### Errors
/// - Returns an `anyhow::Error` if the window cannot be opened or activated.
///
/// ### Returns
/// - `Ok(())`: The window is open and active
/// - `Err(E)`: The window could not be opened, so `on_registered` never ran, or could not be
///   activated
pub async fn open_registered_window(
    init: WindowInit,
    placement: Option<(WindowBounds, Option<DisplayId>)>,
    on_registered: impl FnOnce(&Entity<Fulgur>, &mut App) + 'static,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let window = cx
        .open_window(fulgur_window_options(placement), move |window, cx| {
            mount_fulgur_window(window, cx, init, on_registered).1
        })
        .await?;
    window.update(cx, |_, window, _| {
        window.activate_window();
    })?;
    cx.update(Fulgur::deliver_all_profile_shares);
    Ok(())
}
