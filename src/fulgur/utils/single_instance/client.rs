//! Client side of the single-instance IPC: a new process forwards its launch to
//! the running instance.

use super::transport::connect;
use crate::fulgur::utils::ipc_protocol::{command_line, file_line};
use std::{
    io::{self, Write},
    path::PathBuf,
};

/// Write one file line per path to a connection to the running instance.
///
/// ### Arguments
/// - `stream`: The connection to the running instance
/// - `paths`: The file paths to forward
/// - `read_only`: Whether the running instance must open these files read-only
///
/// ### Errors
/// Returns an `io::Error` if a line cannot be written or flushed.
///
/// ### Returns
/// - `Ok(())`: Every line was written
/// - `Err(io::Error)`: The connection failed before every line was written
pub(super) fn forward_files(
    mut stream: impl Write,
    paths: &[PathBuf],
    read_only: bool,
) -> io::Result<()> {
    for path in paths {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        writeln!(stream, "{}", file_line(&path, read_only))?;
    }
    stream.flush()
}

/// Try to forward `paths` to an already-running Fulgur instance.
///
/// Connects to the listener started by the primary instance. If the
/// connection succeeds the paths are written one per line and the caller
/// should exit immediately. If the connection is refused this is the first
/// instance and the caller should continue normally.
///
/// ### Arguments
/// - `paths`: The file paths to forward to the running instance
/// - `read_only`: Whether the running instance must open these files read-only
///
/// ### Returns
/// - `true`: Another instance was found and the paths were forwarded - caller should exit
/// - `false`: No existing instance is running, or forwarding failed - caller should continue
#[must_use]
pub fn try_forward_to_existing_instance(paths: &[PathBuf], read_only: bool) -> bool {
    let Ok(stream) = connect() else {
        return false;
    };
    match forward_files(stream, paths, read_only) {
        Ok(()) => {
            log::info!(
                "Single-instance: forwarded {} path(s) to running instance",
                paths.len()
            );
            true
        }
        Err(e) => {
            log::warn!("Single-instance: forwarding paths failed, starting normally: {e}");
            false
        }
    }
}

/// Try to send a command to an already-running Fulgur instance.
///
/// Writes a single `CMD:<cmd>` line (e.g. `CMD:new-tab`) to the running
/// instance's listener. If the write succeeds the command has been delivered
/// and the caller should exit immediately. If there is no existing instance,
/// or the write fails, the caller should start normally.
///
/// ### Arguments
/// - `cmd`: The command identifier to send (e.g. `"new-tab"`, `"new-window"`)
///
/// ### Returns
/// - `true`: Another instance was found and the command was forwarded - caller should exit
/// - `false`: No existing instance is running, or sending failed - caller should continue
#[must_use]
pub fn try_send_command_to_existing_instance(cmd: &str) -> bool {
    let Ok(mut stream) = connect() else {
        return false;
    };
    match writeln!(stream, "{}", command_line(cmd)).and_then(|()| stream.flush()) {
        Ok(()) => {
            log::info!("Single-instance: forwarded command '{cmd}' to running instance");
            true
        }
        Err(e) => {
            log::warn!("Single-instance: sending command '{cmd}' failed, starting normally: {e}");
            false
        }
    }
}
