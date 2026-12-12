use super::attributes::FileOwner;
use super::ops::RemoteReplaceOps;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(super) const DEST: &str = "/srv/app/config.toml";
pub(super) const TMP: &str = "/srv/app/config.toml.fulgur.tmp.1.2";
pub(super) const BACKUP: &str = "/srv/app/config.toml.fulgur.bak.1.2";
pub(super) const ORIGINAL: &[u8] = b"original";
pub(super) const UPDATED: &[u8] = b"updated";
pub(super) const SSH_USER: FileOwner = FileOwner {
    uid: 1000,
    gid: 1000,
};
pub(super) const SHARED_GROUP: FileOwner = FileOwner { uid: 1000, gid: 33 };
pub(super) const OTHER_USER: FileOwner = FileOwner { uid: 1001, gid: 33 };

/// In-memory remote filesystem whose renames follow SFTP v3 (OpenSSH) semantics:
/// renaming onto an existing path always fails, whatever flags are requested.
#[derive(Default)]
pub(super) struct SftpV3Mock {
    pub(super) files: RefCell<HashMap<PathBuf, Vec<u8>>>,
    pub(super) owners: RefCell<HashMap<PathBuf, FileOwner>>,
    pub(super) attribute_changes: RefCell<Vec<&'static str>>,
    pub(super) refuse_owner_changes: bool,
    pub(super) refused_renames: HashSet<(PathBuf, PathBuf)>,
    pub(super) refuse_all_renames: bool,
    pub(super) fail_truncating_writes: bool,
    pub(super) truncating_writes: Cell<usize>,
}

impl SftpV3Mock {
    /// Build a mock holding the original destination and the fully written temp file.
    ///
    /// ### Returns
    /// - `SftpV3Mock`: Mock with `DEST` and `TMP` present and no failure injected.
    pub(super) fn with_dest_and_tmp() -> Self {
        let mock = Self::default();
        mock.files
            .borrow_mut()
            .insert(PathBuf::from(DEST), ORIGINAL.to_vec());
        mock.files
            .borrow_mut()
            .insert(PathBuf::from(TMP), UPDATED.to_vec());
        mock
    }

    /// Make the server refuse one specific rename.
    ///
    /// ### Arguments
    /// - `src`: Source path of the refused rename.
    /// - `dst`: Destination path of the refused rename.
    ///
    /// ### Returns
    /// - `SftpV3Mock`: The mock with the rename refused.
    pub(super) fn refusing(mut self, src: &str, dst: &str) -> Self {
        self.refused_renames
            .insert((PathBuf::from(src), PathBuf::from(dst)));
        self
    }

    /// Read the content currently stored at `path`.
    ///
    /// ### Arguments
    /// - `path`: Remote path to read.
    ///
    /// ### Returns
    /// - `Some(Vec<u8>)`: Content of the file.
    /// - `None`: The file does not exist.
    pub(super) fn content(&self, path: &str) -> Option<Vec<u8>> {
        self.files.borrow().get(Path::new(path)).cloned()
    }

    /// Give the destination and the temp file their owners.
    ///
    /// ### Arguments
    /// - `dest`: Owner of the original destination.
    /// - `tmp`: Owner of the temp file, i.e. the SSH user.
    ///
    /// ### Returns
    /// - `SftpV3Mock`: The mock with both owners recorded.
    pub(super) fn owned_by(self, dest: FileOwner, tmp: FileOwner) -> Self {
        self.owners.borrow_mut().insert(PathBuf::from(DEST), dest);
        self.owners.borrow_mut().insert(PathBuf::from(TMP), tmp);
        self
    }
}

impl RemoteReplaceOps for SftpV3Mock {
    fn rename(&self, src: &Path, dst: &Path) -> Result<(), String> {
        let refused = self
            .refused_renames
            .contains(&(src.to_path_buf(), dst.to_path_buf()));
        let mut files = self.files.borrow_mut();
        if self.refuse_all_renames || refused || files.contains_key(dst) {
            return Err("SFTP(4) failure".to_string());
        }
        let content = files.remove(src).ok_or("SFTP(2) no such file")?;
        files.insert(dst.to_path_buf(), content);
        let mut owners = self.owners.borrow_mut();
        if let Some(owner) = owners.remove(src) {
            owners.insert(dst.to_path_buf(), owner);
        }
        Ok(())
    }

    fn unlink(&self, path: &Path) -> Result<(), String> {
        self.owners.borrow_mut().remove(path);
        self.files
            .borrow_mut()
            .remove(path)
            .map(|_| ())
            .ok_or_else(|| "SFTP(2) no such file".to_string())
    }

    fn owner(&self, path: &Path) -> Option<FileOwner> {
        self.owners.borrow().get(path).copied()
    }

    fn set_owner(&self, path: &Path, owner: FileOwner) -> Result<(), String> {
        self.attribute_changes.borrow_mut().push("owner");
        if self.refuse_owner_changes {
            return Err("SFTP(3) permission denied".to_string());
        }
        self.owners.borrow_mut().insert(path.to_path_buf(), owner);
        Ok(())
    }

    fn set_mode(&self, _path: &Path, _mode: u32) -> Result<(), String> {
        self.attribute_changes.borrow_mut().push("mode");
        Ok(())
    }

    fn write_truncating(&self, path: &Path, data: &[u8], _mode: u32) -> Result<(), String> {
        self.truncating_writes.set(self.truncating_writes.get() + 1);
        let mut files = self.files.borrow_mut();
        if self.fail_truncating_writes {
            files.insert(path.to_path_buf(), Vec::new());
            return Err("connection dropped".to_string());
        }
        files.insert(path.to_path_buf(), data.to_vec());
        Ok(())
    }
}
