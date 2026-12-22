use super::{WindowManager, mount_fulgur_window};
use crate::fulgur::WindowInit;
use crate::fulgur::shared_state::AppNotification;
use crate::fulgur::ui::command_palette::{CommandPaletteEvent, PaletteCommand};
use crate::fulgur::ui::dialogs::application_close::CloseScope;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{
    Fulgur,
    editor_tab::TabLocation,
    shared_state::SharedAppState,
    state::{StateDb, StateWriter},
    sync::ssh::url::RemoteSpec,
};
use crate::test_support::open_test_window_with;
use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::component::{WindowExt, input::InputEvent, notification::NotificationType};
use gpui_kit::{
    Action, AnyWindowHandle, BorrowAppContext, Bounds, Entity, EntityId, Modifiers, Pixels,
    TestAppContext, VisualTestContext, WeakEntity, WindowId, WindowOptions,
};
use parking_lot::Mutex;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// Initialize test globals required by `Fulgur::new`.
///
/// ### Arguments
/// - `cx`: The GPUI test application context to initialize.
fn setup_test_globals(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::test_support::init_test_app(cx);
        let pending_files = Arc::new(Mutex::new(Vec::new()));
        let state_db = StateDb::open_in_memory().expect("failed to open in-memory state database");
        cx.set_global(SharedAppState::new(
            crate::test_support::test_settings(),
            pending_files,
            None,
            Some(state_db),
        ));
        cx.set_global(WindowManager::new());
        Fulgur::register_window_actions(cx);
    });
}

/// Replace the test state writer with the same fallback used after a corrupt database.
///
/// ### Arguments
/// - `cx`: The GPUI test application context containing [`SharedAppState`]
/// - `path`: Path where an invalid SQLite file should be created
fn install_ephemeral_fallback_writer(cx: &mut TestAppContext, path: &Path) {
    std::fs::write(path, b"not a database").expect("create corrupt state database");
    let db = StateDb::open_or_fallback(path).expect("open fallback state database");
    cx.update(|cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.state_writer =
                Arc::new(StateWriter::new(Some(db), shared.notification_tx.clone()));
        });
    });
}

/// Open a window mounted the way production mounts one, registered with the `WindowManager`.
///
/// ### Arguments
/// - `cx`: The GPUI test application context used to open the window.
///
/// ### Returns
/// - `(WindowId, Entity<Fulgur>)`: The window ID and the associated `Fulgur` entity.
fn open_window_with_fulgur(cx: &mut TestAppContext) -> (WindowId, Entity<Fulgur>) {
    let (window, fulgur) = open_test_window_with(cx, WindowOptions::default(), |window, cx| {
        let (fulgur, root) = mount_fulgur_window(window, cx, WindowInit::Empty, |_, _| {});
        (root, fulgur)
    });
    (window.window_id(), fulgur)
}

/// Build an OS-agnostic temporary path for file lookup tests.
///
/// ### Arguments
/// - `file_name`: The file name to append to the platform temp directory.
///
/// ### Returns
/// - `PathBuf`: A path rooted under `std::env::temp_dir()`.
fn temp_test_path(file_name: &str) -> PathBuf {
    std::env::temp_dir().join(file_name)
}

/// Invoke `on_window_close_requested` against a specific window in tests.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID to run close handling against.
/// - `fulgur`: The `Fulgur` entity that owns the close handler.
///
/// ### Returns
/// - `bool`: The return value from `Fulgur::on_window_close_requested`.
fn invoke_window_close_requested(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
) -> bool {
    cx.update(|cx| {
        for handle in cx.windows() {
            if handle.window_id() == window_id {
                return handle
                    .update(cx, |_, window, cx| {
                        fulgur.update(cx, |this, cx| this.on_window_close_requested(window, cx))
                    })
                    .expect("failed to run close handler on test window");
            }
        }
        panic!("failed to locate target test window by id");
    })
}

/// Invoke application Quit against a specific window in tests.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID where Quit should begin.
/// - `fulgur`: The `Fulgur` entity that owns the quit handler.
fn invoke_quit(cx: &mut TestAppContext, window_id: WindowId, fulgur: &Entity<Fulgur>) {
    cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("failed to locate target test window by id");
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| this.quit(window, cx));
            })
            .expect("failed to invoke Quit on test window");
    });
}

/// Attempt the persistence gate used immediately before application Quit.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID supplying bounds and notifications.
/// - `fulgur`: The `Fulgur` entity that owns the quit handler.
///
/// ### Returns
/// - `true`: Quit may proceed after this save attempt.
/// - `false`: Quit must remain blocked after the first persistence failure.
fn invoke_quit_persistence_gate(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
) -> bool {
    cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("failed to locate target test window by id");
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| {
                    this.can_close_after_state_save(CloseScope::Application, window, cx)
                })
            })
            .expect("failed to invoke the Quit persistence gate")
    })
}

/// Invoke `do_open_file` against a specific window in tests.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID where the open request should run.
/// - `fulgur`: The `Fulgur` entity that owns the open handler.
/// - `path`: The file path to open.
fn invoke_do_open_file(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    path: &Path,
) {
    cx.update(|cx| {
        for handle in cx.windows() {
            if handle.window_id() == window_id {
                handle
                    .update(cx, |_, window, cx| {
                        fulgur.update(cx, |this, cx| {
                            this.do_open_file(window, cx, path.to_path_buf());
                        });
                    })
                    .expect("failed to run do_open_file on test window");
                return;
            }
        }
        panic!("failed to locate target test window by id");
    });
}

/// Invoke `process_window_state_updates` against a specific window in tests.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID where the render-phase processing should run.
/// - `fulgur`: The `Fulgur` entity that owns the processing method.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn invoke_process_window_state_updates(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
) {
    cx.update(|cx| {
        for handle in cx.windows() {
            if handle.window_id() == window_id {
                handle
                    .update(cx, |_, window, cx| {
                        fulgur.update(cx, |this, cx| {
                            this.process_window_state_updates(window, cx);
                        });
                    })
                    .expect("failed to run process_window_state_updates on test window");
                return;
            }
        }
        panic!("failed to locate target test window by id");
    });
}

/// Invoke `handle_dock_activate_tab` against a specific window in tests.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID where the dock action should run.
/// - `fulgur`: The `Fulgur` entity that owns the dock handler.
/// - `path`: The file path carried by `DockActivateTab`.
fn invoke_dock_activate_tab(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    path: &Path,
) {
    cx.update(|cx| {
        for handle in cx.windows() {
            if handle.window_id() == window_id {
                handle
                    .update(cx, |_, window, cx| {
                        fulgur.update(cx, |this, cx| {
                            let action =
                                crate::fulgur::ui::menus::DockActivateTab(path.to_path_buf());
                            this.handle_dock_activate_tab(&action, window, cx);
                        });
                    })
                    .expect("failed to run DockActivateTab on test window");
                return;
            }
        }
        panic!("failed to locate target test window by id");
    });
}

/// Invoke `handle_dock_activate_tab_by_id` against a specific window in tests.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The target window ID where the dock action should run.
/// - `fulgur`: The `Fulgur` entity that owns the dock handler.
/// - `action`: The `DockActivateTabById` action to run.
fn invoke_dock_activate_tab_by_id(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    action: &crate::fulgur::ui::menus::DockActivateTabById,
) {
    cx.update(|cx| {
        for handle in cx.windows() {
            if handle.window_id() == window_id {
                handle
                    .update(cx, |_, window, cx| {
                        fulgur.update(cx, |this, cx| {
                            this.handle_dock_activate_tab_by_id(action, window, cx);
                        });
                    })
                    .expect("failed to run DockActivateTabById on test window");
                return;
            }
        }
        panic!("failed to locate target test window by id");
    });
}

