use crate::fulgur::i18n::ts;
mod write;

#[cfg(all(test, feature = "gpui-test-support"))]
mod conflict_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;

use super::super::{
    EncodedContents, RemoteSaveRequest, RemoteSavedContent, SaveContinuation, encode_for_save,
};
use super::completion::SaveCompletion;
use super::queue::QueuedSave;
use super::snapshot::SaveSnapshot;
use crate::fulgur::ui::dialogs::lossy_save::LossySaveReason;
use crate::fulgur::ui::dialogs::save_conflict::ConflictedFile;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{
    Fulgur,
    editor_tab::{EditorTab, TabLocation},
    tab::Tab,
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{Context, SharedString, Window};
pub(crate) use write::{DiskBaseline, DiskChangePolicy};
use write::{LocalSaveTarget, LocalWriteOutcome, write_local_snapshot};

/// Explain why a tab must not be saved over its own file, if it must not.
///
/// ### Arguments
/// - `editor_tab`: The tab about to be saved
///
/// ### Returns
/// - `Some(SharedString)`: The notice to show instead of saving
/// - `None`: The tab can be saved in place
fn in_place_save_refusal(editor_tab: &EditorTab) -> Option<SharedString> {
    if editor_tab.read_only {
        Some(ts!("notification.file.read_only_save"))
    } else if editor_tab.log_view && !editor_tab.file_missing {
        Some(ts!("notification.log_view.save_refused"))
    } else {
        None
    }
}

impl Fulgur {
    /// Save the active tab
    ///
    /// ### Arguments
    /// - `window`: The window to save the file in
    /// - `cx`: The application context
    pub fn save_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || self.refuse_save_of_unloaded_tab(window, cx) {
            return;
        }
        let Some(tab_id) = self
            .active_tab_index(cx)
            .map(|index| self.tabs[index].read(cx).id())
        else {
            return;
        };
        self.save_editor_tab(tab_id, DiskChangePolicy::Prompt, None, window, cx);
    }

    /// Save an editor tab to its backing location, or queue the save behind the
    /// local write the tab already has in flight
    ///
    /// ### Arguments
    /// - `tab_id`: Stable identifier of the tab to save
    /// - `disk_change_policy`: What the save does if the file changed since it was loaded
    /// - `on_saved`: Runs once the write succeeds; dropped unrun when the save is
    ///   refused or fails
    /// - `window`: The window to save the file in
    /// - `cx`: The application context
    pub(crate) fn save_editor_tab(
        &mut self,
        tab_id: TabId,
        disk_change_policy: DiskChangePolicy,
        on_saved: Option<SaveContinuation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tab_entity_of(tab_id, cx) else {
            return;
        };
        if self.inflight_saves.contains_key(&tab_id) {
            self.queue_save(
                tab_id,
                QueuedSave::Resave {
                    disk_change_policy,
                    on_saved,
                },
            );
            return;
        }
        let (location, snapshot, encoding, lossy_decode, refusal, disk_baseline) =
            match tab.read(cx) {
                Tab::Editor(editor_tab) => (
                    editor_tab.location.clone(),
                    SaveSnapshot::capture(editor_tab, cx),
                    editor_tab.encoding.clone(),
                    editor_tab.lossy_decode,
                    in_place_save_refusal(editor_tab),
                    editor_tab.disk_baseline(),
                ),
                Tab::Settings(_) | Tab::MarkdownPreview(_) => return,
            };
        if !location.has_backing_file() {
            self.save_file_as(window, cx);
            return;
        }
        if let Some(notice) = refusal {
            window.push_notification((NotificationType::Info, notice), cx);
            return;
        }
        if lossy_decode {
            Self::show_lossy_save_dialog(tab_id, LossySaveReason::LossyDecode, window, cx);
            return;
        }
        // Both branches re-encode using the tab's stored encoding so
        // legacy-encoded files are not silently rewritten as UTF-8.
        match location {
            TabLocation::Local(path) => {
                let target = LocalSaveTarget {
                    path,
                    disk_baseline: match disk_change_policy {
                        DiskChangePolicy::Prompt => disk_baseline,
                        DiskChangePolicy::Overwrite => DiskBaseline::Any,
                    },
                };
                let completion = SaveCompletion {
                    tab_id,
                    path: target.path.clone(),
                    on_saved,
                };
                self.spawn_local_save(completion, target, snapshot, encoding, window, cx);
            }
            TabLocation::Remote(spec) => {
                let line_ending = snapshot.line_ending();
                let contents = snapshot.into_string();
                let EncodedContents::Encoded(bytes) =
                    encode_for_save(&contents, &encoding, line_ending)
                else {
                    Self::show_lossy_save_dialog(
                        tab_id,
                        LossySaveReason::Unrepresentable(encoding),
                        window,
                        cx,
                    );
                    return;
                };
                let request = RemoteSaveRequest {
                    tab_id,
                    spec,
                    contents: RemoteSavedContent {
                        text: contents,
                        line_ending,
                    },
                    bytes,
                    disk_change_policy,
                    on_saved,
                };
                self.save_remote_file(window, cx, request);
            }
            TabLocation::Untitled | TabLocation::Shared(_) => {}
        }
    }

    /// Dispatch the background encoding and atomic write of a local tab's content.
    ///
    /// ### Arguments
    /// - `completion`: The tab being saved and the work to run once it is written
    /// - `target`: Destination path and the disk state the write expects to replace
    /// - `snapshot`: The editor text to write
    /// - `encoding`: The encoding label to write the text in
    /// - `window`: The window context
    /// - `cx`: The application context
    fn spawn_local_save(
        &mut self,
        completion: SaveCompletion,
        target: LocalSaveTarget,
        snapshot: SaveSnapshot,
        encoding: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::debug!("Saving file: {}", target.path.display());
        self.inflight_saves
            .insert(completion.tab_id, target.path.clone());
        cx.notify();
        cx.spawn_in(window, async move |view, window| {
            let write_result = window
                .background_executor()
                .spawn(async move { write_local_snapshot(&target, snapshot, encoding) })
                .await;
            window
                .update(|window, cx| {
                    _ = view.update(cx, |this, cx| {
                        this.finish_local_save(&completion, write_result, window, cx);
                    });
                })
                .ok();
        })
        .detach();
    }

    /// Apply the outcome of a background local save back on the UI thread.
    ///
    /// ### Arguments
    /// - `completion`: Dispatch-time context of the save being completed
    /// - `write_result`: The outcome of the background disk check and write
    /// - `window`: The window context
    /// - `cx`: The application context
    fn finish_local_save(
        &mut self,
        completion: &SaveCompletion,
        write_result: anyhow::Result<LocalWriteOutcome>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inflight_saves.remove(&completion.tab_id);
        let succeeded = matches!(write_result, Ok(LocalWriteOutcome::Written(..)));
        match write_result {
            Ok(LocalWriteOutcome::Written(written, saved)) => {
                log::debug!("File saved successfully: {}", completion.path.display());
                // For Inode-based backends (Linux inotify, BSD kqueue).
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    self.unwatch_file(&completion.path);
                    self.watch_file(&completion.path);
                }
                self.record_known_disk_state(&completion.path, &written, window, cx);
                self.update_editor_tab(completion.tab_id, cx, |editor_tab, cx| {
                    saved.record_on(editor_tab, &written, cx);
                    cx.notify();
                });
                cx.notify();
                crate::fulgur::state::schedule_session_autosave(cx);
            }
            Ok(LocalWriteOutcome::ChangedOnDisk) => {
                log::warn!(
                    "Not saving {}: it changed on disk since it was last loaded or saved",
                    completion.path.display()
                );
                self.show_save_conflict_dialog(
                    ConflictedFile::Local(completion.path.clone()),
                    completion.tab_id,
                    window,
                    cx,
                );
                cx.notify();
            }
            Ok(LocalWriteOutcome::Unencodable(encoding)) => {
                Self::show_lossy_save_dialog(
                    completion.tab_id,
                    LossySaveReason::Unrepresentable(encoding),
                    window,
                    cx,
                );
                cx.notify();
            }
            Err(e) => Self::handle_failed_save(completion, &e, window, cx),
        }
        self.settle_local_save(completion, succeeded, window, cx);
    }
}
