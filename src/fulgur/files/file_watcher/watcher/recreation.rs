use super::FileWatcher;
use notify::{RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

impl FileWatcher {
    /// Wait for a deleted watched file to be recreated by watching its parent directory
    ///
    /// ### Arguments
    /// - `path`: The watched file that is missing from disk
    ///
    /// ### Errors
    /// - Returns an error if the path has no parent or the parent directory cannot be watched.
    ///
    /// ### Returns
    /// - `Ok(())`: The parent directory is watched, or the path is not tracked by this watcher
    /// - `Err(String)`: The parent directory could not be watched
    pub fn await_recreation(&mut self, path: &Path) -> Result<(), String> {
        if !self.watched_paths.contains_key(path) {
            return Ok(());
        }
        let parent = path
            .parent()
            .ok_or_else(|| format!("No parent directory to watch for {}", path.display()))?;
        if let Some(awaited) = self.awaited_recreations.get_mut(parent) {
            awaited.insert(path.to_path_buf());
            return Ok(());
        }
        if let Some(watcher) = &mut self.watcher {
            watcher
                .watch(parent, RecursiveMode::NonRecursive)
                .map_err(|e| {
                    format!(
                        "Failed to watch {} for the recreation of {}: {}",
                        parent.display(),
                        path.display(),
                        e
                    )
                })?;
        }
        self.awaited_recreations
            .insert(parent.to_path_buf(), HashSet::from([path.to_path_buf()]));
        log::debug!("Waiting for {} to be recreated", path.display());
        Ok(())
    }

    /// Stop waiting for a file to be recreated, dropping its parent directory watch
    /// once no other file of that directory is awaited
    ///
    /// ### Arguments
    /// - `path`: The file that is back on disk or no longer watched
    pub(super) fn stop_awaiting_recreation(&mut self, path: &Path) {
        let Some(parent) = path.parent() else {
            return;
        };
        let Some(awaited) = self.awaited_recreations.get_mut(parent) else {
            return;
        };
        if !awaited.remove(path) || !awaited.is_empty() {
            return;
        }
        self.awaited_recreations.remove(parent);
        if let Some(watcher) = &mut self.watcher
            && let Err(e) = watcher.unwatch(parent)
        {
            log::warn!("Failed to unwatch directory {}: {}", parent.display(), e);
        }
    }

    /// Whether a watch event comes from a parent directory watch and concerns an
    /// entry nobody waits for
    ///
    /// ### Arguments
    /// - `path`: The path a watch event refers to
    ///
    /// ### Returns
    /// - `true`: The path is neither watched nor awaited, but sits in a directory watched for a recreation
    /// - `false`: The event concerns a watched file, or no directory watch could have produced it
    #[must_use]
    pub fn is_unrelated_directory_event(&self, path: &Path) -> bool {
        !self.watched_paths.contains_key(path)
            && path
                .parent()
                .is_some_and(|parent| self.awaited_recreations.contains_key(parent))
    }

    /// Whether a watched file is waiting to be recreated
    ///
    /// ### Arguments
    /// - `path`: The path to look up
    ///
    /// ### Returns
    /// - `true`: The parent directory of `path` is watched for its recreation
    /// - `false`: The path is not awaited
    #[cfg(test)]
    pub(crate) fn is_awaiting_recreation(&self, path: &Path) -> bool {
        path.parent()
            .and_then(|parent| self.awaited_recreations.get(parent))
            .is_some_and(|awaited| awaited.contains(path))
    }

    /// Directories watched for a recreation, for `stop`
    ///
    /// ### Returns
    /// - `Vec<PathBuf>`: The watched parent directories
    pub(super) fn take_awaited_directories(&mut self) -> Vec<PathBuf> {
        self.awaited_recreations
            .drain()
            .map(|(dir, _)| dir)
            .collect()
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::super::FileWatcher;
    use gpui_kit::TestAppContext;
    use tempfile::TempDir;

    #[gpui_kit::test]
    fn test_missing_file_is_awaited_until_it_is_watched_again(_cx: &mut TestAppContext) {
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("recreated.txt");
        let sibling = dir.path().join("sibling.txt");
        std::fs::write(&path, "content").expect("failed to write test file");
        let (mut watcher, _event_rx) = FileWatcher::new();
        watcher.track_without_os_watch(&path);
        std::fs::remove_file(&path).expect("failed to delete test file");

        watcher
            .await_recreation(&path)
            .expect("failed to await the recreation");
        assert!(watcher.is_awaiting_recreation(&path));
        assert!(!watcher.is_unrelated_directory_event(&path));
        assert!(
            watcher.is_unrelated_directory_event(&sibling),
            "events for other entries of the directory must be dropped"
        );

        std::fs::write(&path, "recreated").expect("failed to recreate test file");
        watcher.rewatch_file(&path).expect("failed to watch again");
        assert!(!watcher.is_awaiting_recreation(&path));
        assert!(watcher.is_watching(&path));
        assert!(
            !watcher.is_unrelated_directory_event(&sibling),
            "the directory is no longer watched once nothing is awaited"
        );
    }

    #[gpui_kit::test]
    fn test_directory_stays_awaited_while_another_file_is_missing(_cx: &mut TestAppContext) {
        let dir = TempDir::new().expect("failed to create temp dir");
        let first = dir.path().join("first.txt");
        let second = dir.path().join("second.txt");
        let (mut watcher, _event_rx) = FileWatcher::new();
        watcher.track_without_os_watch(&first);
        watcher.track_without_os_watch(&second);
        watcher.await_recreation(&first).expect("await first");
        watcher.await_recreation(&second).expect("await second");

        watcher.unwatch_file(&first);
        assert!(!watcher.is_awaiting_recreation(&first));
        assert!(watcher.is_awaiting_recreation(&second));

        watcher.stop();
        assert!(!watcher.is_awaiting_recreation(&second));
    }

    #[gpui_kit::test]
    fn test_untracked_path_is_not_awaited(_cx: &mut TestAppContext) {
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("untracked.txt");
        let (mut watcher, _event_rx) = FileWatcher::new();
        watcher.await_recreation(&path).expect("no-op");
        assert!(!watcher.is_awaiting_recreation(&path));
    }
}
