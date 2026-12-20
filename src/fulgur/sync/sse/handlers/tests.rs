use super::super::{ShareNotification, SseEvent, SseState, types::SSE_WORKER_JOIN_TIMEOUT};
use crate::fulgur::{
    Fulgur,
    settings::{ServerProfile, Settings},
    shared_state::SharedAppState,
    sync::{
        share::{DecryptedShare, ShareOrigin},
        synchronization::SynchronizationStatus,
    },
    utils::worker::Worker,
    window_manager::WindowManager,
};
use crate::test_support::{open_window_with_fulgur, register_window_in_global_manager};
use gpui_kit::{BorrowAppContext, Entity, TestAppContext};
use parking_lot::Mutex;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use crate::test_support::setup_fulgur_with_root as setup_fulgur;

/// Install the globals event routing needs, without opening a window.
///
/// ### Arguments
/// - `cx`: The test application context to install the globals into.
fn setup_globals(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = Settings::new();
        settings.editor_settings.watch_files = false;
        let pending_files = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(SharedAppState::new(settings, pending_files, None, None));
        cx.set_global(WindowManager::new());
    });
}

/// Build a minimal valid `ShareNotification` for use in tests.
fn make_share_notification(share_id: &str) -> ShareNotification {
    ShareNotification {
        share_id: share_id.to_string(),
    }
}

fn test_profile_id() -> String {
    String::new()
}

// --- SseState construction (no GPUI context needed) ---

#[test]
fn test_sse_state_new_is_fully_empty() {
    let state = SseState::new();
    assert!(state.sse_events.is_none());
    assert!(state.sse_event_tx.is_none());
    assert!(state.worker.is_none());
}

// --- handle_sse_event_for_profile: Heartbeat ---

#[gpui_kit::test]
fn test_handle_heartbeat_sets_last_heartbeat(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_none(),
            "last_heartbeat should start as None"
        );
        Fulgur::handle_sse_event_for_profile(
            &test_profile_id(),
            SseEvent::Heartbeat {
                timestamp: "2024-01-01T00:00:00Z".to_string(),
            },
            cx,
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_some(),
            "last_heartbeat must be set after a heartbeat event"
        );
    });
}

#[gpui_kit::test]
fn test_handle_heartbeat_when_disconnected_restores_connected_status(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        *Fulgur::shared_state(cx)
            .primary_sync_state()
            .connection_status
            .lock() = SynchronizationStatus::Disconnected;
        Fulgur::handle_sse_event_for_profile(
            &test_profile_id(),
            SseEvent::Heartbeat {
                timestamp: "ts".to_string(),
            },
            cx,
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .connection_status
                .lock()
                .is_connected(),
            "Heartbeat while Disconnected must restore Connected status"
        );
    });
}

#[gpui_kit::test]
fn test_handle_heartbeat_when_connected_keeps_connected_status(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        *Fulgur::shared_state(cx)
            .primary_sync_state()
            .connection_status
            .lock() = SynchronizationStatus::Connected;
        Fulgur::handle_sse_event_for_profile(
            &test_profile_id(),
            SseEvent::Heartbeat {
                timestamp: "ts".to_string(),
            },
            cx,
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .connection_status
                .lock()
                .is_connected(),
            "Heartbeat while already Connected must keep Connected status"
        );
    });
}

// --- handle_sse_event_for_profile: share delivery ---

/// Install the test globals with an active profile and one registered window.
///
/// ### Arguments
/// - `cx`: The test application context.
///
/// ### Returns
/// - `(String, Entity<Fulgur>)`: The active profile's id and the window's `Fulgur`.
fn setup_active_profile_with_window(cx: &mut TestAppContext) -> (String, Entity<Fulgur>) {
    setup_globals(cx);
    let mut profile = ServerProfile::new("Doorbell server");
    profile.is_active = true;
    let profile_id = profile.id.clone();
    cx.update(|cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared
                .settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile);
        });
    });
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    register_window_in_global_manager(cx, window_id, &fulgur);
    (profile_id, fulgur)
}

