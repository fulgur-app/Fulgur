use super::begin::{InitialSyncOutcome, queue_pending_shares};
use super::error::SynchronizationStatus;
use super::limits::store_server_max_file_size;
use super::version::{
    FULGURANT_VERSION_WITHOUT_HEADER, RECOMMENDED_FULGURANT_VERSION, VersionCompatibility,
    compare_required_version,
};
use crate::fulgur::i18n::ts;
use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::{AppNotification, SyncState};
use crate::fulgur::sync::share::rejected_share_notification;
use crate::fulgur::sync::sse::{
    InitialSyncStage, SSE_WORKER_JOIN_TIMEOUT, SseAgents, connect_sse_after_initial_sync,
};
use crate::fulgur::utils::crypto_helper::load_device_api_key_from_keychain;
use crate::fulgur::utils::worker::{Worker, WorkerHooks};
use gpui_kit::component::notification::NotificationType;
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

/// Store everything a successful initial synchronization produced into the
/// profile's sync state and build the version notifications it warrants.
///
/// ### Arguments
/// - `sync_state`: The profile's shared sync state, updated in place.
/// - `profile_name`: Profile name used in the notification text.
/// - `outcome`: The successful initial synchronization outcome.
///
/// ### Returns
/// - `(String, Vec<AppNotification>)`: The device name the
///   server registered for this device, and zero to two version notifications.
#[must_use]
pub fn apply_initial_sync_outcome(
    sync_state: &SyncState,
    profile_name: &str,
    outcome: InitialSyncOutcome,
) -> (String, Vec<AppNotification>) {
    let InitialSyncOutcome {
        begin,
        min_fulgur_version,
        fulgurant_version,
    } = outcome;
    store_server_max_file_size(&sync_state.max_file_size_bytes, begin.max_file_size_bytes);
    *sync_state.device_name.lock() = Some(begin.device_name.clone());
    queue_pending_shares(&sync_state.pending_shared_files, begin.shares);
    for error in &begin.rejected_shares {
        sync_state.notify(rejected_share_notification(profile_name, error));
    }
    let notifications = record_versions_and_build_notifications(
        &sync_state.server_min_fulgur_version,
        &sync_state.server_version,
        profile_name,
        min_fulgur_version,
        fulgurant_version,
    );
    (begin.device_name, notifications)
}

/// Record both versions advertised by a begin response and build an update
/// notification for each direction whose gap requires one.
///
/// ### Arguments
/// - `server_min_fulgur_slot`: Per-profile storage for the server's `min_fulgur_version`.
/// - `server_version_slot`: Per-profile storage for the connected Fulgurant version.
/// - `profile_name`: Profile name used in the notification text.
/// - `min_fulgur_version`: The minimum Fulgur version advertised by the server, if any.
/// - `fulgurant_version`: The Fulgurant version advertised by the server, if any.
///
/// ### Returns
/// - `Vec<AppNotification>`: Zero, one, or two update notifications.
fn record_versions_and_build_notifications(
    server_min_fulgur_slot: &Arc<Mutex<Option<String>>>,
    server_version_slot: &Arc<Mutex<Option<String>>>,
    profile_name: &str,
    min_fulgur_version: Option<String>,
    fulgurant_version: Option<String>,
) -> Vec<AppNotification> {
    let mut notifications = Vec::new();
    if let Some(notification) =
        record_server_min_fulgur_version(server_min_fulgur_slot, profile_name, min_fulgur_version)
    {
        notifications.push(notification);
    }
    if let Some(notification) =
        record_fulgurant_version(server_version_slot, profile_name, fulgurant_version)
    {
        notifications.push(notification);
    }
    notifications
}

/// Store the server's advertised minimum Fulgur version and decide whether the
/// running Fulgur is too old to keep up with it.
///
/// ### Arguments
/// - `slot`: Per-profile storage for the server's advertised `min_fulgur_version`.
/// - `profile_name`: Profile name used in the notification text.
/// - `min_fulgur_version`: The minimum Fulgur version advertised by the server, if any.
///
/// ### Returns
/// - `Some(AppNotification)`: An "update Fulgur" notification.
/// - `None`: The running Fulgur is recent enough, or the server advertised no version.
pub fn record_server_min_fulgur_version(
    slot: &Arc<Mutex<Option<String>>>,
    profile_name: &str,
    min_fulgur_version: Option<String>,
) -> Option<AppNotification> {
    slot.lock().clone_from(&min_fulgur_version);
    let required = min_fulgur_version?;
    let current = env!("CARGO_PKG_VERSION");
    if compare_required_version(current, &required) == VersionCompatibility::UpdateRequired {
        Some(AppNotification::background(
            NotificationType::Warning,
            ts!(
                "notification.sync.fulgur_too_old",
                name = profile_name,
                required = required,
                current = current
            ),
        ))
    } else {
        None
    }
}

