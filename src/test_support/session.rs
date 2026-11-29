//! Production-like application sessions for workflow tests.

use super::driver::{UiDriver, bind_default_keys};
use super::{finish_window, init_test_app, test_settings, test_window_options};
use crate::fulgur::settings::Settings;
use crate::fulgur::shared_state::{SharedAppState, spawn_notification_consumer};
use crate::fulgur::state::{StateDb, WindowsState};
use crate::fulgur::window_manager::{WindowManager, mount_fulgur_window};
use crate::fulgur::{Fulgur, WindowInit};
use gpui_kit::{Entity, TestAppContext};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

/// Launch Fulgur with its session database in `dir` and open its first window.
///
/// ### Arguments
/// - `cx`: The test application context, standing for one process run
/// - `dir`: The directory holding the session database, shared across relaunches
///
/// ### Returns
/// - `UiDriver`: The driver of the launched window
pub fn launch_session(cx: &mut TestAppContext, dir: &Path) -> UiDriver {
    launch_session_with(cx, dir, |_| {})
}

/// Launch Fulgur with custom settings and its session database in `dir`.
///
/// ### Arguments
/// - `cx`: The test application context, standing for one process run
/// - `dir`: The directory holding the session database, shared across relaunches
/// - `customize`: Applied to the default test settings before they become global
///
/// ### Returns
/// - `UiDriver`: The driver of the launched window
///
/// ### Panics
/// - Panics if the session database cannot be opened or loaded, or the window cannot open.
pub fn launch_session_with(
    cx: &mut TestAppContext,
    dir: &Path,
    customize: impl FnOnce(&mut Settings),
) -> UiDriver {
    let db = StateDb::open(&dir.join(crate::fulgur::state::db::STATE_DB_FILE_NAME))
        .expect("open the session database");
    let (windows_state, db) = WindowsState::load_from_db(db).expect("load the stored session");
    let restore_state = Some(windows_state).filter(|state| !state.windows.is_empty());
    let mut settings = test_settings();
    customize(&mut settings);
    cx.update(|cx| {
        init_test_app(cx);
        let pending_files = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(SharedAppState::new(
            settings,
            pending_files,
            restore_state,
            Some(db),
        ));
        cx.set_global(WindowManager::new());
        WindowManager::register_window_closed_cleanup(cx);
        Fulgur::register_window_actions(cx);
        bind_default_keys(cx);
        Fulgur::register_app_quit_state_save(cx);
        spawn_notification_consumer(cx);
    });
    let fulgur_slot: RefCell<Option<Entity<Fulgur>>> = RefCell::new(None);
    let window = cx
        .update(|cx| {
            cx.open_window(test_window_options(), |window, cx| {
                let (fulgur, root) =
                    mount_fulgur_window(window, cx, WindowInit::Restore(0), |_, _| {});
                *fulgur_slot.borrow_mut() = Some(fulgur);
                root
            })
        })
        .expect("open the first window");
    let (fulgur, _handle, visual_cx) = finish_window(window.into(), fulgur_slot, cx);
    UiDriver::new(fulgur, visual_cx)
}