/// Queue a decrypted share, as a finished decryption pass does.
///
/// ### Arguments
/// - `profile_id`: The profile the share was received on.
/// - `file_name`: The name of the shared file.
/// - `cx`: The application context.
fn queue_decrypted_share(profile_id: &str, file_name: &str, cx: &gpui_kit::App) {
    Fulgur::shared_state(cx)
        .sync_state_for(profile_id)
        .pending_decrypted_files
        .lock()
        .push(DecryptedShare {
            file_name: file_name.to_string(),
            content: "shared".to_string(),
            origin: ShareOrigin {
                source_device_name: None,
                shared_at: None,
                size_bytes: 6,
            },
        });
}

/// Count the tabs open in a window.
///
/// ### Arguments
/// - `fulgur`: The window's `Fulgur` entity.
/// - `cx`: The test application context.
///
/// ### Returns
/// - `usize`: The number of tabs in the window.
fn tab_count(fulgur: &Entity<Fulgur>, cx: &mut TestAppContext) -> usize {
    fulgur.read_with(cx, |this, _| this.tabs.len())
}

#[gpui_kit::test]
fn test_back_to_back_doorbells_are_each_delivered(cx: &mut TestAppContext) {
    // A 500 ms debounce used to swallow the second of two close doorbells,
    // leaving its share unopened until something else re-rendered a window.
    let (profile_id, fulgur) = setup_active_profile_with_window(cx);
    let tabs_before = tab_count(&fulgur, cx);

    cx.update(|cx| {
        queue_decrypted_share(&profile_id, "first.txt", cx);
        Fulgur::handle_sse_event_for_profile(
            &profile_id,
            SseEvent::ShareAvailable(make_share_notification("share-1")),
            cx,
        );
        queue_decrypted_share(&profile_id, "second.txt", cx);
        Fulgur::handle_sse_event_for_profile(
            &profile_id,
            SseEvent::ShareAvailable(make_share_notification("share-2")),
            cx,
        );
    });
    cx.run_until_parked();

    assert_eq!(
        tab_count(&fulgur, cx),
        tabs_before + 2,
        "each doorbell must deliver the share queued before it"
    );
}

#[gpui_kit::test]
fn test_share_queue_changed_delivers_decrypted_shares(cx: &mut TestAppContext) {
    let (profile_id, fulgur) = setup_active_profile_with_window(cx);
    let tabs_before = tab_count(&fulgur, cx);

    cx.update(|cx| {
        queue_decrypted_share(&profile_id, "queued.txt", cx);
        Fulgur::handle_sse_event_for_profile(&profile_id, SseEvent::ShareQueueChanged, cx);
    });
    cx.run_until_parked();

    assert_eq!(
        tab_count(&fulgur, cx),
        tabs_before + 1,
        "the end of a decryption pass must open what it decrypted"
    );
}

#[gpui_kit::test]
fn test_wake_share_delivery_sends_share_queue_changed(cx: &mut TestAppContext) {
    setup_globals(cx);
    cx.update(|cx| {
        let tx = install_test_sse_channel(cx);
        drop(tx);
        let sync_state = Fulgur::shared_state(cx).sync_state_for("");
        sync_state.wake_share_delivery();
        let mut events = sync_state
            .sse
            .lock()
            .sse_events
            .take()
            .expect("the test channel receiver must be installed");
        assert!(matches!(events.try_recv(), Ok(SseEvent::ShareQueueChanged)));
    });
}

// --- handle_sse_event_for_profile: ShareAvailable ---

#[gpui_kit::test]
fn test_handle_share_available_does_not_touch_pending_files(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .pending_shared_files
                .lock()
                .is_empty(),
            "pending_shared_files should start empty"
        );
        let notification = make_share_notification("share-abc");
        Fulgur::handle_sse_event_for_profile(
            &test_profile_id(),
            SseEvent::ShareAvailable(notification),
            cx,
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .pending_shared_files
                .lock()
                .is_empty(),
            "UI doorbell handler must not push into pending_shared_files; \
             the SSE worker fetches via /api/v2/shares/:id instead"
        );
    });
}

// --- handle_sse_event_for_profile: Error ---