#[gpui_kit::test]
fn test_register_unregister_and_focus_tracking(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id_one, fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    cx.update(|_| {
        let mut manager = WindowManager::new();
        assert_eq!(manager.window_count(), 0);
        assert_eq!(manager.get_last_focused(), None);
        manager.register(window_id_one, fulgur_one.downgrade());
        assert_eq!(manager.window_count(), 1);
        assert_eq!(manager.get_last_focused(), Some(window_id_one));
        assert!(manager.get_window(window_id_one).is_some());
        manager.register(window_id_two, fulgur_two.downgrade());
        assert_eq!(manager.window_count(), 2);
        assert_eq!(manager.get_last_focused(), Some(window_id_two));
        let window_ids = manager.get_all_window_ids();
        assert_eq!(window_ids.len(), 2);
        assert!(window_ids.contains(&window_id_one));
        assert!(window_ids.contains(&window_id_two));
        assert_eq!(manager.get_all_windows().len(), 2);
        manager.set_focused(window_id_one);
        assert_eq!(manager.get_last_focused(), Some(window_id_one));
        manager.unregister(window_id_one);
        assert_eq!(manager.window_count(), 1);
        assert_eq!(manager.get_last_focused(), Some(window_id_two));
        assert!(manager.get_window(window_id_one).is_none());
        // Focusing an unregistered window must leave focus unchanged.
        manager.set_focused(window_id_one);
        assert_eq!(manager.get_last_focused(), Some(window_id_two));
        manager.unregister(window_id_two);
        assert_eq!(manager.window_count(), 0);
        assert_eq!(manager.get_last_focused(), None);
    });
}

#[gpui_kit::test]
fn test_window_iteration_follows_registration_order_across_unregister(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    // Registered in reverse opening order so a map ordered by `WindowId` would also fail.
    let windows: Vec<(WindowId, Entity<Fulgur>)> = (0..6)
        .map(|_| open_window_with_fulgur(cx))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    cx.update(|_| {
        let mut manager = WindowManager::new();
        for (window_id, fulgur) in &windows {
            manager.register(*window_id, fulgur.downgrade());
        }
        manager.unregister(windows[2].0);
        let expected: Vec<WindowId> = windows
            .iter()
            .map(|(window_id, _)| *window_id)
            .filter(|window_id| *window_id != windows[2].0)
            .collect();
        assert_eq!(manager.get_all_window_ids(), expected);
        let entity_ids: Vec<EntityId> = manager
            .get_all_windows()
            .iter()
            .filter_map(WeakEntity::upgrade)
            .map(|entity| entity.entity_id())
            .collect();
        let expected_entity_ids: Vec<EntityId> = windows
            .iter()
            .filter(|(window_id, _)| *window_id != windows[2].0)
            .map(|(_, fulgur)| fulgur.entity_id())
            .collect();
        assert_eq!(entity_ids, expected_entity_ids);
    });
}

#[gpui_kit::test]
fn test_find_window_with_file_returns_other_window_with_matching_tab(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let target_path = temp_test_path("fulgur_window_manager_cross_window_lookup.md");
    cx.update(|cx| {
        other_fulgur.update(cx, |fulgur, cx| {
            let tab = fulgur
                .tabs
                .first()
                .expect("expected initial editor tab")
                .clone();
            tab.update(cx, |tab, _| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.location = TabLocation::Local(target_path.clone());
                }
            });
        });
        let mut manager = WindowManager::new();
        manager.register(current_window_id, current_fulgur.downgrade());
        manager.register(other_window_id, other_fulgur.downgrade());
        let found_window_id = manager.find_window_with_file(&target_path, current_window_id, cx);
        assert_eq!(found_window_id, Some(other_window_id));
    });
}

#[gpui_kit::test]
fn test_find_window_with_file_skips_current_window_and_returns_none_on_miss(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let current_only_path = temp_test_path("fulgur_window_manager_current_only.rs");
    let missing_path = temp_test_path("fulgur_window_manager_missing.rs");
    cx.update(|cx| {
        current_fulgur.update(cx, |fulgur, cx| {
            let tab = fulgur
                .tabs
                .first()
                .expect("expected initial editor tab")
                .clone();
            tab.update(cx, |tab, _| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.location = TabLocation::Local(current_only_path.clone());
                }
            });
        });
        let mut manager = WindowManager::new();
        manager.register(current_window_id, current_fulgur.downgrade());
        manager.register(other_window_id, other_fulgur.downgrade());
        let found_in_other =
            manager.find_window_with_file(&current_only_path, current_window_id, cx);
        assert_eq!(
            found_in_other, None,
            "current window must be ignored during cross-window lookup"
        );
        let missing = manager.find_window_with_file(&missing_path, current_window_id, cx);
        assert_eq!(
            missing, None,
            "missing files should return no matching window"
        );
    });
}

#[gpui_kit::test]
fn test_on_window_close_requested_last_window_with_confirm_exit_blocks_close(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = true;
        });
    });
    let should_close = invoke_window_close_requested(cx, window_id, &fulgur);
    assert!(
        !should_close,
        "last window should remain open when confirm_exit is enabled"
    );
    cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert_eq!(manager.window_count(), 1);
        assert!(manager.get_window(window_id).is_some());
    });
}

#[gpui_kit::test]
fn test_on_window_close_requested_last_window_without_confirm_exit_closes_and_unregisters(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });
    let should_close = invoke_window_close_requested(cx, window_id, &fulgur);
    assert!(
        should_close,
        "last window should close when confirm_exit is disabled"
    );
    cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert_eq!(manager.window_count(), 0);
        assert!(manager.get_window(window_id).is_none());
    });
}

#[gpui_kit::test]
fn test_on_window_close_requested_non_last_window_closes_even_with_confirm_exit_enabled(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (window_id_one, _fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur_two.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = true;
        });
    });
    let should_close = invoke_window_close_requested(cx, window_id_two, &fulgur_two);
    assert!(
        should_close,
        "non-last windows should close without quit confirmation flow"
    );
    cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert_eq!(manager.window_count(), 1);
        assert!(manager.get_window(window_id_one).is_some());
        assert!(manager.get_window(window_id_two).is_none());
        assert_eq!(manager.get_last_focused(), Some(window_id_one));
    });
}

#[gpui_kit::test]
fn test_ephemeral_session_warns_and_blocks_the_first_close(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_ephemeral_fallback_writer(cx, &state_path);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    let handle = cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("test window");
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| {
                    this.settings.app_settings.confirm_exit = false;
                    let tab = this.tabs.first().expect("initial untitled tab").clone();
                    tab.update(cx, |tab, cx| {
                        let editor = tab.as_editor_mut().expect("editor tab");
                        editor.content.update(cx, |content, cx| {
                            content.set_value("unsaved recovery text", window, cx);
                        });
                    });
                });
            })
            .expect("update test window");
        handle
    });
    {
        let mut visual_cx = VisualTestContext::from_window(handle, cx);
        visual_cx.run_until_parked();
        visual_cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            visual_cx
                .debug_bounds("session-persistence-warning")
                .is_some(),
            "ephemeral storage must remain visible while the window is open"
        );
    }

    assert!(
        !invoke_window_close_requested(cx, window_id, &fulgur),
        "the first close must be blocked when recovery state is not durable"
    );
    cx.update(|cx| {
        assert_eq!(cx.global::<WindowManager>().window_count(), 1);
    });
    assert!(
        invoke_window_close_requested(cx, window_id, &fulgur),
        "repeating close explicitly force-closes after the warning"
    );
}

