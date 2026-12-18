use super::watcher::FileWatchEvent;
use crate::fulgur::Fulgur;
use gpui_kit::{Context, Window};
use std::path::PathBuf;

mod deletion;
mod modification;
#[cfg(all(test, feature = "gpui-test-support"))]
mod test_support;

impl Fulgur {
    /// Re-check a watched path once its watch events have gone quiet and apply
    /// the change the file actually went through
    ///
    /// ### Description
    /// - If a save of the editor is writing the path, nothing happens: its completion records the new state
    /// - If the file's size and modification time match the known state (an echo of the editor's own save, or a metadata-only change), nothing happens
    /// - If the file exists, it is an external modification (an atomic-rename replacement included): the tab is reloaded or a conflict is raised
    /// - If the file is gone, the tab is marked modified and a deletion notification is shown;
    ///   on Linux its parent directory is then watched until the file is recreated
    ///
    /// ### Arguments
    /// - `path`: The path whose scheduled check fired
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(super) fn run_file_change_check(
        &mut self,
        path: &PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.file_watch_state.scheduled_checks.remove(path);
        if self.is_saving_path(path) {
            return;
        }
        if let Some(watcher) = &mut self.file_watch_state.file_watcher
            && !watcher.acknowledge_disk_change(path)
        {
            return;
        }
        if path.exists() {
            // Inode-based backends lose the watch when the file is replaced.
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                if let Some(watcher) = &mut self.file_watch_state.file_watcher
                    && let Err(e) = watcher.rewatch_file(path)
                {
                    log::warn!("{e}");
                }
            }
            self.apply_external_modification(path, window, cx);
        } else {
            self.mark_tab_deleted_externally(path, cx);
            Self::show_notification_file_deleted(path, window, cx);
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            self.await_file_recreation(path, window, cx);
        }
    }

    /// Handle file watch events received from the file watcher
    ///
    /// ### Description
    /// - If the event is a modification or a deletion, the path is re-checked once its events go quiet (see `run_file_change_check`)
    /// - If the event is a rename, it shows a notification that the file was renamed
    /// - If the event is an error, it logs the error
    ///
    /// ### Arguments
    /// - `event`: The file watch event to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn handle_file_watch_event(
        &mut self,
        event: FileWatchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FileWatchEvent::Modified(path) | FileWatchEvent::Deleted(path) => {
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                if self
                    .file_watch_state
                    .file_watcher
                    .as_ref()
                    .is_some_and(|watcher| watcher.is_unrelated_directory_event(&path))
                {
                    return;
                }
                self.schedule_file_change_check(path, window, cx);
            }
            FileWatchEvent::Renamed { from, to } => {
                if self.is_saving_path(&from) {
                    return;
                }
                if let Some(tab_entity) = self
                    .find_tab_by_path(&from, cx)
                    .and_then(|tab_index| self.tabs.get(tab_index).cloned())
                {
                    self.unwatch_file(&from);
                    self.watch_file(&to);
                    tab_entity.update(cx, |tab, cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.retarget_local(to.clone(), cx);
                            cx.notify();
                        }
                    });
                    Self::show_notification_file_renamed(&from, &to, window, cx);
                }
            }
            FileWatchEvent::Error(msg) => {
                log::error!("File watcher error: {msg}");
            }
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::test_support::deliver;
    use crate::fulgur::editor_tab::TabLocation;
    use crate::fulgur::files::file_watcher::FileWatchEvent;
    use crate::fulgur::files::file_watcher::test_helpers::{setup_fulgur, temp_test_path};
    use crate::fulgur::languages::supported_languages::SupportedLanguage;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn test_handle_file_watch_event_renamed_updates_path_and_title(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let from = temp_test_path("fulgur_rename_from.rs");
        let to = temp_test_path("fulgur_rename_to.rs");
        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, _cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(from.clone());
                            editor_tab.title = crate::fulgur::ui::tabs::editor_tab::TabTitle::named(
                                "fulgur_rename_from.rs",
                            );
                        }
                    });
                this.file_watch_state.pending_conflicts.insert(from.clone());
            });
        });
        // A check still scheduled for the old path must not outlive the rename.
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Modified(from.clone()),
        );
        deliver(
            &fulgur,
            &mut visual_cx,
            FileWatchEvent::Renamed {
                from: from.clone(),
                to: to.clone(),
            },
        );
        visual_cx.update(|_window, cx| {
            let this = fulgur.read(cx);
            let (current_path, current_title) = this
                .tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map(|editor_tab| {
                    (
                        editor_tab.file_path().cloned(),
                        editor_tab.title.display().to_string(),
                    )
                })
                .expect("expected active editor tab");
            assert_eq!(current_path, Some(to));
            assert_eq!(current_title, "fulgur_rename_to.rs");
            assert!(
                !this.file_watch_state.scheduled_checks.contains_key(&from),
                "rename should cancel the old path's scheduled check"
            );
            assert!(
                !this.file_watch_state.pending_conflicts.contains(&from),
                "rename should prune old-path deferred conflict bookkeeping"
            );
        });
    }

    #[gpui_kit::test]
    fn test_handle_file_watch_event_renamed_refreshes_language(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let from = temp_test_path("fulgur_rename_language_from.txt");
        let to = temp_test_path("fulgur_rename_language_to.rs");
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, _cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(from.clone());
                            editor_tab.title = crate::fulgur::ui::tabs::editor_tab::TabTitle::named(
                                "fulgur_rename_language_from.txt",
                            );
                            editor_tab.language = SupportedLanguage::Plain;
                        }
                    });
                this.handle_file_watch_event(
                    FileWatchEvent::Renamed {
                        from: from.clone(),
                        to: to.clone(),
                    },
                    window,
                    cx,
                );
                let language = this
                    .tabs
                    .first()
                    .and_then(|t| t.read(cx).as_editor())
                    .map(|editor_tab| editor_tab.language)
                    .expect("expected active editor tab");
                assert_eq!(
                    language,
                    SupportedLanguage::Rust,
                    "rename should re-detect the language from the new extension"
                );
            });
        });
    }
}
