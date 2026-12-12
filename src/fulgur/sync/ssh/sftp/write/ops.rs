use super::attributes::FileOwner;
use ssh2::{OpenFlags, OpenType, RenameFlags};
use std::io::Write;
use std::path::Path;

/// The SFTP primitives needed to move a fully written temp file over a destination.
pub(super) trait RemoteReplaceOps {
    /// Read the owner and group of a remote file.
    ///
    /// ### Arguments
    /// - `path`: File to inspect.
    ///
    /// ### Returns
    /// - `Some(FileOwner)`: The server reported the file's uid and gid.
    /// - `None`: The file cannot be read or the server omitted either id.
    fn owner(&self, path: &Path) -> Option<FileOwner>;

    /// Change the owner and group of a remote file.
    ///
    /// ### Arguments
    /// - `path`: File to change.
    /// - `owner`: Requested uid and gid.
    ///
    /// ### Returns
    /// - `Ok(())`: The server accepted the request.
    /// - `Err(String)`: The server refused it, typically because the SSH user is neither root
    ///   nor a member of the requested group.
    fn set_owner(&self, path: &Path, owner: FileOwner) -> Result<(), String>;

    /// Set the permission bits of a remote file.
    ///
    /// ### Arguments
    /// - `path`: File to change.
    /// - `mode`: Permission bits to apply.
    ///
    /// ### Returns
    /// - `Ok(())`: The server accepted the request.
    /// - `Err(String)`: The server refused it.
    fn set_mode(&self, path: &Path, mode: u32) -> Result<(), String>;

    /// Rename `src` to `dst`, asking the server to overwrite `dst` atomically.
    ///
    /// ### Description
    /// The overwrite request is only honoured by SFTP v5+ servers. SFTP v3 servers (OpenSSH)
    /// ignore it and fail when `dst` already exists.
    ///
    /// ### Arguments
    /// - `src`: Existing path to move.
    /// - `dst`: New path.
    ///
    /// ### Returns
    /// - `Ok(())`: `src` now lives at `dst`.
    /// - `Err(String)`: The server refused or failed the rename.
    fn rename(&self, src: &Path, dst: &Path) -> Result<(), String>;

    /// Delete a remote file.
    ///
    /// ### Arguments
    /// - `path`: File to delete.
    ///
    /// ### Returns
    /// - `Ok(())`: File deleted.
    /// - `Err(String)`: Deletion failed.
    fn unlink(&self, path: &Path) -> Result<(), String>;

    /// Write `data` to `path` in place, truncating any existing content (non-atomic).
    ///
    /// ### Arguments
    /// - `path`: Destination file, created with `mode` when missing.
    /// - `data`: File contents to write.
    /// - `mode`: Permission bits applied when the file is created.
    ///
    /// ### Returns
    /// - `Ok(())`: Write succeeded.
    /// - `Err(String)`: Open or write failed, possibly leaving `path` truncated.
    fn write_truncating(&self, path: &Path, data: &[u8], mode: u32) -> Result<(), String>;
}

impl RemoteReplaceOps for ssh2::Sftp {
    fn owner(&self, path: &Path) -> Option<FileOwner> {
        ssh2::Sftp::stat(self, path)
            .ok()
            .as_ref()
            .and_then(FileOwner::from_stat)
    }

    fn set_owner(&self, path: &Path, owner: FileOwner) -> Result<(), String> {
        self.setstat(
            path,
            ssh2::FileStat {
                size: None,
                uid: Some(owner.uid),
                gid: Some(owner.gid),
                perm: None,
                atime: None,
                mtime: None,
            },
        )
        .map_err(|e| e.to_string())
    }

    fn set_mode(&self, path: &Path, mode: u32) -> Result<(), String> {
        self.setstat(
            path,
            ssh2::FileStat {
                size: None,
                uid: None,
                gid: None,
                perm: Some(mode),
                atime: None,
                mtime: None,
            },
        )
        .map_err(|e| e.to_string())
    }

    fn rename(&self, src: &Path, dst: &Path) -> Result<(), String> {
        ssh2::Sftp::rename(
            self,
            src,
            dst,
            Some(RenameFlags::OVERWRITE | RenameFlags::ATOMIC),
        )
        .map_err(|e| e.to_string())
    }

    fn unlink(&self, path: &Path) -> Result<(), String> {
        ssh2::Sftp::unlink(self, path).map_err(|e| e.to_string())
    }

    fn write_truncating(&self, path: &Path, data: &[u8], mode: u32) -> Result<(), String> {
        let mut file = self
            .open_mode(
                path,
                OpenFlags::WRITE | OpenFlags::TRUNCATE | OpenFlags::CREATE,
                mode.cast_signed(),
                OpenType::File,
            )
            .map_err(|e| format!("cannot open {} for direct write: {e}", path.display()))?;
        file.write_all(data)
            .map_err(|e| format!("write error on {}: {e}", path.display()))
    }
}
