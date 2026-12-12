use super::super::completion::SavedSnapshot;
use super::LocalWriteOutcome;
use super::SaveCompletion;
use super::SaveSnapshot;
use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::TabLocation;
use crate::fulgur::editor_tab::replace_editor_text;
use crate::fulgur::files::file_operations::test_helpers::setup_fulgur_with_root;
use crate::fulgur::state::file_modified_system_time;
use crate::fulgur::ui::components_utils::UTF_8;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::utils::atomic_write::atomic_write_file;
use crate::test_support::{click_dialog_button, has_active_dialog, write_with_mtime};
use gpui_kit::TestAppContext;
use gpui_kit::{App, Entity, VisualTestContext};
use std::path::Path;
use std::time::SystemTime;
use tempfile::TempDir;

const LOCAL_TEXT: &str = "local edits";
const EXTERNAL_TEXT: &str = "rewritten by another program";

/// Back the active tab with a file whose watcher is off, give it unsaved
/// edits, and record `baseline` as the disk version the edits are based on.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
/// - `path`: The file backing the tab
/// - `baseline`: The modification time of the version the buffer is based on
///
/// ### Returns
/// - `TabId`: The id of the prepared tab
fn open_unwatched_dirty_tab(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    path: &Path,
    baseline: SystemTime,
) -> TabId {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.stop_file_watcher();
            let tab = this.active_tab_entity(cx).expect("expected an active tab");
            tab.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                editor_tab.location = TabLocation::Local(path.to_path_buf());
                editor_tab.file_last_modified = Some(baseline);
                editor_tab.content.update(cx, |state, cx| {
                    replace_editor_text(state, LOCAL_TEXT, window, cx);
                });
            });
            tab.read(cx).id()
        })
    })
}

/// Save the active tab and let the background write complete.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
fn save_active_tab(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| fulgur.update(cx, |this, cx| this.save_file(window, cx)));
    visual_cx.run_until_parked();
}

/// Save a dirty tab over a file rewritten by another program, so the save
/// conflict dialog opens.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
/// - `path`: The file backing the tab
///
/// ### Returns
/// - `TabId`: The id of the tab whose save was refused
fn raise_save_conflict(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    path: &Path,
) -> TabId {
    let baseline = write_with_mtime(path, "loaded", 1_000);
    let tab_id = open_unwatched_dirty_tab(fulgur, visual_cx, path, baseline);
    write_with_mtime(path, EXTERNAL_TEXT, 2_000);
    save_active_tab(fulgur, visual_cx);
    assert!(has_active_dialog(visual_cx));
    tab_id
}

/// Describe a tab's current buffer as the snapshot a UTF-8 save would write.
///
/// ### Arguments
/// - `this`: The window state owning the tab
/// - `tab_id`: The tab to describe
/// - `cx`: The application context
///
/// ### Returns
/// - `SavedSnapshot`: The byte length, fingerprint and revision of the buffer
fn saved_snapshot_of(this: &Fulgur, tab_id: TabId, cx: &App) -> SavedSnapshot {
    let tab = this.tab_entity_of(tab_id, cx).expect("expected the tab");
    let editor_tab = tab.read(cx).as_editor().expect("expected an editor tab");
    let prepared = SaveSnapshot::capture(editor_tab, cx).prepare(UTF_8);
    SavedSnapshot {
        byte_len: prepared.encoded.expect("UTF-8 encodes any text").len(),
        fingerprint: prepared.fingerprint,
    }
}

/// Read a tab's buffer text, dirty flag and disk baseline.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
/// - `tab_id`: The tab to inspect
///
/// ### Returns
/// - `(String, bool, Option<SystemTime>)`: The buffer text, whether the tab is
///   modified, and the modification time its buffer is based on
fn tab_state(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    tab_id: TabId,
) -> (String, bool, Option<SystemTime>) {
    visual_cx.update(|_, cx| {
        let tab = fulgur
            .read(cx)
            .tab_entity_of(tab_id, cx)
            .expect("tab should still exist");
        let editor_tab = tab.read(cx).as_editor().expect("expected an editor tab");
        (
            editor_tab.content.read(cx).text().to_string(),
            editor_tab.modified,
            editor_tab.file_last_modified,
        )
    })
}

#[gpui_kit::test]
fn test_save_refuses_file_changed_on_disk_while_unwatched(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("changed_on_disk.txt");

    let tab_id = raise_save_conflict(&fulgur, &mut visual_cx, &path);

    assert_eq!(
        std::fs::read_to_string(&path).expect("file should exist"),
        EXTERNAL_TEXT,
        "a save must not overwrite a change the watcher never reported"
    );
    let (text, modified, _) = tab_state(&fulgur, &mut visual_cx, tab_id);
    assert_eq!(text, LOCAL_TEXT);
    assert!(modified, "a refused save must keep the edits dirty");
    visual_cx.update(|_, cx| {
        let this = fulgur.read(cx);
        assert!(this.inflight_saves.is_empty());
        assert!(this.file_watch_state.open_conflict_dialogs.contains(&path));
    });
}