#[gpui_kit::test]
fn test_ephemeral_session_quit_allows_a_second_attempt(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    install_ephemeral_fallback_writer(cx, &dir.path().join("state.db"));
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });

    assert!(
        !invoke_quit_persistence_gate(cx, window_id, &fulgur),
        "the first persistence failure must block Quit"
    );
    assert!(
        invoke_quit_persistence_gate(cx, window_id, &fulgur),
        "repeating Quit must allow an explicit force-quit"
    );
}

#[gpui_kit::test]
fn test_native_window_close_runs_the_guarded_close_lifecycle(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });
    let handle = cx.update(|cx| {
        cx.windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("test window")
    });
    let mut visual_cx = VisualTestContext::from_window(handle, cx);

    assert!(
        visual_cx.simulate_close(),
        "the native title-bar close must be allowed after a successful state save"
    );
    visual_cx.update(|_window, cx| {
        assert_eq!(
            cx.global::<WindowManager>().window_count(),
            0,
            "native close must unregister the window through the lifecycle guard"
        );
    });
}

#[gpui_kit::test]
fn test_close_window_action_runs_the_guarded_close_lifecycle(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });
    let handle = cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("test window");
        handle
            .update(cx, |_, window, cx| window.blur(cx))
            .expect("clear window focus");
        handle
    });
    {
        let mut visual_cx = VisualTestContext::from_window(handle, cx);
        visual_cx.run_until_parked();
        visual_cx.update(|window, cx| window.draw(cx).clear(cx));
        visual_cx.dispatch_action(crate::fulgur::ui::menus::CloseWindow);
    }
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(
            cx.windows()
                .into_iter()
                .all(|handle| handle.window_id() != window_id),
            "Close Window must remove the active window"
        );
        assert_eq!(
            cx.global::<WindowManager>().window_count(),
            0,
            "Close Window must unregister the window through the lifecycle guard"
        );
    });
}

#[gpui_kit::test]
fn test_close_window_palette_command_runs_the_guarded_close_lifecycle(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("test window");
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| {
                    this.on_command_palette_event(
                        CommandPaletteEvent::Run(PaletteCommand::CloseWindow),
                        window,
                        cx,
                    );
                });
            })
            .expect("run the Close window palette command");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(
            cx.windows()
                .into_iter()
                .all(|handle| handle.window_id() != window_id),
            "the Close window palette command must remove its window"
        );
        assert_eq!(
            cx.global::<WindowManager>().window_count(),
            0,
            "the Close window palette command must unregister the window through the lifecycle guard"
        );
    });
}

#[cfg(target_os = "linux")]
#[gpui_kit::test]
fn test_classic_title_bar_close_button_runs_the_guarded_close_lifecycle(cx: &mut TestAppContext) {
    use crate::fulgur::settings::TitleBarStyle;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Decorations, Tiling};

    setup_test_globals(cx);
    cx.update(|cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.settings.app_settings.title_bar_style = TitleBarStyle::Classic;
        });
    });
    let (first_id, first) = open_window_with_fulgur(cx);
    let (_second_id, _second) = open_window_with_fulgur(cx);
    let classic = first.read_with(cx, |this, _| {
        !this.settings.app_settings.uses_unified_title_bar()
    });
    assert!(classic, "the test settings must use the classic title bar");
    dirty_every_tab(cx, first_id, &first, "unsaved classic title bar text");
    let handle = find_window_handle(cx, first_id).expect("test window should be open");
    cx.simulate_window_decorations_change(
        handle,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    cx.run_until_parked();

    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| window.click("close", cx))
            .expect("click the classic title bar close button");
    });
    cx.run_until_parked();

    assert!(
        find_window_handle(cx, first_id).is_some(),
        "the close button must not remove a window with unsaved changes"
    );
    assert!(
        window_has_dialog(cx, first_id),
        "the close button must ask about unsaved changes"
    );
    cx.update(|cx| {
        assert_eq!(
            cx.global::<WindowManager>().window_count(),
            2,
            "the window must stay registered while the prompt is open"
        );
    });
}

#[gpui_kit::test]
fn test_quit_action_without_focused_element_reaches_persistence_gate(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    install_ephemeral_fallback_writer(cx, &dir.path().join("state.db"));
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });
    let handle = cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("test window");
        handle
            .update(cx, |_, window, cx| window.blur(cx))
            .expect("clear window focus");
        handle
    });
    {
        let mut visual_cx = VisualTestContext::from_window(handle, cx);
        visual_cx.run_until_parked();
        visual_cx.update(|window, cx| window.draw(cx).clear(cx));
        visual_cx.dispatch_action(crate::fulgur::ui::menus::Quit);
    }
    cx.run_until_parked();
    // Flush the application-scoped quit preflight queued by the action handler.
    cx.update(|_| {});

    cx.update(|cx| {
        assert!(
            fulgur.read(cx).save_failed_once,
            "Quit must reach the persistence gate even when no element owns focus"
        );
        assert_eq!(
            cx.global::<WindowManager>().window_count(),
            1,
            "the first persistence failure must keep the window open"
        );
    });
}

#[gpui_kit::test]
fn test_quit_warns_for_large_dirty_file_in_other_window_and_cancel_aborts(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (initiator_window_id, initiator) = open_window_with_fulgur(cx);
    let (dirty_window_id, dirty_window) = open_window_with_fulgur(cx);

    cx.update(|cx| {
        initiator.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });
    dirty_first_tab_as_large_local_file(
        cx,
        dirty_window_id,
        &dirty_window,
        "fulgur-large-other-window.txt",
    );

    invoke_quit(cx, initiator_window_id, &initiator);
    cx.run_until_parked();

    let (initiator_has_dialog, dirty_window_has_dialog) = cx.update(|cx| {
        let mut states = (false, false);
        for handle in cx.windows() {
            let has_dialog = handle
                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                .expect("failed to inspect test window dialog");
            if handle.window_id() == initiator_window_id {
                states.0 = has_dialog;
            } else if handle.window_id() == dirty_window_id {
                states.1 = has_dialog;
            }
        }
        states
    });
    assert!(
        !initiator_has_dialog,
        "the clean initiating window must not receive the other window's warning"
    );
    assert!(
        dirty_window_has_dialog,
        "Quit must route the warning to the window that owns the dirty large file"
    );

    click_debug_selector(cx, dirty_window_id, "large-file-close-cancel");

    cx.update(|cx| {
        assert_eq!(
            cx.global::<WindowManager>().window_count(),
            2,
            "cancelling in the second window must abort application Quit"
        );
        assert!(
            !dirty_window
                .read(cx)
                .large_unpersistable_tabs(cx)
                .is_empty(),
            "cancelling must preserve the dirty large buffer"
        );
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == dirty_window_id)
            .expect("dirty test window should remain open after cancellation");
        let has_dialog = handle
            .update(cx, |_, window, cx| window.has_active_dialog(cx))
            .expect("failed to inspect dirty window after cancellation");
        assert!(!has_dialog, "cancel should close the warning dialog");
    });
}

/// Replace the test state writer with one backed by a database file on disk.
///
/// ### Arguments
/// - `cx`: The GPUI test application context containing [`SharedAppState`]
/// - `path`: Path of the database file, so a second connection can read it back
fn install_file_backed_writer(cx: &mut TestAppContext, path: &Path) {
    let db = StateDb::open(path).expect("open file-backed state database");
    cx.update(|cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.state_writer =
                Arc::new(StateWriter::new(Some(db), shared.notification_tx.clone()));
        });
    });
}

/// Locate an open test window by id.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The id of the window to find
///
/// ### Returns
/// - `Option<AnyWindowHandle>`: The handle, or `None` once the window is closed
fn find_window_handle(cx: &mut TestAppContext, window_id: WindowId) -> Option<AnyWindowHandle> {
    cx.update(|cx| {
        cx.windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
    })
}