/// Store the connected Fulgurant version and decide whether it is too old for
/// the version of Fulgurant this Fulgur build is best paired with.
///
/// ### Arguments
/// - `slot`: Per-profile storage for the connected Fulgurant version (`server_version`).
/// - `profile_name`: Profile name used in the notification text.
/// - `fulgurant_version`: The Fulgurant version advertised by the server, if any.
///
/// ### Returns
/// - `Some(AppNotification)`: An "update Fulgurant" notification.
/// - `None`: The connected Fulgurant is recent enough.
pub fn record_fulgurant_version(
    slot: &Arc<Mutex<Option<String>>>,
    profile_name: &str,
    fulgurant_version: Option<String>,
) -> Option<AppNotification> {
    record_fulgurant_version_against(
        slot,
        profile_name,
        fulgurant_version,
        RECOMMENDED_FULGURANT_VERSION,
    )
}

/// Store the connected Fulgurant version and judge it against an explicit
/// recommended version, so tests do not depend on the value of
/// `RECOMMENDED_FULGURANT_VERSION`.
///
/// ### Arguments
/// - `slot`: Per-profile storage for the connected Fulgurant version (`server_version`).
/// - `profile_name`: Profile name used in the notification text.
/// - `fulgurant_version`: The Fulgurant version advertised by the server, if any.
/// - `recommended`: The Fulgurant version this Fulgur build is best paired with.
///
/// ### Returns
/// - `Some(AppNotification)`: An "update Fulgurant" notification.
/// - `None`: The connected Fulgurant is recent enough.
fn record_fulgurant_version_against(
    slot: &Arc<Mutex<Option<String>>>,
    profile_name: &str,
    fulgurant_version: Option<String>,
    recommended: &str,
) -> Option<AppNotification> {
    let effective = fulgurant_version
        .as_deref()
        .unwrap_or(FULGURANT_VERSION_WITHOUT_HEADER);
    let notification = if compare_required_version(effective, recommended)
        == VersionCompatibility::UpdateRequired
    {
        Some(AppNotification::background(
            NotificationType::Warning,
            ts!(
                "notification.sync.fulgurant_too_old",
                name = profile_name,
                recommended = recommended,
                current = effective
            ),
        ))
    } else {
        None
    };
    *slot.lock() = fulgurant_version;
    notification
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fulgur::shared_state::NotificationOrigin;

    const PROFILE: &str = "Work";
    const CURRENT_FULGUR: &str = env!("CARGO_PKG_VERSION");
    /// Fixed recommended version for the gap tests: shifting the real
    /// `RECOMMENDED_FULGURANT_VERSION` down fails once its minor is below 3.
    const TEST_RECOMMENDED_FULGURANT: &str = "1.4.0";
    /// Oldest possible version, an update is required against any realistic
    /// recommended version (always at least the 0.8 supported minimum).
    const OLDEST_FULGURANT: &str = "0.0.0";

    fn slot(value: Option<&str>) -> Arc<Mutex<Option<String>>> {
        Arc::new(Mutex::new(value.map(str::to_string)))
    }

    fn stored(slot: &Arc<Mutex<Option<String>>>) -> Option<String> {
        slot.lock().clone()
    }

    fn shift_minor(version: &str, delta: i64) -> String {
        let parsed = semver::Version::parse(version).expect("test base version is valid semver");
        let minor = parsed
            .minor
            .checked_add_signed(delta)
            .expect("test base version has room for the minor shift");
        format!("{}.{minor}.0", parsed.major)
    }

    fn assert_background_warning(notification: &AppNotification, expected_fragments: &[&str]) {
        assert!(matches!(
            notification.notification_type,
            NotificationType::Warning
        ));
        assert_eq!(notification.origin, NotificationOrigin::Background);
        for fragment in expected_fragments {
            assert!(
                notification.message.contains(fragment),
                "message {:?} should contain {fragment:?}",
                notification.message
            );
        }
    }

    #[test]
    fn min_fulgur_absent_clears_the_slot_without_notifying() {
        let slot = slot(Some("0.1.0"));
        assert!(record_server_min_fulgur_version(&slot, PROFILE, None).is_none());
        assert_eq!(stored(&slot), None);
    }

    #[test]
    fn min_fulgur_equal_to_current_is_stored_without_notifying() {
        let slot = slot(None);
        let notification =
            record_server_min_fulgur_version(&slot, PROFILE, Some(CURRENT_FULGUR.to_string()));
        assert!(notification.is_none());
        assert_eq!(stored(&slot).as_deref(), Some(CURRENT_FULGUR));
    }

    #[test]
    fn min_fulgur_within_the_recommended_gap_does_not_notify() {
        let required = shift_minor(CURRENT_FULGUR, 1);
        let slot = slot(None);
        let notification = record_server_min_fulgur_version(&slot, PROFILE, Some(required.clone()));
        assert!(notification.is_none());
        assert_eq!(stored(&slot), Some(required));
    }

    #[test]
    fn min_fulgur_three_minors_ahead_requires_a_fulgur_update() {
        let required = shift_minor(CURRENT_FULGUR, 3);
        let slot = slot(None);
        let notification = record_server_min_fulgur_version(&slot, PROFILE, Some(required.clone()))
            .expect("a required update notifies");
        assert_background_warning(
            &notification,
            &[
                PROFILE,
                &format!("v{required}"),
                &format!("v{CURRENT_FULGUR}"),
                "update Fulgur",
            ],
        );
        assert_eq!(stored(&slot), Some(required));
    }

    #[test]
    fn fulgurant_at_or_above_recommended_does_not_notify() {
        for version in [
            RECOMMENDED_FULGURANT_VERSION.to_string(),
            shift_minor(RECOMMENDED_FULGURANT_VERSION, 1),
        ] {
            let slot = slot(None);
            assert!(record_fulgurant_version(&slot, PROFILE, Some(version.clone())).is_none());
            assert_eq!(stored(&slot), Some(version));
        }
    }

    #[test]
    fn fulgurant_within_the_recommended_gap_does_not_notify() {
        let version = shift_minor(TEST_RECOMMENDED_FULGURANT, -1);
        let slot = slot(None);
        let notification = record_fulgurant_version_against(
            &slot,
            PROFILE,
            Some(version.clone()),
            TEST_RECOMMENDED_FULGURANT,
        );
        assert!(notification.is_none());
        assert_eq!(stored(&slot), Some(version));
    }

    #[test]
    fn fulgurant_three_minors_behind_requires_a_fulgurant_update() {
        let version = shift_minor(TEST_RECOMMENDED_FULGURANT, -3);
        let slot = slot(None);
        let notification = record_fulgurant_version_against(
            &slot,
            PROFILE,
            Some(version.clone()),
            TEST_RECOMMENDED_FULGURANT,
        )
        .expect("a required update notifies");
        assert_background_warning(
            &notification,
            &[
                PROFILE,
                &format!("v{TEST_RECOMMENDED_FULGURANT}"),
                &format!("v{version}"),
                "update Fulgurant",
            ],
        );
        assert_eq!(stored(&slot), Some(version));
    }

    #[test]
    fn fulgurant_without_header_is_judged_as_the_assumed_version_but_stored_as_absent() {
        let slot = slot(Some("0.8.0"));
        let notification = record_fulgurant_version(&slot, PROFILE, None);
        let expects_notification = compare_required_version(
            FULGURANT_VERSION_WITHOUT_HEADER,
            RECOMMENDED_FULGURANT_VERSION,
        ) == VersionCompatibility::UpdateRequired;
        assert_eq!(notification.is_some(), expects_notification);
        if let Some(notification) = notification {
            assert_background_warning(
                &notification,
                &[&format!("v{FULGURANT_VERSION_WITHOUT_HEADER}")],
            );
        }
        assert_eq!(stored(&slot), None);
    }

    #[test]
    fn both_required_updates_produce_fulgur_then_fulgurant_notifications() {
        let min_fulgur_slot = slot(None);
        let server_version_slot = slot(None);
        let notifications = record_versions_and_build_notifications(
            &min_fulgur_slot,
            &server_version_slot,
            PROFILE,
            Some(shift_minor(CURRENT_FULGUR, 3)),
            Some(OLDEST_FULGURANT.to_string()),
        );
        assert_eq!(notifications.len(), 2);
        assert_background_warning(&notifications[0], &["update Fulgur."]);
        assert_background_warning(&notifications[1], &["update Fulgurant."]);
        assert!(stored(&min_fulgur_slot).is_some());
        assert!(stored(&server_version_slot).is_some());
    }

    #[test]
    fn compatible_versions_produce_no_notifications() {
        let notifications = record_versions_and_build_notifications(
            &slot(None),
            &slot(None),
            PROFILE,
            Some(CURRENT_FULGUR.to_string()),
            Some(RECOMMENDED_FULGURANT_VERSION.to_string()),
        );
        assert!(notifications.is_empty());
    }
}
