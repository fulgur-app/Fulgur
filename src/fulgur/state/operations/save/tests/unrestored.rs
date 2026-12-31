use super::startup_snapshot;
use crate::fulgur::{
    Fulgur, WindowInit,
    shared_state::SharedAppState,
    state::{
        SnapshotKind, StateDb,
        persistence::{TabContent, TabState, WindowState, WindowsState},
    },
    window_manager::mount_fulgur_window,
};
use crate::test_support::{open_test_window_with, setup_test_globals};
use gpui_kit::{TestAppContext, WindowOptions};

/// Build a saved window holding one untitled tab with unsaved text.
///
/// ### Arguments
/// - `window_id`: The persisted identity of the window
/// - `text`: The unsaved text of its tab
///
/// ### Returns
/// - `WindowState`: The saved window
fn saved_window(window_id: i64, text: &str) -> WindowState {
    let tab = TabState {
        tab_id: 0,
        title: "Untitled".to_string(),
        file_path: None,
        content: Some(TabContent::from(text)),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    WindowState {
        window_id,
        ..startup_snapshot(tab).windows.remove(0)
    }
}

/// Save three windows, restore only the one at `opened`, then persist the next snapshot.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `opened`: The index of the only saved window that opens
fn assert_unopened_windows_stay_saved(cx: &mut TestAppContext, opened: usize) {
    setup_test_globals(cx);
    let mut db = StateDb::open_in_memory().expect("open in-memory state database");
    let saved = WindowsState {
        windows: vec![
            saved_window(30, "first draft"),
            saved_window(20, "second draft"),
            saved_window(10, "third draft"),
        ],
    };
    db.apply(&saved).expect("seed the session");
    cx.update(|cx| {
        *cx.global::<SharedAppState>().restore_state.borrow_mut() =
            saved.windows.into_iter().map(Some).collect();
    });
    let (_window, _fulgur) =
        open_test_window_with(cx, WindowOptions::default(), move |window, cx| {
            let (fulgur, root) =
                mount_fulgur_window(window, cx, WindowInit::Restore(opened), |_, _| {});
            (root, fulgur)
        });

    let snapshot = cx
        .update(|cx| Fulgur::build_session_snapshot(cx, SnapshotKind::Background))
        .expect("a window is registered");
    let stats = db.apply(&snapshot).expect("apply the snapshot");

    assert_eq!(stats.windows_deleted, 0, "no saved window may be deleted");
    assert_eq!(stats.tabs_deleted, 0, "no saved tab may be deleted");
    assert_eq!(
        stats.tabs_content_written, 0,
        "unsaved text already stored must not be rewritten"
    );
    assert!(
        stats.windows_written <= 1,
        "only the opened window may be rewritten, for its bounds: {stats:?}"
    );
    let stored: Vec<(i64, String)> = db
        .load()
        .expect("load the session")
        .windows
        .into_iter()
        .map(|mut window| {
            let content = window.tabs.remove(0).content.expect("unsaved text");
            (window.window_id, content.into_string())
        })
        .collect();
    assert_eq!(
        stored,
        [
            (30, "first draft".to_string()),
            (20, "second draft".to_string()),
            (10, "third draft".to_string()),
        ],
        "every window must keep its text and its place"
    );
}

#[gpui_kit::test]
fn test_windows_after_the_opened_one_stay_saved(cx: &mut TestAppContext) {
    assert_unopened_windows_stay_saved(cx, 0);
}

#[gpui_kit::test]
fn test_windows_around_the_opened_one_stay_saved(cx: &mut TestAppContext) {
    assert_unopened_windows_stay_saved(cx, 1);
}

#[gpui_kit::test]
fn test_windows_before_the_opened_one_stay_saved(cx: &mut TestAppContext) {
    assert_unopened_windows_stay_saved(cx, 2);
}
