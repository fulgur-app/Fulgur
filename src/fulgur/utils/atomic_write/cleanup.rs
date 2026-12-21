use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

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
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, SystemTime};
    use tempfile::TempDir;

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
}
