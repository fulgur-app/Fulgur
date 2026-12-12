//! File extension checks deciding when the log view is offered.

use std::path::Path;

/// Return whether the log-view toggle should be offered for a file path.
///
/// ### Arguments
/// - `path`: The local file path of the tab
///
/// ### Returns
/// - `bool`: `true` for `log`, `txt`, `out`, and `err` extensions
pub fn log_toggle_available(path: &Path) -> bool {
    matches!(
        extension_lowercase(path).as_deref(),
        Some("log" | "txt" | "out" | "err")
    )
}

/// Return whether a file should open directly in log view by default.
///
/// ### Arguments
/// - `path`: The local file path of the tab
///
/// ### Returns
/// - `bool`: `true` only for the `log` extension
pub fn opens_as_log_by_default(path: &Path) -> bool {
    extension_lowercase(path).as_deref() == Some("log")
}

/// Return the lowercased file extension of a path, if any.
///
/// ### Arguments
/// - `path`: The path to inspect
///
/// ### Returns
/// - `Some(String)`: The lowercased extension
/// - `None`: If the path has no extension
fn extension_lowercase(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::{log_toggle_available, opens_as_log_by_default};
    use std::path::Path;

    #[test]
    fn test_log_toggle_available_for_supported_extensions() {
        assert!(log_toggle_available(Path::new("server.log")));
        assert!(log_toggle_available(Path::new("notes.txt")));
        assert!(log_toggle_available(Path::new("build.out")));
        assert!(log_toggle_available(Path::new("build.err")));
        assert!(log_toggle_available(Path::new("SERVER.LOG")));
    }

    #[test]
    fn test_log_toggle_unavailable_for_other_extensions() {
        assert!(!log_toggle_available(Path::new("main.rs")));
        assert!(!log_toggle_available(Path::new("data.csv")));
        assert!(!log_toggle_available(Path::new("noextension")));
    }

    #[test]
    fn test_opens_as_log_by_default_only_for_log() {
        assert!(opens_as_log_by_default(Path::new("server.log")));
        assert!(opens_as_log_by_default(Path::new("SERVER.LOG")));
        assert!(!opens_as_log_by_default(Path::new("notes.txt")));
        assert!(!opens_as_log_by_default(Path::new("build.out")));
    }
}
