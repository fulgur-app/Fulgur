use crate::fulgur::Fulgur;
use crate::fulgur::tab::{Tab, TabId};
use gpui_kit::{Context, Window};
use std::path::Path;

impl Fulgur {
    /// Apply an external-modification event to the tab backing a path.
    ///
    /// ### Arguments
    /// - `path`: The path of the externally modified file
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(super) fn apply_external_modification(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab_index) = self.find_tab_by_path(path, cx)
            && let Some(Tab::Editor(editor_tab)) = self.tabs.get(tab_index).map(|t| t.read(cx))
        {
            if editor_tab.log_view {
                return;
            }
            if editor_tab.modified {
                self.raise_file_conflict(editor_tab.id, path, window, cx);
            } else {
                self.reload_tab_from_disk(tab_index, window, cx);
                Self::show_notification_file_reloaded(path, window, cx);
            }
        }
    }

    /// Ask which version to keep for a modified tab whose file changed on disk:
    /// now if the tab is on screen, otherwise when it is next activated.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab holding the local edits
    /// - `path`: The file that changed
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn raise_file_conflict(
        &mut self,
        tab_id: TabId,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The tab active at startup is activated again after the first render,
        // which shows its queued conflict once dialogs can open.
        let is_on_screen =
            self.active_tab_id == Some(tab_id) && self.pending_initial_active_tab.is_none();
        if is_on_screen {
            self.show_file_conflict_dialog(path, tab_id, window, cx);
        } else {
            self.file_watch_state
                .pending_conflicts
                .insert(path.to_path_buf());
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::super::test_support::{
        deliver, existing_file, first_tab_text, open_dirty_active_tab,
    };
    use crate::fulgur::editor_tab::TabLocation;
    use crate::fulgur::files::file_watcher::FileWatchEvent;
    use crate::fulgur::files::file_watcher::test_helpers::{settle_file_checks, setup_fulgur};
    use gpui_kit::TestAppContext;
    use tempfile::TempDir;

    #[gpui_kit::test]
    fn test_handle_file_watch_event_modified_reloads_unmodified_tab(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir, "modified_reload_test.txt");
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(path.clone());
                            editor_tab.content.update(cx, |input_state, cx| {
                                input_state.set_value("stale-content", window, cx);
                            });
                            editor_tab.set_original_content_from_str("stale-content");
                            editor_tab.modified = false;
                        }
                    });
                this.handle_file_watch_event(FileWatchEvent::Modified(path.clone()), window, cx);
                assert!(
                    this.file_watch_state.scheduled_checks.contains_key(&path),
                    "modified event should schedule a check of the path"
                );
            });
        });
        assert_eq!(
            first_tab_text(&fulgur, &mut visual_cx),
            "stale-content",
            "the reload must wait for the events to go quiet"
        );
        settle_file_checks(&mut visual_cx);
        assert_eq!(first_tab_text(&fulgur, &mut visual_cx), "content-from-disk");
    }

    #[gpui_kit::test]
    fn test_handle_file_watch_event_modified_active_tab_does_not_queue_conflict(
        cx: &mut TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir, "conflict_active.txt");
        open_dirty_active_tab(&fulgur, &mut visual_cx, &path);
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Modified(path.clone()),
        );
        settle_file_checks(&mut visual_cx);
        visual_cx.update(|_window, cx| {
            let state = &fulgur.read(cx).file_watch_state;
            assert!(
                !state.pending_conflicts.contains(&path),
                "active-tab conflict should prompt immediately, not queue"
            );
            assert!(state.open_conflict_dialogs.contains(&path));
        });
    }

    #[gpui_kit::test]
    fn test_repeated_external_modifications_show_a_single_conflict_dialog(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir, "conflict_repeated.txt");
        open_dirty_active_tab(&fulgur, &mut visual_cx, &path);
        for _ in 0..3 {
            // Let each event settle so every iteration counts as a genuinely
            // separate external write rather than a burst.
            deliver(
                &fulgur,
                &mut visual_cx,
                FileWatchEvent::Modified(path.clone()),
            );
            settle_file_checks(&mut visual_cx);
        }
        visual_cx.update(|_window, cx| {
            assert_eq!(
                fulgur.read(cx).file_watch_state.open_conflict_dialogs.len(),
                1,
                "repeated external writes must not stack conflict dialogs"
            );
        });
    }

    #[gpui_kit::test]
    fn test_handle_file_watch_event_modified_inactive_tab_defers_until_activation(
        cx: &mut TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let deferred_path = existing_file(&dir, "conflict_inactive.txt");
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.new_tab(window, cx);
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, _cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(deferred_path.clone());
                            editor_tab.modified = true;
                        }
                    });
                this.set_active_tab(1, window, cx);
            });
        });
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Modified(deferred_path.clone()),
        );
        settle_file_checks(&mut visual_cx);
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                assert!(
                    this.file_watch_state
                        .pending_conflicts
                        .contains(&deferred_path),
                    "inactive modified tab should queue deferred conflict"
                );
                this.set_active_tab(0, window, cx);
                assert!(
                    !this
                        .file_watch_state
                        .pending_conflicts
                        .contains(&deferred_path),
                    "deferred conflict should be consumed when tab is activated"
                );
            });
        });
    }

    #[gpui_kit::test]
    fn test_handle_file_watch_event_deleted_existing_path_reloads(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir, "atomic_rename_reload.txt");
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(path.clone());
                            editor_tab.content.update(cx, |input_state, cx| {
                                input_state.set_value("stale-content", window, cx);
                            });
                            editor_tab.set_original_content_from_str("stale-content");
                            editor_tab.modified = false;
                        }
                    });
            });
        });
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Deleted(path.clone()),
        );
        settle_file_checks(&mut visual_cx);
        assert_eq!(
            first_tab_text(&fulgur, &mut visual_cx),
            "content-from-disk",
            "a delete whose path still exists is an atomic-rename replacement and should reload"
        );
    }
}
