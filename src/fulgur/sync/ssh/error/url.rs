use crate::fulgur::i18n::ts;
use gpui_kit::SharedString;
use std::fmt;

/// Why a remote URL could not be parsed into a `RemoteSpec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlProblem {
    /// The URL is empty.
    Empty,
    /// The host part is empty.
    EmptyHost,
    /// A `:` follows the host with no port after it.
    EmptyPort,
    /// An IPv6 host opens a `[` that is never closed.
    UnclosedIpv6Bracket,
    /// The port is not a number between 0 and 65535, as typed by the user.
    InvalidPort(String),
    /// Text other than a port follows a bracketed IPv6 host, as typed by the user.
    InvalidIpv6Suffix(String),
}

impl fmt::Display for UrlProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UrlProblem::Empty => write!(f, "URL must not be empty"),
            UrlProblem::EmptyHost => write!(f, "Host must not be empty"),
            UrlProblem::EmptyPort => write!(f, "Port must not be empty"),
            UrlProblem::UnclosedIpv6Bracket => write!(f, "Unclosed '[' in IPv6 address"),
            UrlProblem::InvalidPort(port) => write!(f, "Invalid port: {port}"),
            UrlProblem::InvalidIpv6Suffix(suffix) => {
                write!(f, "Invalid IPv6 host suffix: {suffix}")
            }
        }
    }
}

impl UrlProblem {
    /// Describe the problem to the user in the active language.
    ///
    /// ### Returns
    /// - `SharedString`: The translated description
    #[must_use]
    pub fn user_message(&self) -> SharedString {
        match self {
            UrlProblem::Empty => ts!("error.ssh.url_problem.empty"),
            UrlProblem::EmptyHost => ts!("error.ssh.url_problem.empty_host"),
            UrlProblem::EmptyPort => ts!("error.ssh.url_problem.empty_port"),
            UrlProblem::UnclosedIpv6Bracket => ts!("error.ssh.url_problem.unclosed_ipv6_bracket"),
            UrlProblem::InvalidPort(port) => ts!("error.ssh.url_problem.invalid_port", port = port),
            UrlProblem::InvalidIpv6Suffix(suffix) => {
                ts!("error.ssh.url_problem.invalid_ipv6_suffix", suffix = suffix)
            }
        }
    }
}
