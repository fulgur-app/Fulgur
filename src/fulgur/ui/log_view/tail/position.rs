//! Identity and length of a tailed file on disk.

use std::fs::File;
use std::path::Path;

/// Identity of the file object behind a path, used to detect rename-based
/// rotation where the path is re-pointed at a different file.
///
/// On Unix this is the device and inode pair; on Windows it is the volume
/// serial number and file index pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogFileIdentity {
    device: u64,
    file_index: u64,
}

impl LogFileIdentity {
    /// Read the identity of an already opened file from its handle.
    ///
    /// ### Arguments
    /// - `file`: The opened file
    ///
    /// ### Returns
    /// - `Some(LogFileIdentity)`: The identity of the file object
    /// - `None`: If the platform could not report it
    #[cfg(unix)]
    pub(super) fn from_file(file: &File) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata().ok()?;
        Some(Self {
            device: metadata.dev(),
            file_index: metadata.ino(),
        })
    }

    /// Read the identity of an already opened file from its handle.
    ///
    /// ### Arguments
    /// - `file`: The opened file
    ///
    /// ### Returns
    /// - `Some(LogFileIdentity)`: The identity of the file object
    /// - `None`: If the platform could not report it
    #[cfg(windows)]
    #[allow(unsafe_code, reason = "GetFileInformationByHandle is a Win32 FFI call")]
    pub(super) fn from_file(file: &File) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is owned by `file` and stays valid for the call,
        // and `info` is a properly sized out-parameter.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
        Some(Self {
            device: u64::from(info.dwVolumeSerialNumber),
            file_index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        })
    }
}

/// The current position of a tailed file: its length and identity, both read
/// from a single opened handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogFilePosition {
    /// The byte length of the file
    pub byte_offset: u64,
    /// The identity of the file object, when the platform reports it
    pub identity: Option<LogFileIdentity>,
}

/// Read the length and identity of the file at a path.
///
/// ### Arguments
/// - `path`: The file to inspect
///
/// ### Returns
/// - `Some(LogFilePosition)`: The file length and identity
/// - `None`: If the file could not be opened or stat-ed
pub(in crate::fulgur::ui::log_view) fn log_file_position(path: &Path) -> Option<LogFilePosition> {
    let file = File::open(path).ok()?;
    Some(LogFilePosition {
        byte_offset: file.metadata().ok()?.len(),
        identity: LogFileIdentity::from_file(&file),
    })
}
