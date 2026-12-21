use super::RemoteSpec;
use crate::fulgur::sync::ssh::DEFAULT_SSH_PORT;

/// Build a stable `ssh://` URL from a `RemoteSpec` for persistence and recents.
///
/// ### Description
/// The generated URL never includes a password. Home-relative paths (`~/...`)
/// are encoded as `/~/...` so they can be round-tripped back to `~/...` by
/// `parse_remote_url`.
///
/// ### Arguments
/// - `spec`: Remote file metadata to encode.
///
/// ### Returns
/// - `String`: Canonical URL that can be fed back into `parse_remote_url`.
#[must_use]
pub fn format_remote_url(spec: &RemoteSpec) -> String {
    format_url(spec, true)
}

/// Build the `ssh://` URL a `RemoteSpec` is remembered under in the remote history.
///
/// ### Arguments
/// - `spec`: Remote location to encode.
///
/// ### Returns
/// - `String`: Canonical URL that can be fed back into `parse_remote_url`.
#[must_use]
pub fn format_remote_history_url(spec: &RemoteSpec) -> String {
    format_url(spec, spec.port != DEFAULT_SSH_PORT)
}

/// Build an `ssh://` URL from a `RemoteSpec`, never including a password.
///
/// ### Arguments
/// - `spec`: Remote location to encode.
/// - `include_port`: Whether the port is written into the authority.
///
/// ### Returns
/// - `String`: URL that can be fed back into `parse_remote_url`.
fn format_url(spec: &RemoteSpec, include_port: bool) -> String {
    let host = format_host_for_url(&spec.host);
    let user_prefix = match spec.user.as_deref() {
        Some(user) if !user.is_empty() => format!("{user}@"),
        _ => String::new(),
    };
    let port_suffix = if include_port {
        format!(":{}", spec.port)
    } else {
        String::new()
    };
    let path = format_path_for_url(&spec.path);
    format!("ssh://{user_prefix}{host}{port_suffix}{path}")
}

/// Convert a runtime path into a URL path segment.
///
/// ### Arguments
/// - `path`: Runtime remote path.
///
/// ### Returns
/// - `String`: URL-ready absolute path.
fn format_path_for_url(path: &str) -> String {
    if let Some(relative) = path.strip_prefix("~/") {
        format!("/~/{relative}")
    } else if path == "~" {
        "/~".to_string()
    } else if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

/// Format hosts in URL authority form (wrap IPv6 literals with brackets).
///
/// ### Arguments
/// - `host`: Raw host or address.
///
/// ### Returns
/// - `String`: URL authority-safe host string.
pub(crate) fn format_host_for_url(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') && !host.ends_with(']') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// When an SSH endpoint label writes its port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointPort {
    /// Always write `:port`, as progress notifications, logs and errors do.
    Always,
    /// Omit the port when it is `DEFAULT_SSH_PORT`, as dialogs do.
    UnlessDefault,
}

/// Build the `[user@]host[:port]` label every SSH message and dialog shows for an endpoint.
///
/// ### Arguments
/// - `user`: Username; an empty string omits the `user@` prefix.
/// - `host`: Remote host or IP; IPv6 literals are bracketed so the port stays unambiguous.
/// - `port`: SSH port.
/// - `port_display`: Whether the default port is written.
///
/// ### Returns
/// - `String`: The endpoint label.
#[must_use]
pub fn format_ssh_endpoint(
    user: &str,
    host: &str,
    port: u16,
    port_display: EndpointPort,
) -> String {
    let host = format_host_for_url(host);
    let user_prefix = if user.is_empty() {
        String::new()
    } else {
        format!("{user}@")
    };
    let omit_port = port_display == EndpointPort::UnlessDefault && port == DEFAULT_SSH_PORT;
    if omit_port {
        format!("{user_prefix}{host}")
    } else {
        format!("{user_prefix}{host}:{port}")
    }
}
