use super::test_support::{
    point_at_unreachable_host, remote_spec, restored_remote_tab, server_version,
};
use super::{RemoteFileResult, RemoteOpenResult};
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::{
    Fulgur,
    editor_tab::{CsvViewMode, TabLocation},
    files::file_operations::{PendingRemoteOpenOutcome, test_helpers::setup_fulgur_with_root},
    languages::supported_languages::SupportedLanguage,
    sync::ssh::url::{RemoteSpec, format_remote_url},
    tab::Tab,
    ui::components_utils::UTF_8,
};
use gpui_kit::{Context, Entity, TestAppContext};

#[gpui_kit::test]
fn test_save_refuses_a_placeholder_and_starts_loading_it(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, _guard) = restored_remote_tab(this, cx);
            point_at_unreachable_host(&tab_entity, cx);
            this.active_tab_id = Some(tab_id);

            this.save_file(window, cx);

            assert!(
                !this.latest_remote_save_request_by_tab.contains_key(&tab_id),
                "an unloaded buffer must never be written over the remote file"
            );
            assert!(this.inflight_content_loads.contains(&tab_id));
        });
    });
}

#[gpui_kit::test]
fn test_save_as_refuses_a_placeholder_without_asking_for_a_path(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (_tab_entity, tab_id, _guard) = restored_remote_tab(this, cx);
            this.inflight_content_loads.insert(tab_id);
            this.active_tab_id = Some(tab_id);

            this.save_file_as(window, cx);
        });
    });

    assert!(!visual_cx.did_prompt_for_new_path());
}

#[gpui_kit::test]
fn test_save_writes_recovered_edits_of_a_restored_remote_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_entity = this.tabs.first().expect("expected an editor tab").clone();
            let tab_id = tab_entity.read(cx).id();
            tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.content.update(cx, |state, cx| {
                    state.set_value("recovered edits", window, cx);
                });
                editor.mark_saved_baseline_unknown();
            });
            point_at_unreachable_host(&tab_entity, cx);
            this.active_tab_id = Some(tab_id);

            this.save_file(window, cx);

            assert!(
                this.latest_remote_save_request_by_tab.contains_key(&tab_id),
                "recovered edits are real content and must stay saveable"
            );
            assert!(
                !this.inflight_content_loads.contains(&tab_id),
                "a reload would replace the recovered edits"
            );
        });
    });
}

#[gpui_kit::test]
fn test_placeholder_refuses_edits_until_its_content_loads(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, guard) = restored_remote_tab(this, cx);
            let editable = |tab: &Entity<Tab>, cx: &Context<Fulgur>| {
                tab.read(cx)
                    .as_editor()
                    .expect("expected an editor tab")
                    .content
                    .read(cx)
                    .is_editable()
            };
            assert!(!editable(&tab_entity, cx));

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

            assert!(editable(&tab_entity, cx));
            let editor = tab_entity
                .read(cx)
                .as_editor()
                .expect("expected an editor tab");
            assert_eq!(editor.content.read(cx).text().to_string(), "remote content");
            assert!(!editor.modified);
            assert_eq!(editor.remote_baseline.get(), Some(server_version()));
            assert_eq!(editor.file_last_modified, server_version().modified());
        });
    });
}

#[gpui_kit::test]
fn test_restored_remote_csv_detects_its_delimiter_once_loaded(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let content = "name;price\nOak;4,9\n";
    let spec = RemoteSpec {
        path: "/tmp/table.csv".to_string(),
        ..remote_spec()
    };

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, mut guard) = restored_remote_tab(this, cx);
            guard.source_url = format_remote_url(&spec);
            tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.location = TabLocation::Remote(spec.clone());
                editor.update_language(cx);
                editor.sniff_csv_state(cx);
                assert_eq!(editor.language, SupportedLanguage::Csv);
                assert_eq!(editor.csv_delimiter, b',');
            });

            this.pending_remote_open
                .lock()
                .push(PendingRemoteOpenOutcome {
                    target_tab_id: Some(tab_id),
                    target_request_id: None,
                    target_reload_guard: Some(guard),
                    history_url: None,
                    result: Ok(RemoteOpenResult::File(RemoteFileResult {
                        spec,
                        content: content.to_string(),
                        encoding: UTF_8.to_string(),
                        line_ending: LineEnding::Lf,
                        lossy: false,
                        file_size: content.len(),
                        version: Some(server_version()),
                    })),
                });
            this.process_pending_remote_files(window, cx);

            let editor = tab_entity
                .read(cx)
                .as_editor()
                .expect("expected an editor tab");
            assert_eq!(editor.csv_view_mode, CsvViewMode::Table);
            assert_eq!(editor.csv_delimiter, b';');
        });
    });
}

