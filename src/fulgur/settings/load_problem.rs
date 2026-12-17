//! What the user is told when the settings file cannot be used at startup.
//!
//! Settings load before the interface language is known (the language is one
//! of the settings), so the problem is kept structured and only worded once a
//! window shows it.

use crate::fulgur::i18n::ts;
use gpui_kit::SharedString;
use std::path::PathBuf;

/// Which settings the application runs with when the settings file is unusable
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replacement {
    /// The settings restored from the backup
    Backup,
    /// The default settings
    Defaults,
}

/// What became of an unusable settings file
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preservation {
    /// The file was renamed out of the way
    Kept {
        /// Where the unusable file now is
        at: PathBuf,
    },
    /// The file was renamed, but the restored backup could not be written back
    KeptRestoreUnsaved {
        /// Where the unusable file now is
        at: PathBuf,
        /// Why the restored settings could not be saved
        error: String,
    },
    /// The file could not be renamed, so the next settings change replaces it
    NotSetAside {
        /// Why the rename failed
        error: String,
    },
}

/// Why the settings file could not be used, to show the user once a window exists
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsLoadProblem {
    /// The settings file path could not be resolved, so the defaults are in use
    Unlocatable {
        /// Why the path could not be resolved
        error: String,
    },
    /// The settings file was unreadable or invalid and was replaced
    Unusable {
        /// Why the file could not be used
        error: String,
        /// The settings used instead
        replacement: Replacement,
        /// What became of the unusable file
        preservation: Preservation,
    },
}

impl SettingsLoadProblem {
    /// Describe the problem to the user in the active language.
    ///
    /// ### Returns
    /// - `SharedString`: One sentence per fact: the failure, the settings in
    ///   use instead, and what became of the unusable file
    #[must_use]
    pub fn user_message(&self) -> SharedString {
        match self {
            Self::Unlocatable { error } => ts!("notification.settings.unlocatable", error = error),
            Self::Unusable {
                error,
                replacement,
                preservation,
            } => {
                let recovery = match replacement {
                    Replacement::Backup => ts!("notification.settings.restored_backup"),
                    Replacement::Defaults => ts!("notification.settings.using_defaults"),
                };
                let preservation = match preservation {
                    Preservation::Kept { at } => {
                        ts!("notification.settings.kept_as", path = at.display())
                    }
                    Preservation::KeptRestoreUnsaved { at, error } => ts!(
                        "notification.settings.kept_as_restore_unsaved",
                        path = at.display(),
                        error = error
                    ),
                    Preservation::NotSetAside { error } => {
                        ts!("notification.settings.not_set_aside", error = error)
                    }
                };
                let failure = ts!("notification.settings.load_failed", error = error);
                SharedString::from(format!("{failure} {recovery} {preservation}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Preservation, Replacement, SettingsLoadProblem};
    use std::path::PathBuf;

    #[test]
    fn unusable_file_message_states_failure_recovery_and_preservation() {
        let problem = SettingsLoadProblem::Unusable {
            error: "expected value".to_string(),
            replacement: Replacement::Backup,
            preservation: Preservation::Kept {
                at: PathBuf::from("settings.json.unusable"),
            },
        };

        assert_eq!(
            problem.user_message(),
            "Settings could not be loaded: expected value. The last backup was restored. \
             The unusable file was kept as 'settings.json.unusable'."
        );
    }

    #[test]
    fn unlocatable_settings_message_names_the_defaults() {
        let problem = SettingsLoadProblem::Unlocatable {
            error: "no home directory".to_string(),
        };

        assert_eq!(
            problem.user_message(),
            "Settings could not be located: no home directory. Default settings are in use."
        );
    }
}
