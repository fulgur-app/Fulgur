use super::{state::StatusBar, widgets::SyncButtonState};
use crate::fulgur::{
    Fulgur, settings::ServerProfile, sync::synchronization::SynchronizationStatus,
};
use gpui_kit::{App, SharedString};
use std::time::{Duration, Instant};

/// Delay before showing the connecting spinner (to avoid flickering on fast connections)
const CONNECTING_SPINNER_DELAY: Duration = Duration::from_millis(500);

impl StatusBar {
    /// Aggregate sync button state across all active profiles.
    ///
    /// Priority order: Connected beats Connecting beats Disconnected. The spinner is
    /// shown once the earliest connecting-since timestamp has exceeded
    /// `CONNECTING_SPINNER_DELAY`.
    ///
    /// ### Arguments
    /// - `profiles`: The configured server profiles to aggregate over
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `(SyncButtonState, bool)`: The aggregated state and whether to show the spinner.
    pub(super) fn sync_button_state(
        profiles: &[ServerProfile],
        cx: &App,
    ) -> (SyncButtonState, bool) {
        let shared = Fulgur::shared_state(cx);
        let sync_states = shared.sync_states.borrow();

        let mut any_connected = false;
        let mut any_connecting = false;
        let mut earliest_connecting_since: Option<Instant> = None;

        for profile in profiles.iter().filter(|p| p.is_active) {
            let Some(state) = sync_states.get(&profile.id) else {
                continue;
            };
            match *state.connection_status.lock() {
                SynchronizationStatus::Connected => any_connected = true,
                SynchronizationStatus::Connecting => {
                    any_connecting = true;
                    if let Some(since) = *state.connecting_since.lock() {
                        earliest_connecting_since = Some(match earliest_connecting_since {
                            None => since,
                            Some(existing) if since < existing => since,
                            Some(existing) => existing,
                        });
                    }
                }
                _ => {}
            }
        }

        if any_connected {
            (SyncButtonState::Connected, false)
        } else if any_connecting {
            let show = earliest_connecting_since
                .is_some_and(|since| since.elapsed() >= CONNECTING_SPINNER_DELAY);
            (SyncButtonState::Connecting, show)
        } else {
            (SyncButtonState::Disconnected, false)
        }
    }

    /// Collect per-profile tooltip data for all active profiles.
    ///
    /// ### Arguments
    /// - `profiles`: The configured server profiles to collect tooltip data for
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<(String, SharedString)>`: Profile name and its status label, in the
    ///   active language
    pub(super) fn sync_profiles_tooltip_data(
        profiles: &[ServerProfile],
        cx: &App,
    ) -> Vec<(String, SharedString)> {
        let shared = Fulgur::shared_state(cx);
        let sync_states = shared.sync_states.borrow();

        profiles
            .iter()
            .filter(|p| p.is_active)
            .map(|profile| {
                let state = sync_states.get(&profile.id);
                let label = state.map_or_else(
                    || SynchronizationStatus::NotActivated.label(),
                    |s| s.connection_status.lock().label(),
                );
                let device_name = state.and_then(|s| s.device_name.lock().clone());
                let name = match device_name {
                    Some(device) if !device.is_empty() => {
                        format!("{} @ {}", device, profile.name)
                    }
                    _ => profile.name.clone(),
                };
                (name, label)
            })
            .collect()
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::{Fulgur, StatusBar, SyncButtonState};
    use crate::fulgur::{
        WindowInit,
        settings::{ServerProfile, Settings},
        shared_state::SharedAppState,
        sync::synchronization::SynchronizationStatus,
        window_manager::WindowManager,
    };
    use crate::test_support::open_test_window_with;
    use gpui_kit::{
        AppContext, Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext,
        Window, WindowOptions, div,
    };
    use parking_lot::Mutex;
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    struct EmptyView;

    impl Render for EmptyView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    /// Set up a `Fulgur` instance with one active sync profile seeded into settings.
    ///
    /// Returns the entity, the visual context, and the profile id so tests can
    /// address the correct per-profile `SyncState` via `sync_state_for`.
    fn setup_fulgur_with_active_profile(
        cx: &mut TestAppContext,
    ) -> (Entity<Fulgur>, VisualTestContext, String) {
        let mut profile = ServerProfile::new("Test");
        profile.is_active = true;
        let profile_id = profile.id.clone();

        cx.update(|cx| {
            crate::test_support::init_test_app(cx);
            let mut settings = Settings::new();
            settings.editor_settings.watch_files = false;
            settings
                .app_settings
                .synchronization_settings
                .is_synchronization_activated = true;
            settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile);
            let pending_files = Arc::new(Mutex::new(Vec::new()));
            cx.set_global(SharedAppState::new(settings, pending_files, None, None));
            cx.set_global(WindowManager::new());
        });

        let (window, fulgur) = open_test_window_with(cx, WindowOptions::default(), |window, cx| {
            let window_id = window.window_handle().window_id();
            let fulgur = Fulgur::new(window, cx, window_id, WindowInit::Empty);
            (cx.new(|_| EmptyView), fulgur)
        });

        let visual_cx = VisualTestContext::from_window(window.into(), cx);
        visual_cx.run_until_parked();
        (fulgur, visual_cx, profile_id)
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_connected(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::Connected;
                *state.connecting_since.lock() = None;

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(state, SyncButtonState::Connected);
                assert!(!show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_connecting_with_elapsed_delay(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::Connecting;
                *state.connecting_since.lock() = Some(
                    Instant::now()
                        .checked_sub(Duration::from_millis(600))
                        .unwrap(),
                );

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Connecting);
                assert!(show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_connecting_before_delay(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::Connecting;
                *state.connecting_since.lock() = Some(
                    Instant::now()
                        .checked_sub(Duration::from_millis(100))
                        .unwrap(),
                );

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Connecting);
                assert!(!show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_non_connected_maps_to_disconnected(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::AuthenticationFailed;
                *state.connecting_since.lock() =
                    Some(Instant::now().checked_sub(Duration::from_secs(2)).unwrap());

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Disconnected);
                assert!(!show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_aggregates_connected_wins_over_connecting(cx: &mut TestAppContext) {
        let mut profile_a = ServerProfile::new("Server A");
        profile_a.is_active = true;
        let id_a = profile_a.id.clone();
        let mut profile_b = ServerProfile::new("Server B");
        profile_b.is_active = true;
        let id_b = profile_b.id.clone();

        cx.update(|cx| {
            crate::test_support::init_test_app(cx);
            let mut settings = Settings::new();
            settings.editor_settings.watch_files = false;
            settings
                .app_settings
                .synchronization_settings
                .is_synchronization_activated = true;
            settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile_a);
            settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile_b);
            let pending_files = Arc::new(Mutex::new(Vec::new()));
            cx.set_global(SharedAppState::new(settings, pending_files, None, None));
            cx.set_global(WindowManager::new());
        });

        let (window, fulgur) = open_test_window_with(cx, WindowOptions::default(), |window, cx| {
            let window_id = window.window_handle().window_id();
            let fulgur = Fulgur::new(window, cx, window_id, WindowInit::Empty);
            (cx.new(|_| EmptyView), fulgur)
        });

        let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
        visual_cx.run_until_parked();

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let shared = Fulgur::shared_state(cx);
                *shared.sync_state_for(&id_a).connection_status.lock() =
                    SynchronizationStatus::Connected;
                *shared.sync_state_for(&id_b).connection_status.lock() =
                    SynchronizationStatus::Connecting;

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, _) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Connected);
            });
        });
    }
}
