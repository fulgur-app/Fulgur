use super::paths::{
    join_remote_path, normalize_remote_path, parent_remote_path, resolve_home_relative_path,
};
use super::version::RemoteFileVersion;
use crate::fulgur::sync::ssh::REMOTE_ROOT_PATH;
use crate::fulgur::sync::ssh::error::{SftpProblem, SshError};
use crate::fulgur::sync::ssh::session::SshSession;
use ssh2::ErrorCode;
use std::io::Read;
use std::path::Path;

/// Largest remote file, in bytes, that Fulgur reads into an editor buffer.
pub const MAX_REMOTE_FILE_BYTES: u64 = 1024 * 1024 * 1024;

/// Largest number of entries a remote directory listing returns.
pub const MAX_REMOTE_DIRECTORY_ENTRIES: usize = 500;

/// SFTP status code of a path that does not exist.
const SFTP_NO_SUCH_FILE: i32 = 2;

/// POSIX mask selecting the file type bits of a mode.
const MODE_TYPE_MASK: u32 = 0o170_000;
/// POSIX file type bits of a directory.
const MODE_TYPE_DIRECTORY: u32 = 0o040_000;
/// POSIX file type bits of a regular file.
const MODE_TYPE_REGULAR: u32 = 0o100_000;

/// Read a regular file from the remote host via SFTP.
///
/// ### Arguments
/// - `session`: Established SSH session with SFTP subsystem.
/// - `remote_path`: Absolute or home-relative (`~/...`) path on the remote host.
/// - `before_read`: Called with the size reported by the server once the file is
///   known to be readable, before its contents are transferred.
///
/// ### Errors
/// - Returns an `SshError::SftpError` when the remote home directory cannot be resolved,
///   when the path cannot be inspected or opened (missing, permission denied), when it
///   is not a regular file, when it is larger than `MAX_REMOTE_FILE_BYTES`, or when an
///   I/O error occurs while reading.
///
/// ### Returns
/// - `Ok((Vec<u8>, RemoteFileVersion))`: Raw file contents, and the version the file was
///   before the read. A file changed during the read therefore differs from it.
/// - `Err(SshError::SftpError)`: The file was refused or could not be read.
pub fn read_remote_file(
    session: &SshSession,
    remote_path: &str,
    before_read: impl FnOnce(u64),
) -> Result<(Vec<u8>, RemoteFileVersion), SshError> {
    let remote_path = resolve_home_relative_path(session, remote_path)?;
    let path = Path::new(&remote_path);
    let stat = session
        .sftp
        .stat(path)
        .map_err(|e| cannot_inspect_error(&remote_path, &e))?;
    if let Some(perm) = stat.perm
        && !matches!(remote_path_kind_from_mode(perm), RemotePathKind::File)
    {
        return Err(not_regular_file_error(&remote_path));
    }
    let reported_size = stat.size.unwrap_or(0);
    if reported_size > MAX_REMOTE_FILE_BYTES {
        return Err(file_too_large_error(&remote_path));
    }
    before_read(reported_size);

    let file = session.sftp.open(path).map_err(|e| {
        SshError::SftpError(SftpProblem::Open {
            path: remote_path.clone(),
            error: e.to_string(),
        })
    })?;
    let bytes = read_bounded(file, MAX_REMOTE_FILE_BYTES, &remote_path)?;
    Ok((bytes, RemoteFileVersion::from_stat(&stat)))
}

/// Read a stream to its end, refusing it once it exceeds a byte limit.
///
/// ### Arguments
/// - `reader`: The stream to read.
/// - `limit`: Largest accepted length, in bytes.
/// - `remote_path`: Path named in the error messages.
///
/// ### Errors
/// - Returns an `SshError::SftpError` when the stream is longer than `limit`, or when
///   an I/O error occurs while reading.
///
/// ### Returns
/// - `Ok(Vec<u8>)`: The whole stream, at most `limit` bytes long.
/// - `Err(SshError::SftpError)`: The stream is too long or could not be read.
fn read_bounded(reader: impl Read, limit: u64, remote_path: &str) -> Result<Vec<u8>, SshError> {
    let mut buf = Vec::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| {
            SshError::SftpError(SftpProblem::Read {
                path: remote_path.to_string(),
                error: e.to_string(),
            })
        })?;
    if buf.len() as u64 > limit {
        return Err(file_too_large_error(remote_path));
    }
    Ok(buf)
}

