use super::conflict_tests::{REQUEST_ID, deliver, saving_remote_tab};
use crate::fulgur::{
    Fulgur, PendingSaveCloseAction,
    files::file_operations::test_helpers::setup_fulgur_with_root,
    sync::ssh::sftp::{RemoteConflict, RemoteFileVersion, RemoteWriteOutcome},
    ui::tabs::tab::TabId,
};
use crate::test_support::{has_active_dialog, register_window_in_global_manager};
use gpui_kit::{Entity, TestAppContext, VisualTestContext};

/// Open a registered window whose active tab has a remote save in flight.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext, TabId)`: The window's state, its visual test
///   context and the tab being saved
fn window_saving_a_remote_tab(
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, VisualTestContext, TabId) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let window_id = fulgur.read_with(cx, |this, _| this.window_id);
    register_window_in_global_manager(cx, window_id, &fulgur);
    let tab_id = saving_remote_tab(&fulgur, &mut visual_cx);
    fulgur.update(cx, |this, _| this.settings.app_settings.confirm_exit = true);
    (fulgur, visual_cx, tab_id)
}

/// The outcome of a save that replaced the remote file.
///
/// ### Returns
/// - `RemoteWriteOutcome`: A completed write
fn written() -> RemoteWriteOutcome {
    RemoteWriteOutcome::Written(RemoteFileVersion {
        size: Some(11),
        mtime: Some(1_000),
    })
}

/// Request an application quit.
///
/// ### Arguments
/// - `fulgur`: The window to quit from
/// - `visual_cx`: The visual test context of the window
fn quit(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| fulgur.update(cx, |this, cx| this.quit(window, cx)));
    visual_cx.run_until_parked();
}

/// Report that the save worker ended.
///
/// ### Arguments
/// - `fulgur`: The window that started the save
/// - `visual_cx`: The visual test context of the window
/// - `tab_id`: The tab that was saved
fn end_worker(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext, tab_id: TabId) {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.finish_remote_save_worker(tab_id, REQUEST_ID, window, cx);
        });
    });
    visual_cx.run_until_parked();
}

/// Whether an application quit is queued behind the window's saves.
///
/// ### Arguments
/// - `fulgur`: The window to inspect
/// - `cx`: The test application context
///
/// ### Returns
/// - `bool`: `true` when a quit is waiting
fn quit_is_queued(fulgur: &Entity<Fulgur>, cx: &mut TestAppContext) -> bool {
    fulgur.read_with(cx, |this, _| {
        matches!(
            this.pending_save_close_action,
            Some(PendingSaveCloseAction::Quit { .. })
        )
    })
}

#[gpui_kit::test]
fn test_quit_waits_for_a_remote_save_then_proceeds(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx, tab_id) = window_saving_a_remote_tab(cx);

    quit(&fulgur, &mut visual_cx);
    assert!(quit_is_queued(&fulgur, cx));
    assert!(!has_active_dialog(&mut visual_cx));

    assert!(deliver(&fulgur, &mut visual_cx, tab_id, written()));
    end_worker(&fulgur, &mut visual_cx, tab_id);

    assert!(!quit_is_queued(&fulgur, cx));
    assert!(
        has_active_dialog(&mut visual_cx),
        "the quit must resume with its confirmation"
    );
}

#[gpui_kit::test]
fn test_refused_remote_save_cancels_the_queued_quit(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx, tab_id) = window_saving_a_remote_tab(cx);
    quit(&fulgur, &mut visual_cx);

    deliver(
        &fulgur,
        &mut visual_cx,
        tab_id,
        RemoteWriteOutcome::Refused(RemoteConflict::Changed),
    );

    assert!(!quit_is_queued(&fulgur, cx));
}

#[gpui_kit::test]
fn test_quit_waits_for_the_worker_of_a_cancelled_save(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx, tab_id) = window_saving_a_remote_tab(cx);
    fulgur.update(cx, |this, _| {
        this.latest_remote_save_request_by_tab.remove(&tab_id);
        assert!(
            !this.defer_tab_close_for_pending_save(tab_id),
            "closing the tab cannot interrupt the worker, so it does not wait"
        );
    });

    quit(&fulgur, &mut visual_cx);
    assert!(
        quit_is_queued(&fulgur, cx),
        "a cancelled save may still be replacing the remote file"
    );

    end_worker(&fulgur, &mut visual_cx, tab_id);
    assert!(!quit_is_queued(&fulgur, cx));
}

#[gpui_kit::test]
fn test_tab_close_waits_for_its_remote_save(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx, tab_id) = window_saving_a_remote_tab(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.close_tab(tab_id, window, cx));
    });
    assert!(!has_active_dialog(&mut visual_cx));
    fulgur.read_with(cx, |this, cx| {
        assert!(this.tab_entity_of(tab_id, cx).is_some());
    });

    deliver(&fulgur, &mut visual_cx, tab_id, written());
    end_worker(&fulgur, &mut visual_cx, tab_id);

    fulgur.read_with(cx, |this, cx| {
        assert!(this.tab_entity_of(tab_id, cx).is_none());
    });
}
