use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::{
    Fulgur,
    languages::supported_languages::{SupportedLanguage, language_registry_name},
    shared_state::SharedAppState,
    state::{StateDb, StateWriter},
    sync::ssh::sftp::RemoteBaseline,
    tab::{Tab, TabId},
    ui::tabs::{
        editor_tab::{TabLocation, TabTransferData},
        tab_bar::CloseAllOtherTabs,
    },
    window_manager::WindowManager,
};
use gpui_kit::component::input::{InputEvent, Undo};
use gpui_kit::{App, BorrowAppContext, Context, Entity, TestAppContext, Window, point, px};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

use crate::test_support::setup_fulgur;

use crate::test_support::{
    dispatch_dialog_action, has_active_dialog, open_fulgur_with_root, setup_fulgur_with_root,
};
use gpui_kit::base::actions::Confirm;

/// Open additional editor tabs on top of the one the test window starts with
///
/// ### Arguments
/// - `fulgur`: The window state to add the tabs to
/// - `count`: How many tabs to open beyond the initial one
/// - `window`: The window context
/// - `cx`: The application context
///
/// ### Returns
/// - `Vec<TabId>`: The ids of every open tab, in tab-strip order
fn open_extra_tabs(
    fulgur: &mut Fulgur,
    count: usize,
    window: &mut Window,
    cx: &mut Context<Fulgur>,
) -> Vec<TabId> {
    for _ in 0..count {
        fulgur.new_tab(window, cx);
    }
    tab_ids(fulgur, cx)
}

/// Collect the ids of the currently open tabs
///
/// ### Arguments
/// - `fulgur`: The window state to read the tabs from
/// - `cx`: The application context
///
/// ### Returns
/// - `Vec<TabId>`: The ids of every open tab, in tab-strip order
fn tab_ids(fulgur: &Fulgur, cx: &App) -> Vec<TabId> {
    fulgur.tabs.iter().map(|t| t.read(cx).id()).collect()
}

/// Flag an editor tab as carrying unsaved changes
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `tab_id`: The id of the editor tab to flag
/// - `cx`: The application context
fn mark_tab_modified(fulgur: &Fulgur, tab_id: TabId, cx: &mut App) {
    fulgur
        .update_editor_tab(tab_id, cx, |editor, _| editor.modified = true)
        .expect("expected an editor tab to flag as modified");
}

// ========== new_tab tests ==========

#[gpui_kit::test]
fn test_new_tab_adds_tab_and_sets_as_active(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let initial_count = this.tabs.len();
            this.new_tab(window, cx);
            assert_eq!(this.tabs.len(), initial_count + 1);
            assert_eq!(this.active_tab_index(cx), Some(this.tabs.len() - 1));
        });
    });
}

#[gpui_kit::test]
fn test_new_tab_increments_next_tab_id(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let id_before = this.next_tab_id;
            this.new_tab(window, cx);
            assert_eq!(this.next_tab_id, id_before.next());
            this.new_tab(window, cx);
            assert_eq!(this.next_tab_id, id_before.next().next());
        });
    });
}

#[gpui_kit::test]
fn test_new_tab_produces_untitled_editor_tab_without_file_path(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            let last = this.tabs.last().expect("expected at least one tab");
            let editor = last.read(cx).as_editor().expect("expected an editor tab");
            assert!(editor.file_path().is_none());
            assert!(!editor.modified);
        });
    });
}

// ========== open_settings tests ==========

#[gpui_kit::test]
fn test_open_settings_adds_settings_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let initial_count = this.tabs.len();
            this.open_settings(window, cx);
            assert_eq!(this.tabs.len(), initial_count + 1);
            assert!(matches!(
                this.tabs.last().map(|t| t.read(cx)),
                Some(Tab::Settings(_))
            ));
        });
    });
}

#[gpui_kit::test]
fn test_open_settings_switches_to_existing_settings_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.open_settings(window, cx);
            let count_after_first = this.tabs.len();
            this.open_settings(window, cx);
            assert_eq!(this.tabs.len(), count_after_first);
        });
    });
}

// ========== close_tab tests ==========

#[gpui_kit::test]
fn test_close_tab_removes_unmodified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            let count_before = this.tabs.len();
            let tab_id = this.tabs.last().expect("expected tab").read(cx).id();
            this.close_tab(tab_id, window, cx);
            assert_eq!(this.tabs.len(), count_before - 1);
            assert!(!this.tabs.iter().any(|t| t.read(cx).id() == tab_id));
        });
    });
}

#[gpui_kit::test]
fn test_close_tab_is_noop_for_unknown_id(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let count_before = this.tabs.len();
            this.close_tab(TabId(u64::MAX), window, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

#[gpui_kit::test]
fn test_close_tab_keeps_active_index_valid_when_closing_before_active(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            // Start with one tab (index 0). Add a second tab (index 1) and switch to it.
            this.new_tab(window, cx);
            this.set_active_tab(1, window, cx);
            assert_eq!(this.active_tab_index(cx), Some(1));

            // Close the tab at index 0 (before the active one).
            let first_id = this.tabs[0].read(cx).id();
            this.close_tab(first_id, window, cx);

            // Active index must have shifted left by one.
            assert_eq!(this.active_tab_index(cx), Some(0));
        });
    });
}

#[gpui_kit::test]
fn test_close_last_tab_leaves_no_active_index(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            assert_eq!(this.tabs.len(), 1);
            let tab_id = this.tabs[0].read(cx).id();
            this.close_tab(tab_id, window, cx);
            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);
            assert_eq!(this.active_tab_index(cx), None);
        });
    });
}

// ========== set_active_tab tests ==========

#[gpui_kit::test]
fn test_set_active_tab_changes_active_index(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.set_active_tab(0, window, cx);
            assert_eq!(this.active_tab_index(cx), Some(0));
            this.set_active_tab(1, window, cx);
            assert_eq!(this.active_tab_index(cx), Some(1));
        });
    });
}

#[gpui_kit::test]
fn test_set_active_tab_is_noop_out_of_bounds(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let active_before = this.active_tab_index(cx);
            this.set_active_tab(usize::MAX, window, cx);
            assert_eq!(this.active_tab_index(cx), active_before);
        });
    });
}

// ========== activation side effects tests ==========

/// Give an editor tab a dirty local file whose external change awaits its activation
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `tab_id`: The id of the editor tab
/// - `path`: The local file the tab shows
/// - `cx`: The application context
fn queue_deferred_conflict(
    fulgur: &mut Fulgur,
    tab_id: TabId,
    path: &std::path::Path,
    cx: &mut App,
) {
    fulgur
        .update_editor_tab(tab_id, cx, |editor, _| {
            editor.location = TabLocation::Local(path.to_path_buf());
            editor.modified = true;
        })
        .expect("expected an editor tab to give a conflict");
    fulgur
        .file_watch_state
        .pending_conflicts
        .insert(path.to_path_buf());
}

