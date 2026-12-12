/// Fallback permission bits used when the remote destination mode cannot be read
const DEFAULT_REMOTE_FILE_MODE: u32 = 0o644;

/// Permission bits preserved across a save, including the setuid, setgid and sticky bits
const PRESERVED_MODE_BITS: u32 = 0o7777;

/// Numeric owner and group of a remote file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FileOwner {
    pub(super) uid: u32,
    pub(super) gid: u32,
}

impl FileOwner {
    /// Read the owner and group reported in SFTP file attributes.
    ///
    /// ### Arguments
    /// - `stat`: Attributes returned by the server.
    ///
    /// ### Returns
    /// - `Some(FileOwner)`: The server reported both the uid and the gid.
    /// - `None`: Either id is missing from the attributes.
    pub(super) fn from_stat(stat: &ssh2::FileStat) -> Option<Self> {
        Some(Self {
            uid: stat.uid?,
            gid: stat.gid?,
        })
    }
}

/// Destination attributes a save must carry over to the new content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DestAttributes {
    pub(super) owner: Option<FileOwner>,
    pub(super) mode: u32,
}

impl DestAttributes {
    /// Collect the attributes to preserve from the destination's current attributes.
    ///
    /// ### Arguments
    /// - `stat`: Attributes of the destination, or `None` when it does not exist or cannot be read.
    ///
    /// ### Returns
    /// - `DestAttributes`: The destination owner when known, and its permission bits, or
    ///   `DEFAULT_REMOTE_FILE_MODE` when they are unknown.
    pub(super) fn from_stat(stat: Option<&ssh2::FileStat>) -> Self {
        Self {
            owner: stat.and_then(FileOwner::from_stat),
            mode: stat
                .and_then(|stat| stat.perm)
                .map_or(DEFAULT_REMOTE_FILE_MODE, |perm| perm & PRESERVED_MODE_BITS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DestAttributes;
    use crate::fulgur::sync::ssh::sftp::write::mock::SHARED_GROUP;

    #[test]
    fn dest_attributes_keep_special_mode_bits_and_owner() {
        let stat = ssh2::FileStat {
            size: None,
            uid: Some(SHARED_GROUP.uid),
            gid: Some(SHARED_GROUP.gid),
            perm: Some(0o100_4755),
            atime: None,
            mtime: None,
        };

        let attributes = DestAttributes::from_stat(Some(&stat));

        assert_eq!(attributes.owner, Some(SHARED_GROUP));
        assert_eq!(attributes.mode, 0o4755);
    }

    #[test]
    fn dest_attributes_default_when_destination_is_missing() {
        let attributes = DestAttributes::from_stat(None);

        assert_eq!(attributes.owner, None);
        assert_eq!(attributes.mode, 0o644);
    }
}