/// Give every editor tab of a window unsaved content.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window owning the tabs
/// - `fulgur`: The `Fulgur` entity of that window
/// - `text`: The unsaved text to type into each tab
fn dirty_every_tab(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    text: &'static str,
) {
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| {
                let contents: Vec<_> = fulgur
                    .read(cx)
                    .tabs
                    .iter()
                    .filter_map(|tab| Some(tab.read(cx).as_editor()?.content.clone()))
                    .collect();
                for content in contents {
                    content.update(cx, |content, cx| {
                        content.set_value(text, window, cx);
                        cx.emit(InputEvent::Change);
                    });
                }
            })
            .expect("failed to dirty the window tabs");
    });
    cx.run_until_parked();
}

/// Whether a window currently shows a dialog.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window to inspect
///
/// ### Returns
/// - `bool`: `true` when the window has an active dialog
fn window_has_dialog(cx: &mut TestAppContext, window_id: WindowId) -> bool {
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| window.has_active_dialog(cx))
            .expect("failed to inspect the window dialog")
    })
}

/// Dispatch a dialog action in a window, as its OK or Cancel button does, and
/// let the result settle.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window showing the dialog
/// - `action`: The dialog action to dispatch
fn dispatch_dialog_action(cx: &mut TestAppContext, window_id: WindowId, action: impl Action) {
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    let mut visual_cx = VisualTestContext::from_window(handle, cx);
    crate::test_support::dispatch_dialog_action(&mut visual_cx, action);
    cx.run_until_parked();
}

/// Turn a window's first tab into a large local file with unsaved changes.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window owning the tab
/// - `fulgur`: The `Fulgur` entity of that window
/// - `file_name`: Name of the backing file under the platform temp directory
fn dirty_first_tab_as_large_local_file(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    file_name: &str,
) {
    let location = TabLocation::Local(temp_test_path(file_name));
    dirty_first_tab_as_large(cx, window_id, fulgur, location);
}

/// Turn a window's first tab into a large buffer with unsaved changes at a location.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window owning the tab
/// - `fulgur`: The `Fulgur` entity of that window
/// - `location`: The location assigned to the tab
fn dirty_first_tab_as_large(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    location: TabLocation,
) {
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| {
                    let tab = this
                        .tabs
                        .first()
                        .expect("window should have an editor tab")
                        .clone();
                    let content = tab.update(cx, |tab, _| {
                        let editor = tab.as_editor_mut().expect("expected editor tab");
                        editor.large_file = true;
                        editor.location = location;
                        editor.content.clone()
                    });
                    content.update(cx, |content, cx| {
                        content.set_value("unsaved oversized content", window, cx);
                        cx.emit(InputEvent::Change);
                    });
                });
            })
            .expect("failed to dirty the window's first tab");
    });
    cx.run_until_parked();
}

/// Draw a window and locate the element tagged with a debug selector.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window to draw
/// - `selector`: The debug selector to look up
///
/// ### Returns
/// - `Some(Bounds<Pixels>)`: The bounds of the rendered element
/// - `None`: No rendered element carries the selector
fn debug_selector_bounds(
    cx: &mut TestAppContext,
    window_id: WindowId,
    selector: &'static str,
) -> Option<Bounds<Pixels>> {
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    let mut visual_cx = VisualTestContext::from_window(handle, cx);
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    visual_cx.debug_bounds(selector)
}

/// Click the element tagged with a debug selector in a window and let the result settle.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window showing the element
/// - `selector`: The debug selector of the element to click
fn click_debug_selector(cx: &mut TestAppContext, window_id: WindowId, selector: &'static str) {
    let bounds = debug_selector_bounds(cx, window_id, selector)
        .unwrap_or_else(|| panic!("`{selector}` should be rendered"));
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    VisualTestContext::from_window(handle, cx).simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn test_closing_non_last_window_with_unsaved_tab_prompts_and_cancel_keeps_it(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (_window_id_one, _fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    dirty_every_tab(cx, window_id_two, &fulgur_two, "unsaved notes");

    assert!(
        !invoke_window_close_requested(cx, window_id_two, &fulgur_two),
        "a non-last window with unsaved tabs must not close without confirmation"
    );
    cx.run_until_parked();
    assert!(
        window_has_dialog(cx, window_id_two),
        "the unsaved-changes prompt must be shown in the closing window"
    );

    dispatch_dialog_action(cx, window_id_two, Cancel);

    assert!(
        !window_has_dialog(cx, window_id_two),
        "cancel should close the prompt"
    );
    cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert_eq!(manager.window_count(), 2, "cancel must abort the close");
        let tab = fulgur_two
            .read(cx)
            .tabs
            .first()
            .expect("the dirty tab should remain")
            .read(cx);
        assert!(
            tab.as_editor().is_some_and(|editor| editor.modified),
            "cancel must keep the unsaved buffer"
        );
    });
}

