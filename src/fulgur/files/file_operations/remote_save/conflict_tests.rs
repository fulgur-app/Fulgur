use crate::fulgur::{
    Fulgur,
    editor_tab::{TabLocation, replace_editor_text},
    files::file_operations::{RemoteSavedContent, test_helpers::setup_fulgur_with_root},
    files::line_ending::LineEnding,
    sync::ssh::{
        sftp::{RemoteConflict, RemoteFileVersion, RemoteWriteOutcome},
        url::RemoteSpec,
    },
    ui::tabs::tab::TabId,
};
use crate::test_support::{click_dialog_button, has_active_dialog};
use gpui_kit::{Entity, TestAppContext, VisualTestContext};

pub(super) const REQUEST_ID: u64 = 7;
const LOCAL_TEXT: &str = "local edits";

/// Turn the active tab into a dirty remote tab whose save is in flight. Nothing
/// listens on its port, so a connection it starts fails at once.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
///
/// ### Returns
/// - `TabId`: The id of the prepared tab
pub(super) fn saving_remote_tab(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
) -> TabId {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this.active_tab_entity(cx).expect("expected an active tab");
            let tab_id = tab.read(cx).id();
            let spec = RemoteSpec {
                host: "127.0.0.1".to_string(),
                port: 1,
                user: Some("alice".to_string()),
                path: "/tmp/notes.txt".to_string(),
                password_in_url: None,
            };
            tab.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.location = TabLocation::Remote(spec.clone());
                editor.content.update(cx, |state, cx| {
                    replace_editor_text(state, LOCAL_TEXT, window, cx);
                });
            });
            this.latest_remote_save_request_by_tab
                .insert(tab_id, REQUEST_ID);
            this.inflight_remote_saves.insert(REQUEST_ID, spec);
            tab_id
        })
    })
}

/// Deliver the outcome of the in-flight save.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
/// - `tab_id`: The tab being saved
/// - `outcome`: The outcome reported by the worker
///
/// ### Returns
/// - `bool`: Whether the tab was recorded as saved
pub(super) fn deliver(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    tab_id: TabId,
    outcome: RemoteWriteOutcome,
) -> bool {
    let saved = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.handle_remote_save_result(
                tab_id,
                REQUEST_ID,
                &RemoteSavedContent {
                    text: LOCAL_TEXT.to_string(),
                    line_ending: LineEnding::Lf,
                },
                Ok(outcome),
                window,
                cx,
            )
        })
    });
    visual_cx.run_until_parked();
    saved
}

/// Raise the conflict dialog for a dirty remote tab.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
/// - `conflict`: Why the save was refused
///
/// ### Returns
/// - `TabId`: The id of the tab whose save was refused
fn raise_conflict(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    conflict: RemoteConflict,
) -> TabId {
    let tab_id = saving_remote_tab(fulgur, visual_cx);
    let saved = deliver(
        fulgur,
        visual_cx,
        tab_id,
        RemoteWriteOutcome::Refused(conflict),
    );
    assert!(!saved, "a refused save must not run its continuation");
    assert!(has_active_dialog(visual_cx));
    tab_id
}

/// Read what a conflict answer started, and the tab's buffer.
///
/// ### Arguments
/// - `fulgur`: The window state owning the tab
/// - `visual_cx`: The visual test context of the window
/// - `tab_id`: The tab to inspect
///
/// ### Returns
/// - `(bool, bool, String, bool)`: Whether a save and a reload are in flight, the
///   buffer text, and whether the tab is modified
fn state_of(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    tab_id: TabId,
) -> (bool, bool, String, bool) {
    visual_cx.update(|_, cx| {
        let this = fulgur.read(cx);
        let tab = this.tab_entity_of(tab_id, cx).expect("expected the tab");
        let editor = tab.read(cx).as_editor().expect("expected an editor tab");
        (
            this.latest_remote_save_request_by_tab.contains_key(&tab_id),
            this.latest_remote_open_request_by_tab.contains_key(&tab_id),
            editor.content.read(cx).text().to_string(),
            editor.modified,
        )
    })
}

