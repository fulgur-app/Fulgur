use super::super::completion::SavedSnapshot;
use super::super::snapshot::SaveSnapshot;
use crate::fulgur::{state::file_modified_system_time, utils::atomic_write::atomic_write_file};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What a save does when the file, on disk or on a remote host, no longer matches
/// the version the buffer is based on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskChangePolicy {
    /// Refuse the write and ask the user how to resolve the conflict.
    Prompt,
    /// Write anyway, replacing the newer version.
    Overwrite,
}

/// Result of a background local save that did not fail.
pub(super) enum LocalWriteOutcome {
    /// The file was written; holds the metadata of the written version and
    /// the editor snapshot it contains.
    Written(Metadata, SavedSnapshot),
    /// The write was refused because the file changed on disk since the
    /// version the buffer is based on.
    ChangedOnDisk,
    /// Nothing was written because the buffer cannot be represented in the
    /// tab's encoding; holds that encoding label.
    Unencodable(String),
}

/// Destination of a local save and the disk state it expects to replace.
pub(super) struct LocalSaveTarget {
    /// Destination path of the local file
    pub(super) path: PathBuf,
    /// Modification time the file must still have for the write to go ahead,
    /// or `None` to write whatever the file on disk is
    pub(super) disk_baseline: Option<SystemTime>,
}

/// Check whether a local file changed on disk since the version a buffer is based on.
///
/// ### Arguments
/// - `path`: The file about to be written
/// - `baseline`: The modification time of the version the buffer is based on
///   (the tab's `file_last_modified`)
///
/// ### Returns
/// - `true`: The file exists and its modification time differs from `baseline`
/// - `false`: The baseline is unknown, the file is missing, or it still matches
pub(crate) fn disk_changed_since(path: &Path, baseline: Option<SystemTime>) -> bool {
    let Some(baseline) = baseline else {
        return false;
    };
    file_modified_system_time(path).is_some_and(|current| current != baseline)
}

/// Encode a save snapshot and write it to a local file, unless the file changed
/// on disk since the version the buffer is based on. Linear in the buffer size,
/// so it must run on a background executor.
///
/// ### Arguments
/// - `target`: Destination path and the disk state the write expects to replace
/// - `snapshot`: The editor text to write
/// - `encoding`: The encoding label to write the text in
///
/// ### Errors
/// - Returns an `anyhow::Error` if the atomic write fails.
///
/// ### Returns
/// - `Ok(LocalWriteOutcome)`: The file was written, or deliberately left alone
/// - `Err(anyhow::Error)`: The write failed
pub(super) fn write_local_snapshot(
    target: &LocalSaveTarget,
    snapshot: SaveSnapshot,
    encoding: String,
) -> anyhow::Result<LocalWriteOutcome> {
    let prepared = snapshot.prepare(&encoding);
    let Ok(bytes) = prepared.encoded else {
        return Ok(LocalWriteOutcome::Unencodable(encoding));
    };
    if disk_changed_since(&target.path, target.disk_baseline) {
        return Ok(LocalWriteOutcome::ChangedOnDisk);
    }
    log::debug!(
        "Writing file: {} ({} bytes)",
        target.path.display(),
        bytes.len()
    );
    let saved = SavedSnapshot {
        byte_len: bytes.len(),
        fingerprint: prepared.fingerprint,
    };
    atomic_write_file(&target.path, &bytes)
        .map(|written| LocalWriteOutcome::Written(written, saved))
}
