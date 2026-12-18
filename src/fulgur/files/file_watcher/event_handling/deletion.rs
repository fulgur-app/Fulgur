use crate::fulgur::Fulgur;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use gpui_kit::{Context, Window};
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use std::path::Path;
use std::path::PathBuf;

impl Fulgur {
    /// Mark the tab backing an externally deleted file as modified, for good.
    ///
    /// ### Arguments
    /// - `path`: The path of the file that was deleted externally
    /// - `cx`: The application context
    pub(super) fn mark_tab_deleted_externally(&mut self, path: &PathBuf, cx: &mut gpui_kit::App) {
        self.file_watch_state.pending_conflicts.remove(path);
        if let Some(tab_entity) = self
            .find_tab_by_path(path, cx)
            .and_then(|tab_index| self.tabs.get(tab_index).cloned())
        {
            tab_entity.update(cx, |tab, cx| {
                if let Some(editor_tab) = tab.as_editor_mut() {
                    editor_tab.mark_file_deleted();
                    cx.notify();
                }
            });
        }
    }

    /// Keep noticing a deleted file once it is recreated, on inode-based backends
    ///
    /// ### Arguments
    /// - `path`: The watched file found missing
    /// - `window`: The window context
    /// - `cx`: The application context
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub(super) fn await_file_recreation(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(watcher) = &mut self.file_watch_state.file_watcher else {
            return;
        };
        if let Err(e) = watcher.await_recreation(path) {
            log::warn!("{e}");
            return;
        }
        if path.exists() {
            self.schedule_file_change_check(path.to_path_buf(), window, cx);
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::super::test_support::deliver;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    use super::super::test_support::{existing_file, open_dirty_active_tab};
    use crate::fulgur::editor_tab::TabLocation;
    use crate::fulgur::files::file_watcher::FileWatchEvent;
    use crate::fulgur::files::file_watcher::test_helpers::{
        settle_file_checks, setup_fulgur, temp_test_path,
    };
    use gpui_kit::TestAppContext;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    use tempfile::TempDir;

    #[gpui_kit::test]
    fn test_handle_file_watch_event_deleted_keeps_editor_state(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let path = temp_test_path("fulgur_deleted_branch.txt");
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
                                input_state.set_value("current-content", window, cx);
                            });
                            editor_tab.set_original_content_from_str("current-content");
                            editor_tab.title = crate::fulgur::ui::tabs::editor_tab::TabTitle::named(
                                "deleted_branch.txt",
                            );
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
        visual_cx.update(|_window, cx| {
            let (current_path, current_title, current_content, current_modified) = fulgur
                .read(cx)
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map(|editor_tab| {
                    (
                        editor_tab.file_path().cloned(),
                        editor_tab.title.display().to_string(),
                        editor_tab.content.read(cx).text().to_string(),
                        editor_tab.modified,
                    )
                })
                .expect("expected active editor tab");
            assert_eq!(current_path, Some(path));
            assert_eq!(current_title, "deleted_branch.txt");
            assert_eq!(current_content, "current-content");
            assert!(
                current_modified,
                "a genuine external deletion should mark the tab modified so closing prompts to save"
            );
        });
    }

    #[gpui_kit::test]
    fn test_deleted_file_stays_modified_after_returning_to_its_original_text(
        cx: &mut TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let path = temp_test_path("fulgur_deleted_undo.txt");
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
                                input_state.set_value("original", window, cx);
                            });
                            editor_tab.set_original_content_from_str("original");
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
        visual_cx.update(|_window, cx| {
            let tab = fulgur
                .read(cx)
                .tabs
                .first()
                .expect("expected at least one tab")
                .clone();
            tab.update(cx, |tab, cx| {
                let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                assert!(
                    editor_tab.check_modified(cx),
                    "the buffer is the only copy of a deleted file, whatever its text"
                );
            });
        });
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[gpui_kit::test]
    fn test_file_recreated_after_its_check_still_raises_a_conflict(cx: &mut TestAppContext) {
        use crate::fulgur::files::file_watcher::FileWatcher;

        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir, "recreated_later.txt");
        let sibling = dir.path().join("sibling.txt");
        open_dirty_active_tab(&fulgur, &mut visual_cx, &path);
        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, _| {
                let (mut watcher, _events) = FileWatcher::new();
                watcher.track_without_os_watch(&path);
                this.file_watch_state.file_watcher = Some(watcher);
            });
        });

        std::fs::remove_file(&path).expect("failed to delete test file");
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Deleted(path.clone()),
        );
        settle_file_checks(&mut visual_cx);
        visual_cx.update(|_window, cx| {
            let watcher = fulgur
                .read(cx)
                .file_watch_state
                .file_watcher
                .as_ref()
                .expect("watcher");
            assert!(
                watcher.is_awaiting_recreation(&path),
                "a file still missing at its check must be awaited through its directory"
            );
        });

        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Modified(sibling.clone()),
        );
        visual_cx.update(|_window, cx| {
            assert!(
                !fulgur
                    .read(cx)
                    .file_watch_state
                    .scheduled_checks
                    .contains_key(&sibling),
                "events for other entries of the directory must be dropped"
            );
        });

        std::fs::write(&path, "recreated by the build").expect("failed to recreate test file");
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Modified(path.clone()),
        );
        settle_file_checks(&mut visual_cx);
        visual_cx.update(|_window, cx| {
            let state = &fulgur.read(cx).file_watch_state;
            assert!(
                state.open_conflict_dialogs.contains(&path),
                "the recreated file must raise a conflict with the dirty tab"
            );
            let watcher = state.file_watcher.as_ref().expect("watcher");
            assert!(!watcher.is_awaiting_recreation(&path));
            assert!(watcher.is_watching(&path));
        });
    }
}