#[gpui_kit::test]
fn test_confirming_every_prompt_closes_window_and_drops_it_from_the_session(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(cx, &state_path);
    let (_window_id_one, fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    let handle_two = find_window_handle(cx, window_id_two).expect("second window");
    cx.update(|cx| {
        handle_two
            .update(cx, |_, window, cx| {
                fulgur_two.update(cx, |this, cx| this.new_tab(window, cx));
            })
            .expect("failed to add a second tab");
    });
    dirty_every_tab(cx, window_id_two, &fulgur_two, "unsaved notes");

    assert!(!invoke_window_close_requested(
        cx,
        window_id_two,
        &fulgur_two
    ));
    cx.run_until_parked();
    dispatch_dialog_action(cx, window_id_two, Confirm { secondary: false });
    assert!(
        window_has_dialog(cx, window_id_two),
        "the second unsaved tab must get its own prompt"
    );
    assert_eq!(
        cx.update(|cx| cx.global::<WindowManager>().window_count()),
        2,
        "the window must stay open until every prompt is confirmed"
    );
    dispatch_dialog_action(cx, window_id_two, Confirm { secondary: false });

    assert!(
        find_window_handle(cx, window_id_two).is_none(),
        "confirming every prompt must close the window"
    );
    let persistent_id_one = cx.update(|cx| fulgur_one.read(cx).persistent_window_id);
    cx.update(|cx| {
        assert_eq!(cx.global::<WindowManager>().window_count(), 1);
    });
    let persisted = StateDb::open(&state_path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session");
    let persisted_ids: Vec<i64> = persisted.windows.iter().map(|w| w.window_id).collect();
    assert_eq!(
        persisted_ids,
        vec![persistent_id_one],
        "the closed window must not linger in the session database"
    );
}

#[gpui_kit::test]
fn test_closing_non_last_window_with_persistence_off_skips_the_prompt(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (_window_id_one, _fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur_two.update(cx, |this, _| {
            this.settings.app_settings.persist_unsaved_buffers = false;
        });
    });
    dirty_every_tab(cx, window_id_two, &fulgur_two, "unsaved notes");

    assert!(
        invoke_window_close_requested(cx, window_id_two, &fulgur_two),
        "with persistence off, closing drops unsaved buffers without a prompt by design"
    );
}

#[gpui_kit::test]
fn test_closing_window_with_large_untitled_tab_saves_it_as_then_closes(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let destination = dir.path().join("pasted.txt");
    let (_window_id_one, _fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    dirty_first_tab_as_large(cx, window_id_two, &fulgur_two, TabLocation::Untitled);

    assert!(!invoke_window_close_requested(
        cx,
        window_id_two,
        &fulgur_two
    ));
    cx.run_until_parked();
    assert!(
        window_has_dialog(cx, window_id_two),
        "a large untitled buffer cannot be persisted, so closing must warn about it"
    );

    click_debug_selector(cx, window_id_two, "large-file-close-save");
    let handle = find_window_handle(cx, window_id_two).expect("test window should be open");
    VisualTestContext::from_window(handle, cx)
        .simulate_new_path_selection(|_| Some(destination.clone()));
    cx.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(&destination).expect("the buffer should be written"),
        "unsaved oversized content"
    );
    assert!(
        find_window_handle(cx, window_id_two).is_none(),
        "the close must resume once the buffer is saved"
    );
}

#[gpui_kit::test]
fn test_ephemeral_non_last_window_with_large_dirty_file_force_closes_on_second_attempt(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    install_ephemeral_fallback_writer(cx, &dir.path().join("state.db"));
    let (_window_id_one, _fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    dirty_first_tab_as_large_local_file(
        cx,
        window_id_two,
        &fulgur_two,
        "fulgur-large-ephemeral-window.txt",
    );

    assert!(!invoke_window_close_requested(
        cx,
        window_id_two,
        &fulgur_two
    ));
    cx.run_until_parked();
    click_debug_selector(cx, window_id_two, "large-file-close-discard");
    assert!(
        find_window_handle(cx, window_id_two).is_some(),
        "the first failed session save must keep the window open"
    );
    assert_eq!(
        cx.update(|cx| cx.global::<WindowManager>().window_count()),
        2
    );

    assert!(!invoke_window_close_requested(
        cx,
        window_id_two,
        &fulgur_two
    ));
    cx.run_until_parked();
    click_debug_selector(cx, window_id_two, "large-file-close-discard");
    assert!(
        find_window_handle(cx, window_id_two).is_none(),
        "repeating the close after the save failure warning must force it"
    );
    assert_eq!(
        cx.update(|cx| cx.global::<WindowManager>().window_count()),
        1
    );
}

#[gpui_kit::test]
fn test_closing_last_window_with_large_dirty_file_confirms_quit_without_repeating_the_warning(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = true;
        });
    });
    dirty_first_tab_as_large_local_file(cx, window_id, &fulgur, "fulgur-large-last-window.txt");

    assert!(!invoke_window_close_requested(cx, window_id, &fulgur));
    cx.run_until_parked();
    click_debug_selector(cx, window_id, "large-file-close-discard");

    assert!(
        window_has_dialog(cx, window_id),
        "discarding the last warning must lead to the quit confirmation"
    );
    assert!(
        debug_selector_bounds(cx, window_id, "large-file-close-discard").is_none(),
        "a discarded file must not be warned about a second time"
    );
    dispatch_dialog_action(cx, window_id, Cancel);
    assert!(!window_has_dialog(cx, window_id));
    assert_eq!(
        cx.update(|cx| cx.global::<WindowManager>().window_count()),
        1,
        "cancelling the quit confirmation must keep the window open"
    );
}

#[gpui_kit::test]
fn test_confirming_quit_persists_session_with_confirm_exit_enabled(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(cx, &state_path);
    cx.update(Fulgur::register_app_quit_state_save);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        fulgur.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = true;
        });
    });
    dirty_every_tab(cx, window_id, &fulgur, "saved on confirmed quit");

    invoke_quit(cx, window_id, &fulgur);
    cx.run_until_parked();
    assert!(
        window_has_dialog(cx, window_id),
        "Quit with confirm_exit enabled must open the confirmation dialog"
    );

    dispatch_dialog_action(cx, window_id, Confirm { secondary: false });
    cx.update(|_| {});

    let persisted = StateDb::open(&state_path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session");
    let contents: Vec<String> = persisted
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter_map(|tab| Some(tab.content.as_ref()?.to_text().into_owned()))
        .collect();
    assert_eq!(
        contents,
        vec!["saved on confirmed quit"],
        "confirming Quit must persist the session cleanly"
    );
}

#[gpui_kit::test]
fn test_successful_state_save_clears_the_force_close_escape(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    install_ephemeral_fallback_writer(cx, &dir.path().join("first-broken.db"));
    let (window_id, fulgur) = open_window_with_fulgur(cx);

    assert!(
        !invoke_quit_persistence_gate(cx, window_id, &fulgur),
        "the first persistence failure must block the close"
    );
    install_file_backed_writer(cx, &dir.path().join("state.db"));
    assert!(invoke_quit_persistence_gate(cx, window_id, &fulgur));
    install_ephemeral_fallback_writer(cx, &dir.path().join("second-broken.db"));
    assert!(
        !invoke_quit_persistence_gate(cx, window_id, &fulgur),
        "a failure after a successful save must warn again instead of forcing the close"
    );
}

#[gpui_kit::test]
fn test_notification_consumer_delivers_channel_notifications_to_window(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id, _fulgur) = open_window_with_fulgur(cx);

    cx.update(|cx| {
        crate::fulgur::shared_state::spawn_notification_consumer(cx);
        Fulgur::shared_state(cx).notify(AppNotification::foreground(
            NotificationType::Warning,
            "notification from app channel",
        ));
        Fulgur::shared_state(cx)
            .primary_sync_state()
            .notify(AppNotification::background(
                NotificationType::Success,
                "notification from sync background task",
            ));
    });
    cx.run_until_parked();

    let displayed = cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|w| w.window_id() == window_id)
            .expect("test window should still be open");
        handle
            .update(cx, |_, window, cx| {
                use gpui_kit::component::WindowExt;
                window.notifications(cx).len()
            })
            .expect("failed to update test window")
    });
    assert_eq!(
        displayed, 2,
        "both app-level and per-profile notifications must be delivered by the consumer task"
    );
}

#[gpui_kit::test]
fn test_do_open_file_does_not_open_duplicate_when_file_exists_in_another_window(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (_other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let shared_path = temp_test_path("fulgur_cross_window_existing_file.rs");
    cx.update(|cx| {
        other_fulgur.update(cx, |fulgur, cx| {
            let tab = fulgur
                .tabs
                .first()
                .expect("expected initial editor tab")
                .clone();
            tab.update(cx, |tab, _| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.location = TabLocation::Local(shared_path.clone());
                }
            });
        });
    });
    let tab_count_before = cx.update(|cx| current_fulgur.read(cx).tabs.len());
    invoke_do_open_file(cx, current_window_id, &current_fulgur, &shared_path);
    cx.run_until_parked();
    let tab_count_after = cx.update(|cx| current_fulgur.read(cx).tabs.len());
    assert_eq!(
        tab_count_after, tab_count_before,
        "opening a file already open in another window should not create a duplicate tab"
    );
}

#[gpui_kit::test]
fn test_dock_activate_tab_transfers_active_tab_to_other_window(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let target_path = temp_test_path("fulgur_dock_focus_transfer.rs");
    cx.update(|cx| {
        for handle in cx.windows() {
            if handle.window_id() == other_window_id {
                handle
                    .update(cx, |_, window, cx| {
                        other_fulgur.update(cx, |this, cx| {
                            this.new_tab(window, cx);
                            this.active_tab_id = this.tabs.first().map(|t| t.read(cx).id());
                            if let Some(tab) = this.tabs.get(1).cloned() {
                                tab.update(cx, |tab, _| {
                                    if let Some(editor) = tab.as_editor_mut() {
                                        editor.location = TabLocation::Local(target_path.clone());
                                        editor.title =
                                            crate::fulgur::ui::tabs::editor_tab::TabTitle::named(
                                                "dock-target.rs",
                                            );
                                    }
                                });
                            }
                        });
                    })
                    .expect("failed to prepare target window tab state");
                break;
            }
        }
    });

    invoke_dock_activate_tab(cx, current_window_id, &current_fulgur, &target_path);
    cx.run_until_parked();

    cx.update(|cx| {
        let other = other_fulgur.read(cx);
        assert_eq!(
            other.active_tab_index(cx),
            Some(1),
            "dock activation by path should activate the matching tab in the other window"
        );
    });
}

