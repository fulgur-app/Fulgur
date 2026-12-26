use super::super::persistence::{SerializedRemoteSpec, is_file_newer};
use std::path::PathBuf;

/// Decision for how to restore a tab from saved state
#[derive(Debug, PartialEq, Eq)]
pub enum TabRestoreDecision {
    /// Restore a remote tab (SSH/SFTP) from serialized metadata.
    RestoreRemote {
        remote: SerializedRemoteSpec,
        content: Option<String>,
    },
    /// Load content from file on disk
    LoadFromFile { path: PathBuf },
    /// Use saved content with file path. The state of the file is checked once
    /// the tab is restored (see `determine_recovered_file_status`).
    UseSavedContentWithPath { path: PathBuf, content: String },
    /// Use saved content without file path (unsaved tab)
    UseSavedContentNoPath { content: String },
    /// Skip this tab (cannot be restored)
    Skip,
}

/// State of the file behind restored unsaved edits, compared with the version
/// the edits were persisted with
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveredFileStatus {
    /// Nothing the user must decide on
    Unchanged,
    /// The file was modified after the edits were persisted, or reappeared after
    /// being persisted as missing, so the user must choose between the recovered
    /// edits and the disk version
    ChangedOnDisk,
    /// The file is missing, possibly only unreachable for now
    Missing,
}

/// Determine how to restore a tab from its saved state alone, without touching
/// the disk, since a file on an unreachable mount can block for a long time
///
/// ### Arguments
/// - `saved_path`: The saved file path (if any)
/// - `saved_remote`: The saved remote location (if any)
/// - `saved_content`: The saved content (if any)
///
/// ### Returns
/// - `TabRestoreDecision`: The decision for how to restore this tab
#[must_use]
pub fn determine_tab_restore_strategy(
    saved_path: Option<PathBuf>,
    saved_remote: Option<SerializedRemoteSpec>,
    saved_content: Option<String>,
) -> TabRestoreDecision {
    if let Some(remote) = saved_remote {
        return TabRestoreDecision::RestoreRemote {
            remote,
            content: saved_content,
        };
    }
    match (saved_path, saved_content) {
        (Some(path), Some(content)) => {
            TabRestoreDecision::UseSavedContentWithPath { path, content }
        }
        (Some(path), None) => TabRestoreDecision::LoadFromFile { path },
        (None, Some(content)) => TabRestoreDecision::UseSavedContentNoPath { content },
        (None, None) => TabRestoreDecision::Skip,
    }
}

/// Compare the file behind restored unsaved edits with the version they are based on.
/// The edits are never dropped: a newer file raises a conflict instead.
///
/// ### Arguments
/// - `last_saved`: The persisted modification time as ISO 8601 string, `None` when
///   the file was missing at the snapshot
/// - `file_exists`: Whether the file exists on disk
/// - `file_modified_time`: The file's modification time as ISO 8601 string (if known)
/// - `can_read_file`: Whether the file can be opened for reading
///
/// ### Returns
/// - `RecoveredFileStatus`: What happened to the file since the edits were persisted
#[must_use]
pub fn determine_recovered_file_status(
    last_saved: Option<&str>,
    file_exists: bool,
    file_modified_time: Option<&str>,
    can_read_file: bool,
) -> RecoveredFileStatus {
    if !file_exists {
        return RecoveredFileStatus::Missing;
    }
    let file_is_newer = match (last_saved, file_modified_time) {
        (Some(saved_time), Some(file_time)) => is_file_newer(file_time, saved_time),
        (None, Some(_)) => true,
        (_, None) => false,
    };
    if file_is_newer && can_read_file {
        RecoveredFileStatus::ChangedOnDisk
    } else {
        RecoveredFileStatus::Unchanged
    }
}

#[cfg(test)]
mod tests {
    use super::{TabRestoreDecision, determine_tab_restore_strategy};
    use crate::fulgur::state::SerializedRemoteSpec;

    #[test]
    fn test_determine_tab_restore_strategy_restores_remote_tabs() {
        let remote = SerializedRemoteSpec {
            host: "example.com".to_string(),
            port: 22,
            user: "alice".to_string(),
            path: "/tmp/test.txt".to_string(),
        };

        let decision =
            determine_tab_restore_strategy(None, Some(remote.clone()), Some("cached".to_string()));

        assert_eq!(
            decision,
            TabRestoreDecision::RestoreRemote {
                remote,
                content: Some("cached".to_string()),
            }
        );
    }
}
