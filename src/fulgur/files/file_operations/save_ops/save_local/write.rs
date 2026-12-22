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
    /// Disk state the file must still be in for the write to go ahead
    pub(super) disk_baseline: DiskBaseline,
}

/// Disk state of a local file that a buffer is based on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskBaseline {
    /// Nothing to compare with: whatever is on disk is accepted.
    Any,
    /// The version of the file with this modification time.
    Version(SystemTime),
    /// The file was missing and its last version is unknown, so any file found
    /// there is one the buffer knows nothing about.
    Missing,
}

impl DiskBaseline {
    /// Check whether a local file no longer is in the state a buffer is based on.
    /// A file that is missing now is never a change, as writing it loses nothing.
    ///
    /// ### Arguments
    /// - `path`: The file to compare with this baseline
    ///
    /// ### Returns
    /// - `true`: The file exists and is not the version this baseline describes
    /// - `false`: The file is missing, still matches, or there is nothing to compare with
    pub(crate) fn changed_on_disk(self, path: &Path) -> bool {
        match self {
            Self::Any => false,
            Self::Version(baseline) => {
                file_modified_system_time(path).is_some_and(|current| current != baseline)
            }
            Self::Missing => file_modified_system_time(path).is_some(),
        }
    }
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
    if target.disk_baseline.changed_on_disk(&target.path) {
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