/// Turn an editor tab into a log view tailing a file on disk
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `tab_id`: The id of the editor tab
/// - `path`: The existing log file to tail
/// - `window`: The window context
/// - `cx`: The application context
fn make_log_view(
    fulgur: &mut Fulgur,
    tab_id: TabId,
    path: &std::path::Path,
    window: &mut Window,
    cx: &mut Context<Fulgur>,
) {
    fulgur
        .update_editor_tab(tab_id, cx, |editor, _| {
            editor.location = TabLocation::Local(path.to_path_buf());
        })
        .expect("expected an editor tab to tail");
    fulgur.activate_log_view(tab_id, window, cx);
}

#[gpui_kit::test]
fn test_closing_the_active_tab_shows_the_neighbours_deferred_conflict(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("changed_on_disk.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 1, window, cx);
            queue_deferred_conflict(this, ids[0], &path, cx);
            this.close_tab(ids[1], window, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        let watch_state = &fulgur.read(cx).file_watch_state;
        assert!(
            !watch_state.pending_conflicts.contains(&path),
            "the neighbour taking over must consume its deferred conflict"
        );
        assert!(watch_state.open_conflict_dialogs.contains(&path));
    });
    assert!(has_active_dialog(&mut visual_cx));
}

#[gpui_kit::test]
fn test_close_fallback_skips_entry_effects_once_another_tab_took_over(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("changed_on_disk.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 1, window, cx);
            queue_deferred_conflict(this, ids[0], &path, cx);
            this.close_tab(ids[1], window, cx);
            this.new_tab(window, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        assert!(
            fulgur
                .read(cx)
                .file_watch_state
                .pending_conflicts
                .contains(&path),
            "a tab only briefly active during a close must keep its conflict for later"
        );
    });
    assert!(!has_active_dialog(&mut visual_cx));
}

#[gpui_kit::test]
fn test_new_tab_stops_and_closing_it_resumes_the_neighbouring_log_view(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("tail.log");
    std::fs::write(&path, "first line\n").expect("failed to write log file");

    let (log_tab_id, new_tab_id) = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let log_tab_id = tab_ids(this, cx)[0];
            make_log_view(this, log_tab_id, &path, window, cx);
            assert!(this.log_tail_cancel.contains_key(&log_tab_id));

            this.new_tab(window, cx);
            assert!(
                !this.log_tail_cancel.contains_key(&log_tab_id),
                "leaving a log view through a new tab must stop its polling"
            );
            (log_tab_id, tab_ids(this, cx)[1])
        })
    });

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.close_tab(new_tab_id, window, cx));
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, _cx| {
            assert_eq!(this.active_tab_id, Some(log_tab_id));
            assert!(
                this.log_tail_cancel.contains_key(&log_tab_id),
                "a log view taking over after a close must resume tailing"
            );
            this.stop_log_poll_task(log_tab_id);
        });
    });
}

// ========== close_other_tabs tests ==========

#[gpui_kit::test]
fn test_close_other_tabs_leaves_only_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // Three tabs total; make the middle one (index 1) active.
            this.set_active_tab(1, window, cx);
            let active_id = this.tabs[1].read(cx).id();

            this.close_other_tabs(active_id, window, cx);

            assert_eq!(this.tabs.len(), 1);
            assert_eq!(this.tabs[0].read(cx).id(), active_id);
            assert_eq!(this.active_tab_index(cx), Some(0));
        });
    });
}

#[gpui_kit::test]
fn test_close_other_tabs_is_noop_with_single_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            assert_eq!(this.tabs.len(), 1);
            let tab_id_before = this.tabs[0].read(cx).id();
            this.close_other_tabs(tab_id_before, window, cx);
            assert_eq!(this.tabs.len(), 1);
            assert_eq!(this.tabs[0].read(cx).id(), tab_id_before);
        });
    });
}

#[gpui_kit::test]
fn test_close_all_other_tabs_action_keeps_targeted_inactive_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            this.set_active_tab(0, window, cx);

            this.on_close_all_other_tabs_action(&CloseAllOtherTabs(ids[2]), window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[2]]);
            assert_eq!(this.active_tab_id, Some(ids[2]));
        });
    });
}

#[gpui_kit::test]
fn test_close_other_tabs_stops_at_modified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 3, window, cx);
            mark_tab_modified(this, ids[2], cx);

            this.close_other_tabs(ids[3], window, cx);

            // The unmodified tabs before it are gone, the modified tab halts
            // the loop behind its confirmation dialog, and the kept tab lives.
            assert_eq!(tab_ids(this, cx), vec![ids[2], ids[3]]);
            assert_eq!(this.active_tab_id, Some(ids[2]));
        });
    });
}

#[gpui_kit::test]
fn test_close_other_tabs_prompts_for_each_modified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let ids = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            mark_tab_modified(this, ids[0], cx);
            mark_tab_modified(this, ids[1], cx);
            this.close_other_tabs(ids[2], window, cx);
            ids
        })
    });
    assert!(has_active_dialog(&mut visual_cx));

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
    assert!(
        has_active_dialog(&mut visual_cx),
        "the second modified tab must get its own prompt"
    );
    visual_cx.update(|_, cx| assert_eq!(tab_ids(fulgur.read(cx), cx), vec![ids[1], ids[2]]));

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
    assert!(
        !has_active_dialog(&mut visual_cx),
        "confirming the last prompt must leave no dialog behind"
    );
    visual_cx.update(|_, cx| {
        let this = fulgur.read(cx);
        assert_eq!(tab_ids(this, cx), vec![ids[2]]);
        assert_eq!(this.active_tab_id, Some(ids[2]));
    });
}

#[gpui_kit::test]
fn test_close_all_tabs_prompts_for_each_modified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 1, window, cx);
            mark_tab_modified(this, ids[0], cx);
            mark_tab_modified(this, ids[1], cx);
            this.close_all_tabs(window, cx);
        });
    });

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
    assert!(
        has_active_dialog(&mut visual_cx),
        "the second modified tab must get its own prompt"
    );

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
    assert!(!has_active_dialog(&mut visual_cx));
    visual_cx.update(|_, cx| assert_eq!(fulgur.read(cx).tabs, [] as [Entity<Tab>; 0]));
}

