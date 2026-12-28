use super::FilePermissions;
use super::attributes::copy_extended_attributes;
use super::in_place::InPlaceReason;
use super::replace::replace_existing;
use std::ffi::OsStr;
use std::fs::{self, Metadata, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static ATOMIC_WRITE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Longest part of the destination name repeated in a temporary file name, which
/// keeps the whole name under the limit of the file system (usually 255 bytes).
const TEMP_NAME_STEM_MAX_BYTES: usize = 64;

/// Result of an attempt to replace a file with a temporary sibling.
pub(super) enum TempFileWrite {
    /// The destination was replaced; holds the metadata of the written file.
    Replaced(Metadata),
    /// Nothing was replaced because the file must be written in place.
    NeedsInPlace(InPlaceReason),
}

/// Persist a directory's metadata (such as a rename into it) to disk.
///
/// ### Arguments
/// - `dir`: the directory to sync
///
/// ### Errors
/// - Returns the I/O error raised while opening or syncing the directory.
///
/// ### Returns
/// - `Ok(())`: the directory metadata reached the disk
/// - `Err(std::io::Error)`: the directory could not be opened or synced
#[cfg(unix)]
fn sync_directory(dir: &Path) -> std::io::Result<()> {
    OpenOptions::new().read(true).open(dir)?.sync_all()
}

/// Tell whether replacing a file with a freshly created one would change its
/// owner or group.
///
/// ### Arguments
/// - `created`: the metadata of the newly created temporary file
/// - `existing`: the metadata of the file it would replace
///
/// ### Returns
/// - `true`: owner or group differ (always `false` off Unix)
/// - `false`: the replacement keeps the same owner and group
fn ownership_differs(created: &Metadata, existing: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        created.uid() != existing.uid() || created.gid() != existing.gid()
    }
    #[cfg(not(unix))]
    {
        let _ = (created, existing);
        false
    }
}

/// Build a unique name for the temporary sibling of a file.
///
/// ### Arguments
/// - `filename`: the name of the destination file
///
/// ### Returns
/// - `String`: the name of the temporary file
pub(super) fn temp_file_name(filename: &OsStr) -> String {
    let filename = filename.to_string_lossy();
    let stem = &filename[..filename.floor_char_boundary(TEMP_NAME_STEM_MAX_BYTES)];
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let counter = ATOMIC_WRITE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(".{stem}.{}.{nonce}.{counter}.tmp", std::process::id())
}

/// Write a file through a synced sibling temporary file renamed over it.
///
/// ### Arguments
/// - `target`: the resolved destination path
/// - `contents`: the content to write in the file
/// - `permissions`: the permissions the written file gets
/// - `kept`: the metadata of the existing file whose permissions, ownership and
///   attributes the write keeps, or `None` for a new file or an owner-only write
///
/// ### Errors
/// - Returns an error if the destination has no parent directory or filename, if
///   the temporary file cannot be created, written or inspected, or if the rename
///   over the destination path fails. The temporary file is left in place if the
///   destination disappeared, since it then holds the only copy.
///
/// ### Returns
/// - `Ok(TempFileWrite::Replaced)`: the destination now holds the contents
/// - `Ok(TempFileWrite::NeedsInPlace)`: nothing was replaced; `kept` must be
///   written in place instead
/// - `Err(anyhow::Error)`: error while writing the file
pub(super) fn replace_with_temp_file(
    target: &Path,
    contents: &[u8],
    permissions: FilePermissions,
    kept: Option<&Metadata>,
) -> anyhow::Result<TempFileWrite> {
    let parent = target.parent().ok_or_else(|| {
        anyhow::anyhow!(
            "Cannot atomically write '{}': destination has no parent directory",
            target.display()
        )
    })?;
    let filename = target.file_name().ok_or_else(|| {
        anyhow::anyhow!(
            "Cannot atomically write '{}': destination has no filename",
            target.display()
        )
    })?;

    let existing_permissions = kept.map(Metadata::permissions);
    let tmp_path = parent.join(temp_file_name(filename));
    let mut is_complete = false;
    let write_result = (|| -> anyhow::Result<TempFileWrite> {
        let mut open_options = OpenOptions::new();
        open_options.create_new(true).write(true);

        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if let Some(existing) = &existing_permissions {
                open_options.mode(existing.mode());
            } else if permissions == FilePermissions::OwnerOnly {
                open_options.mode(0o600);
            }
        }
        #[cfg(not(unix))]
        let _ = permissions;
        let mut tmp_file = match open_options.open(&tmp_path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::PermissionDenied && kept.is_some() => {
                return Ok(TempFileWrite::NeedsInPlace(
                    InPlaceReason::DirectoryNotWritable,
                ));
            }
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "Failed to create temp file '{}' for atomic write: {}",
                    tmp_path.display(),
                    e
                ));
            }
        };
        if let Some(existing) = kept {
            let created = tmp_file.metadata().map_err(|e| {
                anyhow::anyhow!(
                    "Failed to read metadata of temp file '{}': {}",
                    tmp_path.display(),
                    e
                )
            })?;
            if ownership_differs(&created, existing) {
                return Ok(TempFileWrite::NeedsInPlace(
                    InPlaceReason::OwnershipWouldChange,
                ));
            }
            copy_extended_attributes(target, &tmp_file);
        }

        tmp_file.write_all(contents).map_err(|e| {
            anyhow::anyhow!("Failed to write temp file '{}': {}", tmp_path.display(), e)
        })?;
        tmp_file.flush().map_err(|e| {
            anyhow::anyhow!("Failed to flush temp file '{}': {}", tmp_path.display(), e)
        })?;
        tmp_file.sync_all().map_err(|e| {
            anyhow::anyhow!(
                "Failed to sync temp file '{}' to disk: {}",
                tmp_path.display(),
                e
            )
        })?;

        if let Some(permissions) = &existing_permissions {
            tmp_file.set_permissions(permissions.clone()).map_err(|e| {
                anyhow::anyhow!(
                    "Failed to apply destination permissions to temp file '{}': {}",
                    tmp_path.display(),
                    e
                )
            })?;
        }
        // Closed before the stat: some file systems settle the timestamps on close.
        drop(tmp_file);
        let written = fs::metadata(&tmp_path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to read metadata of temp file '{}': {}",
                tmp_path.display(),
                e
            )
        })?;
        is_complete = true;
        let written = if kept.is_some() {
            replace_existing(&tmp_path, target, written)
        } else {
            fs::rename(&tmp_path, target).map(|()| written)
        }
        .map_err(|e| {
            anyhow::anyhow!(
                "Failed to replace '{}' with '{}' atomically: {}",
                target.display(),
                tmp_path.display(),
                e
            )
        })?;
        #[cfg(unix)]
        if let Err(e) = sync_directory(parent) {
            log::warn!(
                "Wrote '{}' but could not sync its parent directory '{}' to disk: {}",
                target.display(),
                parent.display(),
                e
            );
        }
        Ok(TempFileWrite::Replaced(written))
    })();
    let is_replaced = matches!(write_result, Ok(TempFileWrite::Replaced(_)));
    let is_only_copy = is_complete && kept.is_some() && !target.exists();
    if !is_replaced && !is_only_copy {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
}