#[gpui_kit::test]
fn test_refused_remote_save_keeps_the_edits_dirty(cx: &mut TestAppContext) {
    for conflict in [RemoteConflict::Changed, RemoteConflict::UnknownBaseline] {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let tab_id = raise_conflict(&fulgur, &mut visual_cx, conflict);

        assert_eq!(
            state_of(&fulgur, &mut visual_cx, tab_id),
            (false, false, LOCAL_TEXT.to_string(), true)
        );
    }
}

#[gpui_kit::test]
fn test_remote_conflict_cancel_does_nothing(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let tab_id = raise_conflict(&fulgur, &mut visual_cx, RemoteConflict::Changed);

    click_dialog_button(&mut visual_cx, "save-conflict-cancel");

    assert!(!has_active_dialog(&mut visual_cx));
    assert_eq!(
        state_of(&fulgur, &mut visual_cx, tab_id),
        (false, false, LOCAL_TEXT.to_string(), true)
    );
}

#[gpui_kit::test]
fn test_remote_conflict_overwrite_starts_a_save(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let tab_id = raise_conflict(&fulgur, &mut visual_cx, RemoteConflict::Changed);

    click_dialog_button(&mut visual_cx, "save-conflict-overwrite");

    assert!(!has_active_dialog(&mut visual_cx));
    let (saving, reloading, _, _) = state_of(&fulgur, &mut visual_cx, tab_id);
    assert!(saving);
    assert!(!reloading);
}

#[gpui_kit::test]
fn test_remote_conflict_reload_starts_a_read(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let tab_id = raise_conflict(&fulgur, &mut visual_cx, RemoteConflict::Changed);
    let first_request_id = visual_cx.update(|_, cx| fulgur.read(cx).next_remote_request_id);

    click_dialog_button(&mut visual_cx, "save-conflict-load-from-file");

    assert!(!has_active_dialog(&mut visual_cx));
    let (saving, _, _, _) = state_of(&fulgur, &mut visual_cx, tab_id);
    assert!(!saving);
    // The read fails at once and its outcome may already be drained; the request
    // counter holds whatever the timing.
    visual_cx.update(|_, cx| {
        assert_eq!(fulgur.read(cx).next_remote_request_id, first_request_id + 1);
    });
}

#[gpui_kit::test]
fn test_remote_conflict_answer_ignores_a_retargeted_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let tab_id = raise_conflict(&fulgur, &mut visual_cx, RemoteConflict::Changed);
    visual_cx.update(|_, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_editor_tab(tab_id, cx, |editor, _| {
                editor.location = TabLocation::Untitled;
            });
        });
    });

    click_dialog_button(&mut visual_cx, "save-conflict-overwrite");

    let (saving, reloading, _, _) = state_of(&fulgur, &mut visual_cx, tab_id);
    assert!(!saving && !reloading);
}

#[gpui_kit::test]
fn test_written_remote_save_records_the_server_version(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let tab_id = saving_remote_tab(&fulgur, &mut visual_cx);
    let version = RemoteFileVersion {
        size: Some(11),
        mtime: Some(1_000),
    };

    assert!(deliver(
        &fulgur,
        &mut visual_cx,
        tab_id,
        RemoteWriteOutcome::Written(version)
    ));

    assert!(!has_active_dialog(&mut visual_cx));
    visual_cx.update(|_, cx| {
        let tab = fulgur
            .read(cx)
            .tab_entity_of(tab_id, cx)
            .expect("expected the tab");
        let editor = tab.read(cx).as_editor().expect("expected an editor tab");
        assert!(!editor.modified);
        assert_eq!(editor.file_size_bytes, Some(11));
        assert_eq!(editor.file_last_modified, version.modified());
    });
}