#[gpui_kit::test]
fn test_close_other_tabs_is_noop_for_unknown_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            let missing_id = ids[2];
            this.remove_tab_by_id(missing_id, window, cx);
            let remaining = tab_ids(this, cx);

            this.close_other_tabs(missing_id, window, cx);

            assert_eq!(tab_ids(this, cx), remaining);
        });
    });
}

// ========== close_tabs_to_left tests ==========

#[gpui_kit::test]
fn test_close_tabs_to_left_removes_preceding_unmodified_tabs(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 3, window, cx);

            this.close_tabs_to_left(2, window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[2], ids[3]]);
            assert_eq!(this.active_tab_index(cx), Some(1));
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_left_is_noop_at_index_zero(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);

            this.close_tabs_to_left(0, window, cx);

            assert_eq!(tab_ids(this, cx), ids);
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_left_is_noop_for_out_of_range_index(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);

            this.close_tabs_to_left(ids.len(), window, cx);

            assert_eq!(tab_ids(this, cx), ids);
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_left_stops_at_modified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 3, window, cx);
            mark_tab_modified(this, ids[1], cx);

            this.close_tabs_to_left(3, window, cx);

            // The unmodified tab before it is gone, the modified tab halts the
            // loop behind its confirmation dialog, and the boundary tab lives.
            assert_eq!(tab_ids(this, cx), vec![ids[1], ids[2], ids[3]]);
            assert_eq!(this.active_tab_id, Some(ids[1]));
        });
    });
}

// ========== close_tabs_to_right tests ==========

#[gpui_kit::test]
fn test_close_tabs_to_right_removes_following_unmodified_tabs(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 3, window, cx);

            this.close_tabs_to_right(1, window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[0], ids[1]]);
            // The active tab was removed, so focus falls back onto the boundary.
            assert_eq!(this.active_tab_id, Some(ids[1]));
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_right_is_noop_at_last_index(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);

            this.close_tabs_to_right(ids.len() - 1, window, cx);

            assert_eq!(tab_ids(this, cx), ids);
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_right_is_noop_without_tabs(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let only_tab = this.tabs[0].read(cx).id();
            this.close_tab(only_tab, window, cx);
            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);

            this.close_tabs_to_right(0, window, cx);

            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_right_stops_at_modified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 3, window, cx);
            mark_tab_modified(this, ids[2], cx);

            this.close_tabs_to_right(0, window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[0], ids[2], ids[3]]);
            assert_eq!(this.active_tab_id, Some(ids[2]));
        });
    });
}

// ========== bulk close keeping a Markdown preview tests ==========

/// Turn an editor tab into Markdown and open its dedicated preview tab
///
/// ### Arguments
/// - `fulgur`: The window state owning the editor tab
/// - `source_id`: The id of the editor tab to preview
/// - `window`: The window context
/// - `cx`: The application context
///
/// ### Returns
/// - `TabId`: The id of the new preview tab, inserted right after its source
fn open_preview_for(
    fulgur: &mut Fulgur,
    source_id: TabId,
    window: &mut Window,
    cx: &mut Context<Fulgur>,
) -> TabId {
    let source_index = fulgur
        .tab_index_of(source_id, cx)
        .expect("expected the source tab to be open");
    fulgur.set_active_tab(source_index, window, cx);
    fulgur.update_active_editor_tab(cx, |editor, _| {
        editor.language = SupportedLanguage::Markdown;
    });
    fulgur.open_markdown_preview_tab(window, cx);
    let preview_id = fulgur
        .active_tab_id
        .expect("expected the preview to be active");
    assert_ne!(preview_id, source_id, "expected a preview tab to open");
    preview_id
}

#[gpui_kit::test]
fn test_close_other_tabs_keeping_a_preview_spares_its_source(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            let preview_id = open_preview_for(this, ids[1], window, cx);

            this.close_other_tabs(preview_id, window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[1], preview_id]);
            assert_eq!(this.active_tab_id, Some(preview_id));
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_left_of_a_preview_spares_its_source(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            let preview_id = open_preview_for(this, ids[1], window, cx);
            let preview_index = this
                .tab_index_of(preview_id, cx)
                .expect("expected the preview to be open");

            this.close_tabs_to_left(preview_index, window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[1], preview_id, ids[2]]);
            assert_eq!(this.active_tab_id, Some(preview_id));
        });
    });
}

#[gpui_kit::test]
fn test_close_tabs_to_right_of_a_preview_spares_its_source(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            let preview_id = open_preview_for(this, ids[1], window, cx);
            // Drag the preview in front of its source.
            this.tabs.swap(1, 2);
            assert_eq!(tab_ids(this, cx), vec![ids[0], preview_id, ids[1], ids[2]]);

            this.close_tabs_to_right(1, window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[0], preview_id, ids[1]]);
            assert_eq!(this.active_tab_id, Some(preview_id));
        });
    });
}

// ========== close_all_tabs tests ==========

#[gpui_kit::test]
fn test_close_all_tabs_removes_every_unmodified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            open_extra_tabs(this, 2, window, cx);

            this.close_all_tabs(window, cx);

            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);
            assert_eq!(this.active_tab_id, None);
            assert_eq!(this.active_tab_index(cx), None);
        });
    });
}

#[gpui_kit::test]
fn test_close_all_tabs_is_noop_without_tabs(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let only_tab = this.tabs[0].read(cx).id();
            this.close_tab(only_tab, window, cx);
            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);

            this.close_all_tabs(window, cx);

            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);
            assert_eq!(this.active_tab_id, None);
        });
    });
}

#[gpui_kit::test]
fn test_close_all_tabs_stops_at_modified_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_extra_tabs(this, 2, window, cx);
            mark_tab_modified(this, ids[1], cx);

            this.close_all_tabs(window, cx);

            assert_eq!(tab_ids(this, cx), vec![ids[1], ids[2]]);
            assert_eq!(this.active_tab_id, Some(ids[1]));
        });
    });
}

// ========== duplicate_tab tests ==========

#[gpui_kit::test]
fn test_duplicate_tab_inserts_copy_after_original_and_becomes_active(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let original_id = this.tabs[0].read(cx).id();
            this.duplicate_tab(0, window, cx);

            assert_eq!(this.tabs.len(), 2);
            assert_eq!(this.tabs[0].read(cx).id(), original_id);
            assert_ne!(this.tabs[1].read(cx).id(), original_id);
            assert_eq!(this.active_tab_index(cx), Some(1));
        });
    });
}

#[gpui_kit::test]
fn test_duplicate_tab_preserves_content_and_language(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Rust;
            });
            this.duplicate_tab(0, window, cx);

            let duplicate = this.tabs[1]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert_eq!(duplicate.language, SupportedLanguage::Rust);
            assert!(duplicate.file_path().is_none());
        });
    });
}