/// Open a second untitled tab in a window and select the first one again.
///
/// ### Arguments
/// - `cx`: The GPUI test application context.
/// - `window_id`: The window to prepare.
/// - `fulgur`: The `Fulgur` entity of that window.
///
/// ### Returns
/// - `TabId`: The id of the second tab, titled like the first
fn add_same_titled_second_tab(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
) -> TabId {
    let handle = find_window_handle(cx, window_id).expect("the window to prepare");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| {
                    this.new_tab(window, cx);
                    this.set_active_tab(0, window, cx);
                    let [first, second] = [0, 1].map(|index| this.tabs[index].read(cx));
                    assert_eq!(
                        first.title(cx),
                        second.title(cx),
                        "both tabs must share the default title"
                    );
                    second.id()
                })
            })
            .expect("failed to prepare the same-titled tabs")
    })
}

#[gpui_kit::test]
fn test_dock_activate_tab_by_id_picks_the_exact_same_titled_tab(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    let second_tab_id = add_same_titled_second_tab(cx, window_id, &fulgur);
    let action = crate::fulgur::ui::menus::DockActivateTabById {
        window_id,
        tab_id: second_tab_id,
    };
    invoke_dock_activate_tab_by_id(cx, window_id, &fulgur, &action);
    cx.run_until_parked();

    cx.update(|cx| {
        assert_eq!(
            fulgur.read(cx).active_tab_index(cx),
            Some(1),
            "dock activation must select the tab it names, not the first one with its title"
        );
    });
}

#[gpui_kit::test]
fn test_dock_activate_tab_by_id_transfers_active_tab_to_other_window(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let second_tab_id = add_same_titled_second_tab(cx, other_window_id, &other_fulgur);
    let action = crate::fulgur::ui::menus::DockActivateTabById {
        window_id: other_window_id,
        tab_id: second_tab_id,
    };
    invoke_dock_activate_tab_by_id(cx, current_window_id, &current_fulgur, &action);
    cx.run_until_parked();

    cx.update(|cx| {
        assert_eq!(
            other_fulgur.read(cx).active_tab_index(cx),
            Some(1),
            "dock activation by id should activate the named tab in the other window"
        );
        assert_eq!(
            current_fulgur.read(cx).active_tab_index(cx),
            Some(0),
            "the current window must keep its own selection"
        );
    });
}

#[gpui_kit::test]
fn test_publish_window_menu_tabs_stores_only_changes(cx: &mut TestAppContext) {
    use super::system_menus::WindowMenuTab;

    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    cx.update(|_| {
        let mut manager = WindowManager::new();
        let snapshot = vec![WindowMenuTab {
            tab_id: TabId(0),
            path: Some(std::path::PathBuf::from("/tmp/menu-tab.rs")),
            title: "menu-tab.rs".into(),
        }];
        assert!(
            !manager.publish_window_menu_tabs(window_id, snapshot.clone()),
            "publishing for an unregistered window must be rejected"
        );
        manager.register(window_id, fulgur.downgrade());
        assert!(
            manager.publish_window_menu_tabs(window_id, snapshot.clone()),
            "first snapshot publication must be stored"
        );
        assert!(
            !manager.publish_window_menu_tabs(window_id, snapshot.clone()),
            "publishing an unchanged snapshot must report no change"
        );
        let changed_snapshot = vec![WindowMenuTab {
            tab_id: TabId(1),
            path: None,
            title: "Untitled".into(),
        }];
        assert!(
            manager.publish_window_menu_tabs(window_id, changed_snapshot.clone()),
            "a changed snapshot must be stored"
        );
        assert_eq!(
            manager.get_window_menu_tabs(window_id),
            Some(changed_snapshot.as_slice()),
            "window manager should store the latest published snapshot"
        );
        assert_eq!(
            manager.ordered_window_menu_tabs(),
            vec![(window_id, changed_snapshot)],
            "ordered snapshots should contain the published window"
        );
        manager.unregister(window_id);
        assert_eq!(
            manager.get_window_menu_tabs(window_id),
            None,
            "unregistering a window must drop its published snapshot"
        );
    });
}

#[gpui_kit::test]
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn test_process_window_state_updates_publishes_menu_tabs_on_tab_change(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (window_id, fulgur) = open_window_with_fulgur(cx);

    invoke_process_window_state_updates(cx, window_id, &fulgur);
    let initial_snapshot = cx.update(|cx| {
        cx.global::<WindowManager>()
            .get_window_menu_tabs(window_id)
            .map(<[_]>::to_vec)
    });
    assert!(
        initial_snapshot.is_some(),
        "first render processing should publish a menu tab snapshot"
    );

    invoke_process_window_state_updates(cx, window_id, &fulgur);
    let snapshot_after_no_change = cx.update(|cx| {
        cx.global::<WindowManager>()
            .get_window_menu_tabs(window_id)
            .map(<[_]>::to_vec)
    });
    assert_eq!(
        snapshot_after_no_change, initial_snapshot,
        "snapshot should be unchanged when tab state is unchanged"
    );

    cx.update(|cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this
                .tabs
                .first()
                .expect("expected initial editor tab")
                .clone();
            tab.update(cx, |tab, _| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.title = crate::fulgur::ui::tabs::editor_tab::TabTitle::named(
                        "menu-state-changed.md",
                    );
                }
            });
        });
    });
    invoke_process_window_state_updates(cx, window_id, &fulgur);
    let updated_snapshot = cx.update(|cx| {
        cx.global::<WindowManager>()
            .get_window_menu_tabs(window_id)
            .map(<[_]>::to_vec)
    });
    assert_ne!(
        updated_snapshot, initial_snapshot,
        "published snapshot should change after tab state update"
    );
    assert!(
        updated_snapshot.as_deref().is_some_and(|tabs| tabs
            .iter()
            .any(|t| t.title.as_ref() == "menu-state-changed.md")),
        "published snapshot should carry the new tab title"
    );
}

#[gpui_kit::test]
fn test_app_quit_persists_unsaved_buffers_of_every_window(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(cx, &state_path);
    cx.update(Fulgur::register_app_quit_state_save);
    let (window_id_one, fulgur_one) = open_window_with_fulgur(cx);
    let (window_id_two, fulgur_two) = open_window_with_fulgur(cx);
    dirty_every_tab(cx, window_id_one, &fulgur_one, "typed before logout");
    dirty_every_tab(cx, window_id_two, &fulgur_two, "typed before restart");

    cx.quit();

    let persisted = StateDb::open(&state_path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session");
    let mut contents: Vec<String> = persisted
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter_map(|tab| Some(tab.content.as_ref()?.to_text().into_owned()))
        .collect();
    contents.sort();
    assert_eq!(
        contents,
        vec!["typed before logout", "typed before restart"],
        "an OS-initiated quit must persist the unsaved buffers of every window"
    );
}

#[gpui_kit::test]
fn test_app_quit_without_windows_keeps_the_persisted_session(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(cx, &state_path);
    cx.update(Fulgur::register_app_quit_state_save);
    let (window_id, fulgur) = open_window_with_fulgur(cx);
    dirty_every_tab(cx, window_id, &fulgur, "saved when the last window closed");
    cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)
            .expect("test window");
        handle
            .update(cx, |_, window, cx| {
                fulgur.update(cx, |this, cx| this.save_state(cx, window))
            })
            .expect("update the test window")
            .expect("save the session");
        cx.update_global::<WindowManager, _>(|manager, _| manager.unregister(window_id));
    });

    cx.quit();

    let persisted = StateDb::open(&state_path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session");
    assert_eq!(
        persisted.windows.len(),
        1,
        "a quit with no registered window must not overwrite the session with an empty one"
    );
}

