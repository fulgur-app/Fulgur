use super::{AppNotification, SharedAppState, SyncState};
use crate::fulgur::i18n::ts;
use crate::fulgur::settings::ProfileId;
use crate::fulgur::state::{DeviceKeyPins, RemoteHistory, StateDb, UnacknowledgedShares};
use crate::fulgur::sync::share::ShareAckLedger;
use crate::fulgur::utils::crypto_helper::{ProfileKeyFailure, describe_key_failures};
use crate::fulgur::{
    settings::Settings, settings::Themes, sync::synchronization::SynchronizationStatus,
};
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::component::notification::NotificationType;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Outcome of the encryption key check run when the app starts.
#[derive(Debug, Default)]
pub(super) struct StartupKeyCheck {
    /// Active profiles whose keypair could not be ensured.
    pub(super) failed_profiles: HashSet<ProfileId>,
    /// User-facing description of what failed, `None` when every check passed.
    pub(super) error: Option<String>,
}

impl SharedAppState {
    /// Read the remote URL history persisted in the session-state database.
    ///
    /// ### Arguments
    /// - `state_db`: The session-state database, `None` when none could be opened
    ///
    /// ### Returns
    /// - `RemoteHistory`: The persisted history, empty when there is no database
    ///   or when it cannot be read
    pub(super) fn load_remote_history(state_db: Option<&StateDb>) -> RemoteHistory {
        let Some(state_db) = state_db else {
            return RemoteHistory::default();
        };
        state_db.load_remote_history().unwrap_or_else(|e| {
            log::error!("Failed to load the remote URL history: {e}");
            RemoteHistory::default()
        })
    }

    /// Read the share recipient public keys pinned in the session-state database.
    ///
    /// ### Arguments
    /// - `state_db`: The session-state database, `None` when none could be opened
    ///
    /// ### Returns
    /// - `DeviceKeyPins`: The persisted pins, empty when there is no database or
    ///   when they cannot be read, so every device is pinned again on next sight
    pub(super) fn load_device_key_pins(state_db: Option<&StateDb>) -> DeviceKeyPins {
        let Some(state_db) = state_db else {
            return DeviceKeyPins::default();
        };
        state_db.load_device_key_pins().unwrap_or_else(|e| {
            log::error!("Failed to load the pinned device keys: {e}");
            DeviceKeyPins::default()
        })
    }

    /// Read the shares whose download acknowledgement failed in an earlier session.
    ///
    /// ### Arguments
    /// - `state_db`: The session-state database, `None` when none could be opened
    ///
    /// ### Returns
    /// - `UnacknowledgedShares`: The persisted shares, empty when there is no
    ///   database or when they cannot be read, in which case the server may
    ///   deliver them once more
    pub(super) fn load_unacknowledged_shares(state_db: Option<&StateDb>) -> UnacknowledgedShares {
        let Some(state_db) = state_db else {
            return UnacknowledgedShares::default();
        };
        state_db.load_unacknowledged_shares().unwrap_or_else(|e| {
            log::error!("Failed to load the unacknowledged shares: {e}");
            UnacknowledgedShares::default()
        })
    }

    /// Ensure the active profiles have encryption keys before synchronization starts.
    ///
    /// ### Arguments
    /// - `settings`: Application settings; active profiles whose public key had to
    ///   be generated or recovered are updated in place
    /// - `check_keys`: Ensures the active profiles have keypairs, called only
    ///   when synchronization is activated
    ///
    /// ### Returns
    /// - `StartupKeyCheck`: The profiles whose keys failed and the message to show the user
    pub(super) fn check_startup_keys(
        settings: &mut Settings,
        check_keys: impl FnOnce(&mut Settings) -> anyhow::Result<Vec<ProfileKeyFailure>>,
    ) -> StartupKeyCheck {
        if !settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated
        {
            return StartupKeyCheck::default();
        }
        match check_keys(settings) {
            Ok(failures) if failures.is_empty() => StartupKeyCheck::default(),
            Ok(failures) => StartupKeyCheck {
                error: Some(describe_key_failures(&failures)),
                failed_profiles: failures
                    .into_iter()
                    .map(|failure| failure.profile_id)
                    .collect(),
            },
            Err(e) => {
                log::error!("Failed to save the generated encryption keys: {e}");
                StartupKeyCheck {
                    failed_profiles: HashSet::new(),
                    error: Some(ts!("notification.sync.key_save_failed", error = e).to_string()),
                }
            }
        }
    }

