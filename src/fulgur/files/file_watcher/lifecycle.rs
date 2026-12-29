use super::watcher::{
    FileWatchEvent, FileWatchEventSender, FileWatcher, PENDING_RENAME_TIMEOUT, PendingRenameSlot,
};
use crate::fulgur::Fulgur;
use crate::fulgur::tab::Tab;
use futures::StreamExt;
use futures::channel::mpsc::Receiver;
use futures::future::Either;
use gpui_kit::{Context, Task, Window};
use std::path::PathBuf;
use std::sync::Arc;

impl Fulgur {
    /// Start the file watcher, watch all open files, and spawn the event consumer task.
    /// A restored file joins once its background read or check has reached it.
    ///
    /// ### Arguments
    /// - `cx`: The application context used to spawn the consumer task
    pub fn start_file_watcher(&mut self, cx: &mut Context<Self>) {
        let (mut watcher, receiver) = FileWatcher::new();
        if let Err(e) = watcher.start() {
            log::error!("Failed to start file watcher: {e}");
            return;
        }
        for tab in &self.tabs {
            if let Tab::Editor(editor_tab) = tab.read(cx)
                && let Some(path) = editor_tab.file_path()
                && !self
                    .file_watch_state
                    .unchecked_restored_files
                    .contains(path)
                && let Err(e) = watcher.watch_file(path)
            {
                log::warn!("Failed to watch file {}: {}", path.display(), e);
            }
        }
        let pending_rename_from = Arc::clone(&watcher.pending_rename_from);
        let event_tx = watcher.event_tx.clone();
        self.file_watch_state.file_watcher = Some(watcher);
        self.file_watch_state.consumer_task =
            Some(self.spawn_file_watch_consumer(receiver, pending_rename_from, event_tx, cx));
    }

    /// Start the file watcher of a window that just opened if the Watch Files setting is on
    ///
    /// ### Arguments
    /// - `cx`: The application context used to spawn the consumer task
    pub fn init_file_watcher_from_settings(&mut self, cx: &mut Context<Self>) {
        let watch_files = self.settings.editor_settings.watch_files;
        self.file_watch_state.applied_watch_setting = watch_files;
        if watch_files {
            self.start_file_watcher(cx);
        }
    }