/// Build the error returned for a remote path that is not a regular file.
///
/// ### Arguments
/// - `remote_path`: The refused path.
///
/// ### Returns
/// - `SshError::SftpError`: The error naming the path.
#[must_use]
pub fn not_regular_file_error(remote_path: &str) -> SshError {
    SshError::SftpError(SftpProblem::NotRegularFile {
        path: remote_path.to_string(),
    })
}

/// Build the error returned for a remote file larger than `MAX_REMOTE_FILE_BYTES`.
///
/// ### Arguments
/// - `remote_path`: The refused path.
///
/// ### Returns
/// - `SshError::SftpError`: The error naming the path and the limit.
fn file_too_large_error(remote_path: &str) -> SshError {
    SshError::SftpError(SftpProblem::TooLarge {
        path: remote_path.to_string(),
        limit_mib: MAX_REMOTE_FILE_BYTES / (1024 * 1024),
    })
}

/// Type classification for a remote SFTP path.
#[derive(Debug, PartialEq, Eq)]
pub enum RemotePathKind {
    /// Path points to a regular file.
    File,
    /// Path points to a directory.
    Directory,
    /// Path points to something else: a character or block device, a FIFO or a socket.
    Other,
    /// Path does not exist on the remote host.
    Missing,
}

/// Classify a path from the POSIX mode bits reported by the server.
///
/// ### Arguments
/// - `perm`: The mode bits of the path.
///
/// ### Returns
/// - `RemotePathKind::Directory`: The mode describes a directory.
/// - `RemotePathKind::File`: The mode describes a regular file.
/// - `RemotePathKind::Other`: The mode describes any other kind of file.
fn remote_path_kind_from_mode(perm: u32) -> RemotePathKind {
    match perm & MODE_TYPE_MASK {
        MODE_TYPE_DIRECTORY => RemotePathKind::Directory,
        MODE_TYPE_REGULAR => RemotePathKind::File,
        _ => RemotePathKind::Other,
    }
}

/// A single entry in a remote directory listing.
#[derive(Clone, Debug)]
pub struct RemoteDirectoryEntry {
    pub name: String,
    pub is_dir: bool,
    pub full_path: String,
}

/// A remote directory listing, capped at `MAX_REMOTE_DIRECTORY_ENTRIES`.
#[derive(Clone, Debug, Default)]
pub struct RemoteDirectoryListing {
    /// Matching entries, directories first, then by case-insensitive name.
    pub entries: Vec<RemoteDirectoryEntry>,
    /// Matching entries left out by the cap.
    pub omitted: usize,
}

/// Every entry of a remote directory, kept sorted so that it can be filtered repeatedly
/// without another read.
#[derive(Debug)]
pub struct RemoteDirectory {
    entries: Vec<RemoteDirectoryEntry>,
}

impl RemoteDirectory {
    /// Sort directory entries, directories first, then by case-insensitive name.
    ///
    /// ### Arguments
    /// - `entries`: Every entry of the directory, in any order.
    ///
    /// ### Returns
    /// - `RemoteDirectory`: The sorted entries.
    pub fn from_entries(entries: impl IntoIterator<Item = RemoteDirectoryEntry>) -> Self {
        let mut entries = entries.into_iter().collect::<Vec<_>>();
        entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
        Self { entries }
    }

    /// List the entries whose name starts with a prefix.
    ///
    /// ### Arguments
    /// - `name_prefix`: Case-insensitive prefix the entry names must start with, empty to
    ///   keep every entry.
    ///
    /// ### Returns
    /// - `RemoteDirectoryListing`: The matching entries, sorted with directories first,
    ///   capped at `MAX_REMOTE_DIRECTORY_ENTRIES`.
    #[must_use]
    pub fn listing(&self, name_prefix: &str) -> RemoteDirectoryListing {
        self.capped_listing(name_prefix, MAX_REMOTE_DIRECTORY_ENTRIES)
    }

    /// List the entries whose name starts with a prefix, up to a limit.
    ///
    /// ### Arguments
    /// - `name_prefix`: Case-insensitive prefix the entry names must start with, empty to
    ///   keep every entry.
    /// - `limit`: Largest number of entries kept.
    ///
    /// ### Returns
    /// - `RemoteDirectoryListing`: The first `limit` matching entries, with the count of
    ///   matching entries left out.
    fn capped_listing(&self, name_prefix: &str, limit: usize) -> RemoteDirectoryListing {
        let prefix_lower = name_prefix.to_lowercase();
        let mut matches = self
            .entries
            .iter()
            .filter(|entry| entry.name.to_lowercase().starts_with(&prefix_lower));
        let entries = matches.by_ref().take(limit).cloned().collect();
        RemoteDirectoryListing {
            entries,
            omitted: matches.count(),
        }
    }
}