#[gpui_kit::test]
fn test_duplicate_tab_is_noop_for_settings_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.open_settings(window, cx);
            let settings_index = this
                .tabs
                .iter()
                .position(|t| matches!(t.read(cx), Tab::Settings(_)))
                .expect("expected settings tab");
            let count_before = this.tabs.len();
            this.duplicate_tab(settings_index, window, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

// ========== open_markdown_preview_tab tests ==========

#[gpui_kit::test]
fn test_open_markdown_preview_tab_creates_preview_tab_for_markdown_editor(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Markdown;
            });
            let count_before = this.tabs.len();
            this.open_markdown_preview_tab(window, cx);
            assert_eq!(this.tabs.len(), count_before + 1);
            assert!(
                this.tabs
                    .iter()
                    .any(|t| t.read(cx).as_markdown_preview().is_some())
            );
        });
    });
}

#[gpui_kit::test]
fn test_open_markdown_preview_tab_preview_is_inserted_after_editor(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Markdown;
            });
            let editor_index = this.active_tab_index(cx).expect("expected active tab");
            this.open_markdown_preview_tab(window, cx);
            assert!(matches!(
                this.tabs.get(editor_index + 1).map(|t| t.read(cx)),
                Some(Tab::MarkdownPreview(_))
            ));
        });
    });
}

#[gpui_kit::test]
fn test_open_markdown_preview_tab_toggle_removes_preview_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Markdown;
            });
            let count_before = this.tabs.len();
            this.open_markdown_preview_tab(window, cx);
            assert_eq!(this.tabs.len(), count_before + 1);
            this.open_markdown_preview_tab(window, cx);
            assert_eq!(this.tabs.len(), count_before);
            assert!(
                !this
                    .tabs
                    .iter()
                    .any(|t| t.read(cx).as_markdown_preview().is_some())
            );
        });
    });
}

/// Read the title of the first Markdown preview tab of a window
///
/// ### Arguments
/// - `fulgur`: The window state holding the preview
/// - `cx`: The application context
///
/// ### Returns
/// - `String`: The preview tab's title
fn preview_tab_title(fulgur: &Fulgur, cx: &App) -> String {
    fulgur
        .tabs
        .iter()
        .find(|tab| tab.read(cx).as_markdown_preview().is_some())
        .expect("expected a preview tab")
        .read(cx)
        .title(cx)
        .to_string()
}

#[gpui_kit::test]
fn test_preview_tab_title_follows_a_renamed_source(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Markdown;
            });
            let source_id = this.active_tab_id.expect("expected an active tab");
            let source_title = this.active_tab(cx).expect("active tab").title(cx);
            this.open_markdown_preview_tab(window, cx);
            assert_eq!(
                preview_tab_title(this, cx),
                format!("Preview - {source_title}")
            );

            assert!(this.rename_tab(source_id, "notes.md", window, cx));

            assert_eq!(preview_tab_title(this, cx), "Preview - notes.md");
        });
    });
}

#[gpui_kit::test]
fn test_preview_tab_title_follows_a_retargeted_source(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = std::env::temp_dir().join("fulgur_preview_title_docs");
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Markdown;
            });
            let source_id = this.active_tab_id.expect("expected an active tab");
            this.open_markdown_preview_tab(window, cx);

            this.update_editor_tab(source_id, cx, |editor, cx| {
                editor.retarget_local(dir.join("moved.md"), cx);
            });

            assert_eq!(preview_tab_title(this, cx), "Preview - moved.md");
        });
    });
}

#[gpui_kit::test]
fn test_open_markdown_preview_tab_is_noop_in_panel_mode(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings.editor_settings.markdown_settings.preview_mode =
                crate::fulgur::settings::MarkdownPreviewMode::Panel;
            this.update_active_editor_tab(cx, |editor, _| {
                editor.language = SupportedLanguage::Markdown;
            });
            let count_before = this.tabs.len();
            this.open_markdown_preview_tab(window, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

#[gpui_kit::test]
fn test_open_markdown_preview_tab_is_noop_without_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.active_tab_id = None;
            let count_before = this.tabs.len();
            this.open_markdown_preview_tab(window, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

// ========== maybe_open_markdown_preview_for_editor tests ==========

#[gpui_kit::test]
fn test_maybe_open_markdown_preview_for_editor_inserts_preview_for_markdown(
    cx: &mut TestAppContext,
) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor) = tab.as_editor_mut() {
                        editor.language = SupportedLanguage::Markdown;
                    }
                });
            let count_before = this.tabs.len();
            this.maybe_open_markdown_preview_for_editor(0, cx);
            assert_eq!(this.tabs.len(), count_before + 1);
            assert!(matches!(
                this.tabs.get(1).map(|t| t.read(cx)),
                Some(Tab::MarkdownPreview(_))
            ));
        });
    });
}

#[gpui_kit::test]
fn test_maybe_open_markdown_preview_for_editor_skips_non_markdown(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            // Default language is Plain, no preview tab should be inserted
            let count_before = this.tabs.len();
            this.maybe_open_markdown_preview_for_editor(0, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

#[gpui_kit::test]
fn test_maybe_open_markdown_preview_for_editor_is_noop_when_disabled(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings
                .editor_settings
                .markdown_settings
                .show_markdown_preview = false;
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor) = tab.as_editor_mut() {
                        editor.language = SupportedLanguage::Markdown;
                    }
                });
            let count_before = this.tabs.len();
            this.maybe_open_markdown_preview_for_editor(0, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

// ========== insert_preview_tabs_for_markdown tests ==========

#[gpui_kit::test]
fn test_insert_preview_tabs_for_markdown_adds_preview_tabs_for_all_markdown_editors(
    cx: &mut TestAppContext,
) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor) = tab.as_editor_mut() {
                        editor.language = SupportedLanguage::Markdown;
                    }
                });
            this.new_tab(window, cx);
            this.tabs
                .last()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor) = tab.as_editor_mut() {
                        editor.language = SupportedLanguage::Markdown;
                    }
                });
            assert_eq!(this.tabs.len(), 2);
            this.insert_preview_tabs_for_markdown(cx);
            assert_eq!(this.tabs.len(), 4);
            assert_eq!(
                this.tabs
                    .iter()
                    .filter(|t| t.read(cx).as_markdown_preview().is_some())
                    .count(),
                2
            );
        });
    });
}

