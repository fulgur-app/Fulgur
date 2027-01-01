use super::super::SaveContinuation;
use super::completion::{SaveCompletion, SavedSnapshot};
use super::queue::QueuedSave;
use super::save_as_duplicates::canonical_destination;
use super::snapshot::{EncodedSave, SaveSnapshot};
use crate::fulgur::ui::components_utils::UTF_8;
use crate::fulgur::ui::dialogs::lossy_save::LossySaveReason;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{Fulgur, tab::Tab, utils::atomic_write::atomic_write_file};
use gpui_kit::{App, Context, Window};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

impl Fulgur {
    /// Save a file as
    ///
    /// ### Arguments
    /// - `window`: The window to save the file as in
    /// - `cx`: The application context
    pub fn save_file_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || self.refuse_save_of_unloaded_tab(window, cx) {
            return;
        }
        let Some(tab_id) = self
            .active_tab(cx)
            .and_then(Tab::as_editor)
            .map(|editor_tab| editor_tab.id)
        else {
            return;
        };
        self.save_tab_as(tab_id, None, window, cx);
    }

    /// Ask where to save an editor tab, then write it there in the background.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the editor tab to save
    /// - `on_saved`: Runs once the write succeeds and the tab points at its new file
    /// - `window`: The window to save the file as in
    /// - `cx`: The application context
    pub(crate) fn save_tab_as(
        &mut self,
        tab_id: TabId,
        on_saved: Option<SaveContinuation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((encoding, lossy_decode)) = self.tab_entity_of(tab_id, cx).and_then(|tab| {
            let editor_tab = tab.read(cx).as_editor()?;
            Some((editor_tab.encoding.clone(), editor_tab.lossy_decode))
        }) else {
            return;
        };
        let Some(path_future) = self.prompt_for_save_as_path(tab_id, cx) else {
            return;
        };
        cx.spawn_in(window, async move |view, window| {
            let path = path_future.await?;
            let snapshot = window
                .update(|_, cx| {
                    view.update(cx, |this, cx| {
                        let tab = this.tab_entity_of(tab_id, cx)?;
                        let editor_tab = tab.read(cx).as_editor()?;
                        Some(SaveSnapshot::capture(editor_tab, cx))
                    })
                    .ok()
                    .flatten()
                })
                .ok()??;
            // Re-encode with the source tab's encoding. If the text cannot be represented, or the
            // file was decoded lossily, defer to a confirm dialog offering UTF-8 instead of writing.
            let prepare_encoding = if lossy_decode {
                UTF_8.to_string()
            } else {
                encoding.clone()
            };
            let prepared = window
                .background_executor()
                .spawn(async move { snapshot.prepare(&prepare_encoding) })
                .await;
            let fingerprint = prepared.fingerprint;
            window
                .update(|window, cx| {
                    _ = view.update(cx, |this, cx| match prepared.encoded {
                        Ok(utf8_bytes) if lossy_decode => {
                            Self::show_lossy_save_as_dialog(
                                tab_id,
                                path,
                                (utf8_bytes, fingerprint),
                                LossySaveReason::LossyDecode,
                                window,
                                cx,
                            );
                        }
                        Ok(bytes) => {
                            let encoded = EncodedSave {
                                bytes,
                                encoding,
                                fingerprint,
                            };
                            this.finalize_save_as(tab_id, &path, encoded, on_saved, window, cx);
                        }
                        Err(contents) => {
                            Self::show_lossy_save_as_dialog(
                                tab_id,
                                path,
                                (contents.into_bytes(), fingerprint),
                                LossySaveReason::Unrepresentable(encoding),
                                window,
                                cx,
                            );
                        }
                    });
                })
                .ok()?;
            Some(())
        })
        .detach();
    }

    /// Ask the user where to save an editor tab, starting next to its current file,
    /// or in the configured default folder when the tab has no file yet.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the editor tab to save
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Future)`: Resolves to the chosen path, or `None` when the user cancels
    /// - `None`: The tab is missing or is not an editor tab
    pub(crate) fn prompt_for_save_as_path(
        &self,
        tab_id: TabId,
        cx: &App,
    ) -> Option<impl Future<Output = Option<PathBuf>> + use<>> {
        let tab = self.tab_entity_of(tab_id, cx)?;
        let editor_tab = tab.read(cx).as_editor()?;
        let directory = save_as_start_directory(
            editor_tab.file_path().map(PathBuf::as_path),
            self.settings.app_settings.reachable_default_folder(),
        );
        let suggested_filename = editor_tab.save_as_filename();
        let receiver = cx.prompt_for_new_path(&directory, suggested_filename.as_deref());
        Some(async move { receiver.await.ok()?.ok()? })
    }

    /// Point a tab at the local file it was just saved to, and watch that file
    /// instead of its previous one. A tab in log view stops following its old log.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the saved editor tab
    /// - `path`: The canonical path the tab was written to
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn retarget_tab_to_saved_file(
        &mut self,
        tab_id: TabId,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old_path = self
            .tab_entity_of(tab_id, cx)
            .and_then(|tab| tab.read(cx).as_editor()?.file_path().cloned());
        self.update_editor_tab(tab_id, cx, |editor_tab, cx| {
            editor_tab.retarget_local(path.to_path_buf(), cx);
            cx.notify();
        });
        self.retarget_log_tail(tab_id, window, cx);
        cx.notify();
        // After the retarget, so the tab no longer counts as backing its old path.
        if let Some(old_path) = old_path {
            self.release_file_watch(&old_path, cx);
        }
        // The atomic write replaced the file, and inode-based backends lose a
        // watch registered on the previous one, so register it afresh.
        self.unwatch_file(&path.to_path_buf());
        self.watch_file(path);
        crate::fulgur::state::schedule_session_autosave(cx);
    }

    /// Write a "Save as" result to disk and update the originating tab on success,
    /// or queue it behind the local write the tab already has in flight.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the editor tab that started `save_file_as`
    /// - `path`: The chosen destination path
    /// - `encoded`: The encoded bytes, their encoding label, and the identity of
    ///   the editor text they encode
    /// - `on_saved`: Runs once the write succeeds and the tab points at its new
    ///   file; dropped unrun when the save is refused or fails
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn finalize_save_as(
        &mut self,
        tab_id: TabId,
        path: &Path,
        encoded: EncodedSave,
        on_saved: Option<SaveContinuation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inflight_saves.contains_key(&tab_id) {
            self.queue_save(
                tab_id,
                QueuedSave::SaveAs {
                    path: path.to_path_buf(),
                    encoded,
                    on_saved,
                },
            );
            return;
        }
        let EncodedSave {
            bytes,
            encoding,
            fingerprint,
        } = encoded;
        let destination = canonical_destination(path);
        if self.save_as_would_overwrite_unsaved_tab(tab_id, &destination, cx) {
            self.refuse_save_as_over_unsaved_tab(tab_id, &destination, window, cx);
            return;
        }
        log::debug!("Saving file as: {} ({} bytes)", path.display(), bytes.len());
        self.inflight_saves.insert(tab_id, path.to_path_buf());
        let completion = SaveCompletion {
            tab_id,
            path: path.to_path_buf(),
            on_saved,
        };
        let saved = SavedSnapshot {
            byte_len: bytes.len(),
            fingerprint,
        };
        cx.spawn_in(window, async move |view, window| {
            let write_path = completion.path.clone();
            let write_result = window
                .background_executor()
                .spawn(async move {
                    atomic_write_file(&write_path, &bytes).map(|written| {
                        let canonical = std::fs::canonicalize(&write_path)
                            .unwrap_or_else(|_| write_path.clone());
                        (canonical, written)
                    })
                })
                .await;
            window
                .update(|window, cx| {
                    _ = view.update(cx, |this, cx| {
                        this.finish_save_as(
                            &completion,
                            (saved, encoding),
                            write_result,
                            window,
                            cx,
                        );
                    });
                })
                .ok();
        })
        .detach();
    }

    /// Apply the outcome of a background "Save as" write back on the UI thread.
    ///
    /// ### Arguments
    /// - `completion`: Dispatch-time context of the save being completed
    /// - `written`: The editor snapshot the bytes encode, and the encoding label
    ///   they were written in
    /// - `write_result`: The canonicalized destination path with the metadata of
    ///   the written file, or the write error
    /// - `window`: The window context
    /// - `cx`: The application context
    fn finish_save_as(
        &mut self,
        completion: &SaveCompletion,
        written: (SavedSnapshot, String),
        write_result: anyhow::Result<(PathBuf, Metadata)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = completion.tab_id;
        let (saved, encoding) = written;
        self.inflight_saves.remove(&tab_id);
        let succeeded = write_result.is_ok();
        match write_result {
            Ok((canonical_path, written)) => {
                let path = canonical_path.as_path();
                log::debug!("File saved successfully as: {}", path.display());
                if self.tab_entity_of(tab_id, cx).is_some() {
                    self.update_editor_tab(tab_id, cx, |editor_tab, cx| {
                        editor_tab.encoding = encoding;
                        // The new file's bytes are exactly the buffer, so nothing is lost on later saves.
                        editor_tab.lossy_decode = false;
                        saved.record_on(editor_tab, &written, cx);
                    });
                    self.retarget_tab_to_saved_file(tab_id, path, window, cx);
                    // After the retarget, so the new path is already watched.
                    self.record_known_disk_state(path, &written, window, cx);
                    self.close_tabs_superseded_by_save_as(path, tab_id, window, cx);
                } else {
                    log::warn!("Save As completed, but tab {tab_id} no longer exists");
                }
            }
            Err(e) => Self::handle_failed_save(completion, &e, window, cx),
        }
        self.settle_local_save(completion, succeeded, window, cx);
    }
}

/// Pick the folder the Save As dialog starts in.
///
/// ### Arguments
/// - `file_path`: The local file the tab is backed by, if any
/// - `default_folder`: The reachable default folder from the settings, if any
///
/// ### Returns
/// - `PathBuf`: The tab file's parent folder when it has one, else the default
///   folder, else the process working directory
fn save_as_start_directory(file_path: Option<&Path>, default_folder: Option<&Path>) -> PathBuf {
    if let Some(path) = file_path {
        return path.parent().unwrap_or(Path::new(".")).to_path_buf();
    }
    default_folder.map_or_else(
        || std::env::current_dir().unwrap_or_default(),
        Path::to_path_buf,
    )
}

#[cfg(test)]
mod start_directory_tests {
    use super::save_as_start_directory;
    use std::path::Path;

    #[test]
    fn a_file_backed_tab_starts_next_to_its_file_even_with_a_default_folder() {
        let directory = save_as_start_directory(
            Some(Path::new("/projects/notes/todo.md")),
            Some(Path::new("/documents")),
        );
        assert_eq!(directory, Path::new("/projects/notes"));
    }

    #[test]
    fn an_untitled_tab_starts_in_the_default_folder() {
        let directory = save_as_start_directory(None, Some(Path::new("/documents")));
        assert_eq!(directory, Path::new("/documents"));
    }

    #[test]
    fn an_untitled_tab_without_default_folder_starts_in_the_working_directory() {
        let directory = save_as_start_directory(None, None);
        assert_eq!(directory, std::env::current_dir().unwrap_or_default());
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    #[cfg(feature = "gpui-test-support")]
    use super::{EncodedSave, SaveSnapshot};
    #[cfg(feature = "gpui-test-support")]
    use crate::fulgur::files::file_operations::test_helpers::setup_fulgur;
    #[cfg(feature = "gpui-test-support")]
    use crate::fulgur::{editor_tab::TabLocation, tab::Tab, ui::components_utils::UTF_8};
    #[cfg(feature = "gpui-test-support")]
    use gpui_kit::TestAppContext;
    #[cfg(feature = "gpui-test-support")]
    use tempfile::TempDir;

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_finalize_save_as_targets_tab_by_id(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let first_path = dir.path().join("first.txt");
        let renamed_path = dir.path().join("renamed.rs");
        let second_path = dir.path().join("second.txt");

        let (first_tab_id, second_tab_id) = visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                let first_tab_id = this.tabs.first().expect("expected first tab").read(cx).id();
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(first_path.clone());
                            editor_tab.content.update(cx, |state, cx| {
                                state.set_value("hello", window, cx);
                            });
                        }
                    });

                this.new_tab(window, cx);
                let second_tab_id = this.tabs.last().expect("expected second tab").read(cx).id();
                this.tabs
                    .last()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, _cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.location = TabLocation::Local(second_path.clone());
                        }
                    });

                let prepared = this
                    .tabs
                    .first()
                    .and_then(|tab| tab.read(cx).as_editor())
                    .map(|editor_tab| SaveSnapshot::capture(editor_tab, cx).prepare(UTF_8))
                    .expect("expected first editor tab");
                let encoded = EncodedSave {
                    bytes: prepared.encoded.expect("UTF-8 encodes any text"),
                    encoding: UTF_8.to_string(),
                    fingerprint: prepared.fingerprint,
                };
                this.finalize_save_as(first_tab_id, &renamed_path, encoded, None, window, cx);
                let first_editor = this
                    .tabs
                    .first()
                    .and_then(|tab| tab.read(cx).as_editor())
                    .expect("expected first editor tab");
                assert!(
                    first_editor.content_differs_from_original(cx),
                    "Save As must retain the old baseline while its write is pending"
                );
                (first_tab_id, second_tab_id)
            })
        });
        visual_cx.run_until_parked();

        visual_cx.update(|_, cx| {
            fulgur.update(cx, |this, cx| {
                let first_tab_path = this
                    .tabs
                    .iter()
                    .map(|tab| tab.read(cx))
                    .find(|tab| tab.id() == first_tab_id)
                    .and_then(Tab::as_editor)
                    .and_then(|editor_tab| editor_tab.file_path().cloned())
                    .expect("first tab path should exist");
                let second_tab_path = this
                    .tabs
                    .iter()
                    .map(|tab| tab.read(cx))
                    .find(|tab| tab.id() == second_tab_id)
                    .and_then(Tab::as_editor)
                    .and_then(|editor_tab| editor_tab.file_path().cloned())
                    .expect("second tab path should exist");

                // finalize_save_as canonicalizes the destination, so compare against the
                // resolved path (macOS resolves /var/ to /private/var/).
                let expected_renamed_path =
                    std::fs::canonicalize(&renamed_path).unwrap_or_else(|_| renamed_path.clone());
                assert_eq!(
                    first_tab_path, expected_renamed_path,
                    "save-as update must target the originating tab id"
                );
                assert_eq!(
                    second_tab_path, second_path,
                    "save-as update must not alter other tabs"
                );
                let first_editor = this
                    .tabs
                    .iter()
                    .map(|tab| tab.read(cx))
                    .find(|tab| tab.id() == first_tab_id)
                    .and_then(Tab::as_editor)
                    .expect("expected first editor tab");
                assert!(
                    !first_editor.content_differs_from_original(cx),
                    "Save As should advance the baseline after the write succeeds"
                );
            });
        });
    }

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn save_as_of_an_untitled_tab_prompts_in_the_default_folder(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let default_folder = TempDir::new().expect("failed to create temp dir");
        let expected_directory = default_folder.path().to_path_buf();

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.settings.app_settings.default_folder = Some(expected_directory.clone());
                this.save_file_as(window, cx);
            });
        });

        let mut prompted_directory = None;
        visual_cx.simulate_new_path_selection(|directory| {
            prompted_directory = Some(directory.to_path_buf());
            None
        });
        assert_eq!(prompted_directory, Some(expected_directory));
    }
}