/// Replace one tab's text and mark it modified without letting deferred work run.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `window_id`: The window owning the tab
/// - `fulgur`: The `Fulgur` entity of that window
/// - `tab_id`: The tab to edit
/// - `text`: The unsaved text to put in the tab
fn dirty_tab_without_parking(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
    tab_id: TabId,
    text: &'static str,
) {
    let handle = find_window_handle(cx, window_id).expect("test window should be open");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| {
                let content = fulgur
                    .read(cx)
                    .editor_tab(tab_id, cx)
                    .expect("expected an editor tab")
                    .content
                    .clone();
                content.update(cx, |content, cx| {
                    content.set_value(text, window, cx);
                    cx.emit(InputEvent::Change);
                });
            })
            .expect("failed to edit the tab");
    });
}

/// Open a source window holding three unsaved tabs, and an empty target window.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
///
/// ### Returns
/// - `([(WindowId, Entity<Fulgur>); 2], Vec<TabId>)`: The source then the target, and the
///   source's tab ids, whose texts are "first", "second" and "third"
fn open_source_and_target(
    cx: &mut TestAppContext,
) -> ([(WindowId, Entity<Fulgur>); 2], Vec<TabId>) {
    let (source_id, source) = open_window_with_fulgur(cx);
    let (target_id, target) = open_window_with_fulgur(cx);
    let source_handle = find_window_handle(cx, source_id).expect("source window");
    let tab_ids: Vec<TabId> = cx.update(|cx| {
        source_handle
            .update(cx, |_, window, cx| {
                source.update(cx, |this, cx| {
                    this.new_tab(window, cx);
                    this.new_tab(window, cx);
                    this.tabs.iter().map(|tab| tab.read(cx).id()).collect()
                })
            })
            .expect("failed to add tabs")
    });
    for (tab_id, text) in tab_ids.iter().zip(["first", "second", "third"]) {
        dirty_tab_without_parking(cx, source_id, &source, *tab_id, text);
    }
    cx.run_until_parked();
    ([(source_id, source), (target_id, target)], tab_ids)
}

/// Read the text of every editor tab of a window, in tab order.
///
/// ### Arguments
/// - `fulgur`: The window to read
/// - `cx`: The application context
///
/// ### Returns
/// - `Vec<String>`: The buffer texts
fn editor_texts(fulgur: &Entity<Fulgur>, cx: &gpui_kit::App) -> Vec<String> {
    fulgur
        .read(cx)
        .tabs
        .iter()
        .filter_map(|tab| {
            Some(
                tab.read(cx)
                    .as_editor()?
                    .content
                    .read(cx)
                    .text()
                    .to_string(),
            )
        })
        .collect()
}

#[gpui_kit::test]
fn test_moving_two_tabs_in_a_row_keeps_both_without_a_render(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let ([(source_id, source), (target_id, target)], tab_ids) = open_source_and_target(cx);

    // gpui's test mode draws dirty windows when an update ends, so everything is checked
    // inside a single update: no window can be drawn before the assertions.
    cx.update(|cx| {
        Fulgur::move_tab_between_windows(tab_ids[0], source_id, target_id, cx);
        Fulgur::move_tab_between_windows(tab_ids[1], source_id, target_id, cx);

        assert_eq!(editor_texts(&source, cx), vec!["third"]);
        assert_eq!(editor_texts(&target, cx), vec!["", "first", "second"]);
        let received = target.read(cx);
        assert!(
            received
                .tabs
                .iter()
                .skip(1)
                .all(|tab| tab.read(cx).is_modified()),
            "moved tabs keep their unsaved state"
        );
    });
}

#[gpui_kit::test]
fn test_a_moved_tab_is_in_the_session_before_any_render(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(cx, &state_path);
    let ([(source_id, source), (target_id, _target)], tab_ids) = open_source_and_target(cx);
    let source_handle = find_window_handle(cx, source_id).expect("source window");

    cx.update(|cx| {
        Fulgur::move_tab_between_windows(tab_ids[0], source_id, target_id, cx);
        source_handle
            .update(cx, |_, window, cx| source.read(cx).save_state(cx, window))
            .expect("source window should be open")
            .expect("save the session");
    });

    let persisted = StateDb::open(&state_path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session");
    let mut texts: Vec<String> = persisted
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter_map(|tab| Some(tab.content.as_ref()?.to_text().into_owned()))
        .collect();
    texts.sort();
    assert_eq!(
        texts,
        vec!["first", "second", "third"],
        "every buffer must be persisted exactly once"
    );
}

#[gpui_kit::test]
fn test_sending_a_tab_to_a_closed_window_keeps_it_in_the_source(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let ([(_source_id, source), (target_id, _target)], tab_ids) = open_source_and_target(cx);
    let target_handle = find_window_handle(cx, target_id).expect("target window");
    cx.update(|cx| {
        target_handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("close the target window");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        source.update(cx, |this, cx| {
            this.send_tab_to_window(tab_ids[0], target_id, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        assert_eq!(editor_texts(&source, cx), vec!["first", "second", "third"]);
    });
}

#[gpui_kit::test]
fn test_move_tab_to_new_window_drops_source_tab_only_once_the_window_opened(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (source_window_id, source) = open_window_with_fulgur(cx);
    let source_handle = find_window_handle(cx, source_window_id).expect("source window");
    cx.update(|cx| {
        source_handle
            .update(cx, |_, window, cx| {
                source.update(cx, |this, cx| this.new_tab(window, cx));
            })
            .expect("failed to add a second tab");
    });
    dirty_every_tab(cx, source_window_id, &source, "unsaved notes");
    let moved_tab_id = cx.update(|cx| source.read(cx).tabs[1].read(cx).id());

    cx.update(|cx| source.update(cx, |this, cx| this.move_tab_to_new_window(moved_tab_id, cx)));
    assert!(
        cx.update(|cx| source.read(cx).tab_index_of(moved_tab_id, cx).is_some()),
        "the source must keep the tab until the new window is open"
    );
    dirty_tab_without_parking(
        cx,
        source_window_id,
        &source,
        moved_tab_id,
        "typed meanwhile",
    );

    cx.run_until_parked();
    let new_window = cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert_eq!(
            manager.window_count(),
            2,
            "the new window must be registered"
        );
        manager
            .get_all_windows()
            .into_iter()
            .filter_map(|weak| weak.upgrade())
            .find(|fulgur| fulgur.entity_id() != source.entity_id())
            .expect("the new window's Fulgur")
    });
    let (moved_text, moved_modified) = cx.update(|cx| {
        let new_fulgur = new_window.read(cx);
        assert_eq!(
            new_fulgur.tabs.len(),
            1,
            "the new window holds the moved tab"
        );
        let editor = new_fulgur.tabs[0]
            .read(cx)
            .as_editor()
            .expect("the moved tab is an editor tab");
        (editor.content.read(cx).text().to_string(), editor.modified)
    });
    assert_eq!(
        moved_text, "typed meanwhile",
        "text typed while the new window opens must move too"
    );
    assert!(moved_modified, "the moved tab keeps its unsaved state");

    assert!(
        cx.update(|cx| source
            .read(cx)
            .tabs
            .iter()
            .all(|tab| tab.read(cx).id() != moved_tab_id)),
        "the source drops the tab once the new window holds it"
    );
}

#[gpui_kit::test]
fn test_moving_the_only_tab_away_unregisters_the_emptied_window_and_keeps_the_session(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(cx, &state_path);
    cx.update(Fulgur::register_app_quit_state_save);
    let (source_window_id, source) = open_window_with_fulgur(cx);
    dirty_every_tab(cx, source_window_id, &source, "moved notes");
    let moved_tab_id = cx.update(|cx| source.read(cx).tabs[0].read(cx).id());

    cx.update(|cx| source.update(cx, |this, cx| this.move_tab_to_new_window(moved_tab_id, cx)));
    cx.run_until_parked();
    if let Some(source_handle) = find_window_handle(cx, source_window_id) {
        cx.update(|cx| {
            source_handle
                .update(cx, |_, window, cx| window.draw(cx).clear(cx))
                .expect("failed to draw the source window");
        });
    }
    cx.run_until_parked();

    let (new_window_id, new_window) = cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert!(
            manager.get_window(source_window_id).is_none(),
            "the emptied source window must be unregistered"
        );
        assert_eq!(
            manager.window_count(),
            1,
            "only the window holding the moved tab is left"
        );
        let new_window_id = manager.get_all_window_ids()[0];
        let new_window = manager
            .get_window(new_window_id)
            .and_then(|weak| weak.upgrade())
            .expect("the new window's Fulgur");
        assert_eq!(
            manager.get_window_name(new_window_id),
            None,
            "a lone window carries no name suffix"
        );
        (new_window_id, new_window)
    });
    assert!(
        find_window_handle(cx, source_window_id).is_none(),
        "the emptied source window must be closed"
    );
    cx.update(|cx| {
        new_window.update(cx, |this, _| {
            this.settings.app_settings.confirm_exit = false;
        });
    });

    let new_handle = find_window_handle(cx, new_window_id).expect("the new window");
    let mut visual_cx = VisualTestContext::from_window(new_handle, cx);
    assert!(
        visual_cx.simulate_close(),
        "closing the remaining window must be allowed"
    );
    cx.quit();

    let persisted = StateDb::open(&state_path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session");
    let contents: Vec<String> = persisted
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter_map(|tab| Some(tab.content.as_ref()?.to_text().into_owned()))
        .collect();
    assert_eq!(
        persisted.windows.len(),
        1,
        "closing the last real window must keep it in the session"
    );
    assert_eq!(
        contents,
        vec!["moved notes"],
        "the moved tab must survive into the next launch"
    );
}

#[gpui_kit::test]
fn test_window_removed_outside_the_close_lifecycle_is_unregistered(cx: &mut TestAppContext) {
    use super::system_menus::WindowMenuTab;

    setup_test_globals(cx);
    cx.update(WindowManager::register_window_closed_cleanup);
    let (removed_window_id, _removed) = open_window_with_fulgur(cx);
    let (remaining_window_id, _remaining) = open_window_with_fulgur(cx);
    cx.update(|cx| {
        cx.update_global::<WindowManager, _>(|manager, _| {
            manager.publish_window_menu_tabs(
                removed_window_id,
                vec![WindowMenuTab {
                    tab_id: TabId(0),
                    path: None,
                    title: "phantom.md".into(),
                }],
            );
        });
    });

    let handle = find_window_handle(cx, removed_window_id).expect("the window to remove");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("failed to remove the test window");
    });

    cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert!(
            manager.get_window(removed_window_id).is_none(),
            "a window removed without the close lifecycle must still be unregistered"
        );
        assert_eq!(manager.window_count(), 1);
        assert!(
            manager.get_window_menu_tabs(removed_window_id).is_none(),
            "the OS menus must stop listing the removed window's tabs"
        );
        assert_eq!(
            manager.get_window_name(remaining_window_id),
            None,
            "the remaining window must drop its name suffix"
        );
    });
}

