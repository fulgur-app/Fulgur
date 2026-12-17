use crate::fulgur::i18n::ts;
use std::fmt;

use super::url::{EndpointPort, format_ssh_endpoint};

/// All errors that can arise from SSH/SFTP operations.
#[derive(Debug)]
pub enum SshError {
    /// A user-supplied URL could not be parsed into a `RemoteSpec`.
    ParseError(String),
    /// TCP connection or SSH handshake failed.
    ConnectionFailed(String),
    /// Server's host key is in `known_hosts` but does not match.
    HostKeyMismatch { host: String, port: u16 },
    /// No agent identity, key, or password was accepted by the server.
    AuthFailed,
    /// The user cancelled a passphrase or login prompt.
    AuthCancelled,
    /// The user cancelled the operation before it reached the remote file.
    Cancelled,
    /// An SFTP-level error (open, read, write, rename, or unlink).
    SftpError(String),
    /// Local filesystem I/O error, e.g. when reading or writing `known_hosts`.
    IoError(String),
}

impl fmt::Display for SshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SshError::ParseError(msg) => write!(f, "Invalid remote URL: {msg}"),
            SshError::ConnectionFailed(msg) => write!(f, "Connection failed: {msg}"),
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
            SshError::SftpError(msg) => write!(f, "SFTP error: {msg}"),
            SshError::IoError(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl SshError {
    /// Describe the error to the user in the active language.
    ///
    /// ### Description
    /// `Display` stays English for the logs; this is the text notifications and
    /// dialogs show. Details coming from the SSH library or the server are passed
    /// through untranslated.
    ///
    /// ### Returns
    /// - `String`: The translated, user-facing message
    #[must_use]
    pub fn user_message(&self) -> String {
        let message = match self {
            SshError::ParseError(msg) => ts!("error.ssh.invalid_url", error = msg),
            SshError::ConnectionFailed(msg) => ts!("error.ssh.connection_failed", error = msg),
            SshError::HostKeyMismatch { host, port } => ts!(
                "error.ssh.host_key_mismatch",
                endpoint = format_ssh_endpoint("", host, *port, EndpointPort::Always)
            ),
            SshError::AuthFailed => ts!("error.ssh.authentication_failed"),
            SshError::AuthCancelled => ts!("error.ssh.login_cancelled"),
            SshError::Cancelled => ts!("error.ssh.cancelled"),
            SshError::SftpError(msg) => ts!("error.ssh.sftp", error = msg),
            SshError::IoError(msg) => ts!("error.ssh.io", error = msg),
        };
        message.to_string()
    }
}