    /// Start or stop this window's file watcher when the Watch Files setting
    /// changed since the window last acted on it. Called by the shared state
    /// observer, so every window follows the setting, not only the one hosting
    /// the Settings tab.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn apply_watch_files_setting(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let watch_files = self.settings.editor_settings.watch_files;
        if watch_files == self.file_watch_state.applied_watch_setting {
            return;
        }
        self.file_watch_state.applied_watch_setting = watch_files;
        if watch_files {
            self.start_file_watcher(cx);
            self.recheck_files_changed_while_unwatched(window, cx);
        } else {
            self.stop_file_watcher();
        }
    }

    /// Schedule a check of every open local file that changed or disappeared
    /// on disk while watching was off, since no watch event will ever report it
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    fn recheck_files_changed_while_unwatched(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stale_paths: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let editor_tab = tab.read(cx).as_editor()?;
                let path = editor_tab.file_path()?;
                let deleted = editor_tab.file_last_modified.is_some()
                    && !editor_tab.file_missing
                    && !path.exists();
                (deleted || editor_tab.disk_baseline().changed_on_disk(path)).then(|| path.clone())
            })
            .collect();
        for path in stale_paths {
            if let Some(watcher) = &mut self.file_watch_state.file_watcher {
                watcher.forget_known_state(&path);
            }
            self.schedule_file_change_check(path, window, cx);
        }
    }

    /// Schedule a check of every watched file after watch events were lost,
    /// except files already known to be missing and still gone
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(super) fn recheck_watched_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watcher) = &self.file_watch_state.file_watcher else {
            return;
        };
        let mut paths = watcher.watched_files();
        paths.retain(|path| {
            let known_missing = self
                .find_tab_by_path(path, cx)
                .and_then(|tab_index| self.tabs.get(tab_index))
                .and_then(|tab| tab.read(cx).as_editor())
                .is_some_and(|editor_tab| editor_tab.file_missing);
            !known_missing || path.exists()
        });
        log::info!(
            "File watch events were lost, re-checking {} watched files",
            paths.len()
        );
        for path in paths {
            self.schedule_file_change_check(path, window, cx);
        }
    }

    /// Stop the file watcher and cancel the event consumer task
    pub fn stop_file_watcher(&mut self) {
        if let Some(mut watcher) = self.file_watch_state.file_watcher.take() {
            watcher.stop();
        }
        self.file_watch_state.consumer_task = None;
        self.clear_file_watch_bookkeeping();
    }

    /// Add a file to the watcher
    ///
    /// ### Arguments
    /// - `path`: The path to the file to watch
    pub fn watch_file(&mut self, path: &std::path::Path) {
        if let Some(watcher) = &mut self.file_watch_state.file_watcher
            && let Err(e) = watcher.watch_file(&path.to_path_buf())
        {
            log::warn!("Failed to watch file {}: {}", path.display(), e);
        }
    }

    /// Remove a file from the watcher
    ///
    /// ### Arguments
    /// - `path`: The path to the file to unwatch
    pub fn unwatch_file(&mut self, path: &PathBuf) {
        if let Some(watcher) = &mut self.file_watch_state.file_watcher {
            watcher.unwatch_file(path);
        }
        self.prune_file_watch_bookkeeping_for_path(path);
    }

    /// Stop watching a path a tab no longer backs, unless another tab of this
    /// window still backs it. Watches are one entry per path, so unwatching
    /// unconditionally would silently stop watching for the remaining tab.
    ///
    /// ### Arguments
    /// - `path`: The path a tab stopped backing
    /// - `cx`: The application context
    pub(crate) fn release_file_watch(&mut self, path: &PathBuf, cx: &gpui_kit::App) {
        if self.find_tab_by_path(path, cx).is_some() {
            log::debug!(
                "Keeping the watch on {}: another tab still backs it",
                path.display()
            );
            return;
        }
        self.unwatch_file(path);
    }

    /// Spawn the task that consumes file watch events for this window
    ///
    /// ### Arguments
    /// - `events`: The receiver side of the watcher's event channel
    /// - `pending_rename_from`: The watcher's pending split-rename accumulator
    /// - `event_tx`: The watcher's event sender, used to emit the synthesized `Deleted`
    ///   event on expiry and to learn that events were dropped
    /// - `cx`: The application context used to spawn the task
    ///
    /// ### Returns
    /// - `Task<()>`: The consumer task; dropping it cancels the consumer
    fn spawn_file_watch_consumer(
        &self,
        mut events: Receiver<FileWatchEvent>,
        pending_rename_from: PendingRenameSlot,
        mut event_tx: FileWatchEventSender,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let window_id = self.window_id;
        cx.spawn(async move |view, cx| {
            loop {
                let has_pending_rename = pending_rename_from
                    .lock()
                    .is_ok_and(|pending| pending.is_some());
                let event = if has_pending_rename {
                    let timer = cx.background_executor().timer(PENDING_RENAME_TIMEOUT);
                    match futures::future::select(events.next(), std::pin::pin!(timer)).await {
                        Either::Left((event, _)) => event,
                        Either::Right(((), _)) => {
                            FileWatcher::expire_pending_rename_from(
                                &pending_rename_from,
                                &mut event_tx,
                            );
                            continue;
                        }
                    }
                } else {
                    events.next().await
                };
                let Some(event) = event else {
                    break;
                };
                let events_lost = event_tx.take_events_lost();
                let handle = cx.update(|cx| {
                    cx.windows()
                        .into_iter()
                        .find(|handle| handle.window_id() == window_id)
                });
                let Some(handle) = handle else {
                    break;
                };
                let delivered = handle.update(cx, |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.handle_file_watch_event(event, window, cx);
                        if events_lost {
                            this.handle_file_watch_event(FileWatchEvent::Rescan, window, cx);
                        }
                        cx.notify();
                    })
                });
                if !matches!(delivered, Ok(Ok(()))) {
                    break;
                }
            }
        })
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use crate::fulgur::Fulgur;
    use crate::fulgur::editor_tab::TabLocation;
    use crate::fulgur::files::file_watcher::state::ScheduledFileCheck;
    use crate::fulgur::files::file_watcher::test_helpers::{
        settle_file_checks, setup_fulgur, temp_test_path,
    };
    use crate::fulgur::shared_state::SharedAppState;
    use crate::test_support::{open_inert_window, setup_test_globals, write_with_mtime};
    use gpui_kit::{BorrowAppContext, Entity, Task, TestAppContext, VisualTestContext};
    use std::time::Instant;
    use tempfile::TempDir;

    /// Change the shared Watch Files setting the way `update_and_propagate_settings` does.
    ///
    /// ### Arguments
    /// - `visual_cx`: Any window's visual test context
    /// - `watch_files`: The new value of the setting
    fn set_shared_watch_files(visual_cx: &mut VisualTestContext, watch_files: bool) {
        visual_cx.update(|_window, cx| {
            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings.editor_settings.watch_files = watch_files;
            });
        });
        visual_cx.run_until_parked();
    }

    /// Check whether a window currently runs a file watcher.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's Fulgur entity
    /// - `visual_cx`: The window's visual test context
    ///
    /// ### Returns
    /// - `true`: The window has a running file watcher
    /// - `false`: The window watches nothing
    fn is_watching(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) -> bool {
        visual_cx.update(|_window, cx| fulgur.read(cx).file_watch_state.file_watcher.is_some())
    }

    #[gpui_kit::test]
    fn test_watch_files_setting_starts_and_stops_every_window(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (first, mut first_cx) = open_inert_window(cx);
        let (second, mut second_cx) = open_inert_window(cx);
        assert!(!is_watching(&first, &mut first_cx));
        assert!(!is_watching(&second, &mut second_cx));

        set_shared_watch_files(&mut first_cx, true);
        assert!(is_watching(&first, &mut first_cx));
        assert!(
            is_watching(&second, &mut second_cx),
            "turning watching on must start the watcher of every window"
        );

        set_shared_watch_files(&mut first_cx, false);
        assert!(!is_watching(&first, &mut first_cx));
        assert!(
            !is_watching(&second, &mut second_cx),
            "turning watching off must stop the watcher of every window"
        );
    }

    #[gpui_kit::test]
    fn test_enabling_watch_files_reloads_a_file_changed_while_unwatched(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("changed_while_unwatched.txt");
        let opened_version = write_with_mtime(&path, "opened version", 1_000);
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                let tab = this.tabs.first().expect("expected a tab").clone();
                tab.update(cx, |tab, cx| {
                    let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                    editor_tab.location = TabLocation::Local(path.clone());
                    editor_tab.content.update(cx, |state, cx| {
                        state.set_value("opened version", window, cx);
                    });
                    editor_tab.set_original_content_from_str("opened version");
                    editor_tab.modified = false;
                    editor_tab.record_disk_version(Some(opened_version));
                });
            });
        });
        write_with_mtime(&path, "changed while unwatched", 2_000);

        set_shared_watch_files(&mut visual_cx, true);
        settle_file_checks(&mut visual_cx);

        let text = visual_cx.update(|_window, cx| {
            fulgur
                .read(cx)
                .tabs
                .first()
                .and_then(|tab| tab.read(cx).as_editor())
                .map_or_default(|editor_tab| editor_tab.content.read(cx).text().to_string())
        });
        assert_eq!(
            text, "changed while unwatched",
            "a change made while watching was off must be picked up once it is back on"
        );
    }

    #[gpui_kit::test]
    fn test_closing_a_tab_keeps_the_watch_while_another_tab_backs_the_path(
        cx: &mut TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let path = temp_test_path("fulgur_shared_watch.txt");
        let is_watched = |fulgur: &Entity<Fulgur>, visual_cx: &VisualTestContext| {
            fulgur.read_with(visual_cx, |this, _| {
                this.file_watch_state
                    .file_watcher
                    .as_ref()
                    .is_some_and(|watcher| watcher.is_watching(&path))
            })
        };
        let (first_id, second_id) = visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.new_tab(window, cx);
                for tab in this.tabs.clone() {
                    tab.update(cx, |tab, _cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(path.clone());
                        }
                    });
                }
                this.start_file_watcher(cx);
                (this.tabs[0].read(cx).id(), this.tabs[1].read(cx).id())
            })
        });
        assert!(is_watched(&fulgur, &visual_cx));

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| this.remove_tab_by_id(first_id, window, cx));
        });
        assert!(
            is_watched(&fulgur, &visual_cx),
            "the path must stay watched while another tab still backs it"
        );

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| this.remove_tab_by_id(second_id, window, cx));
        });
        assert!(
            !is_watched(&fulgur, &visual_cx),
            "closing the last tab backing the path must unwatch it"
        );
    }

    #[gpui_kit::test]
    fn test_unwatch_file_prunes_bookkeeping_maps(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let path = temp_test_path("fulgur_unwatch_cleanup.txt");
        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, _cx| {
                this.file_watch_state.scheduled_checks.insert(
                    path.clone(),
                    ScheduledFileCheck {
                        first_event_at: Instant::now(),
                        task: Task::ready(()),
                    },
                );
                this.file_watch_state.pending_conflicts.insert(path.clone());
                this.unwatch_file(&path);
                assert!(
                    !this.file_watch_state.scheduled_checks.contains_key(&path),
                    "unwatch must cancel the scheduled check"
                );
                assert!(
                    !this.file_watch_state.pending_conflicts.contains(&path),
                    "unwatch must prune deferred conflict bookkeeping"
                );
            });
        });
    }

    #[gpui_kit::test]
    fn test_stop_file_watcher_clears_bookkeeping_maps(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let path = temp_test_path("fulgur_stop_watcher_cleanup.txt");
        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, _cx| {
                this.file_watch_state.scheduled_checks.insert(
                    path.clone(),
                    ScheduledFileCheck {
                        first_event_at: Instant::now(),
                        task: Task::ready(()),
                    },
                );
                this.file_watch_state.pending_conflicts.insert(path.clone());
                this.stop_file_watcher();
                assert!(
                    this.file_watch_state.scheduled_checks.is_empty(),
                    "stopping watcher must cancel scheduled checks"
                );
                assert!(
                    this.file_watch_state.pending_conflicts.is_empty(),
                    "stopping watcher must clear deferred conflict bookkeeping"
                );
            });
        });
    }
}
