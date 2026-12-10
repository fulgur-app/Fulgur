//! Saves requested while a tab already has a local write in flight.

use super::super::{DiskChangePolicy, SaveContinuation};
use super::completion::SaveCompletion;
use super::snapshot::EncodedSave;
use crate::fulgur::Fulgur;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, Context, Window};
use std::path::PathBuf;

/// A save waiting for its tab's write in flight to complete.
pub(crate) enum QueuedSave {
    /// Save the tab to the file backing it, with the text it holds by then.
    Resave {
        /// What the save does if the file changed since it was loaded
        disk_change_policy: DiskChangePolicy,
        /// Runs after a successful save; dropped unrun when the save fails or is refused
        on_saved: Option<SaveContinuation>,
    },
    /// Write a "Save as" whose destination the user already chose.
    SaveAs {
        /// The chosen destination path
        path: PathBuf,
        /// The content to write
        encoded: EncodedSave,
        /// Runs after a successful save; dropped unrun when the save fails or is refused
        on_saved: Option<SaveContinuation>,
    },
}

impl Fulgur {
    /// Queue a save until the tab's local write in flight completes.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab being saved
    /// - `save`: The save to run next
    pub(super) fn queue_save(&mut self, tab_id: TabId, save: QueuedSave) {
        log::debug!("Save already in flight for tab {tab_id}; queueing the new one");
        let queue = self.queued_saves.entry(tab_id).or_default();
        let repeats_last = matches!(
            (queue.back(), &save),
            (
                Some(QueuedSave::Resave { on_saved: None, .. }),
                QueuedSave::Resave { .. }
            )
        );
        if repeats_last {
            queue.pop_back();
        }
        queue.push_back(save);
    }

    /// Take the oldest save queued for a tab.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab
    ///
    /// ### Returns
    /// - `Some(QueuedSave)`: The save to run next
    /// - `None`: No save is queued for the tab
    fn take_queued_save(&mut self, tab_id: TabId) -> Option<QueuedSave> {
        let queue = self.queued_saves.get_mut(&tab_id)?;
        let save = queue.pop_front();
        if queue.is_empty() {
            self.queued_saves.remove(&tab_id);
        }
        save
    }

    /// Whether a queued resave still has something to write.
    ///
    /// ### Arguments
    /// - `completion`: Dispatch-time context of the save that completed before it
    /// - `succeeded`: Whether that save succeeded
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The tab has unsaved changes, and its file is not the one whose
    ///   save just failed and was already reported
    /// - `false`: The tab is gone or clean, or the save would repeat that failure
    fn is_resave_due(&self, completion: &SaveCompletion, succeeded: bool, cx: &App) -> bool {
        self.tab_entity_of(completion.tab_id, cx)
            .is_some_and(|tab| {
                tab.read(cx).as_editor().is_some_and(|editor_tab| {
                    editor_tab.modified
                        && editor_tab.location.has_backing_file()
                        && (succeeded || editor_tab.file_path() != Some(&completion.path))
                })
            })
    }