#[gpui_kit::test]
fn test_save_conflict_overwrite_writes_the_buffer(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("overwrite.txt");
    let tab_id = raise_save_conflict(&fulgur, &mut visual_cx, &path);

    click_dialog_button(&mut visual_cx, "save-conflict-overwrite");

    assert!(!has_active_dialog(&mut visual_cx));
    assert_eq!(
        std::fs::read_to_string(&path).expect("file should exist"),
        LOCAL_TEXT
    );
    let (_, modified, baseline) = tab_state(&fulgur, &mut visual_cx, tab_id);
    assert!(!modified);
    assert_eq!(
        baseline,
        file_modified_system_time(&path),
        "the overwrite must become the new baseline, or the next save conflicts again"
    );
    visual_cx.update(|_, cx| {
        assert!(
            fulgur
                .read(cx)
                .file_watch_state
                .open_conflict_dialogs
                .is_empty()
        );
    });
}

#[gpui_kit::test]
fn test_save_conflict_load_from_file_reloads_disk_version(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("load_from_file.txt");
    let tab_id = raise_save_conflict(&fulgur, &mut visual_cx, &path);

    click_dialog_button(&mut visual_cx, "save-conflict-load-from-file");

    assert!(!has_active_dialog(&mut visual_cx));
    let (text, modified, _) = tab_state(&fulgur, &mut visual_cx, tab_id);
    assert_eq!(text, EXTERNAL_TEXT);
    assert!(!modified);
}

#[gpui_kit::test]
fn test_save_conflict_cancel_keeps_both_versions(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("cancel.txt");
    let tab_id = raise_save_conflict(&fulgur, &mut visual_cx, &path);

    click_dialog_button(&mut visual_cx, "save-conflict-cancel");

    assert!(!has_active_dialog(&mut visual_cx));
    assert_eq!(
        std::fs::read_to_string(&path).expect("file should exist"),
        EXTERNAL_TEXT
    );
    let (text, modified, _) = tab_state(&fulgur, &mut visual_cx, tab_id);
    assert_eq!(text, LOCAL_TEXT);
    assert!(modified);
}

#[gpui_kit::test]
fn test_save_over_unchanged_file_writes_without_prompt(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("unchanged.txt");
    let baseline = write_with_mtime(&path, "loaded", 1_000);
    open_unwatched_dirty_tab(&fulgur, &mut visual_cx, &path, baseline);

    save_active_tab(&fulgur, &mut visual_cx);

    assert!(!has_active_dialog(&mut visual_cx));
    assert_eq!(
        std::fs::read_to_string(&path).expect("file should exist"),
        LOCAL_TEXT
    );
}

#[gpui_kit::test]
fn test_save_conflict_cancels_deferred_close(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("close_after_conflict.txt");
    let baseline = write_with_mtime(&path, "loaded", 1_000);
    let tab_id = open_unwatched_dirty_tab(&fulgur, &mut visual_cx, &path, baseline);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.inflight_saves.insert(tab_id, path.clone());
            this.close_tab(tab_id, window, cx);
            this.finish_local_save(
                &SaveCompletion {
                    tab_id,
                    path: path.clone(),
                    on_saved: None,
                },
                Ok(LocalWriteOutcome::ChangedOnDisk),
                window,
                cx,
            );
            assert!(this.tab_entity_of(tab_id, cx).is_some());
            assert!(!this.pending_save_tab_closes.contains(&tab_id));
        });
    });
    visual_cx.run_until_parked();
    assert!(has_active_dialog(&mut visual_cx));
}

#[gpui_kit::test]
fn test_write_landing_after_own_save_is_not_overwritten_next(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("write_after_rename.txt");
    let baseline = write_with_mtime(&path, "loaded", 1_000);
    let tab_id = open_unwatched_dirty_tab(&fulgur, &mut visual_cx, &path, baseline);
    let written = atomic_write_file(&path, LOCAL_TEXT.as_bytes()).expect("write should succeed");
    // Lands after the editor's rename, before its save completes.
    write_with_mtime(&path, EXTERNAL_TEXT, 3_000);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.inflight_saves.insert(tab_id, path.clone());
            let saved = saved_snapshot_of(this, tab_id, cx);
            this.finish_local_save(
                &SaveCompletion {
                    tab_id,
                    path: path.clone(),
                    on_saved: None,
                },
                Ok(LocalWriteOutcome::Written(written.clone(), saved)),
                window,
                cx,
            );
        });
    });
    let (_, _, recorded) = tab_state(&fulgur, &mut visual_cx, tab_id);
    assert_eq!(
        recorded,
        written.modified().ok(),
        "the baseline must be the editor's own write, not the file found after it"
    );

    save_active_tab(&fulgur, &mut visual_cx);

    assert_eq!(
        std::fs::read_to_string(&path).expect("file should exist"),
        EXTERNAL_TEXT,
        "the next save must not silently overwrite the later external write"
    );
    assert!(has_active_dialog(&mut visual_cx));
}