#[gpui_kit::test]
fn test_insert_preview_tabs_for_markdown_is_noop_when_disabled(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings
                .editor_settings
                .markdown_settings
                .show_markdown_preview = false;
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor) = tab.as_editor_mut() {
                        editor.language = SupportedLanguage::Markdown;
                    }
                });
            let count_before = this.tabs.len();
            this.insert_preview_tabs_for_markdown(cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

// ========== panel mode show_markdown_preview flag tests ==========

#[gpui_kit::test]
fn test_panel_preview_flag_is_true_by_default(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            assert!(
                this.get_active_editor_tab(cx)
                    .is_some_and(|e| e.show_markdown_preview),
                "show_markdown_preview should default to true"
            );
        });
    });
}

#[gpui_kit::test]
fn test_panel_preview_flag_can_be_toggled(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let initial = this
                .get_active_editor_tab(cx)
                .is_some_and(|e| e.show_markdown_preview);
            this.update_active_editor_tab(cx, |editor, _| {
                editor.show_markdown_preview = !editor.show_markdown_preview;
            });
            cx.notify();
            let after = this
                .get_active_editor_tab(cx)
                .is_some_and(|e| e.show_markdown_preview);
            assert_ne!(initial, after, "show_markdown_preview should toggle");
        });
    });
}

// ========== tab-entity modified tracking tests ==========

#[gpui_kit::test]
fn test_tab_entity_updates_modified_on_input_change(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let editor_content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert!(!editor.modified, "fresh tab should start as unmodified");
            editor.content.clone()
        })
    });

    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("changed in active tab", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert!(
                editor.modified,
                "InputEvent::Change should update modified state through the tab's own subscription"
            );
        });
    });
}

#[gpui_kit::test]
fn test_force_language_keeps_content_entity_and_subscription(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let content_before = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0].clone().update(cx, |tab, cx| {
                tab.choose_language(cx, SupportedLanguage::Rust);
            });
        });
    });

    let content_after = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });

    assert_eq!(
        content_before.entity_id(),
        content_after.entity_id(),
        "force_language must swap the grammar in place, not rebuild the EditorState"
    );

    visual_cx.update(|window, cx| {
        content_after.update(cx, |input_state, cx| {
            input_state.set_value("edited after language change", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert_eq!(editor.language, SupportedLanguage::Rust);
            assert!(
                editor.modified,
                "InputEvent::Change must still update modified state after a language change"
            );
        });
    });
}

/// Name the first tab, pick a language for it, then rename it.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `name`: The name the tab has when the language is picked
/// - `picked`: The picked language
/// - `new_name`: The name given afterwards
///
/// ### Returns
/// - `SupportedLanguage`: The language of the tab after the rename
fn language_after_rename(
    cx: &mut TestAppContext,
    name: &str,
    picked: SupportedLanguage,
    new_name: &str,
) -> SupportedLanguage {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let tab = fulgur.read_with(&visual_cx, |this, _| this.tabs[0].clone());
    visual_cx.update(|_window, cx| {
        tab.update(cx, |tab, cx| {
            assert!(tab.rename_editor(name, cx));
            tab.choose_language(cx, picked);
            assert!(tab.rename_editor(new_name, cx));
            tab.as_editor().expect("expected editor tab").language
        })
    })
}

#[gpui_kit::test]
fn test_picked_language_survives_a_rename_that_says_nothing_new(cx: &mut TestAppContext) {
    let language = language_after_rename(cx, "deploy", SupportedLanguage::Bash, "deploy.txt");
    assert_eq!(language, SupportedLanguage::Bash);
}

#[gpui_kit::test]
fn test_picked_language_yields_to_a_name_of_another_language(cx: &mut TestAppContext) {
    let language = language_after_rename(cx, "deploy", SupportedLanguage::Bash, "Dockerfile");
    assert_eq!(language, SupportedLanguage::Dockerfile);
}

#[gpui_kit::test]
fn test_picked_language_follows_a_duplicate_and_a_window_transfer(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0].clone().update(cx, |tab, cx| {
                tab.choose_language(cx, SupportedLanguage::Bash);
            });
            this.duplicate_tab(0, window, cx);
            let source = this.tabs[0].read(cx).id();
            let data = this
                .extract_tab_transfer_data(source, cx)
                .expect("expected transfer data");
            this.receive_transferred_tab(data, window, cx);
            for tab in &this.tabs {
                let editor = tab.read(cx).as_editor().expect("expected editor tab");
                assert_eq!(editor.language, SupportedLanguage::Bash);
                assert_eq!(editor.language_override, Some(SupportedLanguage::Bash));
            }
            assert_eq!(this.tabs.len(), 3);
        });
    });
}

#[gpui_kit::test]
fn test_force_language_rebuilds_the_highlighter(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    let content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });

    // `EditorState` exposes no reader for its highlighter, so observe the
    // factory it builds one from instead. Returning `None` keeps the highlighter
    // slot empty, which is enough to record every build attempt.
    let requested: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let recorder = requested.clone();
    visual_cx.update(|_window, cx| {
        content.update(cx, |input_state, cx| {
            input_state.set_highlighter_factory(
                Rc::new(move |language: &str| {
                    recorder.borrow_mut().push(language.to_string());
                    None
                }),
                cx,
            );
        });
    });
    visual_cx.run_until_parked();
    requested.borrow_mut().clear();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0].clone().update(cx, |tab, cx| {
                tab.choose_language(cx, SupportedLanguage::Rust);
            });
        });
    });
    visual_cx.run_until_parked();

    let expected = language_registry_name(&SupportedLanguage::Rust);
    assert!(
        requested.borrow().iter().any(|name| name == expected),
        "force_language must rebuild the highlighter for {expected}, but the \
         factory was only asked for {:?}",
        requested.borrow()
    );
}

#[gpui_kit::test]
fn test_force_language_preserves_undo_history_and_scroll(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    let content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });

    // Type through the editable path so the edit lands on the undo stack. The
    // text is long enough to overflow the viewport, so the caret-following
    // scroll leaves the buffer scrolled away from the origin.
    let typed = format!("{}\ntyped by the user", "filler line\n".repeat(200));
    visual_cx.update(|window, cx| {
        content.update(cx, |input_state, cx| {
            input_state.focus(window, cx);
            input_state.insert(typed, window, cx);
        });
    });
    visual_cx.run_until_parked();

    let scroll_before = visual_cx.update(|_window, cx| content.read(cx).scroll_offset());
    assert_ne!(
        scroll_before,
        point(px(0.), px(0.)),
        "the test needs a non-zero scroll offset to be meaningful"
    );

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs[0].clone().update(cx, |tab, cx| {
                tab.choose_language(cx, SupportedLanguage::Rust);
            });
        });
    });
    visual_cx.run_until_parked();

    assert_eq!(
        visual_cx.update(|_window, cx| content.read(cx).scroll_offset()),
        scroll_before,
        "force_language must not reset the scroll offset"
    );

    visual_cx.update(|_window, cx| {
        assert!(
            content
                .read(cx)
                .text()
                .to_string()
                .contains("typed by the user"),
            "the typed text must be present before undo, otherwise the undo assertion is vacuous"
        );
    });

    visual_cx.dispatch_action(Undo);
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        assert!(
            !content
                .read(cx)
                .text()
                .to_string()
                .contains("typed by the user"),
            "undo history must survive a language change"
        );
    });
}

