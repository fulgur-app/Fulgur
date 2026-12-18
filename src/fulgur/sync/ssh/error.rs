mod connection;
mod sftp;
mod url;

#[cfg(test)]
mod tests;

use crate::fulgur::i18n::ts;
use std::fmt;

use super::url::{EndpointPort, format_ssh_endpoint};
pub use connection::ConnectionProblem;
pub use sftp::SftpProblem;
pub use url::UrlProblem;

/// All errors that can arise from SSH/SFTP operations.
#[derive(Debug)]
pub enum SshError {
    /// A user-supplied URL could not be parsed into a `RemoteSpec`.
    ParseError(UrlProblem),
    /// TCP connection or SSH handshake failed.
    ConnectionFailed(ConnectionProblem),
    /// Server's host key is in `known_hosts` but does not match.
    HostKeyMismatch { host: String, port: u16 },
    /// No agent identity, key, or password was accepted by the server.
    AuthFailed,
    /// The user cancelled a passphrase or login prompt.
    AuthCancelled,
    /// The user cancelled the operation before it reached the remote file.
    Cancelled,
    /// An SFTP-level error (open, read, write, rename, or unlink).
    SftpError(SftpProblem),
    /// `~/.ssh` could not be created; holds the system error.
    SshDirCreationFailed(String),
}

impl fmt::Display for SshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SshError::ParseError(problem) => write!(f, "Invalid remote URL: {problem}"),
            SshError::ConnectionFailed(problem) => write!(f, "Connection failed: {problem}"),
            SshError::HostKeyMismatch { host, port } => write!(
                f,
                "Host key mismatch for {} - possible MITM. \
                 Verify or update ~/.ssh/known_hosts.",
                format_ssh_endpoint("", host, *port, EndpointPort::Always)
            ),
            SshError::AuthFailed => write!(
                f,
                "Authentication failed - no SSH agent identity, key, or password was accepted."
            ),
            SshError::AuthCancelled => write!(f, "SSH login cancelled."),
            SshError::Cancelled => write!(f, "Remote operation cancelled."),
            SshError::SftpError(problem) => write!(f, "SFTP error: {problem}"),
            SshError::SshDirCreationFailed(error) => {
                write!(f, "I/O error: Failed to create ~/.ssh: {error}")
            }
        }
    }
}

impl SshError {
    /// Describe the error to the user in the active language.
    ///
    /// ### Description
    /// `Display` stays English for the logs; this is the text notifications and
    /// dialogs show. Remote paths, user input, and details coming from the SSH
    /// library or the operating system are passed through untranslated.
    ///
    /// ### Returns
    /// - `String`: The translated, user-facing message
    #[must_use]
    pub fn user_message(&self) -> String {
        let message = match self {
            SshError::ParseError(problem) => {
                ts!("error.ssh.invalid_url", error = problem.user_message())
            }
            SshError::ConnectionFailed(problem) => {
                ts!(
                    "error.ssh.connection_failed",
                    error = problem.user_message()
                )
            }
            SshError::HostKeyMismatch { host, port } => ts!(
                "error.ssh.host_key_mismatch",
                endpoint = format_ssh_endpoint("", host, *port, EndpointPort::Always)
            ),
            SshError::AuthFailed => ts!("error.ssh.authentication_failed"),
            SshError::AuthCancelled => ts!("error.ssh.login_cancelled"),
            SshError::Cancelled => ts!("error.ssh.cancelled"),
            SshError::SftpError(problem) => ts!("error.ssh.sftp", error = problem.user_message()),
            SshError::SshDirCreationFailed(error) => {
                ts!("error.ssh.ssh_dir_creation_failed", error = error)
            }
        };
        message.to_string()
    }
}
