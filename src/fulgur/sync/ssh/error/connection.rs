use crate::fulgur::i18n::ts;
use gpui_kit::SharedString;
use std::fmt;

/// Why the connection to an SSH server could not be established.
///
/// Library and system error texts are kept as untranslated details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionProblem {
    /// libssh2 failed (session setup, handshake, `known_hosts` collection); holds its message.
    Ssh(String),
    /// The host name did not resolve.
    Resolve { endpoint: String, error: String },
    /// The host name resolved to no address.
    NoAddresses { endpoint: String },
    /// No resolved address accepted the TCP connection; holds the last system error.
    Tcp(String),
    /// The server sent no host key during the handshake.
    NoHostKey,
    /// The user refused to trust the server's unknown host key.
    HostKeyRejected { endpoint: String },
    /// The server's host key is not in SSH wire format, so it cannot be saved.
    UnrecognizedHostKey,
    /// The user's `known_hosts` file could not be opened.
    KnownHostsOpen(String),
    /// The user's `known_hosts` file could not be read.
    KnownHostsRead(String),
    /// The user's `known_hosts` file could not be written.
    KnownHostsWrite(String),
    /// An authentication request failed for a reason other than a rejection.
    AuthRequest(String),
    /// The home directory, which holds the SSH trust storage, is not set.
    HomeUnresolved,
    /// The home directory is set to a relative path.
    HomeNotAbsolute,
}

/// Environment variables that locate the home directory on this platform.
const HOME_VARIABLES: &str = if cfg!(windows) {
    "USERPROFILE or HOMEDRIVE/HOMEPATH"
} else {
    "HOME"
};

impl fmt::Display for ConnectionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectionProblem::Ssh(error) | ConnectionProblem::Tcp(error) => write!(f, "{error}"),
            ConnectionProblem::Resolve { endpoint, error } => {
                write!(f, "Cannot resolve {endpoint}: {error}")
            }
            ConnectionProblem::NoAddresses { endpoint } => {
                write!(f, "No addresses found for {endpoint}")
            }
            ConnectionProblem::NoHostKey => write!(f, "Server provided no host key"),
            ConnectionProblem::HostKeyRejected { endpoint } => {
                write!(f, "Host key rejected for {endpoint}")
            }
            ConnectionProblem::UnrecognizedHostKey => write!(
                f,
                "Server host key is not in a recognizable SSH wire format"
            ),
            ConnectionProblem::KnownHostsOpen(error) => {
                write!(f, "Failed to open known_hosts: {error}")
            }
            ConnectionProblem::KnownHostsRead(error) => {
                write!(f, "Failed to read known_hosts: {error}")
            }
            ConnectionProblem::KnownHostsWrite(error) => {
                write!(f, "Failed to write known_hosts: {error}")
            }
            ConnectionProblem::AuthRequest(error) => {
                write!(f, "SSH authentication request failed: {error}")
            }
            ConnectionProblem::HomeUnresolved => write!(
                f,
                "Cannot resolve the home directory for SSH trust storage. \
                 Set {HOME_VARIABLES} and retry."
            ),
            ConnectionProblem::HomeNotAbsolute => write!(
                f,
                "Resolved home directory is not an absolute path; \
                 cannot use it for SSH trust storage."
            ),
        }
    }
}

impl ConnectionProblem {
    /// Describe the problem to the user in the active language.
    ///
    /// ### Returns
    /// - `SharedString`: The translated description, with library errors left as is
    #[must_use]
    pub fn user_message(&self) -> SharedString {
        match self {
            ConnectionProblem::Ssh(error) | ConnectionProblem::Tcp(error) => {
                SharedString::from(error.clone())
            }
            ConnectionProblem::Resolve { endpoint, error } => ts!(
                "error.ssh.connection_problem.resolve",
                endpoint = endpoint,
                error = error
            ),
            ConnectionProblem::NoAddresses { endpoint } => {
                ts!(
                    "error.ssh.connection_problem.no_addresses",
                    endpoint = endpoint
                )
            }
            ConnectionProblem::NoHostKey => ts!("error.ssh.connection_problem.no_host_key"),
            ConnectionProblem::HostKeyRejected { endpoint } => ts!(
                "error.ssh.connection_problem.host_key_rejected",
                endpoint = endpoint
            ),
            ConnectionProblem::UnrecognizedHostKey => {
                ts!("error.ssh.connection_problem.unrecognized_host_key")
            }
            ConnectionProblem::KnownHostsOpen(error) => {
                ts!(
                    "error.ssh.connection_problem.known_hosts_open",
                    error = error
                )
            }
            ConnectionProblem::KnownHostsRead(error) => {
                ts!(
                    "error.ssh.connection_problem.known_hosts_read",
                    error = error
                )
            }
            ConnectionProblem::KnownHostsWrite(error) => {
                ts!(
                    "error.ssh.connection_problem.known_hosts_write",
                    error = error
                )
            }
            ConnectionProblem::AuthRequest(error) => {
                ts!("error.ssh.connection_problem.auth_request", error = error)
            }
            ConnectionProblem::HomeUnresolved if cfg!(windows) => {
                ts!("error.ssh.connection_problem.home_unresolved_windows")
            }
            ConnectionProblem::HomeUnresolved => {
                ts!("error.ssh.connection_problem.home_unresolved")
            }
            ConnectionProblem::HomeNotAbsolute => {
                ts!("error.ssh.connection_problem.home_not_absolute")
            }
        }
    }
}
