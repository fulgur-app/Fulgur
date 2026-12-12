//! Platform channel of the single-instance IPC: a named pipe on Windows, a
//! private Unix domain socket on Linux and macOS.

#[cfg(target_os = "windows")]
use crate::fulgur::utils::windows_pipe;
#[cfg(target_os = "windows")]
pub(super) use crate::fulgur::utils::windows_pipe::PipeListener as IpcListener;
use crate::fulgur::utils::{instance_key, paths};
#[cfg(target_os = "windows")]
pub(super) use std::fs::File as IpcStream;
use std::io;
#[cfg(unix)]
pub(super) use std::os::unix::net::{UnixListener as IpcListener, UnixStream as IpcStream};
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::{path::PathBuf, time::Duration};

/// Read timeout of an accepted Unix socket connection, bounding the lifetime of
/// its reader thread when a client never closes.
#[cfg(unix)]
const IPC_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Resolve the name of this installation's IPC pipe.
///
/// ### Errors
/// Returns an `io::Error` if the configuration directory, the user SID or the
/// session id cannot be resolved.
///
/// ### Returns
/// - `Ok(String)`: The pipe name, scoped to the user, session and configuration directory
/// - `Err(io::Error)`: The pipe name could not be built
#[cfg(target_os = "windows")]
fn pipe_name() -> io::Result<String> {
    let config_dir = paths::config_dir().map_err(io::Error::other)?;
    windows_pipe::pipe_name(&instance_key::instance_id(&config_dir))
}

/// Resolve the path of the Unix domain socket used for IPC.
///
/// ### Returns
/// - `Ok(PathBuf)`: The socket path derived from the configuration directory
/// - `Err(io::Error)`: The configuration directory could not be resolved
#[cfg(unix)]
fn socket_path() -> io::Result<PathBuf> {
    let config_dir = paths::config_dir().map_err(io::Error::other)?;
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute());
    let fallback_dir = if crate::fulgur::utils::portable::is_portable() {
        std::env::temp_dir()
    } else {
        config_dir.clone()
    };
    Ok(instance_key::socket_path(
        &config_dir,
        runtime_dir.as_deref(),
        &fallback_dir,
    ))
}

/// Connect to the IPC listener of the running instance.
///
/// On Windows the pipe server must run as the current user, otherwise the pipe
/// is treated as absent so this process starts normally. A trusted server is
/// then allowed to take the foreground, so the window it activates for the
/// forwarded message comes to the front.
///
/// ### Returns
/// - `Ok(IpcStream)`: A connection to the running instance
/// - `Err(io::Error)`: No trusted instance is listening
pub(super) fn connect() -> io::Result<IpcStream> {
    #[cfg(target_os = "windows")]
    return windows_pipe::connect_trusted(&pipe_name()?)
        .inspect(windows_pipe::allow_server_foreground);
    #[cfg(unix)]
    return IpcStream::connect(socket_path()?);
}

/// Connect to this instance's own listener so a pending `accept` returns on shutdown.
pub(super) fn unblock_own_listener() {
    #[cfg(target_os = "windows")]
    if let Ok(name) = pipe_name() {
        let _ = windows_pipe::connect(&name);
    }
    #[cfg(unix)]
    if let Ok(path) = socket_path() {
        let _ = IpcStream::connect(path);
    }
}

/// Bind the IPC listener of this instance.
///
/// ### Returns
/// - `Ok(IpcListener)`: The bound listener
/// - `Err(io::Error)`: The listener could not be bound
pub(super) fn bind() -> io::Result<IpcListener> {
    #[cfg(target_os = "windows")]
    return IpcListener::bind(&pipe_name()?);
    #[cfg(unix)]
    return bind_socket(&socket_path()?);
}

/// Wait for the next connection on the IPC listener.
///
/// ### Arguments
/// - `listener`: The bound listener
///
/// ### Returns
/// - `Ok(IpcStream)`: The accepted connection
/// - `Err(io::Error)`: The accept failed, or (Windows) the client was not trusted
pub(super) fn accept(listener: &mut IpcListener) -> io::Result<IpcStream> {
    #[cfg(target_os = "windows")]
    return listener.accept();
    #[cfg(unix)]
    return listener.accept().map(|(stream, _)| {
        if let Err(e) = stream.set_read_timeout(Some(IPC_READ_TIMEOUT)) {
            log::warn!("Could not set the IPC connection read timeout: {e}");
        }
        stream
    });
}

/// Bind a Unix domain socket listener, recovering from a crashed instance.
///
/// ### Arguments
/// - `path`: The socket path to bind
///
/// ### Returns
/// - `Ok(IpcListener)`: The bound listener
/// - `Err(io::Error)`: The listener could not be bound, or another instance is listening
#[cfg(unix)]
pub(super) fn bind_socket(path: &Path) -> io::Result<IpcListener> {
    match IpcListener::bind(path) {
        Err(e) if e.kind() == io::ErrorKind::AddrInUse && IpcStream::connect(path).is_err() => {
            log::info!("Removing stale single-instance socket: {}", path.display());
            std::fs::remove_file(path)?;
            IpcListener::bind(path)
        }
        result => result,
    }
}
