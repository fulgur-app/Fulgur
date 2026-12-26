//! Unit tests for tab restoration decision logic
//!
//! These tests verify how a tab is restored from its saved state alone
//! (`determine_tab_restore_strategy()`), and how the file behind restored edits
//! is then compared with them (`determine_recovered_file_status()`).

use std::path::PathBuf;

use fulgur::fulgur::state::{
    RecoveredFileStatus, TabRestoreDecision, determine_recovered_file_status,
    determine_tab_restore_strategy,
};

const PAST: &str = "2024-01-15T11:00:00Z";
const NOW: &str = "2024-01-15T12:00:00Z";
const ONE_SECOND_LATER: &str = "2024-01-15T12:00:01Z";

/// Build an OS-agnostic temporary test path.
///
/// ### Returns
/// - `PathBuf`: A path under `std::env::temp_dir()` suitable for cross-platform tests.
fn test_path() -> PathBuf {
    std::env::temp_dir().join("test.txt")
}

#[test]
fn test_restore_modified_file_uses_saved_content() {
    assert_eq!(
        determine_tab_restore_strategy(Some(test_path()), None, Some("edits".to_string())),
        TabRestoreDecision::UseSavedContentWithPath {
            path: test_path(),
            content: "edits".to_string(),
        }
    );
}

#[test]
fn test_restore_unmodified_file_loads_it_whatever_its_path() {
    for path in [
        test_path(),
        PathBuf::from("home/user/file.txt"),
        PathBuf::from("C:\\Users\\user\\file.txt"),
        PathBuf::from("relative/path/file.txt"),
    ] {
        assert_eq!(
            determine_tab_restore_strategy(Some(path.clone()), None, None),
            TabRestoreDecision::LoadFromFile { path }
        );
    }
}

#[test]
fn test_restore_unsaved_tab() {
    assert_eq!(
        determine_tab_restore_strategy(None, None, Some("edits".to_string())),
        TabRestoreDecision::UseSavedContentNoPath {
            content: "edits".to_string()
        }
    );
}

#[test]
fn test_restore_nothing() {
    assert_eq!(
        determine_tab_restore_strategy(None, None, None),
        TabRestoreDecision::Skip
    );
}

#[test]
fn test_recovered_file_newer_than_saved_is_changed() {
    for (last_saved, file_time) in [(PAST, NOW), (NOW, ONE_SECOND_LATER)] {
        assert_eq!(
            determine_recovered_file_status(Some(last_saved), true, Some(file_time), true),
            RecoveredFileStatus::ChangedOnDisk
        );
    }
}

#[test]
fn test_recovered_file_not_newer_than_saved_is_unchanged() {
    for file_time in [PAST, NOW] {
        assert_eq!(
            determine_recovered_file_status(Some(NOW), true, Some(file_time), true),
            RecoveredFileStatus::Unchanged
        );
    }
}

#[test]
fn test_recovered_file_newer_but_unreadable_is_unchanged() {
    assert_eq!(
        determine_recovered_file_status(Some(PAST), true, Some(NOW), false),
        RecoveredFileStatus::Unchanged
    );
}

#[test]
fn test_recovered_file_without_modification_time_is_unchanged() {
    for last_saved in [None, Some(NOW)] {
        assert_eq!(
            determine_recovered_file_status(last_saved, true, None, true),
            RecoveredFileStatus::Unchanged
        );
    }
}

#[test]
fn test_recovered_file_persisted_as_missing_and_back_is_changed() {
    assert_eq!(
        determine_recovered_file_status(None, true, Some(NOW), true),
        RecoveredFileStatus::ChangedOnDisk
    );
}

#[test]
fn test_recovered_file_that_is_gone_is_missing() {
    for last_saved in [None, Some(PAST)] {
        assert_eq!(
            determine_recovered_file_status(last_saved, false, None, false),
            RecoveredFileStatus::Missing
        );
    }
}
