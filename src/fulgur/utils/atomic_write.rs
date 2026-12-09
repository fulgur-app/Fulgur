use std::fs::{self, Metadata, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static ATOMIC_WRITE_COUNTER: AtomicU64 = AtomicU64::new(0);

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

/// Write file contents atomically by writing to a sibling temporary file,
/// syncing it, then renaming it over the destination path.
///
/// ### Arguments
/// - `path`: the path to the file to write
/// - `content`: the content to write in the file
///
/// ### Errors
/// Returns an error if the destination has no parent directory or filename, if
/// the temporary file cannot be created, written or inspected, or if the rename
/// over the destination path fails.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file, read from the temporary
///   file before it replaced the destination, so a write landing on the path
///   after the rename cannot be mistaken for this one
/// - `Err(anyhow::Error)`: error while writing the file
pub fn atomic_write_file(path: &Path, contents: &[u8]) -> anyhow::Result<Metadata> {
    write_atomically(path, contents, FilePermissions::KeepExisting)
}

/// Write a file holding secrets atomically, readable by its owner only.
///
/// ### Arguments
/// - `path`: the path to the file to write
/// - `contents`: the content to write in the file
///
/// ### Errors
/// - Returns an error if the destination has no parent directory or filename, if
///   the temporary file cannot be created or written, or if the rename over the
///   destination path fails.
///
/// ### Returns
/// - `Ok(())`: the write is successful
/// - `Err(anyhow::Error)`: error while writing the file
pub fn atomic_write_private_file(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    write_atomically(path, contents, FilePermissions::OwnerOnly).map(|_| ())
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

/// Shared implementation of the atomic writes.
///
/// ### Arguments
/// - `path`: the path to the file to write
/// - `contents`: the content to write in the file
/// - `permissions`: the permissions the written file gets
///
/// ### Errors
/// - Returns an error if the destination has no parent directory or filename, if
///   the temporary file cannot be created, written or inspected, or if the rename
///   over the destination path fails.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file, taken before the rename
/// - `Err(anyhow::Error)`: error while writing the file
fn write_atomically(
    path: &Path,
    contents: &[u8],
    permissions: FilePermissions,
) -> anyhow::Result<Metadata> {
    let target = resolve_target(path);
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

    let existing_permissions = match permissions {
        FilePermissions::KeepExisting => fs::metadata(&target).ok().map(|meta| meta.permissions()),
        FilePermissions::OwnerOnly => None,
    };
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let counter = ATOMIC_WRITE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{}.{}.tmp",
        filename.to_string_lossy(),
        std::process::id(),
        nonce,
        counter
    );
    let tmp_path = parent.join(tmp_name);
    let write_result = (|| -> anyhow::Result<Metadata> {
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
        let mut tmp_file = open_options.open(&tmp_path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to create temp file '{}' for atomic write: {}",
                tmp_path.display(),
                e
            )
        })?;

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
        fs::rename(&tmp_path, &target).map_err(|e| {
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
        Ok(written)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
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

/// Age below which a temporary file may still belong to a write in progress.
const ORPHAN_TEMP_FILE_MIN_AGE: Duration = Duration::from_mins(10);

/// Tell whether a temporary file is old enough to be an orphan of a crashed write.
///
/// ### Arguments
/// - `entry`: The directory entry of the temporary file
/// - `now`: The current time
///
/// ### Returns
/// - `true`: The file was last modified at least `ORPHAN_TEMP_FILE_MIN_AGE` ago
/// - `false`: The file is recent, dated in the future, or its age is unknown
fn is_stale_temp_file(entry: &fs::DirEntry, now: SystemTime) -> bool {
    entry
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age >= ORPHAN_TEMP_FILE_MIN_AGE)
}

/// Remove orphan temporary files left by previously crashed atomic writes.
///
/// ### Arguments
/// - `dir`: The directory to scan
pub fn cleanup_orphan_temp_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if name.starts_with('.') && name.ends_with(".tmp") && is_stale_temp_file(&entry, now) {
            let path = entry.path();
            if let Err(e) = fs::remove_file(&path) {
                log::warn!(
                    "Failed to remove orphan temp file '{}': {}",
                    path.display(),
                    e
                );
            } else {
                log::info!("Removed orphan temp file '{}'", path.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::atomic_write_file;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};
    use tempfile::TempDir;

    #[test]
    fn backup_path_for_appends_bak_extension() {
        let path = Path::new("/config/settings.json");
        assert_eq!(
            super::backup_path_for(path),
            PathBuf::from("/config/settings.json.bak")
        );
    }

    /// Write a file and set its modification time.
    ///
    /// ### Arguments
    /// - `path`: The file to create
    /// - `modified`: The modification time to give the file
    fn write_file_modified_at(path: &Path, modified: SystemTime) {
        fs::write(path, b"content").expect("failed to write file");
        fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(modified))
            .expect("failed to set the file modification time");
    }

    #[test]
    fn cleanup_orphan_temp_files_removes_stale_tmp_files() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let stale = SystemTime::now() - super::ORPHAN_TEMP_FILE_MIN_AGE - Duration::from_mins(1);

        let orphan = temp_dir.path().join(".settings.json.1234.567.0.tmp");
        write_file_modified_at(&orphan, stale);
        let regular = temp_dir.path().join("settings.json");
        write_file_modified_at(&regular, stale);

        super::cleanup_orphan_temp_files(temp_dir.path());

        assert!(!orphan.exists(), "stale .tmp file should be removed");
        assert!(regular.exists(), "non-tmp file should not be removed");
    }

    #[test]
    fn cleanup_orphan_temp_files_keeps_fresh_tmp_files() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");

        let in_progress = temp_dir.path().join(".settings.json.1234.567.0.tmp");
        fs::write(&in_progress, b"in progress").expect("failed to write temp file");
        let future = temp_dir.path().join(".secrets.json.1234.567.1.tmp");
        write_file_modified_at(&future, SystemTime::now() + Duration::from_hours(1));

        super::cleanup_orphan_temp_files(temp_dir.path());

        assert!(
            in_progress.exists(),
            "a fresh .tmp file may be a write in progress"
        );
        assert!(
            future.exists(),
            "a .tmp file dated in the future has no known age"
        );
    }

    #[test]
    fn atomic_write_creates_new_file_with_expected_contents() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let file_path = temp_dir.path().join("settings.json");

        atomic_write_file(&file_path, br#"{"a":1}"#).expect("atomic write should succeed");

        let written = fs::read_to_string(&file_path).expect("file should exist after atomic write");
        assert_eq!(written, r#"{"a":1}"#);
    }

    #[test]
    fn atomic_write_replaces_existing_file_contents() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let file_path = temp_dir.path().join("state.json");
        fs::write(&file_path, "old contents").expect("failed to write initial file");

        atomic_write_file(&file_path, b"new contents").expect("atomic write should succeed");

        let written = fs::read_to_string(&file_path).expect("file should exist after replacement");
        assert_eq!(written, "new contents");
    }

    #[test]
    fn atomic_write_returns_the_metadata_of_the_written_file() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let file_path = temp_dir.path().join("written.txt");
        fs::write(&file_path, "old").expect("failed to write initial file");

        let written =
            atomic_write_file(&file_path, b"new contents").expect("atomic write should succeed");

        let on_disk = fs::metadata(&file_path).expect("file should exist after the write");
        assert_eq!(written.len(), on_disk.len());
        assert_eq!(
            written.modified().expect("mtime should be supported"),
            on_disk.modified().expect("mtime should be supported"),
            "the rename must not change the modification time captured before it"
        );
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_existing_unix_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let file_path = temp_dir.path().join("private.txt");
        fs::write(&file_path, "secret").expect("failed to write initial file");
        fs::set_permissions(&file_path, fs::Permissions::from_mode(0o600))
            .expect("failed to set initial permissions");

        atomic_write_file(&file_path, b"new secret").expect("atomic write should succeed");

        let mode = fs::metadata(&file_path)
            .expect("file should exist")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "0600 permissions should survive the save");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_file_is_owner_only_when_new_or_replaced() {
        use super::atomic_write_private_file;
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let new_file = temp_dir.path().join("new-secrets.json");
        let replaced_file = temp_dir.path().join("old-secrets.json");
        fs::write(&replaced_file, "{}").expect("failed to write initial file");
        fs::set_permissions(&replaced_file, fs::Permissions::from_mode(0o644))
            .expect("failed to set initial permissions");

        atomic_write_private_file(&new_file, b"{}").expect("atomic write should succeed");
        atomic_write_private_file(&replaced_file, b"{}").expect("atomic write should succeed");

        for path in [&new_file, &replaced_file] {
            let mode = fs::metadata(path)
                .expect("file should exist")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "{} must be owner-only", path.display());
        }
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_through_symlink_keeps_link_and_updates_target() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let target_path = temp_dir.path().join("real.txt");
        let link_path = temp_dir.path().join("link.txt");
        fs::write(&target_path, "original").expect("failed to write target");
        std::os::unix::fs::symlink(&target_path, &link_path).expect("failed to create symlink");

        atomic_write_file(&link_path, b"updated").expect("atomic write should succeed");

        let link_meta = fs::symlink_metadata(&link_path).expect("link should still exist");
        assert!(
            link_meta.file_type().is_symlink(),
            "the symlink must not be replaced by a regular file"
        );
        let target_contents = fs::read_to_string(&target_path).expect("target should exist");
        assert_eq!(
            target_contents, "updated",
            "the link target receives the write"
        );
    }

    #[test]
    fn atomic_write_errors_when_parent_directory_is_missing() {
        let temp_dir = TempDir::new().expect("failed to create temp dir");
        let missing_parent = temp_dir.path().join("missing");
        let file_path = missing_parent.join("settings.json");

        let result = atomic_write_file(&file_path, b"content");

        assert!(
            result.is_err(),
            "write should fail when parent directory is missing"
        );
        assert!(
            !file_path.exists(),
            "destination should not be created on failure"
        );
    }

    #[test]
    fn atomic_write_errors_with_empty_path() {
        let result = atomic_write_file(Path::new(""), b"content");
        assert!(result.is_err(), "empty destination path should fail");
    }
}
