//! Which user the current process and the peers of the pipe run as.

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows::{
    Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, HANDLE, HLOCAL, LocalFree, STILL_ACTIVE},
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::Threading::{
            GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    core::PWSTR,
};

/// Read the user SID of a process, as a string.
///
/// ### Arguments
/// - `process`: A process handle with `PROCESS_QUERY_LIMITED_INFORMATION` access
///
/// ### Errors
/// Returns an `io::Error` if the process token cannot be opened or queried.
///
/// ### Returns
/// - `Ok(String)`: The SID of the user the process runs as, e.g. `S-1-5-21-...`
/// - `Err(io::Error)`: The token could not be opened or queried
///
/// ### Safety
/// `process` must be a valid process handle (or the current-process pseudo handle).
unsafe fn process_user_sid(process: HANDLE) -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: `token` is a valid out-pointer; the caller guarantees `process` is valid.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.map_err(io::Error::other)?;
    // SAFETY: `OpenProcessToken` succeeded, so `token` is an owned, open handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    let token = HANDLE(token.as_raw_handle());

    let mut length = 0u32;
    // SAFETY: a null buffer with a zero length only queries the required size.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut length) };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    // A `u64` buffer keeps `TOKEN_USER` (pointer-aligned) correctly aligned.
    let mut buffer = vec![0u64; (length as usize).div_ceil(size_of::<u64>())];
    // SAFETY: `buffer` holds at least `length` writable bytes.
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            length,
            &mut length,
        )
    }
    .map_err(io::Error::other)?;
    // SAFETY: `GetTokenInformation(TokenUser)` filled `buffer` with a `TOKEN_USER`.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };

    let mut sid = PWSTR::null();
    // SAFETY: `user.User.Sid` points into `buffer`, which outlives the call.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) }.map_err(io::Error::other)?;
    // SAFETY: on success `sid` is a NUL-terminated string allocated with `LocalAlloc`.
    let result = unsafe { sid.to_string() };
    // SAFETY: `sid` was allocated by `ConvertSidToStringSidW` and is not used afterwards.
    unsafe { LocalFree(Some(HLOCAL(sid.0.cast()))) };
    result.map_err(io::Error::other)
}

/// Read the user SID of the current process.
///
/// ### Errors
/// Returns an `io::Error` if the process token cannot be opened or queried.
///
/// ### Returns
/// - `Ok(String)`: The SID of the current user
/// - `Err(io::Error)`: The token could not be opened or queried
pub(super) fn current_user_sid() -> io::Result<String> {
    // SAFETY: `GetCurrentProcess` returns a pseudo handle that is always valid.
    unsafe { process_user_sid(GetCurrentProcess()) }
}

/// Who a peer process of the pipe runs as.
#[derive(Debug)]
pub(super) enum PeerUser {
    /// The process runs as the current user
    Current,
    /// The process runs as another user
    Other,
    /// The process has already exited, so its user can no longer be read
    Exited,
    /// The user of a still-running process could not be determined
    Unknown(io::Error),
}

/// Check whether a process has exited.
///
/// ### Arguments
/// - `process`: A process handle with `PROCESS_QUERY_LIMITED_INFORMATION` access
///
/// ### Returns
/// - `true`: The process has exited
/// - `false`: It is still running, or its state could not be read
///
/// ### Safety
/// `process` must be a valid process handle.
unsafe fn process_has_exited(process: HANDLE) -> bool {
    let mut exit_code = 0u32;
    // SAFETY: the caller guarantees `process` is valid; `exit_code` is a valid out-pointer.
    unsafe { GetExitCodeProcess(process, &mut exit_code) }.is_ok()
        && exit_code != STILL_ACTIVE.0.cast_unsigned()
}

/// Find out who a peer process of the pipe runs as.
///
/// ### Arguments
/// - `pid`: The id of the process to check
///
/// ### Returns
/// - `PeerUser`: The user the process runs as, or why it cannot be told
pub(super) fn peer_user(pid: u32) -> PeerUser {
    // SAFETY: `OpenProcess` has no pointer arguments.
    let process = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(process) => process,
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => return PeerUser::Exited,
        Err(e) => return PeerUser::Unknown(io::Error::other(e)),
    };
    // SAFETY: `OpenProcess` succeeded, so `process` is an owned, open handle.
    let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let process = HANDLE(process.as_raw_handle());
    // SAFETY: `process` is a valid handle opened with the required access right.
    let peer = unsafe { process_user_sid(process) };
    match (peer, current_user_sid()) {
        (Ok(peer), Ok(current)) if peer == current => PeerUser::Current,
        (Ok(_), Ok(_)) => PeerUser::Other,
        // SAFETY: `process` is still open, with the access `GetExitCodeProcess` needs.
        (Err(_), Ok(_)) if unsafe { process_has_exited(process) } => PeerUser::Exited,
        (Err(e), _) | (_, Err(e)) => PeerUser::Unknown(e),
    }
}

/// Check whether a process runs as the current user.
///
/// ### Arguments
/// - `pid`: The id of the process to check
///
/// ### Returns
/// - `true`: The process runs as the current user
/// - `false`: It runs as another user, has exited, or its user could not be determined
pub(super) fn process_is_current_user(pid: u32) -> bool {
    match peer_user(pid) {
        PeerUser::Current => true,
        PeerUser::Other => false,
        PeerUser::Exited => {
            log::warn!("Single-instance: peer process {pid} has already exited");
            false
        }
        PeerUser::Unknown(e) => {
            log::warn!("Single-instance: cannot read the user of process {pid}: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PeerUser, peer_user};

    /// A process id past the end of any process id table, so it never resolves
    ///
    /// The id of an exited process resolves the same way once the last handle to it
    /// is closed. Spawning and waiting for a real child cannot reproduce that
    /// reliably: another process (antivirus, console host) may still hold a handle
    /// to it, and a parallel test may be handed the freed id.
    const RELEASED_PID: u32 = 0xFFFF_FFFC;

    #[test]
    fn test_peer_user_reports_a_released_process_id_as_exited() {
        let peer = peer_user(RELEASED_PID);

        assert!(matches!(peer, PeerUser::Exited), "got {peer:?}");
    }

    #[test]
    fn test_peer_user_reports_the_current_process_as_current_user() {
        let peer = peer_user(std::process::id());

        assert!(matches!(peer, PeerUser::Current), "got {peer:?}");
    }
}
