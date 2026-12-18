//! User-facing texts shared by the local and remote file operations, in the
//! active language.

use crate::fulgur::i18n::ts;
use gpui_kit::SharedString;
use std::path::Path;

/// File operation named by a notice about a file that cannot be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    Open,
    Reload,
    Restore,
}

/// File name of a path as shown in user-facing notifications.
///
/// ### Arguments
/// - `path`: The path of the file
///
/// ### Returns
/// - `String`: The final path component, or the translated word for "file"
///   when it is missing or not UTF-8
pub fn notice_file_name(path: &Path) -> String {
    path.file_name().and_then(|name| name.to_str()).map_or_else(
        || ts!("notification.file.fallback_name").to_string(),
        str::to_string,
    )
}

/// Build the user-facing message shown when a local file cannot be read.
///
/// ### Arguments
/// - `action`: The attempted operation
/// - `path`: The path of the file that could not be read
/// - `error`: The I/O error returned by the read
///
/// ### Returns
/// - `SharedString`: The notification text
pub fn read_failure_notice(
    action: FileAction,
    path: &Path,
    error: &std::io::Error,
) -> SharedString {
    let name = notice_file_name(path);
    match action {
        FileAction::Open => ts!(
            "notification.file.read_failed.open",
            name = name,
            error = error
        ),
        FileAction::Reload => {
            ts!(
                "notification.file.read_failed.reload",
                name = name,
                error = error
            )
        }
        FileAction::Restore => {
            ts!(
                "notification.file.read_failed.restore",
                name = name,
                error = error
            )
        }
    }
}

/// Build the user-facing message shown when a file is refused as binary.
///
/// ### Arguments
/// - `action`: The refused operation
/// - `file_name`: The display name of the refused file
///
/// ### Returns
/// - `SharedString`: The notification text
pub fn binary_file_notice(action: FileAction, file_name: &str) -> SharedString {
    match action {
        FileAction::Open => ts!("notification.file.binary.open", name = file_name),
        FileAction::Reload => ts!("notification.file.binary.reload", name = file_name),
        FileAction::Restore => ts!("notification.file.binary.restore", name = file_name),
    }
}

/// Build the user-facing message shown before a large file is read.
///
/// ### Arguments
/// - `file_name`: The display name of the file being opened
///
/// ### Returns
/// - `SharedString`: The notification text
pub fn large_file_notice(file_name: &str) -> SharedString {
    ts!("notification.file.large", name = file_name)
}

#[cfg(test)]
mod tests {
    use super::{FileAction, binary_file_notice, read_failure_notice};
    use std::{io, path::Path};

    #[test]
    fn read_failure_notice_names_the_file_and_the_error() {
        let error = io::Error::new(io::ErrorKind::PermissionDenied, "permission denied");
        let notice = read_failure_notice(FileAction::Open, Path::new("/tmp/secret.txt"), &error);
        assert_eq!(notice, "Cannot open 'secret.txt': permission denied");
    }

    #[test]
    fn binary_file_notice_names_the_refused_action() {
        assert_eq!(
            binary_file_notice(FileAction::Reload, "image.png"),
            "Cannot reload 'image.png': appears to be a binary file"
        );
        assert_eq!(
            binary_file_notice(FileAction::Restore, "image.png"),
            "Cannot restore 'image.png': appears to be a binary file"
        );
    }
}
