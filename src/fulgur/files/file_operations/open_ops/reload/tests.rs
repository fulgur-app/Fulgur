#[cfg(feature = "gpui-test-support")]
use crate::fulgur::{
    editor_tab::{EditorTab, LARGE_FILE_THRESHOLD_BYTES, TabLocation},
    tab::Tab,
    ui::tabs::markdown_preview_source::{large_file_placeholder, test_helpers::preview_source},
};

#[cfg(feature = "gpui-test-support")]
use crate::fulgur::files::file_operations::test_helpers::{
    notification_count, setup_fulgur, setup_fulgur_with_root,
};
#[cfg(feature = "gpui-test-support")]
use gpui_kit::TestAppContext;
#[cfg(feature = "gpui-test-support")]
use std::fmt::Write as _;
#[cfg(feature = "gpui-test-support")]
use tempfile::TempDir;

// ========== reload_tab_from_disk tests ==========

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_updates_content_from_file(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("reload_test.txt");
    std::fs::write(&path, "initial content").expect("failed to write initial file");

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .last()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(editor_tab) = tab.as_editor_mut() {
                        editor_tab.location = TabLocation::Local(path.clone());
                        editor_tab.set_original_content_from_str("initial content");
                    }
                });
        });
    });

    std::fs::write(&path, "updated content").expect("failed to overwrite file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.reload_tab_from_disk(0, window, cx);
        });
    });
    // The read and decode now run on the background executor and are applied
    // asynchronously, so let the spawned task complete before asserting.
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let content = this
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map_or_default(|e| e.content.read(cx).text().to_string());
            assert_eq!(content, "updated content");
            let modified = this
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .is_none_or(|e| e.modified);
            assert!(!modified, "tab should not be marked modified after reload");
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_keeps_caret_and_input_state(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("reload_position.txt");
    let numbered_lines = |suffix: &str| {
        (0..200).fold(String::new(), |mut acc, i| {
            writeln!(acc, "line {i}{suffix}").expect("writing to a String cannot fail");
            acc
        })
    };
    let initial = numbered_lines("");
    std::fs::write(&path, &initial).expect("failed to write initial file");

    let caret = initial
        .find("line 120")
        .expect("expected the anchor line in the fixture");

    let input_before = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_entity = this.tabs.last().expect("expected at least one tab").clone();
            tab_entity.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                editor_tab.location = TabLocation::Local(path.clone());
                editor_tab.content.update(cx, |input_state, cx| {
                    input_state.set_value(&initial, window, cx);
                    input_state.set_selected_range(caret..caret, cx);
                });
                editor_tab.set_original_content_from_str(&initial);
                editor_tab.modified = false;
                editor_tab.content.entity_id()
            })
        })
    });

    // Rewrite the file with the same shape, as an external editor would.
    let updated = numbered_lines(" edited");
    std::fs::write(&path, &updated).expect("failed to overwrite file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.reload_tab_from_disk(0, window, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor_tab = this
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .expect("expected an editor tab");
            assert_eq!(
                editor_tab.content.entity_id(),
                input_before,
                "an unchanged language must not rebuild the input state, which would drop the scroll offset"
            );
            assert_eq!(
                editor_tab.content.read(cx).cursor(),
                caret,
                "the caret must survive an external edit instead of snapping back to the top"
            );
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_enters_large_file_mode_past_threshold(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("grows_past_threshold.md");
    std::fs::write(&path, "small").expect("failed to write initial file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected an editor tab")
                .clone()
                .update(cx, |tab, _cx| {
                    let editor = tab.as_editor_mut().expect("expected an editor tab");
                    editor.location = TabLocation::Local(path.clone());
                    editor.set_original_content_from_str("");
                    editor.modified = false;
                });
            this.open_markdown_preview_tab(window, cx);
        });
    });
    let preview = visual_cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .tabs
            .iter()
            .find_map(|tab| match tab.read(cx) {
                Tab::MarkdownPreview(preview_tab) => Some(preview_tab.preview.clone()),
                _ => None,
            })
            .expect("expected a dedicated preview tab")
    });

    let threshold = usize::try_from(LARGE_FILE_THRESHOLD_BYTES).expect("threshold fits in usize");
    std::fs::write(&path, "x".repeat(threshold + 1)).expect("failed to grow the file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.reload_tab_from_disk(0, window, cx));
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        let editor = fulgur
            .read(cx)
            .tabs
            .first()
            .and_then(|tab| tab.read(cx).as_editor())
            .expect("expected an editor tab");
        assert!(
            editor.large_file,
            "a reload past the threshold must switch the tab to large-file mode"
        );
        assert_eq!(editor.content.read(cx).text().len(), threshold + 1);
        assert!(!editor.modified, "a reload leaves the tab clean");
    });
    assert_eq!(
        preview_source(&preview, &mut visual_cx),
        large_file_placeholder(),
        "an open dedicated preview must not parse a large file"
    );
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_is_noop_without_file_path(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            // The default tab created on Fulgur::new has no file_path
            let initial_content = this
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map_or_default(|e| e.content.read(cx).text().to_string());
            this.reload_tab_from_disk(0, window, cx);
            let content_after = this
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map_or_default(|e| e.content.read(cx).text().to_string());
            assert_eq!(content_after, initial_content);
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_notifies_when_read_fails(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("deleted_before_reload.txt");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected an editor tab")
                .clone()
                .update(cx, |tab, cx| {
                    let editor = tab.as_editor_mut().expect("expected an editor tab");
                    editor.location = TabLocation::Local(path.clone());
                    editor.content.update(cx, |state, cx| {
                        state.set_value("content kept in memory", window, cx);
                    });
                    editor.set_original_content_from_str("content kept in memory");
                });
        });
    });
    let notifications_before = notification_count(&mut visual_cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.reload_tab_from_disk(0, window, cx));
    });
    visual_cx.run_until_parked();

    assert_eq!(
        notification_count(&mut visual_cx),
        notifications_before + 1,
        "a failed reload must tell the user the buffer no longer matches the disk"
    );
    visual_cx.update(|_window, cx| {
        let editor = fulgur
            .read(cx)
            .tabs
            .first()
            .and_then(|tab| tab.read(cx).as_editor())
            .expect("expected an editor tab");
        assert_eq!(
            editor.content.read(cx).text().to_string(),
            "content kept in memory",
            "a failed reload must leave the buffer untouched"
        );
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_refuses_binary_content(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("replaced_by_binary.txt");
    std::fs::write(&path, "text kept in the editor").expect("failed to write text file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected an editor tab")
                .clone()
                .update(cx, |tab, cx| {
                    let editor = tab.as_editor_mut().expect("expected an editor tab");
                    editor.location = TabLocation::Local(path.clone());
                    editor.content.update(cx, |state, cx| {
                        state.set_value("text kept in the editor", window, cx);
                    });
                    editor.set_original_content_from_str("text kept in the editor");
                    editor.modified = false;
                });
        });
    });
    std::fs::write(&path, [0x7F, b'E', b'L', b'F', 0x00, 0x01])
        .expect("failed to overwrite with binary content");
    let notifications_before = notification_count(&mut visual_cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.reload_tab_from_disk(0, window, cx));
    });
    visual_cx.run_until_parked();

    assert_eq!(
        notification_count(&mut visual_cx),
        notifications_before + 1,
        "a refused binary reload must warn the user"
    );
    visual_cx.update(|_window, cx| {
        let editor = fulgur
            .read(cx)
            .tabs
            .first()
            .and_then(|tab| tab.read(cx).as_editor())
            .expect("expected an editor tab");
        assert_eq!(
            editor.content.read(cx).text().to_string(),
            "text kept in the editor",
            "binary content must not replace the buffer"
        );
        assert!(
            !editor.lossy_decode,
            "the refused bytes must not be decoded"
        );
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_keeps_edits_made_while_reading(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("reload_race.txt");
    std::fs::write(&path, "content-from-disk").expect("failed to write test file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab_entity = this.tabs.first().expect("expected an editor tab").clone();
            tab_entity.update(cx, |tab, _cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.location = TabLocation::Local(path.clone());
                editor.set_original_content_from_str("");
                editor.modified = false;
            });

            this.reload_tab_from_disk(0, window, cx);

            tab_entity.update(cx, |tab, cx| {
                let editor = tab.as_editor_mut().expect("expected an editor tab");
                editor.content.update(cx, |state, cx| {
                    state.set_value("local edit", window, cx);
                });
            });
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        let editor = fulgur
            .read(cx)
            .tabs
            .first()
            .and_then(|tab| tab.read(cx).as_editor())
            .expect("expected an editor tab");
        assert_eq!(editor.content.read(cx).text().to_string(), "local edit");
        assert!(editor.modified, "the intervening edit must remain dirty");
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_reload_tab_from_disk_does_not_target_reopened_path(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let dir = TempDir::new().expect("failed to create temp dir");
    let path = dir.path().join("reopened_path.txt");
    std::fs::write(&path, "stale async result").expect("failed to write test file");

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let old_tab = this.tabs.first().expect("expected an editor tab").clone();
            old_tab.update(cx, |tab, _cx| {
                tab.as_editor_mut()
                    .expect("expected an editor tab")
                    .location = TabLocation::Local(path.clone());
            });
            this.reload_tab_from_disk(0, window, cx);

            let new_id = this.allocate_tab_id();
            let mut replacement = EditorTab::new(
                new_id,
                crate::fulgur::ui::tabs::editor_tab::TabTitle::named("reopened_path.txt"),
                window,
                cx,
                &this.settings.editor_settings,
            );
            replacement.location = TabLocation::Local(path.clone());
            replacement.content.update(cx, |state, cx| {
                state.set_value("new tab content", window, cx);
            });
            replacement.set_original_content_from_str("new tab content");
            this.tabs[0] = Tab::Editor(replacement).into_entity(cx);
            this.active_tab_id = Some(new_id);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        let editor = fulgur
            .read(cx)
            .tabs
            .first()
            .and_then(|tab| tab.read(cx).as_editor())
            .expect("expected an editor tab");
        assert_eq!(
            editor.content.read(cx).text().to_string(),
            "new tab content"
        );
    });
}
