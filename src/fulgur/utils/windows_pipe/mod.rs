//! Windows named-pipe transport for the single-instance channel.
//!
//! The pipe is private to the user at every level:
//! - its name embeds the user SID and the logon session id, so two accounts (or two
//!   sessions of the same account) never share a channel;
//! - its DACL grants access to the current user only, and remote clients are rejected;
//! - the first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a pipe
//!   pre-created by another process is never joined by the listener;
//! - both ends check that the peer process runs as the same user, so a squatted pipe
//!   is not trusted by a client and a foreign client is dropped by the listener; a
//!   client that exited before the listener looked it up is accepted, since only the
//!   current user can open the pipe.
//!
//! Connected ends are returned as `std::fs::File`, whose `Read` / `Write` map to
//! `ReadFile` / `WriteFile` and which closes the pipe handle on drop.
#![allow(
    unsafe_code,
    reason = "Win32 named-pipe, token and security-descriptor FFI calls"
)]

mod client;
mod peer;
mod server;

pub use client::{allow_server_foreground, connect, connect_trusted};
pub use server::PipeListener;

use peer::current_user_sid;
use std::io;
use windows::Win32::System::{RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId};

/// Build the name of the single-instance pipe of the current user, session and installation.
///
/// ### Arguments
/// - `instance_id`: Identifier of the configuration directory, so an installed
///   Fulgur, a portable Fulgur and a `-d` development instance never share a pipe
///
/// ### Errors
/// Returns an `io::Error` if the user SID or the session id cannot be queried.
///
/// ### Returns
/// - `Ok(String)`: The pipe name, e.g. `\\.\pipe\Fulgur-S-1-5-21-...-1-0123456789abcdef`
/// - `Err(io::Error)`: The user SID or the session id could not be queried
pub fn pipe_name(instance_id: &str) -> io::Result<String> {
    let sid = current_user_sid()?;
    let mut session = 0u32;
    // SAFETY: `session` is a valid out-pointer for the duration of the call.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }
        .map_err(io::Error::other)?;
    Ok(format!(r"\\.\pipe\Fulgur-{sid}-{session}-{instance_id}"))
}