    /// Load themes from disk, logging the failure when they cannot be loaded
    ///
    /// ### Returns
    /// - `Some(Themes)`: The loaded themes
    /// - `None`: If themes cannot be loaded
    pub(super) fn load_themes() -> Option<Themes> {
        Themes::load()
            .inspect_err(|e| log::error!("Failed to load themes: {e}"))
            .ok()
    }

    /// Determine the initial synchronization status based on settings
    ///
    /// ### Arguments
    /// - `settings`: The application settings
    ///
    /// ### Returns
    /// - `SynchronizationStatus`: Connecting if sync is activated, `NotActivated` otherwise
    pub(super) fn determine_initial_sync_status(settings: &Settings) -> SynchronizationStatus {
        if settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated
        {
            SynchronizationStatus::Connecting
        } else {
            SynchronizationStatus::NotActivated
        }
    }

    /// Queue the startup key-check error, if any, as a single app-wide notification.
    ///
    /// ### Arguments
    /// - `error`: The user-facing key-check error, `None` when every check passed.
    /// - `notification_tx`: The app-wide notification sender.
    pub(super) fn queue_startup_key_error(
        error: Option<&str>,
        notification_tx: &UnboundedSender<AppNotification>,
    ) {
        let Some(message) = error else {
            return;
        };
        let notification = AppNotification::background(NotificationType::Error, message.to_owned());
        if notification_tx.unbounded_send(notification).is_err() {
            log::warn!("Notification channel closed, dropping startup key error");
        }
    }