#[gpui_kit::test]
fn test_window_count_ignores_windows_whose_fulgur_was_released(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (released_window_id, released) = open_window_with_fulgur(cx);
    let (remaining_window_id, _remaining) = open_window_with_fulgur(cx);
    drop(released);

    let handle = find_window_handle(cx, released_window_id).expect("the window to remove");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("failed to remove the test window");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let manager = cx.global::<WindowManager>();
        assert!(
            manager.get_window(released_window_id).is_some(),
            "without the close observer the stale entry stays registered"
        );
        assert_eq!(
            manager.window_count(),
            1,
            "a stale entry whose Fulgur was released must not count as an open window"
        );
        assert_eq!(manager.get_window_name(remaining_window_id), None);
    });
}

/// Build the remote location used by the cross-window remote lookup tests.
///
/// ### Returns
/// - `RemoteSpec`: A remote file with its user resolved
fn shared_remote_spec() -> RemoteSpec {
    RemoteSpec {
        host: "nas".to_string(),
        port: 22,
        user: Some("alice".to_string()),
        path: "/etc/app.conf".to_string(),
        password_in_url: None,
    }
}

/// Point the first tab of a window at a remote location.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `fulgur`: The window whose first tab is updated
/// - `spec`: The remote location to assign
fn set_first_tab_remote(cx: &mut TestAppContext, fulgur: &Entity<Fulgur>, spec: &RemoteSpec) {
    cx.update(|cx| {
        fulgur.update(cx, |fulgur, cx| {
            let tab = fulgur
                .tabs
                .first()
                .expect("expected initial editor tab")
                .clone();
            tab.update(cx, |tab, _| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.location = TabLocation::Remote(spec.clone());
                }
            });
        });
    });
}

#[gpui_kit::test]
fn test_find_window_with_remote_spec_matches_other_windows_only(cx: &mut TestAppContext) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let spec = shared_remote_spec();
    set_first_tab_remote(cx, &other_fulgur, &spec);
    cx.update(|cx| {
        let mut manager = WindowManager::new();
        manager.register(current_window_id, current_fulgur.downgrade());
        manager.register(other_window_id, other_fulgur.downgrade());
        assert_eq!(
            manager.find_window_with_remote_spec(&spec, current_window_id, cx),
            Some(other_window_id)
        );
        assert_eq!(
            manager.find_window_with_remote_spec(&spec, other_window_id, cx),
            None,
            "the current window must be ignored during cross-window lookup"
        );
        let other_user = RemoteSpec {
            user: Some("bob".to_string()),
            ..shared_remote_spec()
        };
        assert_eq!(
            manager.find_window_with_remote_spec(&other_user, current_window_id, cx),
            None,
            "the same path under another login is a different file"
        );
    });
}

#[gpui_kit::test]
fn test_do_open_remote_file_does_not_open_duplicate_when_open_in_another_window(
    cx: &mut TestAppContext,
) {
    setup_test_globals(cx);
    let (current_window_id, current_fulgur) = open_window_with_fulgur(cx);
    let (_other_window_id, other_fulgur) = open_window_with_fulgur(cx);
    let spec = shared_remote_spec();
    set_first_tab_remote(cx, &other_fulgur, &spec);
    let tab_count_before = cx.update(|cx| current_fulgur.read(cx).tabs.len());

    let displayed = cx.update(|cx| {
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == current_window_id)
            .expect("failed to locate target test window by id");
        handle
            .update(cx, |_, window, cx| {
                current_fulgur.update(cx, |this, cx| {
                    this.do_open_remote_file(window, cx, spec.clone());
                });
                window.notifications(cx).len()
            })
            .expect("failed to run do_open_remote_file on test window")
    });
    cx.run_until_parked();

    let (tab_count_after, connection_started) = cx.update(|cx| {
        let fulgur = current_fulgur.read(cx);
        (
            fulgur.tabs.len(),
            fulgur.last_failed_remote_open_url.is_some(),
        )
    });
    assert_eq!(tab_count_after, tab_count_before);
    assert!(
        !connection_started,
        "a remote file open in another window must not be loaded again"
    );
    assert_eq!(displayed, 1, "the user must be told where the file is open");
}
