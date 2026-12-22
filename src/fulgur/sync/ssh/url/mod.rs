mod format;
mod parse;

#[cfg(test)]
mod tests;

pub use format::{EndpointPort, format_remote_history_url, format_remote_url, format_ssh_endpoint};
pub use parse::parse_remote_url;
use zeroize::Zeroizing;

/// Parsed remote file specification extracted from a user-supplied SSH URL.
#[derive(Debug, Clone)]
pub struct RemoteSpec {
    pub host: String,
    /// SSH port, defaults to 22.
    pub port: u16,
    /// Username parsed from the URL, if present. `None` means the UI must prompt.
    pub user: Option<String>,
    /// Absolute remote path, or a home-relative `~` / `~/...` path that the SFTP
    /// helpers resolve against the remote home directory.
    pub path: String,
    /// Password embedded in the URL (immediately moved to the session cache, never re-emitted).
    pub password_in_url: Option<Zeroizing<String>>,
}

impl RemoteSpec {
    /// Check whether two specs point at the same remote file for the same login.
    ///
    /// ### Arguments
    /// - `other`: The spec to compare with
    ///
    /// ### Returns
    /// - `true`: Host, port, user and path are all equal
    /// - `false`: The specs differ in at least one of them
    #[must_use]
    pub fn same_location(&self, other: &RemoteSpec) -> bool {
        self.host == other.host
            && self.port == other.port
            && self.user == other.user
            && self.path == other.path
    }

    /// Return the last segment of the remote path, used as the file's display name.
    ///
    /// ### Returns
    /// - `&str`: The text after the last `/`, or the whole path when it has none
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}
