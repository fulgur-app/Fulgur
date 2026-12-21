//! Listening end of the single-instance pipe.

use super::peer::{PeerUser, current_user_sid, peer_user};
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle},
};
use windows::{
    Win32::{
        Foundation::{ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        },
    },
    core::HSTRING,
};

/// Size of the inbound buffer of each pipe instance.
const PIPE_BUFFER_SIZE: u32 = 64 * 1024;

/// Create one instance of the pipe, accessible to the current user only.
///
/// ### Arguments
/// - `name`: The pipe name
/// - `first`: Whether this must be the first instance; creation then fails if the
///   pipe already exists, whoever created it
///
/// ### Errors
/// Returns an `io::Error` if the security descriptor cannot be built or the pipe
/// instance cannot be created (including when `first` is set and the pipe exists).
///
/// ### Returns
/// - `Ok(File)`: The server end of the new instance, waiting for a client
/// - `Err(io::Error)`: The instance could not be created
fn create_instance(name: &str, first: bool) -> io::Result<File> {
    let sid = current_user_sid()?;
    let attributes_length =
        u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).map_err(io::Error::other)?;
    // Protected DACL with one ACE: generic all for the current user.
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})"));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` is a valid out-pointer for the duration of the call.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &sddl,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(io::Error::other)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: attributes_length,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let open_mode = if first {
        PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        PIPE_ACCESS_INBOUND
    };
    // SAFETY: `attributes` and its descriptor stay alive for the duration of the call.
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            PIPE_BUFFER_SIZE,
            0,
            Some(&attributes),
        )
    };
    let create_error = io::Error::last_os_error();
    // SAFETY: the descriptor was allocated by the conversion above; the kernel has
    // copied it into the pipe object, so it is no longer needed.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if handle.is_invalid() {
        return Err(create_error);
    }
    // SAFETY: `CreateNamedPipeW` succeeded, so `handle` is an owned, open handle.
    Ok(unsafe { File::from_raw_handle(handle.0) })
}

/// Server side of the single-instance pipe.
///
/// Always holds one instance waiting for a client. Each accepted client gets
/// its own instance, so a slow or stuck client never blocks the next one.
pub struct PipeListener {
    /// The pipe name
    name: String,
    /// The instance waiting for the next client
    pending: File,
}

impl PipeListener {
    /// Create the pipe, failing if it already exists.
    ///
    /// ### Arguments
    /// - `name`: The pipe name
    ///
    /// ### Errors
    /// Returns an `io::Error` if the pipe already exists (another instance is
    /// listening, or another process squats the name) or cannot be created.
    ///
    /// ### Returns
    /// - `Ok(PipeListener)`: The listener, ready to accept clients
    /// - `Err(io::Error)`: The pipe could not be created
    pub fn bind(name: &str) -> io::Result<Self> {
        Ok(Self {
            name: name.to_string(),
            pending: create_instance(name, true)?,
        })
    }

    /// Wait for the next client and return its connection.
    ///
    /// ### Errors
    /// Returns an `io::Error` if waiting for a client fails, the next pipe
    /// instance cannot be created, or the client runs as another user or its
    /// user cannot be read (its connection is then closed). A client that has
    /// already exited is accepted: the pipe's DACL only admits the current user.
    ///
    /// ### Returns
    /// - `Ok(File)`: The connection to a client running as the current user
    /// - `Err(io::Error)`: No trusted client connection could be obtained
    pub fn accept(&mut self) -> io::Result<File> {
        // SAFETY: `pending` owns an open pipe handle; the call is synchronous.
        match unsafe { ConnectNamedPipe(HANDLE(self.pending.as_raw_handle()), None) } {
            Ok(()) => {}
            // The client connected (or connected and already closed) between the
            // instance creation and this call: its data is still readable.
            Err(e)
                if e.code() == ERROR_PIPE_CONNECTED.to_hresult()
                    || e.code() == ERROR_NO_DATA.to_hresult() => {}
            Err(e) => return Err(io::Error::other(e)),
        }
        let next = create_instance(&self.name, false)?;
        let connection = std::mem::replace(&mut self.pending, next);

        let mut pid = 0u32;
        // SAFETY: `connection` owns a connected pipe handle; `pid` is a valid out-pointer.
        unsafe { GetNamedPipeClientProcessId(HANDLE(connection.as_raw_handle()), &mut pid) }
            .map_err(io::Error::other)?;
        match peer_user(pid) {
            PeerUser::Current => Ok(connection),
            // A forwarding client exits as soon as it has written, possibly before
            // this lookup. The pipe's DACL only lets the current user open it, so a
            // client that is already gone is still one of the current user's.
            PeerUser::Exited => {
                log::debug!("Single-instance: client process {pid} exited before its check");
                Ok(connection)
            }
            PeerUser::Other => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("rejected client process {pid} not running as the current user"),
            )),
            PeerUser::Unknown(e) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("rejected client process {pid} whose user cannot be read: {e}"),
            )),
        }
    }
}
