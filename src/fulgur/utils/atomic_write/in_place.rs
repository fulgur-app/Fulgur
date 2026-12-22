use std::fs::{Metadata, OpenOptions, TryLockError};
use std::io::Write;
use std::path::Path;

/// Why a save writes into the existing file instead of replacing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InPlaceReason {
    /// The directory does not allow creating the temporary file.
    DirectoryNotWritable,
    /// The file has other hard links, which a rename would detach from it.
    HardLinked,
    /// A rename would give the file the owner or group of the saving user.
    OwnershipWouldChange,
}

impl InPlaceReason {
    /// Describe the reason for the log.
    ///
    /// ### Returns
    /// - `&'static str`: A short human-readable explanation
    fn describe(self) -> &'static str {
        match self {
            Self::DirectoryNotWritable => "its directory does not allow creating a temporary file",
            Self::HardLinked => "it has other hard links",
            Self::OwnershipWouldChange => "replacing it would change its owner or group",
        }
    }
}

/// Write contents into an existing file, keeping its inode, links, owner,
/// group, permissions and extended attributes.
///
/// ### Arguments
/// - `target`: the resolved path of the existing file
/// - `contents`: the content to write in the file
/// - `reason`: why the file is not replaced through a temporary file
///
/// ### Errors
/// - Returns an error if the file cannot be opened for writing, is locked by
///   another process, or cannot be truncated, written, synced or inspected.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file, read before the lock is
///   released
/// - `Err(anyhow::Error)`: error while writing the file
pub(super) fn write_in_place(
    target: &Path,
    contents: &[u8],
    reason: InPlaceReason,
) -> anyhow::Result<Metadata> {
    log::info!(
        "Writing '{}' in place because {}",
        target.display(),
        reason.describe()
    );
    let mut file = OpenOptions::new()
        .write(true)
        .open(target)
        .map_err(|e| anyhow::anyhow!("Failed to open '{}' for writing: {}", target.display(), e))?;
    file.try_lock().map_err(|e| match e {
        TryLockError::WouldBlock => {
            anyhow::anyhow!("'{}' is locked by another program", target.display())
        }
        TryLockError::Error(e) => {
            anyhow::anyhow!("Failed to lock '{}': {}", target.display(), e)
        }
    })?;
    file.set_len(0)
        .map_err(|e| anyhow::anyhow!("Failed to truncate '{}': {}", target.display(), e))?;
    file.write_all(contents)
        .map_err(|e| anyhow::anyhow!("Failed to write '{}': {}", target.display(), e))?;
    file.sync_all()
        .map_err(|e| anyhow::anyhow!("Failed to sync '{}' to disk: {}", target.display(), e))?;
    // Read through the handle: the synced data settles the timestamps, and a
    // write landing on the path once the lock is released cannot be adopted.
    file.metadata()
        .map_err(|e| anyhow::anyhow!("Failed to read metadata of '{}': {}", target.display(), e))
}