#[gpui_kit::test]
fn test_loaded_placeholder_stays_locked_when_the_tab_is_read_only(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, _tab_id, _guard) = restored_remote_tab(this, cx);
            tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.make_read_only(cx);
                editor.finish_awaiting_content(cx);
                assert!(!editor.content.read(cx).is_editable());
            });
        });
    });
}

#[gpui_kit::test]
fn test_closing_the_active_tab_loads_the_placeholder_beside_it(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    let (tab_id, first_request_id) = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, _guard) = restored_remote_tab(this, cx);
            point_at_unreachable_host(&tab_entity, cx);
            this.new_tab(window, cx);
            let new_tab_id = this
                .active_tab_id
                .expect("expected the new tab to be active");
            let first_request_id = this.next_remote_request_id;
            this.close_tab(new_tab_id, window, cx);
            (tab_id, first_request_id)
        })
    });

    // The read starts in a deferred effect, so the window draws before the next
    // check, and a draw drains whatever outcome the worker thread already
    // published. `inflight_content_loads` is cleared by that drain; the request
    // counter is not, so it is the only witness that holds whatever the timing.
    visual_cx.update(|_window, cx| {
        let this = fulgur.read(cx);
        assert_eq!(this.active_tab_id, Some(tab_id));
        assert_eq!(
            this.next_remote_request_id,
            first_request_id + 1,
            "exactly one remote read must start, for the placeholder that became active"
        );
    });
}

#[gpui_kit::test]
fn test_bulk_close_does_not_connect_for_tabs_it_passes_through(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    let (first_request_id, kept_tab_id) = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            restored_remote_tab(this, cx);
            this.new_tab(window, cx);
            let kept_tab_id = this
                .active_tab_id
                .expect("expected the new tab to be active");
            this.new_tab(window, cx);
            let moved_tab = this.tabs.pop().expect("expected the last tab");
            this.tabs.insert(0, moved_tab);
            // Tabs are now [active, placeholder, kept]: closing the active tab
            // briefly activates the placeholder, which is closed right after.
            let first_request_id = this.next_remote_request_id;
            this.close_other_tabs(kept_tab_id, window, cx);
            (first_request_id, kept_tab_id)
        })
    });

    visual_cx.update(|_window, cx| {
        let this = fulgur.read(cx);
        assert_eq!(this.active_tab_id, Some(kept_tab_id));
        assert_eq!(
            this.next_remote_request_id, first_request_id,
            "no remote read may start for a tab that is closing"
        );
    });
}

#[gpui_kit::test]
fn test_transferred_placeholder_loads_in_the_target_window(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let (tab_entity, tab_id, _guard) = restored_remote_tab(this, cx);
            point_at_unreachable_host(&tab_entity, cx);
            let data = this
                .extract_tab_transfer_data(tab_id, cx)
                .expect("expected transfer data");
            this.receive_transferred_tab(data, window, cx);

            let received_id = this.active_tab_id.expect("expected the received tab");
            assert_ne!(received_id, tab_id);
            let editor = this.get_active_editor_tab(cx).expect("expected an editor");
            assert!(editor.awaiting_content);
            assert!(!editor.content.read(cx).is_editable());
            assert!(this.inflight_content_loads.contains(&received_id));
        });
    });
}