    /// Build the initial per-profile `SyncState` map from settings.
    ///
    /// ### Arguments
    /// - `settings`: The application settings.
    /// - `default_status`: The status assigned to profiles flagged as active
    ///   when the master switch is on; ignored otherwise.
    /// - `key_failures`: Active profiles whose encryption keys could not be
    ///   ensured, seeded as disconnected instead of `default_status`.
    /// - `notification_tx`: The app-wide notification sender cloned into each state.
    /// - `ack_ledger`: The app-wide record of unacknowledged shares shared by each state.
    ///
    /// ### Returns
    /// - `HashMap<ProfileId, Arc<SyncState>>`: Map keyed by profile id.
    pub(super) fn seed_sync_states(
        settings: &Settings,
        default_status: SynchronizationStatus,
        key_failures: &HashSet<ProfileId>,
        notification_tx: &UnboundedSender<AppNotification>,
        ack_ledger: &Arc<ShareAckLedger>,
    ) -> HashMap<ProfileId, Arc<SyncState>> {
        let master_on = settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated;
        settings
            .app_settings
            .synchronization_settings
            .profiles
            .iter()
            .map(|profile| {
                let status = if !master_on || !profile.is_active {
                    SynchronizationStatus::NotActivated
                } else if key_failures.contains(&profile.id) {
                    SynchronizationStatus::Disconnected
                } else {
                    default_status
                };
                (
                    profile.id.clone(),
                    Arc::new(SyncState::new(
                        status,
                        notification_tx.clone(),
                        Arc::clone(ack_ledger),
                    )),
                )
            })
            .collect()
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::*;
    use crate::fulgur::settings::ServerProfile;
    use crate::fulgur::shared_state::NotificationOrigin;
    use futures::channel::mpsc::unbounded;

    /// Build settings whose synchronization master switch has the given value.
    ///
    /// ### Arguments
    /// - `sync_activated`: The value of the synchronization master switch.
    ///
    /// ### Returns
    /// - `Settings`: Default settings with the master switch set.
    fn settings_with_sync(sync_activated: bool) -> Settings {
        let mut settings = Settings::new();
        settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated = sync_activated;
        settings
    }

    /// Build a key failure report for a profile.
    ///
    /// ### Arguments
    /// - `profile`: The profile whose keys failed.
    /// - `error`: The error text to carry.
    ///
    /// ### Returns
    /// - `ProfileKeyFailure`: The failure report.
    fn key_failure(profile: &ServerProfile, error: &str) -> ProfileKeyFailure {
        ProfileKeyFailure {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            error: anyhow::anyhow!(error.to_string()),
        }
    }

    /// Read the master switch of the given settings.
    ///
    /// ### Arguments
    /// - `settings`: The settings to read.
    ///
    /// ### Returns
    /// - `bool`: The value of the synchronization master switch.
    fn master_switch(settings: &Settings) -> bool {
        settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated
    }

    #[test]
    fn test_check_startup_keys_skips_key_check_when_sync_is_off() {
        let mut settings = settings_with_sync(false);
        let key_check = SharedAppState::check_startup_keys(&mut settings, |_| {
            panic!("the key check must not run while synchronization is off")
        });
        assert!(key_check.error.is_none());
        assert!(key_check.failed_profiles.is_empty());
        assert!(!master_switch(&settings));
    }

    #[test]
    fn test_check_startup_keys_reports_nothing_when_keys_are_valid() {
        let mut settings = settings_with_sync(true);
        let key_check = SharedAppState::check_startup_keys(&mut settings, |_| Ok(Vec::new()));
        assert!(key_check.error.is_none());
        assert!(key_check.failed_profiles.is_empty());
        assert!(master_switch(&settings));
    }

    #[test]
    fn test_check_startup_keys_keeps_sync_on_and_reports_failing_profiles() {
        let mut settings = settings_with_sync(true);
        let locked = ServerProfile::new("Locked");
        let healthy = ServerProfile::new("Healthy");
        settings.app_settings.synchronization_settings.profiles =
            vec![locked.clone(), healthy.clone()];

        let key_check = SharedAppState::check_startup_keys(&mut settings, |_| {
            Ok(vec![key_failure(&locked, "keychain locked")])
        });

        assert!(
            master_switch(&settings),
            "a key failure must never switch synchronization off, or the next save persists it"
        );
        assert_eq!(
            key_check.failed_profiles,
            HashSet::from([locked.id.clone()])
        );
        let message = key_check
            .error
            .expect("a key failure must produce a user-facing message");
        assert!(
            message.contains("Locked: keychain locked"),
            "the message must name the profile and carry the underlying error: {message}"
        );
        assert!(!message.contains("Healthy"));
    }

    #[test]
    fn test_check_startup_keys_reports_save_failure_without_skipping_profiles() {
        let mut settings = settings_with_sync(true);
        let key_check = SharedAppState::check_startup_keys(&mut settings, |_| {
            Err(anyhow::anyhow!("disk full"))
        });
        assert!(master_switch(&settings));
        assert!(
            key_check.failed_profiles.is_empty(),
            "the keys exist in the keychain, only their persistence failed"
        );
        let message = key_check.error.expect("a save failure must be reported");
        assert!(message.contains("disk full"));
    }

    #[test]
    fn test_seed_sync_states_leaves_key_failures_disconnected() {
        let mut settings = settings_with_sync(true);
        let mut locked = ServerProfile::new("Locked");
        locked.is_active = true;
        let mut healthy = ServerProfile::new("Healthy");
        healthy.is_active = true;
        settings.app_settings.synchronization_settings.profiles =
            vec![locked.clone(), healthy.clone()];
        let (notification_tx, _notification_rx) = unbounded();

        let sync_states = SharedAppState::seed_sync_states(
            &settings,
            SynchronizationStatus::Connecting,
            &HashSet::from([locked.id.clone()]),
            &notification_tx,
            &Arc::new(ShareAckLedger::default()),
        );

        assert_eq!(
            *sync_states[&locked.id].connection_status.lock(),
            SynchronizationStatus::Disconnected
        );
        assert_eq!(
            *sync_states[&healthy.id].connection_status.lock(),
            SynchronizationStatus::Connecting
        );
    }

    #[test]
    fn test_queue_startup_key_error_sends_one_background_error() {
        let (notification_tx, mut notification_rx) = unbounded();

        SharedAppState::queue_startup_key_error(Some("keychain locked"), &notification_tx);

        let notification = notification_rx
            .try_recv()
            .expect("a key-check error must be queued");
        assert_eq!(notification.message.as_ref(), "keychain locked");
        assert!(matches!(
            notification.notification_type,
            NotificationType::Error
        ));
        assert_eq!(notification.origin, NotificationOrigin::Background);
        assert!(
            notification_rx.try_recv().is_err(),
            "the error must be queued exactly once"
        );
    }

    #[test]
    fn test_queue_startup_key_error_sends_nothing_without_error() {
        let (notification_tx, mut notification_rx) = unbounded();

        SharedAppState::queue_startup_key_error(None, &notification_tx);

        assert!(notification_rx.try_recv().is_err());
    }
}