#[gpui_kit::test]
fn test_large_file_tab_keeps_modified_after_restoring_original_content(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let editor_content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.large_file = true;
            });
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });

    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("changed in large file", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert!(
                editor.modified,
                "large-file tab should be marked modified on change"
            );
        });
    });

    // Restore the original (empty) content: the large-file flag must stay set
    // because the per-change fingerprint is intentionally skipped.
    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert!(
                editor.modified,
                "large-file modified flag must stay set until save or reload"
            );
        });
    });
}

#[gpui_kit::test]
fn test_modified_detected_for_same_length_edit(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let editor_content = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.set_original_content_from_str("abc");
            });
            this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab")
                .content
                .clone()
        })
    });

    // Same byte length as the baseline: the length fast path cannot answer,
    // so the content hash must still detect the difference.
    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("abd", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert!(
                editor.modified,
                "a same-length edit must still be detected as modified"
            );
        });
    });

    visual_cx.update(|window, cx| {
        editor_content.update(cx, |input_state, cx| {
            input_state.set_value("abc", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            assert!(
                !editor.modified,
                "restoring the baseline content must clear the modified flag"
            );
        });
    });
}

// ========== reorder_tab tests ==========

#[gpui_kit::test]
fn test_reorder_tab_moves_tab_backward(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // tabs: [0, 1, 2]; move tab at index 2 to slot 0
            let id_2 = this.tabs[2].read(cx).id();
            this.reorder_tab(2, 0, window, cx);
            assert_eq!(
                this.tabs[0].read(cx).id(),
                id_2,
                "tab moved backward should be at position 0"
            );
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_moves_tab_forward(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // tabs: [0, 1, 2]; move tab at index 0 to slot 3 (after last)
            let id_0 = this.tabs[0].read(cx).id();
            this.reorder_tab(0, 3, window, cx);
            assert_eq!(
                this.tabs[2].read(cx).id(),
                id_0,
                "tab moved forward should be at last position"
            );
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_noop_when_to_equals_from(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            let ids_before: Vec<crate::fulgur::tab::TabId> =
                this.tabs.iter().map(|t| t.read(cx).id()).collect();
            this.reorder_tab(1, 1, window, cx);
            let ids_after: Vec<crate::fulgur::tab::TabId> =
                this.tabs.iter().map(|t| t.read(cx).id()).collect();
            assert_eq!(ids_before, ids_after, "to == from should be a no-op");
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_noop_when_to_equals_from_plus_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            let ids_before: Vec<crate::fulgur::tab::TabId> =
                this.tabs.iter().map(|t| t.read(cx).id()).collect();
            // to == from+1 means inserting immediately after the tab, which is its current position
            this.reorder_tab(1, 2, window, cx);
            let ids_after: Vec<crate::fulgur::tab::TabId> =
                this.tabs.iter().map(|t| t.read(cx).id()).collect();
            assert_eq!(ids_before, ids_after, "to == from+1 should be a no-op");
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_noop_when_from_out_of_bounds(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let count_before = this.tabs.len();
            this.reorder_tab(usize::MAX, 0, window, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_noop_when_to_out_of_bounds(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let count_before = this.tabs.len();
            this.reorder_tab(0, usize::MAX, window, cx);
            assert_eq!(this.tabs.len(), count_before);
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_active_index_follows_moved_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // tabs: [0*, 1, 2]; active = 0; move tab 0 to slot 3
            this.set_active_tab(0, window, cx);
            this.reorder_tab(0, 3, window, cx);
            // After remove: [1, 2]; insert_at = 3-1 = 2 → [1, 2, 0*]; active should be 2
            assert_eq!(
                this.active_tab_index(cx),
                Some(2),
                "active index should follow the moved tab"
            );
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_active_index_decrements_when_earlier_tab_moves_past(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // tabs: [0, 1*, 2]; active = 1; move tab 0 past active to slot 3
            this.set_active_tab(1, window, cx);
            this.reorder_tab(0, 3, window, cx);
            // from(0) < active(1), insert_at(2) >= active(1) → active - 1 = 0
            assert_eq!(
                this.active_tab_index(cx),
                Some(0),
                "active index should decrement when a preceding tab moves past it"
            );
        });
    });
}

#[gpui_kit::test]
fn test_reorder_tab_active_index_increments_when_later_tab_moves_before(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // tabs: [0, 1*, 2]; active = 1; move tab 2 before active to slot 0
            this.set_active_tab(1, window, cx);
            this.reorder_tab(2, 0, window, cx);
            // from(2) > active(1), insert_at(0) <= active(1) → active + 1 = 2
            assert_eq!(
                this.active_tab_index(cx),
                Some(2),
                "active index should increment when a following tab moves before it"
            );
        });
    });
}

// ========== handle_tab_drop tests ==========

#[gpui_kit::test]
fn test_handle_tab_drop_reorders_tab_to_target_slot(cx: &mut TestAppContext) {
    use crate::fulgur::ui::tabs::tab_drag::DraggedTab;
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            let id_2 = this.tabs[2].read(cx).id();
            let dragged = DraggedTab {
                tab_id: id_2,
                title: "test.rs".into(),
                is_modified: false,
            };
            this.handle_tab_drop(&dragged, 0, window, cx);
            assert_eq!(
                this.tabs[0].read(cx).id(),
                id_2,
                "dropped tab should land at slot 0"
            );
        });
    });
}

// ========== send-to: helpers ==========