    /// Run the next save queued for a tab whose local save completed, or the close
    /// work that was waiting on the tab once none is left.
    ///
    /// ### Arguments
    /// - `completion`: Dispatch-time context of the save that completed
    /// - `succeeded`: Whether the file was written
    /// - `window`: Window containing the completed save
    /// - `cx`: The application context
    pub(super) fn settle_local_save(
        &mut self,
        completion: &SaveCompletion,
        succeeded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = completion.tab_id;
        if !succeeded {
            self.cancel_close_after_failed_local_save(tab_id, cx);
        }
        let waiting = completion.on_saved.clone().filter(|_| succeeded);
        let attempted_path = match self.take_queued_save(tab_id) {
            None => {
                if succeeded {
                    self.resume_after_local_save(tab_id, window, cx);
                    self.run_on_saved(completion, window, cx);
                }
                return;
            }
            Some(QueuedSave::Resave {
                disk_change_policy,
                on_saved,
            }) => {
                let on_saved = on_saved.or(waiting);
                if !self.is_resave_due(completion, succeeded, cx) {
                    let already_saved = SaveCompletion {
                        tab_id,
                        path: completion.path.clone(),
                        on_saved,
                    };
                    self.settle_local_save(&already_saved, succeeded, window, cx);
                    return;
                }
                self.save_editor_tab(tab_id, disk_change_policy, on_saved, window, cx);
                completion.path.clone()
            }
            Some(QueuedSave::SaveAs {
                path,
                encoded,
                on_saved,
            }) => {
                self.finalize_save_as(tab_id, &path, encoded, on_saved.or(waiting), window, cx);
                path
            }
        };
        if !self.inflight_saves.contains_key(&tab_id) {
            // Refused before anything was written, so no completion will settle it.
            let refused = SaveCompletion {
                tab_id,
                path: attempted_path,
                on_saved: None,
            };
            self.settle_local_save(&refused, false, window, cx);
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::super::snapshot::{EncodedSave, SaveSnapshot};
    use crate::fulgur::{
        Fulgur,
        editor_tab::{TabLocation, replace_editor_text},
        files::file_operations::{DiskChangePolicy, SaveContinuation},
        tab::TabId,
        ui::components_utils::UTF_8,
    };
    use crate::test_support::{has_active_dialog, setup_fulgur_with_root};
    use gpui_kit::{Context, Entity, TestAppContext, VisualTestContext, Window};
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use tempfile::TempDir;

    const FIRST_TEXT: &str = "first version";
    const SECOND_TEXT: &str = "second version, typed during the write";

    /// Replace a tab's text the way typing does.
    ///
    /// ### Arguments
    /// - `this`: The window state owning the tab
    /// - `tab_id`: The tab to edit
    /// - `text`: The new buffer content
    /// - `window`: The window owning the tab
    /// - `cx`: The application context
    fn edit_tab(
        this: &mut Fulgur,
        tab_id: TabId,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Fulgur>,
    ) {
        this.update_editor_tab(tab_id, cx, |editor_tab, cx| {
            editor_tab.content.update(cx, |state, cx| {
                replace_editor_text(state, text, window, cx);
            });
        });
    }

    /// Back the window's tab with `path`, then save it and leave the write in flight.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `path`: The file backing the tab
    /// - `on_saved`: The continuation of the save
    ///
    /// ### Returns
    /// - `TabId`: The id of the tab being saved
    fn start_first_save(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        path: &Path,
        on_saved: Option<SaveContinuation>,
    ) -> TabId {
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.stop_file_watcher();
                let tab_id = this.tabs.last().expect("expected a tab").read(cx).id();
                this.update_editor_tab(tab_id, cx, |editor_tab, _| {
                    editor_tab.location = TabLocation::Local(path.to_path_buf());
                });
                edit_tab(this, tab_id, FIRST_TEXT, window, cx);
                this.save_editor_tab(tab_id, DiskChangePolicy::Prompt, on_saved, window, cx);
                assert!(this.inflight_saves.contains_key(&tab_id));
                tab_id
            })
        })
    }

    /// Edit a tab whose save is in flight and save it again.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `tab_id`: The tab being saved
    fn edit_and_save_again(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        tab_id: TabId,
    ) {
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                edit_tab(this, tab_id, SECOND_TEXT, window, cx);
                this.save_file(window, cx);
            });
        });
    }

    /// Save a tab's current text to another path, as once the user picked it.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `tab_id`: The tab to save
    /// - `path`: The chosen destination
    fn save_as(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        tab_id: TabId,
        path: &Path,
    ) {
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                let tab = this.tab_entity_of(tab_id, cx).expect("expected the tab");
                let editor_tab = tab.read(cx).as_editor().expect("expected an editor tab");
                let prepared = SaveSnapshot::capture(editor_tab, cx).prepare(UTF_8);
                let encoded = EncodedSave {
                    bytes: prepared.encoded.expect("UTF-8 encodes any text"),
                    encoding: UTF_8.to_string(),
                    fingerprint: prepared.fingerprint,
                };
                this.finalize_save_as(tab_id, path, encoded, None, window, cx);
            });
        });
    }

    /// Check that no save is left behind, then read a tab's path and dirty flag.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `tab_id`: The tab to inspect
    ///
    /// ### Returns
    /// - `(Option<PathBuf>, bool)`: The file backing the tab and whether it is modified
    fn settled_tab(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        tab_id: TabId,
    ) -> (Option<PathBuf>, bool) {
        visual_cx.update(|_, cx| {
            let this = fulgur.read(cx);
            assert!(this.inflight_saves.is_empty());
            assert!(this.queued_saves.is_empty());
            let tab = this.tab_entity_of(tab_id, cx).expect("expected the tab");
            let editor_tab = tab.read(cx).as_editor().expect("expected an editor tab");
            (editor_tab.file_path().cloned(), editor_tab.modified)
        })
    }

    /// Create a canonical temporary directory.
    ///
    /// ### Returns
    /// - `(TempDir, PathBuf)`: The directory guard and its canonical path
    fn canonical_temp_dir() -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("failed to create temp dir");
        let root = dir.path().canonicalize().expect("canonicalize temp dir");
        (dir, root)
    }

    #[gpui_kit::test]
    fn test_save_during_a_write_saves_the_newer_text(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let (_dir, root) = canonical_temp_dir();
        let path = root.join("notes.txt");
        let tab_id = start_first_save(&fulgur, &mut visual_cx, &path, None);

        edit_and_save_again(&fulgur, &mut visual_cx, tab_id);
        visual_cx.run_until_parked();

        assert_eq!(
            std::fs::read_to_string(&path).expect("read saved file"),
            SECOND_TEXT
        );
        let (_, modified) = settled_tab(&fulgur, &mut visual_cx, tab_id);
        assert!(!modified);
        assert!(
            !has_active_dialog(&mut visual_cx),
            "the second save must not conflict with the first one's write"
        );
    }

    #[gpui_kit::test]
    fn test_close_waits_for_the_queued_save(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let (_dir, root) = canonical_temp_dir();
        let path = root.join("notes.txt");
        let tab_id = start_first_save(&fulgur, &mut visual_cx, &path, None);

        edit_and_save_again(&fulgur, &mut visual_cx, tab_id);
        visual_cx
            .update(|window, cx| fulgur.update(cx, |this, cx| this.close_tab(tab_id, window, cx)));
        visual_cx.run_until_parked();

        assert!(!has_active_dialog(&mut visual_cx));
        assert!(visual_cx.update(|_, cx| fulgur.read(cx).tab_entity_of(tab_id, cx).is_none()));
        assert_eq!(
            std::fs::read_to_string(&path).expect("read saved file"),
            SECOND_TEXT
        );
    }

    #[gpui_kit::test]
    fn test_continuation_runs_once_after_the_queued_save(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let (_dir, root) = canonical_temp_dir();
        let path = root.join("notes.txt");
        let contents_at_resume = Rc::new(RefCell::new(Vec::new()));
        let on_saved: SaveContinuation = {
            let contents_at_resume = Rc::clone(&contents_at_resume);
            let path = path.clone();
            Rc::new(move |_, _, _| {
                let contents = std::fs::read_to_string(&path).expect("read saved file");
                contents_at_resume.borrow_mut().push(contents);
            })
        };
        let tab_id = start_first_save(&fulgur, &mut visual_cx, &path, Some(on_saved));

        edit_and_save_again(&fulgur, &mut visual_cx, tab_id);
        visual_cx.run_until_parked();

        assert_eq!(*contents_at_resume.borrow(), [SECOND_TEXT]);
    }

    #[gpui_kit::test]
    fn test_save_as_during_a_write_reaches_its_destination(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let (_dir, root) = canonical_temp_dir();
        let path = root.join("notes.txt");
        let copy = root.join("copy.txt");
        let tab_id = start_first_save(&fulgur, &mut visual_cx, &path, None);

        save_as(&fulgur, &mut visual_cx, tab_id, &copy);
        edit_and_save_again(&fulgur, &mut visual_cx, tab_id);
        visual_cx.run_until_parked();

        assert_eq!(
            std::fs::read_to_string(&path).expect("read original file"),
            FIRST_TEXT
        );
        assert_eq!(
            std::fs::read_to_string(&copy).expect("read copy"),
            SECOND_TEXT,
            "a save requested after the Save As must go to the new file"
        );
        assert_eq!(
            settled_tab(&fulgur, &mut visual_cx, tab_id),
            (Some(copy), false)
        );
    }

    #[gpui_kit::test]
    fn test_failed_write_only_drops_saves_to_the_same_file(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let (_dir, root) = canonical_temp_dir();
        let unwritable = root.join("missing-parent").join("notes.txt");
        let copy = root.join("copy.txt");
        let tab_id = start_first_save(&fulgur, &mut visual_cx, &unwritable, None);
        edit_and_save_again(&fulgur, &mut visual_cx, tab_id);
        visual_cx.run_until_parked();
        assert_eq!(
            settled_tab(&fulgur, &mut visual_cx, tab_id),
            (Some(unwritable), true)
        );

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| this.save_file(window, cx));
        });
        save_as(&fulgur, &mut visual_cx, tab_id, &copy);
        visual_cx.run_until_parked();

        assert_eq!(
            std::fs::read_to_string(&copy).expect("read copy"),
            SECOND_TEXT
        );
        assert_eq!(
            settled_tab(&fulgur, &mut visual_cx, tab_id),
            (Some(copy), false)
        );
    }
}