/// Classify a remote path as file, directory, or missing.
///
/// ### Arguments
/// - `session`: Established SSH session with SFTP subsystem.
/// - `remote_path`: Path to classify on the remote host.
///
/// ### Errors
/// - Returns an `SshError::SftpError` if the remote home directory cannot be
///   resolved, or if the SFTP metadata lookup fails for a reason other than the
///   path being missing.
///
/// ### Returns
/// - `Ok(RemotePathKind::File)`: Path exists and is a regular file, or the server
///   omits the mode bits of something that is not a directory.
/// - `Ok(RemotePathKind::Directory)`: Path exists and is a directory.
/// - `Ok(RemotePathKind::Other)`: Path exists and is a device, a FIFO or a socket.
/// - `Ok(RemotePathKind::Missing)`: Path does not exist.
/// - `Err(SshError::SftpError)`: Metadata lookup failed for another reason.
pub fn classify_remote_path(
    session: &SshSession,
    remote_path: &str,
) -> Result<RemotePathKind, SshError> {
    let normalized = resolve_home_relative_path(session, &normalize_remote_path(remote_path))?;
    let path = Path::new(&normalized);
    match session.sftp.stat(path) {
        Ok(stat) => {
            if let Some(perm) = stat.perm {
                return Ok(remote_path_kind_from_mode(perm));
            }

            // Fallback when the server omits mode bits.
            if session.sftp.opendir(path).is_ok() {
                Ok(RemotePathKind::Directory)
            } else {
                Ok(RemotePathKind::File)
            }
        }
        Err(err) if is_missing_path_error(&err) => Ok(RemotePathKind::Missing),
        Err(err) => Err(cannot_inspect_error(&normalized, &err)),
    }
}

/// Check whether an SFTP error means that the path does not exist.
///
/// ### Arguments
/// - `error`: Error returned by an SFTP metadata lookup.
///
/// ### Returns
/// - `bool`: `true` for the SFTP "no such file" status.
pub(super) fn is_missing_path_error(error: &ssh2::Error) -> bool {
    matches!(error.code(), ErrorCode::SFTP(SFTP_NO_SUCH_FILE))
}

/// Build the error returned when the attributes of a remote path cannot be read.
///
/// ### Arguments
/// - `remote_path`: The path that was inspected.
/// - `error`: Error returned by the metadata lookup.
///
/// ### Returns
/// - `SshError::SftpError`: The error naming the path and the cause.
pub(super) fn cannot_inspect_error(remote_path: &str, error: &ssh2::Error) -> SshError {
    SshError::SftpError(SftpProblem::Inspect {
        path: remote_path.to_string(),
        error: error.to_string(),
    })
}

/// Find the closest existing remote directory for an input path.
///
/// ### Description
/// Walks upward through parent paths until it finds an existing directory,
/// falling back to `/` if needed.
///
/// ### Arguments
/// - `session`: Established SSH session with SFTP subsystem.
/// - `path`: Candidate path to resolve.
///
/// ### Errors
/// - Returns an `SshError::SftpError` if the remote home directory cannot be
///   resolved, or if a path classification check fails unexpectedly while walking
///   upward.
///
/// ### Returns
/// - `Ok(String)`: Closest existing directory path, always absolute.
/// - `Err(SshError::SftpError)`: Path checks failed unexpectedly.
pub fn closest_existing_remote_directory(
    session: &SshSession,
    path: &str,
) -> Result<String, SshError> {
    let mut candidate = resolve_home_relative_path(session, &normalize_remote_path(path))?;
    loop {
        match classify_remote_path(session, &candidate)? {
            RemotePathKind::Directory => return Ok(candidate),
            RemotePathKind::File | RemotePathKind::Other | RemotePathKind::Missing => {
                if candidate == REMOTE_ROOT_PATH {
                    return Ok(REMOTE_ROOT_PATH.to_string());
                }
                candidate = parent_remote_path(&candidate);
            }
        }
    }
}

