use super::super::{DecodedContents, binary_file_notice, decode_text_file, large_file_notice};
use super::{notice_file_name, read_failure_notice};
use crate::fulgur::{
    Fulgur,
    editor_tab::{EditorTab, FromFileParams},
    tab::Tab,
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{AsyncWindowContext, Context, SharedString, WeakEntity, Window};
use std::path::Path;

/// Result of reading and classifying a file on the background executor.
pub(super) enum FileReadOutcome {
    /// A text file.
    Decoded(DecodedContents),
    Binary,
    Failed(std::io::Error),
}

/// Read a local file and decode it as text. Blocking: run it on the background executor.
///
/// ### Arguments
/// - `path`: The file to read
///
/// ### Returns
/// - `(FileReadOutcome, Option<Metadata>)`: The classified contents, and the
///   file's metadata taken just before the read (`None` when it cannot be read)
pub(super) fn read_and_classify_file(path: &Path) -> (FileReadOutcome, Option<std::fs::Metadata>) {
    // Taken before the read so a write racing it reads as a later change.
    let disk_metadata = std::fs::metadata(path).ok();
    let outcome = match std::fs::read(path) {
        Ok(bytes) => {
            log::debug!(
                "Successfully read file: {} ({} bytes)",
                path.display(),
                bytes.len()
            );
            decode_text_file(bytes).map_or(FileReadOutcome::Binary, FileReadOutcome::Decoded)
        }
        Err(e) => FileReadOutcome::Failed(e),
    };
    (outcome, disk_metadata)
}

impl Fulgur {
    /// Focus an existing tab for a local path and resolve modified-content conflicts.
    ///
    /// ### Arguments
    /// - `path`: The path being opened again
    /// - `tab_index`: The index of the existing tab for this path
    /// - `window`: The active window context
    /// - `cx`: The application context
    pub(super) fn focus_existing_local_tab_for_open(
        &mut self,
        path: &Path,
        tab_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_modified = self
            .tabs
            .get(tab_index)
            .and_then(|tab| tab.read(cx).as_editor())
            .is_some_and(|editor_tab| editor_tab.modified);

        // Activate the tab before any prompt opens, so the prompt keeps the keyboard
        // focus and hands it back to this tab once dismissed.
        self.set_active_tab(tab_index, window, cx);
        let conflict_prompt_open = self.file_watch_state.open_conflict_dialogs.contains(path);

        if !is_modified {
            log::debug!(
                "Tab for {} is already open and not modified; focusing existing tab",
                path.display()
            );
        } else if conflict_prompt_open {
            log::debug!(
                "Tab for {} already shows an external-change prompt; not asking twice",
                path.display()
            );
        } else {
            log::debug!(
                "Tab for {} has unsaved changes; asking user which version to keep",
                path.display()
            );
            if let Some(tab_id) = self.active_tab_id {
                self.show_reopen_modified_file_dialog(path, tab_id, window, cx);
            }
        }
        cx.notify();
    }

    /// Internal helper function to open a file from a path. This function handles reading the file, detecting encoding, and creating the editor tab
    ///
    /// ### Arguments
    /// - `view`: The view entity (`WeakEntity`)
    /// - `window`: The async window context
    /// - `path`: The path to the file to open
    /// - `read_only`: Whether the new tab must be read-only even if the session is not
    ///
    /// ### Returns
    /// - `None`: If the file could not be opened
    /// - `Some(())`: If the file was opened successfully
    pub(super) async fn open_file_from_path(
        view: &WeakEntity<Self>,
        window: &mut AsyncWindowContext,
        path: &Path,
        read_only: bool,
    ) -> Option<()> {
        log::debug!("Attempting to open file: {}", path.display());
        let canonical_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let file_size = std::fs::metadata(&canonical_path).map_or(0, |metadata| metadata.len());
        if file_size > crate::fulgur::ui::tabs::editor_tab::LARGE_FILE_THRESHOLD_BYTES {
            let file_name = notice_file_name(&canonical_path);
            window
                .update(|window, cx| {
                    window.push_notification(
                        (
                            NotificationType::Info,
                            SharedString::from(large_file_notice(&file_name)),
                        ),
                        cx,
                    );
                })
                .ok();
        }
        let read_path = canonical_path.clone();
        let (outcome, disk_metadata) = window
            .background_executor()
            .spawn(async move { read_and_classify_file(&read_path) })
            .await;
        let path = canonical_path.as_path();
        let decoded = match outcome {
            FileReadOutcome::Decoded(decoded) => decoded,
            FileReadOutcome::Failed(error) => {
                log::error!("Failed to read file {}: {error}", path.display());
                let notice = read_failure_notice("open", path, &error);
                window
                    .update(|window, cx| {
                        window.push_notification(
                            (NotificationType::Error, SharedString::from(notice)),
                            cx,
                        );
                    })
                    .ok();
                return None;
            }
            FileReadOutcome::Binary => {
                log::warn!("Refusing to open binary file: {}", path.display());
                let notice = binary_file_notice("open", &notice_file_name(path));
                window
                    .update(|window, cx| {
                        window.push_notification(
                            (NotificationType::Warning, SharedString::from(notice)),
                            cx,
                        );
                    })
                    .ok();
                return None;
            }
        };
        window
            .update(|window, cx| {
                _ = view.update(cx, |this, cx| {
                    if this.redirect_open_to_existing_tab(path, read_only, window, cx) {
                        return;
                    }
                    let new_tab_id = this.allocate_tab_id();
                    let mut editor_tab = EditorTab::from_file(
                        FromFileParams {
                            id: new_tab_id,
                            path: path.to_path_buf(),
                            contents: decoded.content,
                            encoding: decoded.encoding,
                            line_ending: decoded.line_ending,
                            is_modified: false,
                            file_last_modified: disk_metadata
                                .as_ref()
                                .and_then(|metadata| metadata.modified().ok()),
                        },
                        window,
                        cx,
                        &this.settings.editor_settings,
                    );
                    editor_tab.lossy_decode = decoded.lossy;
                    if read_only || Fulgur::shared_state(cx).read_only_session {
                        editor_tab.make_read_only(cx);
                    }
                    let editor_tab_index =
                        this.place_editor_tab_reusing_scratch(Tab::Editor(editor_tab), window, cx);
                    this.maybe_open_markdown_preview_for_editor(editor_tab_index, cx);
                    this.watch_file(path);
                    if let Some(disk_metadata) = &disk_metadata {
                        this.record_known_disk_state(path, disk_metadata, window, cx);
                    }
                    if crate::fulgur::ui::log_view::opens_as_log_by_default(path)
                        && let Some(tab_id) =
                            this.tabs.get(editor_tab_index).map(|tab| tab.read(cx).id())
                    {
                        this.activate_log_view(tab_id, window, cx);
                    }
                    this.focus_active_tab(window, cx);
                    this.record_recent_file(path.to_path_buf(), cx);
                    let title = path.file_name().map(|file_name| {
                        SharedString::from(file_name.to_string_lossy().to_string())
                    });
                    this.set_title(title, cx);
                    log::debug!("File opened successfully in new tab: {}", path.display());
                    this.save_state_async(cx, window);
                    cx.notify();
                });
            })
            .ok();
        Some(())
    }
}
