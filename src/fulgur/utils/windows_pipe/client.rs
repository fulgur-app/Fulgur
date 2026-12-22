//! Connecting end of the single-instance pipe.

use super::peer::process_is_current_user;
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{ERROR_PIPE_BUSY, HANDLE},
    Storage::FileSystem::SECURITY_IDENTIFICATION,
    System::Pipes::GetNamedPipeServerProcessId,
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

/// Maximum time a client waits for a free pipe instance when all are busy.
const CONNECT_BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// Delay between two connection attempts while all pipe instances are busy.
const CONNECT_BUSY_RETRY: Duration = Duration::from_millis(50);

/// Open the client end of the pipe, waiting briefly while all instances are busy.
///
/// The server cannot impersonate the client beyond identification level.
///
/// ### Arguments
/// - `name`: The pipe name
///
/// ### Errors
/// Returns an `io::Error` if the pipe does not exist, stays busy past the
/// timeout, or cannot be opened.
///
/// ### Returns
/// - `Ok(File)`: The client end of the pipe, open for writing
/// - `Err(io::Error)`: The pipe could not be opened
pub fn connect(name: &str) -> io::Result<File> {
    let deadline = Instant::now() + CONNECT_BUSY_TIMEOUT;
    loop {
        match OpenOptions::new()
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(name)
        {
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0.cast_signed())
                    && Instant::now() < deadline =>
            {
                thread::sleep(CONNECT_BUSY_RETRY);
            }
            result => return result,
        }
    }
}

/// Open the client end of the pipe and check that its server runs as the current user.
///
/// ### Arguments
/// - `name`: The pipe name
///
/// ### Errors
/// Returns an `io::Error` if the pipe cannot be opened, or with
/// `PermissionDenied` if the server is not a process of the current user
/// (e.g. another account created the pipe first).
///
/// ### Returns
/// - `Ok(File)`: A connection to a server running as the current user
/// - `Err(io::Error)`: No trusted server is listening
pub fn connect_trusted(name: &str) -> io::Result<File> {
    let connection = connect(name)?;
    let pid = server_process_id(&connection)?;
    if !process_is_current_user(pid) {
        log::warn!("Single-instance: ignoring pipe served by process {pid} of another user");
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("pipe server process {pid} does not run as the current user"),
        ));
    }
    Ok(connection)
}

/// Query the id of the process serving a connected pipe.
///
/// ### Arguments
/// - `connection`: The client end of a connected pipe
///
/// ### Errors
/// - Returns an `io::Error` if Windows cannot report the server process.
///
/// ### Returns
/// - `Ok(u32)`: The server process id
/// - `Err(io::Error)`: The server process id could not be queried
fn server_process_id(connection: &File) -> io::Result<u32> {
    let mut pid = 0u32;
    // SAFETY: `connection` owns a connected pipe handle; `pid` is a valid out-pointer.
    unsafe { GetNamedPipeServerProcessId(HANDLE(connection.as_raw_handle()), &mut pid) }
        .map_err(io::Error::other)?;
    Ok(pid)
}

/// Let the process serving a connected pipe bring its window to the foreground.
///
/// ### Arguments
/// - `connection`: The client end of a pipe connected to the running instance
pub fn allow_server_foreground(connection: &File) {
    let result = server_process_id(connection).and_then(|pid| {
        // SAFETY: `AllowSetForegroundWindow` only reads its process id argument.
        unsafe { AllowSetForegroundWindow(pid) }.map_err(io::Error::other)
    });
    if let Err(e) = result {
        log::debug!("Single-instance: could not hand the foreground to the running instance: {e}");
    }
}
