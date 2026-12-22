use crate::fulgur::Fulgur;
use crate::fulgur::settings::ProfileId;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::state::SaveReceipt;
use crate::fulgur::sync::share;
use crate::fulgur::ui::tabs::editor_tab;
use crate::fulgur::ui::tabs::tab::Tab;
use crate::fulgur::window_manager::WindowManager;
use gpui_kit::{App, Context, Global, Task, Window};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// The timer of each profile whose pending shares all wait out a retry backoff.
///
/// Kept apart from `SharedAppState` because every window observes that global,
/// and a timer is re-armed after every decryption pass.
#[derive(Default)]
struct ShareRetryTimers {
    pending: HashMap<ProfileId, Task<()>>,
}

impl Global for ShareRetryTimers {}

/// Shares just opened in tabs, still owed an acknowledgement.
struct OpenedShares {
    ids: Vec<String>,
    /// Answered once the session including the new tabs is on disk.
    session_saved: SaveReceipt,
}

impl Fulgur {
    /// Run share delivery for every profile that has a sync state.
    ///
    /// Called once a window is mounted, so shares decrypted while no window
    /// was open are not left waiting for the next sync event.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn deliver_all_profile_shares(cx: &mut App) {
        let profile_ids: Vec<ProfileId> = Fulgur::shared_state(cx)
            .sync_states
            .borrow()
            .keys()
            .cloned()
            .collect();
        for profile_id in profile_ids {
            Self::deliver_profile_shares(&profile_id, cx);
        }
    }

    /// Move one profile's received shares forward, outside of any render pass.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares should be delivered
    /// - `cx`: The application context
    pub fn deliver_profile_shares(profile_id: &str, cx: &mut App) {
        let shared = Fulgur::shared_state(cx);
        let Some(profile) = shared
            .settings
            .app_settings
            .synchronization_settings
            .find_profile(profile_id)
            .filter(|profile| profile.is_active)
            .cloned()
        else {
            return;
        };
        let sync_state = shared.sync_state_for(profile_id);
        let http_agent = Arc::clone(&shared.http_agent);
        if let Some(opened) = Self::open_decrypted_shares_in_target_window(&sync_state, cx) {
            share::acknowledge_opened_shares(
                &profile,
                &sync_state,
                &http_agent,
                opened.ids,
                opened.session_saved,
            );
        }
        share::start_decryption_if_idle(&profile, &sync_state, &http_agent);
        Self::arm_share_retry_timer(profile_id, &sync_state, cx);
    }

    /// Open a profile's decrypted shares in the last focused window.
    ///
    /// When no window exists the shares stay queued: window creation runs the
    /// delivery again once the window is mounted.
    ///
    /// ### Arguments
    /// - `sync_state`: The profile's sync state holding the decrypted shares
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(OpenedShares)`: The shares now open in tabs
    /// - `None`: Nothing was waiting, or no window could open the shares
    fn open_decrypted_shares_in_target_window(
        sync_state: &SyncState,
        cx: &mut App,
    ) -> Option<OpenedShares> {
        if sync_state.pending_decrypted_files.lock().is_empty() {
            return None;
        }
        let Some((handle, fulgur)) = WindowManager::target_window(cx) else {
            log::debug!("No window yet for decrypted shares, keeping them queued");
            return None;
        };
        let pending = Arc::clone(&sync_state.pending_decrypted_files);
        handle
            .update(cx, |_, window, cx| {
                let decrypted = std::mem::take(&mut *pending.lock());
                fulgur.update(cx, |this, cx| {
                    this.open_decrypted_shares(decrypted, window, cx)
                })
            })
            .inspect_err(|e| {
                log::error!(
                    "Failed to open decrypted shares in window {:?}: {e}",
                    handle.window_id()
                );
            })
            .ok()
    }

    /// Open decrypted shares as new tabs, activating each one, then save the session.
    ///
    /// ### Arguments
    /// - `decrypted_files`: The shares to open, in arrival order
    /// - `window`: The window to create the tabs in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `OpenedShares`: The opened share ids and the receipt of the session save
    fn open_decrypted_shares(
        &mut self,
        decrypted_files: Vec<share::DecryptedShare>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> OpenedShares {
        let mut ids = Vec::with_capacity(decrypted_files.len());
        for decrypted in decrypted_files {
            let tab_id = self.allocate_tab_id();
            let mut new_tab = editor_tab::EditorTab::from_share(
                tab_id,
                &decrypted.content,
                &decrypted.file_name,
                decrypted.origin,
                window,
                cx,
                &self.settings.editor_settings,
            );
            if Self::shared_state(cx).read_only_session {
                new_tab.make_read_only(cx);
            }
            self.tabs.push(Tab::Editor(new_tab).into_entity(cx));
            self.activate_tab(tab_id, window, cx);
            log::info!("Opened shared file: {}", decrypted.file_name);
            ids.push(decrypted.id);
        }
        OpenedShares {
            ids,
            session_saved: self.save_state_with_receipt(cx, window),
        }
    }

    /// Wake share delivery when the earliest backed-off share becomes due.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the timer belongs to
    /// - `sync_state`: The profile's sync state holding the retry bookkeeping
    /// - `cx`: The application context
    fn arm_share_retry_timer(profile_id: &str, sync_state: &SyncState, cx: &mut App) {
        let now = Instant::now();
        let deadline = if sync_state.decrypt_in_flight.load(Ordering::Acquire) {
            None
        } else {
            share::earliest_retry_deadline(sync_state, now)
        };
        let Some(deadline) = deadline else {
            cx.default_global::<ShareRetryTimers>()
                .pending
                .remove(profile_id);
            return;
        };
        let delay = deadline.saturating_duration_since(now);
        let owner = profile_id.to_string();
        let timer = cx.spawn(async move |cx| {
            cx.background_executor().timer(delay).await;
            cx.update(|cx| {
                // Detach this timer's own handle before the delivery re-arms
                // the slot, so replacing it does not cancel the running task.
                if let Some(own) = cx
                    .default_global::<ShareRetryTimers>()
                    .pending
                    .remove(&owner)
                {
                    own.detach();
                }
                Self::deliver_profile_shares(&owner, cx);
            });
        });
        cx.default_global::<ShareRetryTimers>()
            .pending
            .insert(profile_id.to_string(), timer);
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::ShareRetryTimers;
    use crate::fulgur::state::{WindowsState, db::STATE_DB_FILE_NAME};
    use crate::fulgur::{
        Fulgur,
        settings::ServerProfile,
        shared_state::SharedAppState,
        sync::share::{DecryptedShare, ShareOrigin, ShareRetryState},
        window_manager::WindowManager,
    };
    use crate::test_support::{launch_session, open_window_with_fulgur, setup_test_globals};
    use fulgur_common::api::shares::SharedFileResponse;
    use gpui_kit::{App, BorrowAppContext, Entity, TestAppContext, WindowId};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Backoff given to the deferred share in the retry timer tests.
    const RETRY_BACKOFF: Duration = Duration::from_secs(30);

    /// Install the test globals with one active sync profile.
    ///
    /// ### Arguments
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `String`: The id of the active profile
    fn setup_with_active_profile(cx: &mut TestAppContext) -> String {
        setup_test_globals(cx);
        add_active_profile(cx)
    }

    /// Add an active sync profile, without a server, to the installed settings.
    ///
    /// ### Arguments
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `String`: The id of the active profile
    fn add_active_profile(cx: &mut TestAppContext) -> String {
        let mut profile = ServerProfile::new("Test server");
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
        profile_id
    }

    /// Open a Fulgur window and register it with the `WindowManager`, focused.
    ///
    /// ### Arguments
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `(WindowId, Entity<Fulgur>)`: The registered window and its Fulgur entity
    fn open_registered_window(cx: &mut TestAppContext) -> (WindowId, Entity<Fulgur>) {
        let (window_id, fulgur) = open_window_with_fulgur(cx);
        cx.update(|cx| {
            cx.update_global::<WindowManager, _>(|manager, _| {
                manager.register(window_id, fulgur.downgrade());
            });
        });
        (window_id, fulgur)
    }

    /// Queue a share as if a decryption pass had just decoded it.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the share was received on
    /// - `file_name`: The name of the shared file
    /// - `cx`: The test application context
    fn queue_decrypted_share(profile_id: &str, file_name: &str, cx: &mut TestAppContext) {
        cx.update(|cx| {
            Fulgur::shared_state(cx)
                .sync_state_for(profile_id)
                .pending_decrypted_files
                .lock()
                .push(DecryptedShare {
                    id: file_name.to_string(),
                    file_name: file_name.to_string(),
                    content: "shared content".to_string(),
                    origin: ShareOrigin {
                        source_device_name: None,
                        shared_at: None,
                        size_bytes: 14,
                    },
                });
        });
    }

    /// Queue an encrypted share whose next decryption attempt is `RETRY_BACKOFF` away.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the share was received on
    /// - `cx`: The test application context
    fn queue_backed_off_share(profile_id: &str, cx: &mut TestAppContext) {
        cx.update(|cx| {
            let sync_state = Fulgur::shared_state(cx).sync_state_for(profile_id);
            sync_state
                .pending_shared_files
                .lock()
                .push(SharedFileResponse {
                    id: "backed-off".to_string(),
                    source_device_id: "device".to_string(),
                    file_name: "backed-off.txt".to_string(),
                    file_size: 0,
                    content: String::new(),
                    created_at: String::new(),
                    expires_at: String::new(),
                    source_device_name: None,
                });
            sync_state.share_retry_state.lock().insert(
                "backed-off".to_string(),
                ShareRetryState {
                    attempts: 1,
                    next_retry_at: Instant::now() + RETRY_BACKOFF,
                },
            );
        });
    }

    /// Whether the window holds a tab with the given title.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's Fulgur entity
    /// - `title`: The tab title to look for
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `true`: A tab with that title is open in the window
    /// - `false`: No tab carries that title
    fn has_tab_titled(fulgur: &Entity<Fulgur>, title: &str, cx: &mut TestAppContext) -> bool {
        fulgur.read_with(cx, |this, cx| {
            this.tabs.iter().any(|tab| tab.read(cx).title(cx) == title)
        })
    }

    /// Whether a share retry timer is armed for a profile.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile to check
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: A timer will wake the profile's share delivery
    /// - `false`: No timer is armed for the profile
    fn has_retry_timer(profile_id: &str, cx: &App) -> bool {
        cx.try_global::<ShareRetryTimers>()
            .is_some_and(|timers| timers.pending.contains_key(profile_id))
    }

    /// Number of decrypted shares still waiting for a window.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile to check
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `usize`: The length of the profile's decrypted share queue
    fn queued_decrypted_shares(profile_id: &str, cx: &App) -> usize {
        Fulgur::shared_state(cx)
            .sync_state_for(profile_id)
            .pending_decrypted_files
            .lock()
            .len()
    }

    #[gpui_kit::test]
    fn test_decrypted_shares_open_in_the_last_focused_window(cx: &mut TestAppContext) {
        let profile_id = setup_with_active_profile(cx);
        let (_first_id, first) = open_registered_window(cx);
        let (second_id, second) = open_registered_window(cx);
        cx.update(|cx| {
            cx.update_global::<WindowManager, _>(|manager, _| manager.set_focused(second_id));
        });
        queue_decrypted_share(&profile_id, "focused.txt", cx);

        cx.update(|cx| Fulgur::deliver_profile_shares(&profile_id, cx));
        cx.run_until_parked();

        assert!(
            has_tab_titled(&second, "focused.txt", cx),
            "the share must open in the last focused window"
        );
        assert!(
            !has_tab_titled(&first, "focused.txt", cx),
            "no other window may open the share"
        );
        cx.update(|cx| assert_eq!(queued_decrypted_shares(&profile_id, cx), 0));
    }

    #[gpui_kit::test]
    fn test_a_delivered_share_is_on_disk_before_its_acknowledgement_is_owed(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().expect("temp dir");
        let _driver = launch_session(cx, dir.path());
        let profile_id = add_active_profile(cx);
        queue_decrypted_share(&profile_id, "delivered.txt", cx);
        let ledger = cx.update(|cx| Arc::clone(&Fulgur::shared_state(cx).share_ack_ledger));

        cx.update(|cx| Fulgur::deliver_profile_shares(&profile_id, cx));

        // The profile has no server, so the failed acknowledgement stays recorded.
        let deadline = Instant::now() + Duration::from_secs(10);
        while ledger.share_ids(&profile_id).is_empty() {
            assert!(
                Instant::now() < deadline,
                "a saved share must owe an acknowledgement"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let session = WindowsState::load_from_path(&dir.path().join(STATE_DB_FILE_NAME))
            .expect("load the session");
        let shared_tab = session
            .windows
            .iter()
            .flat_map(|window| &window.tabs)
            .find(|tab| tab.title == "delivered.txt")
            .expect("the shared tab must be in the session with no other action");
        assert!(
            shared_tab
                .content
                .as_ref()
                .is_some_and(|content| content == "shared content")
        );
    }

    #[gpui_kit::test]
    fn test_decrypted_shares_stay_queued_without_a_window(cx: &mut TestAppContext) {
        let profile_id = setup_with_active_profile(cx);
        queue_decrypted_share(&profile_id, "early.txt", cx);

        cx.update(|cx| Fulgur::deliver_profile_shares(&profile_id, cx));

        cx.update(|cx| {
            assert_eq!(
                queued_decrypted_shares(&profile_id, cx),
                1,
                "a share decrypted before any window exists must wait for one"
            );
        });

        let (_window_id, fulgur) = open_registered_window(cx);
        cx.update(Fulgur::deliver_all_profile_shares);
        cx.run_until_parked();
        assert!(
            has_tab_titled(&fulgur, "early.txt", cx),
            "the first mounted window must open the waiting share"
        );
    }

    #[gpui_kit::test]
    fn test_inactive_profile_shares_are_not_delivered(cx: &mut TestAppContext) {
        let profile_id = setup_with_active_profile(cx);
        cx.update(|cx| {
            cx.update_global::<SharedAppState, _>(|shared, _| {
                for profile in &mut shared
                    .settings
                    .app_settings
                    .synchronization_settings
                    .profiles
                {
                    profile.is_active = false;
                }
            });
        });
        let (_window_id, fulgur) = open_registered_window(cx);
        queue_decrypted_share(&profile_id, "inactive.txt", cx);

        cx.update(|cx| Fulgur::deliver_profile_shares(&profile_id, cx));
        cx.run_until_parked();

        assert!(!has_tab_titled(&fulgur, "inactive.txt", cx));
    }

    #[gpui_kit::test]
    fn test_backed_off_share_arms_a_timer_that_wakes_the_delivery(cx: &mut TestAppContext) {
        // Decryption retries used to start only from a window render, so an idle
        // app left a backed-off share waiting for unrelated input.
        let profile_id = setup_with_active_profile(cx);
        let (_window_id, fulgur) = open_registered_window(cx);
        queue_backed_off_share(&profile_id, cx);

        cx.update(|cx| Fulgur::deliver_profile_shares(&profile_id, cx));
        cx.update(|cx| {
            assert!(
                has_retry_timer(&profile_id, cx),
                "a share waiting out its backoff must arm a retry timer"
            );
        });

        // Queued after the delivery ran: only the timer can open it.
        queue_decrypted_share(&profile_id, "after-backoff.txt", cx);
        cx.executor().advance_clock(RETRY_BACKOFF);
        cx.run_until_parked();

        assert!(
            has_tab_titled(&fulgur, "after-backoff.txt", cx),
            "the retry timer must run the share delivery on its own"
        );
        cx.update(|cx| {
            assert!(
                has_retry_timer(&profile_id, cx),
                "a share still backed off must keep a timer armed"
            );
        });
    }

    #[gpui_kit::test]
    fn test_retry_timer_is_cleared_once_no_share_is_backed_off(cx: &mut TestAppContext) {
        let profile_id = setup_with_active_profile(cx);
        queue_backed_off_share(&profile_id, cx);
        cx.update(|cx| Fulgur::deliver_profile_shares(&profile_id, cx));
        cx.update(|cx| assert!(has_retry_timer(&profile_id, cx)));

        cx.update(|cx| {
            Fulgur::shared_state(cx)
                .sync_state_for(&profile_id)
                .pending_shared_files
                .lock()
                .clear();
            Fulgur::deliver_profile_shares(&profile_id, cx);
            assert!(
                !has_retry_timer(&profile_id, cx),
                "an empty queue must not keep a retry timer"
            );
        });
    }
}