fn make_transfer_data() -> TabTransferData {
    TabTransferData {
        title: crate::fulgur::ui::tabs::editor_tab::TabTitle::named("sent.rs"),
        content: "let x = 42;".to_string(),
        location: crate::fulgur::ui::tabs::editor_tab::TabLocation::Untitled,
        modified: false,
        original_content_hash: crate::fulgur::ui::tabs::editor_tab::content_fingerprint_from_str(
            "let x = 42;",
        )
        .0,
        original_content_len: "let x = 42;".len(),
        saved_baseline_known: true,
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        saved_line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Rust,
        language_override: None,
        soft_wrap_override: None,
        show_markdown_toolbar: false,
        show_markdown_preview: false,
        file_size_bytes: None,
        file_last_modified: None,
        file_missing: false,
        remote_baseline: RemoteBaseline::default(),
        selections: Vec::new(),
        csv_view_mode: crate::fulgur::ui::tabs::editor_tab::CsvViewMode::Text,
        csv_delimiter: b',',
        color_tag: None,
        log_view: false,
        read_only: false,
        awaiting_content: false,
        search: None,
        color_picker: None,
        word_count_choice: None,
    }
}

// ========== extract_tab_transfer_data() tests ==========

#[gpui_kit::test]
fn test_extract_transfer_data_returns_none_for_missing_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        let result = fulgur.update(cx, |this, cx| {
            this.extract_tab_transfer_data(crate::fulgur::tab::TabId(9999), cx)
        });
        assert!(result.is_none(), "unknown tab id must return None");
    });
}

#[gpui_kit::test]
fn test_extract_transfer_data_captures_content_and_metadata(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        // The initial tab created by setup_fulgur has id=0 and empty content
        let data = fulgur
            .update(cx, |this, cx| {
                this.extract_tab_transfer_data(crate::fulgur::tab::TabId(0), cx)
            })
            .expect("should extract data from the initial tab");
        assert_eq!(data.content, "");
        assert!(data.location.is_untitled());
        assert!(!data.modified);
        assert_eq!(data.encoding, "UTF-8");
        assert_eq!(data.language, SupportedLanguage::Plain);
    });
}

// ========== receive_transferred_tab() tests ==========

#[gpui_kit::test]
fn test_receive_transferred_tab_adds_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let count_before = this.tabs.len();
            this.receive_transferred_tab(make_transfer_data(), window, cx);
            assert_eq!(this.tabs.len(), count_before + 1);
        });
    });
}

#[gpui_kit::test]
fn test_receive_transferred_tab_sets_as_active(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.receive_transferred_tab(make_transfer_data(), window, cx);
            assert_eq!(
                this.active_tab_index(cx),
                Some(this.tabs.len() - 1),
                "transferred tab must become the active tab"
            );
        });
    });
}

#[gpui_kit::test]
fn test_receive_transferred_tab_preserves_content(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.receive_transferred_tab(make_transfer_data(), window, cx);
            let last = this.tabs.len() - 1;
            let editor = this.tabs[last]
                .read(cx)
                .as_editor()
                .expect("transferred tab must be an editor tab");
            assert_eq!(editor.content.read(cx).text().to_string(), "let x = 42;");
            assert_eq!(editor.language, SupportedLanguage::Rust);
        });
    });
}

#[gpui_kit::test]
fn test_tab_transfer_keeps_every_caret_and_selection_direction(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let selections = vec![(6..10, true), (2..2, false), (13..13, false)];
    let source = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.get_active_editor_tab(cx)
                .expect("expected the initial editor tab")
                .content
                .clone()
        })
    });
    visual_cx.update(|window, cx| {
        source.update(cx, |state, cx| {
            state.set_value("alpha\nbeta\ngamma\n", window, cx);
            state.set_selections(selections.clone(), cx);
        });
    });
    assert_eq!(
        visual_cx.update(|_window, cx| source.read(cx).selections()),
        selections,
        "the source editor must hold two carets plus a reversed selection"
    );

    let transferred = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let data = this
                .extract_tab_transfer_data(TabId(0), cx)
                .expect("expected an editor tab to transfer");
            this.receive_transferred_tab(data, window, cx);
            this.get_active_editor_tab(cx)
                .expect("expected the transferred tab to be active")
                .content
                .clone()
        })
    });
    assert_eq!(
        visual_cx.update(|_window, cx| transferred.read(cx).selections()),
        selections,
        "the new tab must start with every selection of the source"
    );
}

#[gpui_kit::test]
fn test_receive_transferred_tab_increments_tab_id(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let id_before = this.next_tab_id;
            this.receive_transferred_tab(make_transfer_data(), window, cx);
            assert_eq!(
                this.next_tab_id,
                id_before.next(),
                "next_tab_id must increment after transfer"
            );
        });
    });
}

/// Receive a soft-wrapped tab, draw it until its wrapping settles, and check its caret shows.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `text`: The content of the tab
/// - `caret`: The byte offset the caret is transferred at
fn assert_transferred_caret_in_view(cx: &mut TestAppContext, text: String, caret: usize) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let line_count = text.lines().count();
    let content = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings.editor_settings.soft_wrap = true;
            let mut data = make_transfer_data();
            data.content = text;
            data.selections = vec![(caret..caret, false)];
            this.receive_transferred_tab(data, window, cx);
            this.get_active_editor_tab(cx)
                .expect("expected the transferred tab to be active")
                .content
                .clone()
        })
    });

    visual_cx.run_until_parked();
    let settled = (0..2000).any(|_| {
        visual_cx.update(|window, cx| {
            let pending_callbacks = window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
            pending_callbacks == 0
        })
    });
    assert!(settled, "the frames must stop once the text is wrapped");

    visual_cx.update(|_window, cx| {
        let state = content.read(cx);
        assert_eq!(state.selections(), vec![(caret..caret, false)]);
        let line_height = state.line_height().expect("the editor must be laid out");
        let row_count = state.display_map().wrap_row_count();
        assert!(
            row_count > line_count + 1,
            "the long lines must wrap, got {row_count}"
        );
        let caret_row = state.display_map().offset_to_display_row(caret, false);
        #[allow(clippy::cast_precision_loss)]
        let caret_top = state.scroll_offset().y + line_height * caret_row as f32;
        assert!(
            caret_top >= px(0.) && caret_top + line_height <= state.input_bounds().size.height,
            "the caret must be in view, got {caret_top:?}"
        );
    });
}

#[gpui_kit::test]
fn test_receive_transferred_tab_scrolls_to_a_caret_on_the_last_row(cx: &mut TestAppContext) {
    let text = format!("{}\n", "word ".repeat(200)).repeat(300);
    let caret = text.len();
    assert_transferred_caret_in_view(cx, text, caret);
}

#[gpui_kit::test]
fn test_receive_transferred_tab_scrolls_to_a_caret_mid_text(cx: &mut TestAppContext) {
    let text = format!("{}\n", "word ".repeat(200)).repeat(300);
    let caret = text.len() / 2;
    assert_transferred_caret_in_view(cx, text, caret);
}

// ========== release_sent_tab() tests ==========

