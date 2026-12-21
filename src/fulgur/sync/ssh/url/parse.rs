use super::RemoteSpec;
use crate::fulgur::sync::ssh::{
    DEFAULT_SSH_PORT, REMOTE_ROOT_PATH,
    error::{SshError, UrlProblem},
};
use zeroize::Zeroizing;

/// Parse a user-supplied string into a `RemoteSpec`.
///
/// ### Description
/// Accepted formats:
/// - `ssh://[user[:pass]@]host[:port]/absolute/path`
/// - `sftp://[user[:pass]@]host[:port]/absolute/path` (alias for `ssh://`)
/// - `ssh://[user[:pass]@]host[:port]` (host only, defaults to `/`)
/// - `[user@]host:/absolute/path` scp-style, absolute path
/// - `[user@]host:relative/path` scp-style, resolved relative to remote `$HOME`
/// - `[user@]host` scp-style host-only shorthand, defaults to `/`
///
/// IPv6 addresses must use bracket notation: `[::1]` or `[::1]:2222`.
///
/// ### Arguments
/// - `input`: Raw string from the URL input field; leading/trailing whitespace is trimmed.
///
/// ### Errors
/// Returns an `SshError::ParseError` if the input is empty or does not match any
/// of the accepted URL or scp-style formats.
///
/// ### Returns
/// - `Ok(RemoteSpec)`: Successfully parsed specification.
/// - `Err(SshError::ParseError)`: The input could not be understood.
pub fn parse_remote_url(input: &str) -> Result<RemoteSpec, SshError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(SshError::ParseError(UrlProblem::Empty));
    }

    if let Some(rest) = input
        .strip_prefix("ssh://")
        .or_else(|| input.strip_prefix("sftp://"))
    {
        parse_url_style(rest)
    } else {
        parse_scp_style(input)
    }
}

/// Parse the authority and path from the portion of a URL that follows the `ssh://` or `sftp://` scheme.
///
/// ### Arguments
/// - `rest`: Everything after the scheme prefix, e.g. `"user@host:22/path"`.
///
/// ### Returns
/// - `Ok(RemoteSpec)`: Successfully parsed specification.
/// - `Err(SshError::ParseError)`: Empty host or invalid port.
fn parse_url_style(rest: &str) -> Result<RemoteSpec, SshError> {
    let (authority, path) = if let Some(slash_idx) = rest.find('/') {
        (
            &rest[..slash_idx],
            normalize_url_style_path(&rest[slash_idx..]),
        )
    } else {
        (rest, REMOTE_ROOT_PATH.to_string())
    };
    if authority.is_empty() {
        return Err(SshError::ParseError(UrlProblem::EmptyHost));
    }

    let (userinfo, hostport) = match authority.rfind('@') {
        Some(idx) => (Some(&authority[..idx]), &authority[idx + 1..]),
        None => (None, authority),
    };

    let (host, port) = parse_hostport(hostport)?;

    let (user, password_in_url) = match userinfo {
        None => (None, None),
        Some(ui) => match ui.find(':') {
            None => (Some(ui.to_string()), None),
            Some(idx) => {
                let u = ui[..idx].to_string();
                let p = Zeroizing::new(ui[idx + 1..].to_string());
                (Some(u), Some(p))
            }
        },
    };

    Ok(RemoteSpec {
        host,
        port,
        user,
        path,
        password_in_url,
    })
}

/// Normalize URL-style path tokens back to runtime representation.
///
/// ### Arguments
/// - `path`: URL-style absolute path as parsed from an `ssh://` URL.
///
/// ### Returns
/// - `String`: Runtime path where `/~/...` is mapped back to `~/...`.
fn normalize_url_style_path(path: &str) -> String {
    if path == "/~" {
        "~".to_string()
    } else if let Some(relative) = path.strip_prefix("/~/") {
        format!("~/{relative}")
    } else {
        path.to_string()
    }
}