/// Read every entry of a remote directory.
///
/// ### Arguments
/// - `session`: Established SSH session with SFTP subsystem.
/// - `directory`: Existing remote directory path.
///
/// ### Errors
/// - Returns an `SshError::SftpError` if the remote home directory cannot be
///   resolved, or if the remote directory cannot be read.
///
/// ### Returns
/// - `Ok(RemoteDirectory)`: All the entries, each with an absolute `full_path`.
/// - `Err(SshError::SftpError)`: Directory read failed.
pub fn read_remote_directory(
    session: &SshSession,
    directory: &str,
) -> Result<RemoteDirectory, SshError> {
    let directory = resolve_home_relative_path(session, &normalize_remote_path(directory))?;
    let path = Path::new(&directory);
    let entries = session
        .sftp
        .readdir(path)
        .map_err(|e| {
            SshError::SftpError(SftpProblem::ListDirectory {
                path: directory.clone(),
                error: e.to_string(),
            })
        })?
        .into_iter()
        .filter_map(|(entry_path, stat)| {
            let name = entry_path.file_name()?.to_string_lossy().to_string();
            if name == "." || name == ".." {
                return None;
            }
            let is_dir = stat
                .perm
                .is_some_and(|perm| remote_path_kind_from_mode(perm) == RemotePathKind::Directory);
            let full_path = join_remote_path(&directory, &name);
            Some(RemoteDirectoryEntry {
                name,
                is_dir,
                full_path,
            })
        });
    Ok(RemoteDirectory::from_entries(entries))
}

#[cfg(test)]
mod tests {
    use super::{
        RemoteDirectory, RemoteDirectoryEntry, RemotePathKind, read_bounded,
        remote_path_kind_from_mode,
    };
    use std::io::{Cursor, Read};

    fn entry(name: &str, is_dir: bool) -> RemoteDirectoryEntry {
        RemoteDirectoryEntry {
            name: name.to_string(),
            is_dir,
            full_path: format!("/dir/{name}"),
        }
    }

    fn names(entries: &[RemoteDirectoryEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn test_remote_directory_listing_filters_before_capping() {
        let entries = (0..10).map(|i| entry(&format!("file{i:02}"), false));
        let listing = RemoteDirectory::from_entries(entries.chain([entry("zeta", false)]))
            .capped_listing("Z", 3);
        assert_eq!(names(&listing.entries), ["zeta"]);
        assert_eq!(listing.omitted, 0);
    }

    #[test]
    fn test_remote_directory_listing_counts_omitted_matches() {
        let entries = (0..10).map(|i| entry(&format!("file{i:02}"), false));
        let listing = RemoteDirectory::from_entries(entries).capped_listing("", 4);
        assert_eq!(listing.entries.len(), 4);
        assert_eq!(listing.omitted, 6);
    }

    #[test]
    fn test_remote_directory_listing_sorts_directories_first_case_insensitively() {
        let entries = [
            entry("b.txt", false),
            entry("Zdir", true),
            entry("A.txt", false),
            entry("adir", true),
        ];
        let listing = RemoteDirectory::from_entries(entries).capped_listing("", 10);
        assert_eq!(names(&listing.entries), ["adir", "Zdir", "A.txt", "b.txt"]);
    }

    #[test]
    fn test_remote_path_kind_from_mode_accepts_only_regular_files_as_files() {
        assert_eq!(remote_path_kind_from_mode(0o100_644), RemotePathKind::File);
        assert_eq!(
            remote_path_kind_from_mode(0o040_755),
            RemotePathKind::Directory
        );
        for special in [0o020_666, 0o060_660, 0o010_644, 0o140_755] {
            assert_eq!(
                remote_path_kind_from_mode(special),
                RemotePathKind::Other,
                "mode {special:o} must not be read as a file"
            );
        }
    }

    #[test]
    fn test_read_bounded_returns_a_stream_at_the_limit() {
        let bytes = read_bounded(Cursor::new(vec![b'a'; 16]), 16, "/tmp/file").unwrap();
        assert_eq!(bytes.len(), 16);
    }

    #[test]
    fn test_read_bounded_refuses_an_endless_stream() {
        let endless = std::io::repeat(0);
        let error = read_bounded(endless.take(u64::MAX), 1024, "/dev/zero").unwrap_err();
        assert!(
            error.to_string().contains("remote file limit"),
            "unexpected error: {error}"
        );
    }
}
