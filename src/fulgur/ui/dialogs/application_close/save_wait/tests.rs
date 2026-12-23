use super::SAVE_WAIT_PROMPT_DELAY;
use crate::fulgur::{
    Fulgur,
    shared_state::SharedAppState,
    state::{StateDb, StateWriter},
    sync::ssh::url::parse_remote_url,
    window_manager::WindowManager,
};
use crate::test_support::{
    click_dialog_button, dispatch_dialog_action, has_active_dialog, open_second_registered_window,
    register_window_in_global_manager, setup_fulgur_with_root,
};
use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::{BorrowAppContext, Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;

const REQUEST_ID: u64 = 7;

/// Open a registered window asking for exit confirmation, with a remote save in flight and
/// a session database, so the session save of a close succeeds.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The window's state and its visual test context
fn saving_window(cx: &mut TestAppContext) -> (Entity<Fulgur>, VisualTestContext) {
    let (fulgur, visual_cx) = setup_fulgur_with_root(cx);
    let db = StateDb::open_in_memory().expect("open an in-memory state database");
    cx.update(|cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.state_writer =
                Arc::new(StateWriter::new(Some(db), shared.notification_tx.clone()));
        });
    });
    let window_id = fulgur.read_with(cx, |this, _| this.window_id);
    register_window_in_global_manager(cx, window_id, &fulgur);
    start_remote_save(&fulgur, cx);
    fulgur.update(cx, |this, _| this.settings.app_settings.confirm_exit = true);
    (fulgur, visual_cx)
}

/// Record a remote save as running in a window.
///
/// ### Arguments
/// - `fulgur`: The window that started the save
/// - `cx`: The test application context
fn start_remote_save(fulgur: &Entity<Fulgur>, cx: &mut TestAppContext) {
    let spec = parse_remote_url("ssh://alice@example.com/tmp/notes.txt").expect("valid URL");
    fulgur.update(cx, |this, _| {
        this.inflight_remote_saves.insert(REQUEST_ID, spec);
    });
}

/// Request an application quit from a window.
///
/// ### Arguments
/// - `fulgur`: The window to quit from
/// - `visual_cx`: The visual test context of that window
fn quit(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| fulgur.update(cx, |this, cx| this.quit(window, cx)));
    visual_cx.run_until_parked();
}

/// Let the delay before the prompt elapse.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the clock
fn elapse_prompt_delay(visual_cx: &mut VisualTestContext) {
    visual_cx
        .background_executor
        .advance_clock(SAVE_WAIT_PROMPT_DELAY);
    visual_cx.run_until_parked();
}

/// End the remote save of a window, as its worker does.
///
/// ### Arguments
/// - `fulgur`: The window that started the save
/// - `visual_cx`: The visual test context of that window
fn end_remote_save(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_id = this.tabs[0].read(cx).id();
            this.inflight_remote_saves.remove(&REQUEST_ID);
            this.resume_after_save(tab_id, window, cx);
        });
    });
    visual_cx.run_until_parked();
}

/// Whether a window still has a queued close or a prompt about one.
///
/// ### Arguments
/// - `fulgur`: The window to inspect
/// - `cx`: The test application context
///
/// ### Returns
/// - `bool`: `true` when a close is still waiting for saves
fn is_waiting(fulgur: &Entity<Fulgur>, cx: &mut TestAppContext) -> bool {
    fulgur.read_with(cx, |this, _| {
        this.pending_save_close_action.is_some() || this.save_wait.is_some()
    })
}

#[gpui_kit::test]
fn test_prompt_opens_after_the_delay_and_closes_with_the_wait(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = saving_window(cx);
    quit(&fulgur, &mut visual_cx);
    assert!(!has_active_dialog(&mut visual_cx));

    elapse_prompt_delay(&mut visual_cx);
    assert!(has_active_dialog(&mut visual_cx));

    fulgur.update(cx, |this, cx| {
        let tab_id = this.tabs[0].read(cx).id();
        this.cancel_close_after_failed_save(tab_id, cx);
    });
    visual_cx.run_until_parked();
    assert!(
        !has_active_dialog(&mut visual_cx),
        "a failed save cancels the quit, so its prompt must go"
    );
    assert!(!is_waiting(&fulgur, cx));
}

#[gpui_kit::test]
fn test_no_prompt_when_the_save_ends_before_the_delay(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = saving_window(cx);
    quit(&fulgur, &mut visual_cx);
    end_remote_save(&fulgur, &mut visual_cx);
    assert!(
        has_active_dialog(&mut visual_cx),
        "the quit resumes with its usual confirmation"
    );
    dispatch_dialog_action(&mut visual_cx, Cancel);
    assert!(!has_active_dialog(&mut visual_cx));

    elapse_prompt_delay(&mut visual_cx);
    assert!(!has_active_dialog(&mut visual_cx));
}

#[gpui_kit::test]
fn test_cancel_abandons_the_quit_in_every_window(cx: &mut TestAppContext) {
    let (first, mut visual_cx) = setup_fulgur_with_root(cx);
    let second = open_second_registered_window(&first, cx);
    start_remote_save(&second, cx);
    quit(&first, &mut visual_cx);
    elapse_prompt_delay(&mut visual_cx);
    assert!(
        has_active_dialog(&mut visual_cx),
        "the window that asked to quit prompts about a save in another one"
    );

    click_dialog_button(&mut visual_cx, "save-wait-cancel");

    assert!(!has_active_dialog(&mut visual_cx));
    assert!(!is_waiting(&first, cx));
    assert!(!is_waiting(&second, cx));
    second.read_with(cx, |this, _| {
        assert!(this.inflight_remote_saves.contains_key(&REQUEST_ID));
    });
}

#[gpui_kit::test]
fn test_enter_never_interrupts_a_save(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = saving_window(cx);
    let second = open_second_registered_window(&fulgur, cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.request_window_close(window, cx));
    });
    elapse_prompt_delay(&mut visual_cx);

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

    assert!(!has_active_dialog(&mut visual_cx));
    assert!(!is_waiting(&fulgur, cx));
    cx.update(|cx| assert_eq!(cx.global::<WindowManager>().window_count(), 2));
    drop(second);
}

#[gpui_kit::test]
fn test_quit_anyway_does_not_ask_for_confirmation_again(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = saving_window(cx);
    quit(&fulgur, &mut visual_cx);
    elapse_prompt_delay(&mut visual_cx);

    click_dialog_button(&mut visual_cx, "save-wait-close-anyway");

    assert!(!has_active_dialog(&mut visual_cx));
    assert!(!is_waiting(&fulgur, cx));
}

#[gpui_kit::test]
fn test_close_anyway_closes_only_that_window(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = saving_window(cx);
    let second = open_second_registered_window(&fulgur, cx);
    let (closed_id, kept_id) = (
        fulgur.read_with(cx, |this, _| this.window_id),
        second.read_with(cx, |this, _| this.window_id),
    );
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.request_window_close(window, cx));
    });
    elapse_prompt_delay(&mut visual_cx);

    click_dialog_button(&mut visual_cx, "save-wait-close-anyway");

    cx.update(|cx| {
        let ids = cx.global::<WindowManager>().get_all_window_ids();
        assert!(!ids.contains(&closed_id));
        assert!(ids.contains(&kept_id));
    });
}