#[gpui_kit::test]
fn test_handle_error_event_does_not_change_shared_state(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_none()
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .pending_shared_files
                .lock()
                .is_empty()
        );
        Fulgur::handle_sse_event_for_profile(
            &test_profile_id(),
            SseEvent::Error("connection timeout".to_string()),
            cx,
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_none()
        );
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .pending_shared_files
                .lock()
                .is_empty()
        );
    });
}

// --- spawn_sse_event_consumer ---

/// Install a fresh SSE channel on the shared sync state for the empty profile
/// id used by the Phase 1 single-profile tests. Returns the `Sender` for the
/// test to emit events through.
fn install_test_sse_channel(
    cx: &gpui_kit::App,
) -> futures::channel::mpsc::UnboundedSender<SseEvent> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    let sync_state = Fulgur::shared_state(cx).sync_state_for("");
    let mut sse = sync_state.sse.lock();
    sse.sse_event_tx = Some(tx.clone());
    sse.sse_events = Some(rx);
    tx
}

#[gpui_kit::test]
fn test_sse_consumer_dispatches_heartbeat_from_channel(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        let tx = install_test_sse_channel(cx);
        Fulgur::spawn_sse_event_consumer("", cx);
        tx.unbounded_send(SseEvent::Heartbeat {
            timestamp: "ts".to_string(),
        })
        .unwrap();
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_none(),
            "the consumer task has not run yet, so the heartbeat must not be applied"
        );
    });
    visual_cx.run_until_parked();
    visual_cx.update(|_window, cx| {
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_some(),
            "Heartbeat from channel must be dispatched by the consumer task"
        );
    });
}

#[gpui_kit::test]
fn test_sse_consumer_spawn_is_idempotent(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        let _tx = install_test_sse_channel(cx);
        Fulgur::spawn_sse_event_consumer("", cx);
        // The receiver was taken by the first consumer; a second spawn is a no-op.
        Fulgur::spawn_sse_event_consumer("", cx);
        assert!(
            Fulgur::shared_state(cx)
                .sync_state_for("")
                .sse
                .lock()
                .sse_events
                .is_none(),
            "the consumer task must take the receiver out of the shared state"
        );
    });
    visual_cx.run_until_parked();
}

// --- Stopping a profile's SSE connection ---

/// Time a worker thread stays alive after being asked to shut down.
///
/// Long enough that a join on the calling thread is unmistakable in the
/// timings, short enough to keep the test fast.
const STUBBORN_WORKER_LIFETIME: Duration = Duration::from_millis(700);

/// Maximum time a non-blocking stop may take before the test considers the
/// caller to have joined the worker thread inline.
const NON_BLOCKING_BUDGET: Duration = Duration::from_millis(250);

/// Install a worker that ignores the shutdown flag for `STUBBORN_WORKER_LIFETIME`.
///
/// Joining it on the calling thread costs at least that long, which is what the
/// timing assertions below detect.
fn install_stubborn_sse_worker(profile_id: &str, cx: &gpui_kit::App) {
    let worker = Worker::spawn("test-stubborn-sse", SSE_WORKER_JOIN_TIMEOUT, |_shutdown| {
        thread::sleep(STUBBORN_WORKER_LIFETIME);
    });
    Fulgur::shared_state(cx)
        .sync_state_for(profile_id)
        .sse
        .lock()
        .worker = Some(worker);
}

#[gpui_kit::test]
fn test_stop_sse_connection_clears_the_worker_without_blocking(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        install_stubborn_sse_worker("", cx);
        *Fulgur::shared_state(cx)
            .sync_state_for("")
            .connection_status
            .lock() = SynchronizationStatus::Connected;

        let started = Instant::now();
        fulgur.update(cx, |this, cx| this.stop_sse_connection_for("", cx));
        assert!(
            started.elapsed() < NON_BLOCKING_BUDGET,
            "stopping must not join the SSE worker on the UI thread (took {:?})",
            started.elapsed()
        );

        let sync_state = Fulgur::shared_state(cx).sync_state_for("");
        assert!(
            sync_state.sse.lock().worker.is_none(),
            "the retired worker must be taken out of the shared SSE state"
        );
        assert!(
            matches!(
                *sync_state.connection_status.lock(),
                SynchronizationStatus::NotActivated
            ),
            "a stopped profile must not keep reporting a live connection"
        );
        assert!(
            sync_state.connecting_since.lock().is_none(),
            "connecting_since must be cleared when the connection is stopped"
        );
    });
}

