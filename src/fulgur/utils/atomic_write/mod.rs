mod attributes;
mod cleanup;
mod in_place;
mod replace;
mod temp_file;
#[cfg(test)]
mod tests;

pub use cleanup::cleanup_orphan_temp_files;

use in_place::{InPlaceReason, write_in_place};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use temp_file::{TempFileWrite, replace_with_temp_file};

/// Resolve the destination path for an atomic write on Unix.
///
/// ### Arguments
/// - `path`: the path to the file to write
///
/// ### Returns
/// - `PathBuf`: the canonicalized path, or the original path if canonicalization fails
#[cfg(unix)]
fn resolve_target(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Resolve the destination path for an atomic write on Windows.
///
/// ### Arguments
/// - `path`: the path to the file to write
///
/// ### Returns
/// - `PathBuf`: the original filename joined onto the canonicalized parent
///   directory, or the original path if the parent cannot be canonicalized
#[cfg(windows)]
fn resolve_target(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(filename)) if !parent.as_os_str().is_empty() => {
            fs::canonicalize(parent).map_or_else(|_| path.to_path_buf(), |dir| dir.join(filename))
        }
        _ => path.to_path_buf(),
    }
}

/// Permissions given to the file written by an atomic write.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FilePermissions {
    /// Keep the permissions of the file being replaced, defaults for a new file.
    KeepExisting,
    /// Readable and writable by the owner only (`0600` on Unix), even if the
    /// replaced file was more permissive.
    OwnerOnly,
}

/// Write file contents to a path, keeping the existing file's identity.
///
/// The permissions, extended attributes, ACL and, on Windows, alternate data
/// streams of the existing file are kept as far as the system allows it.
///
/// ### Arguments
/// - `path`: the path to the file to write
/// - `content`: the content to write in the file
///
/// ### Errors
/// - Returns an error if the destination is read-only, has no parent directory or
///   filename, if the temporary file cannot be created, written or inspected, if
///   the rename over the destination path fails, or if the in-place write cannot
///   open, lock, write or sync the file.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file, read before the rename
///   (or before the in-place write released its lock), so a write landing on the
///   path right after this one cannot be mistaken for it
/// - `Err(anyhow::Error)`: error while writing the file
pub fn atomic_write_file(path: &Path, contents: &[u8]) -> anyhow::Result<Metadata> {
    write_file(path, contents, FilePermissions::KeepExisting)
}

/// Write a file holding secrets atomically, readable by its owner only.
///
/// ### Arguments
/// - `path`: the path to the file to write
/// - `contents`: the content to write in the file
///
/// ### Errors
/// - Returns an error if the destination is read-only, has no parent directory or
///   filename, if the temporary file cannot be created or written, or if the
///   rename over the destination path fails.
///
/// ### Returns
/// - `Ok(())`: the write is successful
/// - `Err(anyhow::Error)`: error while writing the file
pub fn atomic_write_private_file(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    write_file(path, contents, FilePermissions::OwnerOnly).map(|_| ())
}

/// Tell whether a file has hard links besides the path being written.
///
/// ### Arguments
/// - `metadata`: the metadata of the existing file
///
/// ### Returns
/// - `true`: the file has more than one link (always `false` off Unix, where the
///   link count is not available on stable Rust)
/// - `false`: the path is the file's only link
fn has_other_hard_links(metadata: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

/// Shared implementation of the file writes.
///
/// ### Arguments
/// - `path`: the path to the file to write
/// - `contents`: the content to write in the file
/// - `permissions`: the permissions the written file gets
///
/// ### Errors
/// - Returns an error if the destination is read-only, has no parent directory or
///   filename, or if the temporary-file write or the in-place write fails.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file
/// - `Err(anyhow::Error)`: error while writing the file
fn write_file(
    path: &Path,
    contents: &[u8],
    permissions: FilePermissions,
) -> anyhow::Result<Metadata> {
    let target = resolve_target(path);
    let existing = fs::metadata(&target).ok();
    if existing
        .as_ref()
        .is_some_and(|metadata| metadata.permissions().readonly())
    {
        return Err(anyhow::anyhow!("'{}' is read-only", target.display()));
    }
    let kept = match permissions {
        FilePermissions::KeepExisting => existing.as_ref(),
        FilePermissions::OwnerOnly => None,
    };
    if kept.is_some_and(has_other_hard_links) {
        return write_in_place(&target, contents, InPlaceReason::HardLinked);
    }
    match replace_with_temp_file(&target, contents, permissions, kept)? {
        TempFileWrite::Replaced(written) => Ok(written),
        TempFileWrite::NeedsInPlace(reason) => write_in_place(&target, contents, reason),
    }
}

/// Compute the companion backup path for a file by appending `.bak` to its name.
///
/// ### Arguments
/// - `path`: The path to the source file
///
/// ### Returns
/// - `PathBuf`: The backup path (e.g. `settings.json` → `settings.json.bak`)
#[must_use]
pub fn backup_path_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut backup = path.to_path_buf();
    backup.set_file_name(format!("{name}.bak"));
    backup
}
