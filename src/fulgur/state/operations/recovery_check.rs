//! Background check of the files behind restored unsaved edits.

use super::super::persistence::format_modified_time;
use super::autosave::schedule_session_autosave;
use super::decision::{RecoveredFileStatus, determine_recovered_file_status};
use crate::fulgur::{
    Fulgur, editor_tab::EditorTab, files::file_operations::DiskBaseline, tab::TabId,
};
use gpui_kit::{Context, Window};
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};

/// A tab restored with unsaved edits, whose file has not been looked at yet.
pub(super) struct RecoveredTab {
    pub(super) tab_id: TabId,
    pub(super) path: PathBuf,
    /// The persisted modification time of the version the edits are based on
    pub(super) last_saved: Option<String>,
    /// The tab's disk baseline at restore, which a save or an answered conflict changes
    pub(super) disk_baseline: DiskBaseline,
}

/// What the disk holds for a restored file.
struct RestoredFileProbe {
    /// The file's metadata, `None` when it is missing
    metadata: Option<Metadata>,
    /// Whether the file can be opened for reading
    can_read: bool,
}

impl RestoredFileProbe {
    /// Look at a file on disk. Blocking, for a long time on an unreachable mount:
    /// run it on the background executor.
    ///
    /// ### Arguments
    /// - `path`: The file to look at
    ///
    /// ### Returns
    /// - `RestoredFileProbe`: What the disk holds for `path`
    fn read(path: &Path) -> Self {
        let metadata = std::fs::metadata(path).ok();
        let can_read = metadata.is_some() && File::open(path).is_ok();
        Self { metadata, can_read }
    }

    /// Compare the file with the version the restored edits are based on.
    ///
    /// ### Arguments
    /// - `last_saved`: The persisted modification time of that version
    ///
    /// ### Returns
    /// - `RecoveredFileStatus`: What happened to the file since then
    fn status(&self, last_saved: Option<&str>) -> RecoveredFileStatus {
        let modified = self
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(format_modified_time);
        determine_recovered_file_status(
            last_saved,
            self.metadata.is_some(),
            modified.as_deref(),
            self.can_read,
        )
    }
}

impl Fulgur {
    /// Check the file behind restored unsaved edits on the background executor.
    ///
    /// ### Arguments
    /// - `recovered`: The restored tab and the version its edits are based on
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    pub(super) fn check_recovered_file(
        recovered: RecoveredTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |view, cx| {
            let path = recovered.path.clone();
            let probe = cx
                .background_executor()
                .spawn(async move { RestoredFileProbe::read(&path) })
                .await;
            view.update_in(cx, |this, window, cx| {
                this.apply_recovered_file_probe(&recovered, &probe, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Start watching the file behind restored edits, then mark it missing or
    /// raise a conflict when it no longer is the version they are based on.
    ///
    /// The tab may have been closed, retargeted or saved while the check ran. A
    /// tab whose disk baseline moved has settled the question by itself, so the
    /// outdated result is dropped.
    ///
    /// ### Arguments
    /// - `recovered`: The restored tab and the version its edits are based on
    /// - `probe`: What the disk held for its file
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    fn apply_recovered_file_probe(
        &mut self,
        recovered: &RecoveredTab,
        probe: &RestoredFileProbe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RecoveredTab { tab_id, path, .. } = recovered;
        self.file_watch_state.unchecked_restored_files.remove(path);
        let Some(current_baseline) = self
            .editor_tab(*tab_id, cx)
            .filter(|editor| editor.file_path() == Some(path))
            .map(EditorTab::disk_baseline)
        else {
            return;
        };
        if current_baseline != recovered.disk_baseline {
            self.watch_file(path);
            return;
        }
        // A missing file cannot be watched, and trying to could block again.
        if let Some(metadata) = &probe.metadata {
            self.watch_file(path);
            self.record_known_disk_state(path, metadata, window, cx);
        }
        match probe.status(recovered.last_saved.as_deref()) {
            RecoveredFileStatus::Unchanged => {}
            RecoveredFileStatus::Missing => {
                // Same state as a file deleted during the session: a save
                // recreates the file, unless another version is back by then.
                self.update_editor_tab(*tab_id, cx, |editor, cx| {
                    editor.mark_file_deleted();
                    cx.notify();
                });
                schedule_session_autosave(cx);
            }
            // A save in flight compares the file itself and asks if needed.
            RecoveredFileStatus::ChangedOnDisk if self.inflight_saves.contains_key(tab_id) => {}
            RecoveredFileStatus::ChangedOnDisk => {
                log::warn!(
                    "{} changed on disk after its unsaved edits were persisted, keeping the edits and raising a conflict",
                    path.display()
                );
                self.raise_file_conflict(*tab_id, path, window, cx);
            }
        }
    }
}