#[gpui_kit::test]
fn test_restart_bail_out_leaves_the_live_connection_untouched(cx: &mut TestAppContext) {
    // `prepare_sse_restart` decides whether to connect from this window's
    // settings snapshot, which is not authoritative about the live connection.
    // Its bail-out must therefore be inert: an earlier version stopped the
    // connection here and marked connected servers as no longer connected.
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, _cx| {
            let mut profile = ServerProfile::new("Deactivated");
            profile.id = String::new();
            profile.is_active = false;
            let settings = &mut this.settings.app_settings.synchronization_settings;
            settings.is_synchronization_activated = true;
            settings.profiles.push(profile);
        });
        install_stubborn_sse_worker("", cx);
        *Fulgur::shared_state(cx)
            .sync_state_for("")
            .connection_status
            .lock() = SynchronizationStatus::Connected;

        let started = Instant::now();
        fulgur.update(cx, |this, cx| this.restart_sse_connection_for("", cx));
        assert!(
            started.elapsed() < NON_BLOCKING_BUDGET,
            "the bail-out must not join a worker on the UI thread (took {:?})",
            started.elapsed()
        );

        let sync_state = Fulgur::shared_state(cx).sync_state_for("");
        assert!(
            sync_state.sse.lock().worker.is_some(),
            "the bail-out must leave the existing worker in place"
        );
        assert!(
            matches!(
                *sync_state.connection_status.lock(),
                SynchronizationStatus::Connected
            ),
            "the bail-out must not rewrite the profile's connection status"
        );
    });
}

/// Upper bound for a background restart to publish its final status.
const RESTART_OUTCOME_DEADLINE: Duration = Duration::from_secs(5);

#[gpui_kit::test]
fn test_failed_restart_publishes_the_error_status(cx: &mut TestAppContext) {
    // A restart whose initial synchronization fails must not leave the profile
    // in `Connecting` (or any state that hides the failure), or the share
    // sheet's reconnect path would never be offered again.
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        let mut profile = ServerProfile::new("Unreachable");
        profile.is_active = true;
        let profile_id = profile.id.clone();
        fulgur.update(cx, |this, _cx| {
            let settings = &mut this.settings.app_settings.synchronization_settings;
            settings.is_synchronization_activated = true;
            settings.profiles.push(profile);
        });
        let sync_state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
        *sync_state.connection_status.lock() = SynchronizationStatus::Disconnected;

        fulgur.update(cx, |this, cx| {
            this.restart_sse_connection_for(&profile_id, cx);
        });
        assert_eq!(
            *sync_state.connection_status.lock(),
            SynchronizationStatus::Connecting,
            "a started restart must report Connecting"
        );
        assert!(sync_state.connecting_since.lock().is_some());

        let started = Instant::now();
        while *sync_state.connection_status.lock() == SynchronizationStatus::Connecting
            && started.elapsed() < RESTART_OUTCOME_DEADLINE
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            *sync_state.connection_status.lock(),
            SynchronizationStatus::Other,
            "a profile without a server URL must end on the error status"
        );
        assert!(
            sync_state.connecting_since.lock().is_none(),
            "connecting_since must be cleared once the restart failed"
        );
    });
}

#[gpui_kit::test]
fn test_sse_consumer_with_closed_channel_is_a_no_op(cx: &mut TestAppContext) {
    let (_fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        let tx = install_test_sse_channel(cx);
        drop(tx);
        Fulgur::spawn_sse_event_consumer("", cx);
    });
    visual_cx.run_until_parked();
    visual_cx.update(|_window, cx| {
        assert!(
            Fulgur::shared_state(cx)
                .primary_sync_state()
                .last_heartbeat
                .lock()
                .is_none(),
            "No events dispatched from closed channel"
        );
    });
}