#[gpui_kit::test]
fn test_release_sent_tab_removes_correct_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            // Add a second tab so closing the first leaves one remaining
            this.new_tab(window, cx);
            let first_id = this.tabs[0].read(cx).id();
            this.release_sent_tab(first_id, window, cx);
            assert!(
                this.tabs.iter().all(|t| t.read(cx).id() != first_id),
                "removed tab must not appear in the tab list"
            );
        });
    });
}

#[gpui_kit::test]
fn test_release_sent_tab_closes_window_when_last_tab(cx: &mut TestAppContext) {
    let (fulgur, handle, mut visual_cx) = open_fulgur_with_root(cx);
    let window_id = handle.window_id();
    let state_db = StateDb::open_in_memory().expect("failed to open in-memory state database");
    cx.update(|cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.state_writer = Arc::new(StateWriter::new(
                Some(state_db),
                shared.notification_tx.clone(),
            ));
        });
        cx.update_global::<WindowManager, _>(|manager, _| {
            manager.register(window_id, fulgur.downgrade());
        });
    });
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            // Exactly one tab exists by default
            assert_eq!(this.tabs.len(), 1, "setup should start with one tab");
            let only_tab_id = this.tabs[0].read(cx).id();
            // Should not panic and should empty the tab list before closing the window
            this.release_sent_tab(only_tab_id, window, cx);
            assert!(
                this.tabs.is_empty(),
                "all tabs must be gone when the only tab is sent away"
            );
        });
    });
    cx.update(|cx| {
        assert!(
            cx.windows()
                .iter()
                .all(|open| open.window_id() != window_id),
            "the emptied window must close"
        );
        assert!(
            cx.global::<WindowManager>().get_window(window_id).is_none(),
            "the emptied window must be unregistered"
        );
    });
}

#[gpui_kit::test]
fn test_large_unpersistable_tabs_detects_modified_large_local_file(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let (tab_id, content) = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| {
                editor.large_file = true;
                editor.location = TabLocation::Local(PathBuf::from("/tmp/huge.log"));
            });
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            (editor.id, editor.content.clone())
        })
    });

    visual_cx.update(|window, cx| {
        content.update(cx, |input_state, cx| {
            input_state.set_value("edited large content", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            assert_eq!(
                this.large_unpersistable_tabs(cx),
                vec![tab_id],
                "a modified large local tab must be flagged for a close warning"
            );
        });
    });
}

/// Give the first tab a location, flag it as a large file, then type into it.
///
/// ### Arguments
/// - `cx`: The GPUI test application context
/// - `location`: The location assigned to the first tab
/// - `persist_unsaved_buffers`: The value of the unsaved buffer persistence setting
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext, Vec<TabId>, TabId)`: The window, its context, the
///   tabs flagged for a large-file close warning, and the first tab's id
fn flagged_large_dirty_tab(
    cx: &mut TestAppContext,
    location: TabLocation,
    persist_unsaved_buffers: bool,
) -> (
    Entity<Fulgur>,
    gpui_kit::VisualTestContext,
    Vec<TabId>,
    TabId,
) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let (tab_id, content) = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings.app_settings.persist_unsaved_buffers = persist_unsaved_buffers;
            this.update_active_editor_tab(cx, |editor, _| {
                editor.large_file = true;
                editor.location = location;
            });
            let editor = this.tabs[0]
                .read(cx)
                .as_editor()
                .expect("expected editor tab");
            (editor.id, editor.content.clone())
        })
    });
    visual_cx.update(|window, cx| {
        content.update(cx, |input_state, cx| {
            input_state.set_value("edited large content", window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    visual_cx.run_until_parked();
    let flagged = fulgur.read_with(&visual_cx, Fulgur::large_unpersistable_tabs);
    (fulgur, visual_cx, flagged, tab_id)
}

#[gpui_kit::test]
fn test_large_unpersistable_tabs_flags_untitled_tabs(cx: &mut TestAppContext) {
    let (_, _, flagged, tab_id) = flagged_large_dirty_tab(cx, TabLocation::Untitled, true);
    assert_eq!(
        flagged,
        vec![tab_id],
        "a large untitled buffer has no other copy, so it must be offered a save"
    );
}

#[gpui_kit::test]
fn test_large_unpersistable_tabs_flags_shared_tabs(cx: &mut TestAppContext) {
    let origin = crate::fulgur::sync::share::ShareOrigin {
        source_device_name: Some("Work laptop".to_string()),
        shared_at: None,
        size_bytes: 13,
    };
    let (_, _, flagged, tab_id) = flagged_large_dirty_tab(cx, TabLocation::Shared(origin), true);
    assert_eq!(flagged, vec![tab_id]);
}

#[gpui_kit::test]
fn test_large_unpersistable_tabs_flags_dirty_remote_tabs(cx: &mut TestAppContext) {
    let spec = crate::fulgur::sync::ssh::url::RemoteSpec {
        host: "example.com".to_string(),
        port: 22,
        user: Some("alice".to_string()),
        path: "/srv/huge.log".to_string(),
        password_in_url: None,
    };
    let (_, _, flagged, tab_id) = flagged_large_dirty_tab(cx, TabLocation::Remote(spec), true);
    assert_eq!(flagged, vec![tab_id]);
}

#[gpui_kit::test]
fn test_large_unpersistable_tabs_is_empty_with_persistence_off(cx: &mut TestAppContext) {
    let (_, _, flagged, _) = flagged_large_dirty_tab(
        cx,
        TabLocation::Local(PathBuf::from("/tmp/huge.log")),
        false,
    );
    assert!(
        flagged.is_empty(),
        "with persistence off every unsaved buffer is dropped by design, whatever its size"
    );
}

#[gpui_kit::test]
fn test_large_unpersistable_tabs_excludes_unmodified_local_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("huge.log");
    std::fs::write(&path, "edited large content").expect("failed to write test file");
    let (fulgur, mut visual_cx, _, _) = flagged_large_dirty_tab(cx, TabLocation::Untitled, true);

    // Give it an existing local file and mark it saved: the file holds the content.
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.location = TabLocation::Local(path.clone());
                editor.mark_as_saved(cx);
            });
            assert!(
                this.large_unpersistable_tabs(cx).is_empty(),
                "an unmodified large local tab must not be flagged for a close warning"
            );
        });
    });

    // Deleting the file leaves the buffer as the only copy of the content.
    std::fs::remove_file(&path).expect("failed to delete test file");
    let flagged = fulgur.read_with(&visual_cx, Fulgur::large_unpersistable_tabs);
    assert_eq!(
        flagged.len(),
        1,
        "a large buffer whose file disappeared must be offered a save"
    );
}
