use super::error::SynchronizationStatus;
use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::sse::{
    InitialSyncStage, SSE_WORKER_JOIN_TIMEOUT, SseAgents, connect_sse_after_initial_sync,
};
use crate::fulgur::utils::crypto_helper::load_device_api_key_from_keychain;
use crate::fulgur::utils::worker::{Worker, WorkerHooks};
use parking_lot::Mutex;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Fetches shared files from each active profile's server and starts SSE
/// connections for real-time updates.
///
/// Profiles whose encryption keys could not be ensured at startup are skipped
/// and stay disconnected until they are reconnected.
///
/// ### Arguments
/// - `entity`: The Fulgur entity
/// - `cx`: The application context.
pub fn begin_synchronization(
    entity: &gpui_kit::Entity<crate::fulgur::Fulgur>,
    cx: &mut gpui_kit::App,
) {
    if !entity
        .read(cx)
        .settings
        .app_settings
        .synchronization_settings
        .is_synchronization_activated
    {
        return;
    }
    let shared = cx.global::<crate::fulgur::shared_state::SharedAppState>();
    if shared.sync_initialized.replace(true) {
        log::debug!("Sync already initialized by another window");
        return;
    }
    log::info!("Initializing sync system");
    let active_profiles: Vec<ServerProfile> = entity
        .read(cx)
        .settings
        .app_settings
        .synchronization_settings
        .profiles
        .iter()
        .filter(|p| p.is_active)
        .filter(|p| {
            let keys_failed = shared.startup_key_failures.contains(&p.id);
            if keys_failed {
                log::warn!(
                    "Profile '{}': encryption keys unavailable at startup, not connecting",
                    p.name
                );
            }
            !keys_failed
        })
        .cloned()
        .collect();
    let http_agent = Arc::clone(&shared.http_agent);
    let sse_http_agent = Arc::clone(&shared.sse_http_agent);
    for profile in active_profiles {
        crate::fulgur::Fulgur::spawn_sse_event_consumer(&profile.id, cx);
        let sync_state = cx
            .global::<crate::fulgur::shared_state::SharedAppState>()
            .sync_state_for(&profile.id);
        let (sse_tx, sse_worker_hooks) = {
            let mut sse = sync_state.sse.lock();
            let sse_tx = sse.sse_event_tx.clone();
            let worker = Worker::new(
                format!("fulgur-sse-{}", profile.name),
                SSE_WORKER_JOIN_TIMEOUT,
            );
            let hooks = worker.hooks();
            sse.worker = Some(worker);
            (sse_tx, Some(hooks))
        };
        let http_agent_clone = Arc::clone(&http_agent);
        let sse_http_agent_clone = Arc::clone(&sse_http_agent);
        thread::spawn(move || {
            run_profile_bootstrap(
                &profile,
                &sync_state,
                sse_tx,
                sse_worker_hooks,
                &http_agent_clone,
                &sse_http_agent_clone,
            );
        });
    }
}

/// Run the bootstrap sequence for a single profile in a background thread.
///
/// ### Arguments
/// - `profile`: The profile being bootstrapped.
/// - `sync_state`: Shared per-profile sync state.
/// - `sse_tx`: Optional SSE event sender; `None` skips the SSE step.
/// - `sse_worker_hooks`: Hooks of the `Worker` stored in the profile's `SseState`;
///   the spawned SSE thread polls its shutdown flag and attaches its handle.
/// - `http_agent`: Shared HTTP agent for short-lived REST calls.
/// - `sse_http_agent`: Dedicated long-timeout HTTP agent for the SSE stream.
fn run_profile_bootstrap(
    profile: &ServerProfile,
    sync_state: &Arc<SyncState>,
    sse_tx: Option<futures::channel::mpsc::UnboundedSender<crate::fulgur::sync::sse::SseEvent>>,
    sse_worker_hooks: Option<WorkerHooks>,
    http_agent: &Arc<ureq::Agent>,
    sse_http_agent: &Arc<ureq::Agent>,
) {
    // Small delay to ensure app initialization doesn't block
    thread::sleep(Duration::from_millis(100));
    let key = match load_device_api_key_from_keychain(&profile.id) {
        Ok(value) => value,
        Err(e) => {
            log::error!(
                "Profile '{}': failed to load device API key from keychain: {e}",
                profile.name
            );
            set_sync_server_connection_status(
                &sync_state.connection_status,
                SynchronizationStatus::Disconnected,
            );
            return;
        }
    };
    if profile.server_url.is_none() || profile.email.is_none() || key.is_none() {
        set_sync_server_connection_status(
            &sync_state.connection_status,
            SynchronizationStatus::Disconnected,
        );
        return;
    }
    let (Some(tx), Some(hooks)) = (sse_tx, sse_worker_hooks) else {
        log::warn!(
            "Profile '{}': SSE channels not available, not connecting",
            profile.name
        );
        set_sync_server_connection_status(
            &sync_state.connection_status,
            SynchronizationStatus::Disconnected,
        );
        return;
    };
    log::info!(
        "Profile '{}': starting the sync worker for real-time updates",
        profile.name
    );
    let agents = SseAgents {
        rest: Arc::clone(http_agent),
        stream: Arc::clone(sse_http_agent),
    };
    let initial_sync = InitialSyncStage {
        sync_state: Arc::clone(sync_state),
        first_attempt_tx: None,
    };
    if let Err(e) = connect_sse_after_initial_sync(profile, tx, &hooks, &agents, initial_sync) {
        log::error!("Profile '{}': failed to start SSE: {e}", profile.name);
        set_sync_server_connection_status(
            &sync_state.connection_status,
            SynchronizationStatus::from_error(&e),
        );
    }
}

/// Set the synchronization status of the sync server
///
/// ### Arguments
/// - `sync_server_connection_status`: The synchronization status of the sync server
/// - `status`: The new synchronization status
pub fn set_sync_server_connection_status(
    sync_server_connection_status: &Arc<Mutex<SynchronizationStatus>>,
    new_status: SynchronizationStatus,
) {
    let mut status = sync_server_connection_status.lock();
    if *status != new_status {
        log::debug!("Sync status {:?} -> {new_status:?}", *status);
    }
    *status = new_status;
}
