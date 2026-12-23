use super::test_support::{remote_spec, restored_remote_tab, server_version};
use super::{RemoteFileResult, RemoteOpenResult};
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::{
    Fulgur,
    editor_tab::{LARGE_FILE_THRESHOLD_BYTES, TabLocation},
    files::file_operations::{
        PendingRemoteOpenOutcome, remote_types::RemoteReloadGuard,
        test_helpers::setup_fulgur_with_root,
    },
    languages::supported_languages::SupportedLanguage,
    sync::ssh::url::RemoteSpec,
    ui::components_utils::UTF_8,
};
use gpui_kit::TestAppContext;

/// Run the dialog-URL recording rule against an opened location.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `history_url`: URL submitted in the dialog, `None` for other opens
/// - `opened`: Location actually opened
///
/// ### Returns
/// - `Vec<String>`: The remote history afterwards, most recent first
fn history_after_opening(
    cx: &mut TestAppContext,
    history_url: Option<String>,
    opened: &RemoteSpec,
) -> Vec<String> {
    let (_fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    visual_cx.update(|_window, cx| {
        Fulgur::record_remote_history_url_if_opened(history_url, opened, cx);
        Fulgur::shared_state(cx).remote_history.urls().to_vec()
    })
}

#[gpui_kit::test]
fn test_a_dialog_url_is_recorded_once_its_location_opens(cx: &mut TestAppContext) {
    let history = history_after_opening(
        cx,
        Some("ssh://alice@example.com/tmp/reconnect.txt".to_string()),
        &remote_spec(),
    );
    assert_eq!(history, ["ssh://alice@example.com/tmp/reconnect.txt"]);
}

#[gpui_kit::test]
fn test_a_missing_path_shown_as_its_parent_directory_is_not_recorded(cx: &mut TestAppContext) {
    let mut parent_directory = remote_spec();
    parent_directory.path = "/tmp".to_string();
    let history = history_after_opening(
        cx,
        Some("ssh://alice@example.com/tmp/reconnect.txt".to_string()),
        &parent_directory,
    );
    assert_eq!(
        history,
        Vec::<String>::new(),
        "a mistyped path must not be offered again"
    );
}

#[gpui_kit::test]
fn test_opens_from_outside_the_dialog_are_not_recorded(cx: &mut TestAppContext) {
    let history = history_after_opening(cx, None, &remote_spec());
    assert_eq!(history, Vec::<String>::new());
}

#[gpui_kit::test]
fn test_remote_reconnect_keeps_edits_made_while_loading(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_entity = this.tabs.first().expect("expected an editor tab").clone();
            let (tab_id, expected_revision) = tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.location = TabLocation::Remote(remote_spec());
                editor.set_original_content_from_str("");
                editor.modified = false;
                editor.mark_awaiting_content(cx);
                (editor.id, editor.content_revision(cx))
            });

            tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.content.update(cx, |state, cx| {
                    state.set_value("local edit", window, cx);
                });
            });
            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: Some(tab_id),
                    target_request_id: None,
                    target_reload_guard: Some(RemoteReloadGuard {
                        content_revision: expected_revision,
                        source_url: crate::fulgur::sync::ssh::url::format_remote_url(
                            &remote_spec(),
                        ),
                    }),
                    history_url: None,
                    result: Ok(RemoteOpenResult::File(RemoteFileResult {
                        spec: remote_spec(),
                        content: "remote content".to_string(),
                        encoding: UTF_8.to_string(),
                        line_ending: LineEnding::Lf,
                        lossy: false,
                        file_size: 14,
                        version: Some(server_version()),
                    })),
                });
            this.process_pending_remote_files(window, cx);

            let editor = tab_entity
                .read(cx)
                .as_editor()
                .expect("expected an editor tab");
            assert_eq!(editor.content.read(cx).text().to_string(), "local edit");
            assert!(editor.modified, "the intervening edit must remain dirty");
            assert!(
                editor.awaiting_content,
                "a rejected stale reload must not mark the restored tab as refreshed"
            );
        });
    });
}

#[gpui_kit::test]
fn test_remote_reload_carries_the_lossy_decode_flag(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, guard) = restored_remote_tab(this, cx);
            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: Some(tab_id),
                    target_request_id: None,
                    target_reload_guard: Some(guard),
                    history_url: None,
                    result: Ok(RemoteOpenResult::File(RemoteFileResult {
                        spec: remote_spec(),
                        content: "caf\u{fffd}".to_string(),
                        encoding: UTF_8.to_string(),
                        line_ending: LineEnding::Lf,
                        lossy: true,
                        file_size: 4,
                        version: Some(server_version()),
                    })),
                });
            this.process_pending_remote_files(window, cx);

            let editor = tab_entity
                .read(cx)
                .as_editor()
                .expect("expected an editor tab");
            assert!(
                editor.lossy_decode,
                "a lossy remote reload must keep the lossy-save confirmation armed"
            );
            assert!(!editor.awaiting_content);
        });
    });
}