/// Parse a `[user@]host:path` scp-style string into a `RemoteSpec`.
///
/// ### Arguments
/// - `input`: Full input string (already confirmed to have no `ssh://` or `sftp://` prefix).
///
/// ### Returns
/// - `Ok(RemoteSpec)`: Successfully parsed specification; relative paths are prefixed with `~/`,
///   and host-only forms default to `/`.
/// - `Err(SshError::ParseError)`: Empty host or invalid port.
fn parse_scp_style(input: &str) -> Result<RemoteSpec, SshError> {
    let (authority, path) = if let Some(colon_idx) = find_scp_path_separator(input) {
        let authority = &input[..colon_idx];
        let raw_path = &input[colon_idx + 1..];
        if raw_path.is_empty() {
            (authority, REMOTE_ROOT_PATH.to_string())
        } else if raw_path.starts_with(REMOTE_ROOT_PATH) {
            (authority, raw_path.to_string())
        } else {
            (authority, format!("~/{raw_path}"))
        }
    } else {
        (input, REMOTE_ROOT_PATH.to_string())
    };

    let (user, host_str) = match authority.find('@') {
        Some(idx) => (Some(authority[..idx].to_string()), &authority[idx + 1..]),
        None => (None, authority),
    };

    let (host, port) = parse_hostport(host_str)?;

    Ok(RemoteSpec {
        host,
        port,
        user,
        path,
        password_in_url: None,
    })
}

/// Find the scp authority/path separator (`:`) outside bracketed IPv6 literals.
///
/// ### Arguments
/// - `input`: SCP-style input such as `user@host:/path` or `user@[::1]:/path`.
///
/// ### Returns
/// - `Some(usize)`: Byte index of the separator colon.
/// - `None`: No path separator was found outside IPv6 brackets.
fn find_scp_path_separator(input: &str) -> Option<usize> {
    let mut in_brackets = false;
    for (idx, ch) in input.char_indices() {
        match ch {
            '[' => in_brackets = true,
            ']' => in_brackets = false,
            ':' if !in_brackets => return Some(idx),
            _ => {}
        }
    }
    None
}

/// Split a `host[:port]` or `[ipv6_addr][:port]` string into a host and port pair.
///
/// ### Arguments
/// - `hostport`: Host-and-port substring, e.g. `"example.com:2222"` or `"[::1]:22"`.
///
/// ### Returns
/// - `Ok((String, u16))`: Parsed host and port; port defaults to 22 when absent.
/// - `Err(SshError::ParseError)`: Empty host, unclosed IPv6 bracket, or non-numeric port.
fn parse_hostport(hostport: &str) -> Result<(String, u16), SshError> {
    if hostport.is_empty() {
        return Err(SshError::ParseError(UrlProblem::EmptyHost));
    }

    if hostport.starts_with('[') {
        let close = hostport
            .find(']')
            .ok_or(SshError::ParseError(UrlProblem::UnclosedIpv6Bracket))?;
        let host = hostport[1..close].to_string();
        if host.is_empty() {
            return Err(SshError::ParseError(UrlProblem::EmptyHost));
        }
        let rest = &hostport[close + 1..];
        let port = if rest.is_empty() {
            DEFAULT_SSH_PORT
        } else if let Some(p) = rest.strip_prefix(':') {
            if p.is_empty() {
                return Err(SshError::ParseError(UrlProblem::EmptyPort));
            }
            p.parse::<u16>()
                .map_err(|_| SshError::ParseError(UrlProblem::InvalidPort(p.to_string())))?
        } else {
            return Err(SshError::ParseError(UrlProblem::InvalidIpv6Suffix(
                rest.to_string(),
            )));
        };
        return Ok((host, port));
    }

    match hostport.rfind(':') {
        None => Ok((hostport.to_string(), DEFAULT_SSH_PORT)),
        Some(idx) => {
            let host = &hostport[..idx];
            let port_str = &hostport[idx + 1..];
            if host.is_empty() {
                return Err(SshError::ParseError(UrlProblem::EmptyHost));
            }
            let port = port_str
                .parse::<u16>()
                .map_err(|_| SshError::ParseError(UrlProblem::InvalidPort(port_str.to_string())))?;
            Ok((host.to_string(), port))
        }
    }
}
