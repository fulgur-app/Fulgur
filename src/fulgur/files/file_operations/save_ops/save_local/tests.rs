#[cfg(feature = "gpui-test-support")]
use super::SaveCompletion;
#[cfg(feature = "gpui-test-support")]
use crate::fulgur::PendingSaveCloseAction;
#[cfg(feature = "gpui-test-support")]
use crate::fulgur::editor_tab::TabLocation;
use crate::fulgur::editor_tab::replace_editor_text;
#[cfg(feature = "gpui-test-support")]
use crate::fulgur::files::file_operations::test_helpers::{setup_fulgur, setup_fulgur_with_root};
#[cfg(feature = "gpui-test-support")]
use gpui_kit::TestAppContext;
#[cfg(feature = "gpui-test-support")]
use tempfile::TempDir;

// ========== save_file tests ==========

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_save_file_writes_content_to_disk(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("save_test.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .last()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.clone());
                    }
                });
            this.save_file(window, cx);
        });
    });
    visual_cx.run_until_parked();

    assert!(path.exists(), "file should exist after save_file");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_save_file_marks_tab_clean_only_after_write_completes(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("mark_saved_test.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .last()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.clone());
                        editor_tab.modified = true;
                    }
                });
            this.save_file(window, cx);
            let modified = this
                .tabs
                .last()
                .and_then(|t| t.read(cx).as_editor())
                .is_none_or(|e| e.modified);
            assert!(modified, "tab must remain dirty while the write is pending");
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_, cx| {
        let modified = fulgur
            .read(cx)
            .tabs
            .last()
            .and_then(|tab| tab.read(cx).as_editor())
            .is_none_or(|editor_tab| editor_tab.modified);
        assert!(
            !modified,
            "tab should become clean after the write succeeds"
        );
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_edit_during_local_save_stays_dirty(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("edited_during_save.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this.tabs.last().expect("expected at least one tab").clone();
            tab.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected editor tab");
                editor_tab.location = TabLocation::Local(path.clone());
                editor_tab.content.update(cx, |state, cx| {
                    state.set_value("dispatched", window, cx);
                });
            });
            this.save_file(window, cx);
            tab.update(cx, |tab, cx| {
                tab.as_editor_mut()
                    .expect("expected editor tab")
                    .content
                    .update(cx, |state, cx| {
                        state.set_value("edited later", window, cx);
                    });
            });
        });
    });
    visual_cx.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(&path).expect("file should have been saved"),
        "dispatched"
    );
    visual_cx.update(|_, cx| {
        let editor_tab = fulgur.read(cx).tabs.last().expect("expected tab").read(cx);
        let editor_tab = editor_tab.as_editor().expect("expected editor tab");
        assert!(editor_tab.modified, "later edit must remain dirty");
        assert!(editor_tab.content_differs_from_original(cx));
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_same_length_edit_during_local_save_stays_dirty(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("same_length_edit.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this.tabs.last().expect("expected at least one tab").clone();
            tab.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected editor tab");
                editor_tab.location = TabLocation::Local(path.clone());
                editor_tab.content.update(cx, |state, cx| {
                    replace_editor_text(state, "aaaa", window, cx);
                });
            });
        });
    });
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.save_file(window, cx);
            let tab = this.tabs.last().expect("expected at least one tab").clone();
            tab.update(cx, |tab, cx| {
                tab.as_editor_mut()
                    .expect("expected editor tab")
                    .content
                    .update(cx, |state, cx| {
                        replace_editor_text(state, "bbbb", window, cx);
                    });
            });
        });
    });
    visual_cx.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(&path).expect("file should have been saved"),
        "aaaa"
    );
    visual_cx.update(|_, cx| {
        let tab = fulgur.read(cx).tabs.last().expect("expected tab").read(cx);
        let editor_tab = tab.as_editor().expect("expected editor tab");
        assert!(
            editor_tab.modified,
            "an edit of the same length made during the write must remain dirty"
        );
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_save_then_close_waits_for_success(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("save_then_close.txt");
    let tab_id = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this.tabs.last().expect("expected tab").clone();
            let tab_id = tab.read(cx).id();
            tab.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected editor tab");
                editor_tab.location = TabLocation::Local(path.clone());
                editor_tab.content.update(cx, |state, cx| {
                    state.set_value("saved before close", window, cx);
                });
            });
            this.save_file(window, cx);
            let editor_tab = tab.read(cx);
            assert!(
                editor_tab
                    .as_editor()
                    .expect("expected editor tab")
                    .content_differs_from_original(cx),
                "pending save must remain recoverable in session state"
            );
            this.close_tab(tab_id, window, cx);
            assert!(this.tabs.iter().any(|tab| tab.read(cx).id() == tab_id));
            assert!(this.pending_save_tab_closes.contains(&tab_id));
            tab_id
        })
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_, cx| {
        assert!(
            !fulgur
                .read(cx)
                .tabs
                .iter()
                .any(|tab| tab.read(cx).id() == tab_id)
        );
    });
    assert_eq!(
        std::fs::read_to_string(path).expect("file should have been saved"),
        "saved before close"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_failed_save_cancels_deferred_close_and_retains_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("missing-parent").join("missing.txt");
    let contents = "not persisted";

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this.tabs.last().expect("expected tab").clone();
            let tab_id = tab.read(cx).id();
            tab.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected editor tab");
                editor_tab.location = TabLocation::Local(path.clone());
                editor_tab.content.update(cx, |state, cx| {
                    state.set_value(contents, window, cx);
                });
            });
            this.inflight_saves.insert(tab_id, path.clone());
            this.close_tab(tab_id, window, cx);
            this.finish_local_save(
                &SaveCompletion {
                    tab_id,
                    path: path.clone(),
                    on_saved: None,
                },
                Err(anyhow::anyhow!("delayed write failed")),
                window,
                cx,
            );

            let editor_tab = this
                .tabs
                .iter()
                .map(|tab| tab.read(cx))
                .find(|tab| tab.id() == tab_id)
                .and_then(crate::fulgur::tab::Tab::as_editor)
                .expect("failed save must retain the tab");
            assert!(editor_tab.content_differs_from_original(cx));
            assert!(!this.pending_save_tab_closes.contains(&tab_id));
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_quit_waits_for_pending_local_save(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let path = std::env::temp_dir().join("pending-quit-save.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_id = this.tabs.last().expect("expected tab").read(cx).id();
            this.inflight_saves.insert(tab_id, path.clone());

            this.quit(window, cx);

            assert_eq!(
                this.pending_save_close_action,
                Some(PendingSaveCloseAction::Quit {
                    initiator: this.window_id
                })
            );
            assert!(this.tabs.iter().any(|tab| tab.read(cx).id() == tab_id));

            // This test exercises only the deferral boundary; do not leave
            // an artificial save pending after the assertion.
            this.inflight_saves.remove(&tab_id);
            this.pending_save_close_action = None;
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_save_file_is_noop_when_no_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.active_tab_id = None;
            this.save_file(window, cx); // Must not panic
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_save_file_preserves_non_utf8_encoding(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("latin1.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .last()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.clone());
                        editor_tab.encoding = "windows-1252".to_string();
                        editor_tab.content.update(cx, |state, cx| {
                            state.set_value("café", window, cx);
                        });
                    }
                });
            this.save_file(window, cx);
        });
    });
    visual_cx.run_until_parked();

    let bytes = std::fs::read(&path).expect("file should exist after save");
    // "café" must be written as the single windows-1252 byte 0xE9, not the
    // UTF-8 two-byte sequence 0xC3 0xA9.
    assert_eq!(bytes, vec![0x63, 0x61, 0x66, 0xE9]);
}