/// Reload a restored remote tab and read back the language it ends up with.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `picked`: The language picked before the reload, `None` to leave it detected
///
/// ### Returns
/// - `SupportedLanguage`: The language of the tab after the reload
fn language_after_remote_reload(
    cx: &mut TestAppContext,
    picked: Option<SupportedLanguage>,
) -> SupportedLanguage {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, guard) = restored_remote_tab(this, cx);
            tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.force_language(cx, SupportedLanguage::Rust);
                if let Some(picked) = picked {
                    editor.choose_language(cx, picked);
                }
            });
            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: Some(tab_id),
                    target_request_id: None,
                    target_reload_guard: Some(guard),
                    history_url: None,
                    result: Ok(RemoteOpenResult::File(RemoteFileResult {
                        spec: remote_spec(),
                        content: "remote content".to_string(),
                        encoding: UTF_8.to_string(),
                        line_ending: LineEnding::Lf,
                        lossy: false,
                        file_size: 14,
                        version: Some(server_version()),
                    })),
                });
            this.process_pending_remote_files(window, cx);
            let editor = tab_entity
                .read(cx)
                .as_editor()
                .expect("expected an editor tab");
            assert_eq!(editor.content.read(cx).text().to_string(), "remote content");
            editor.language
        })
    })
}

#[gpui_kit::test]
fn test_remote_reload_keeps_a_picked_language(cx: &mut TestAppContext) {
    let language = language_after_remote_reload(cx, Some(SupportedLanguage::Bash));
    assert_eq!(language, SupportedLanguage::Bash);
}

#[gpui_kit::test]
fn test_remote_reload_detects_a_language_nobody_picked(cx: &mut TestAppContext) {
    let language = language_after_remote_reload(cx, None);
    assert_eq!(language, SupportedLanguage::Plain);
}

#[gpui_kit::test]
fn test_remote_reload_past_the_threshold_enters_large_file_mode(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let content_len =
        usize::try_from(LARGE_FILE_THRESHOLD_BYTES).expect("threshold fits in usize") + 1;

    let tab_entity = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, guard) = restored_remote_tab(this, cx);
            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: Some(tab_id),
                    target_request_id: None,
                    target_reload_guard: Some(guard),
                    history_url: None,
                    result: Ok(RemoteOpenResult::File(RemoteFileResult {
                        spec: remote_spec(),
                        content: "x".repeat(content_len),
                        encoding: UTF_8.to_string(),
                        line_ending: LineEnding::Lf,
                        lossy: false,
                        file_size: content_len,
                        version: Some(server_version()),
                    })),
                });
            this.process_pending_remote_files(window, cx);
            tab_entity
        })
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        let editor = tab_entity
            .read(cx)
            .as_editor()
            .expect("expected an editor tab");
        assert!(
            editor.large_file,
            "a restored remote tab reloaded past the threshold must switch to large-file mode"
        );
        assert_eq!(editor.content.read(cx).text().len(), content_len);
        assert!(!editor.modified, "a remote reload leaves the tab clean");
        assert!(!editor.awaiting_content);
    });
}

#[gpui_kit::test]
fn test_binary_remote_reload_leaves_the_tab_untouched(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, guard) = restored_remote_tab(this, cx);
            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: Some(tab_id),
                    target_request_id: None,
                    target_reload_guard: Some(guard),
                    history_url: None,
                    result: Ok(RemoteOpenResult::Binary(remote_spec())),
                });
            this.process_pending_remote_files(window, cx);

            let editor = tab_entity
                .read(cx)
                .as_editor()
                .expect("expected an editor tab");
            assert_eq!(editor.content.read(cx).text().to_string(), "");
            assert!(!editor.modified);
            assert!(
                editor.awaiting_content,
                "a refused binary reload must leave the tab pending a retry"
            );
        });
    });
}

#[gpui_kit::test]
fn test_completed_open_of_an_already_open_file_focuses_its_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_entity = this.tabs.first().expect("expected an editor tab").clone();
            let tab_id = tab_entity.update(cx, |tab, _cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.location = TabLocation::Remote(remote_spec());
                editor.id
            });
            this.new_tab(window, cx);
            let tab_count_before = this.tabs.len();
            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: None,
                    target_request_id: None,
                    target_reload_guard: None,
                    history_url: None,
                    result: Ok(RemoteOpenResult::File(RemoteFileResult {
                        spec: remote_spec(),
                        content: "server text".to_string(),
                        encoding: UTF_8.to_string(),
                        line_ending: LineEnding::Lf,
                        lossy: false,
                        file_size: 11,
                        version: Some(server_version()),
                    })),
                });
            this.process_pending_remote_files(window, cx);

            assert_eq!(
                this.tabs.len(),
                tab_count_before,
                "a second open of the same file must not create a duplicate tab"
            );
            assert_eq!(this.active_tab_id, Some(tab_id));
        });
    });
}
