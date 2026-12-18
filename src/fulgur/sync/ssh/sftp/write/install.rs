use super::attributes::{DestAttributes, FileOwner};
use super::ops::RemoteReplaceOps;
use super::swap::replace_with_temp;
use crate::fulgur::sync::ssh::error::{SftpProblem, SshError};
use crate::fulgur::sync::ssh::session::SshSession;
use ssh2::{OpenFlags, OpenType};
use std::io::Write;
use std::path::Path;

/// Replace a remote file's contents using a temp-then-rename approach.
///
/// ### Description
/// Writes to a `.fulgur.tmp.{pid}.{nanos}` sibling, then installs it with `install_temp`: the
/// temp file gets the destination's owner, group and permission bits, and `replace_with_temp`
/// moves it over the destination, keeping a complete copy of either the original or the new
/// content on the server at every step. A partial write therefore never corrupts the original.
/// The non-atomic truncating write is used when the temp file cannot be created, when it
/// cannot be given the destination's owner (so the file keeps its owner and group), or when
/// the server refuses every rename. Hard links cannot be detected because SFTP v3 attributes
/// carry no link count, so a hard-linked destination is still split by the rename.
///
/// ### Arguments
/// - `session`: Established SSH session with SFTP subsystem.
/// - `resolved`: Absolute destination path, with symlinks resolved.
/// - `data`: File contents to write.
/// - `dest_attributes`: Attributes of the destination to carry over.
///
/// ### Errors
/// - Returns an `SshError::SftpError` on any write, rename, or permission failure against
///   the temporary file or the destination path.
///
/// ### Returns
/// - `Ok(())`: File written and renamed successfully.
/// - `Err(SshError::SftpError)`: Write, rename, or permission error.
pub(super) fn replace_destination(
    session: &SshSession,
    resolved: &str,
    data: &[u8],
    dest_attributes: DestAttributes,
) -> Result<(), SshError> {
    let dest_mode = dest_attributes.mode;

    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();

    let tmp_str = format!("{resolved}.fulgur.tmp.{pid}.{nanos}");
    let backup_str = format!("{resolved}.fulgur.bak.{pid}.{nanos}");
    let tmp_path = Path::new(&tmp_str);
    let backup_path = Path::new(&backup_str);
    let dest_path = Path::new(resolved);

    let mut tmp = match session.sftp.open_mode(
        tmp_path,
        OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE,
        dest_mode.cast_signed(),
        OpenType::File,
    ) {
        Ok(tmp) => tmp,
        Err(create_err) => {
            log::warn!(
                "Cannot create temp file {tmp_str} ({create_err}); trying direct write fallback (non-atomic)"
            );
            return session
                .sftp
                .write_truncating(dest_path, data, dest_mode)
                .map_err(|write_err| {
                    SshError::SftpError(SftpProblem::TempAndDirectWrite {
                        temp_path: tmp_str.clone(),
                        temp_error: create_err.to_string(),
                        path: resolved.to_string(),
                        error: write_err,
                    })
                });
        }
    };

    if let Err(e) = tmp.write_all(data) {
        drop(tmp);
        let _ = session.sftp.unlink(tmp_path);
        return Err(SshError::SftpError(SftpProblem::Write {
            path: tmp_str,
            error: e.to_string(),
        }));
    }
    drop(tmp);

    install_temp(
        &session.sftp,
        tmp_path,
        dest_path,
        backup_path,
        data,
        dest_attributes,
    )
    .map_err(|e| {
        SshError::SftpError(SftpProblem::Replace {
            path: resolved.to_string(),
            error: e,
        })
    })
}

/// Give a fully written temp file the destination's attributes, then move it over the destination.
///
/// ### Description
/// When the temp file's owner or group differs from the destination's, it is changed to
/// match (a non-root user can only switch to a group it belongs to). If the ownership still
/// differs, the destination is written in place instead, which keeps its inode and therefore
/// its owner, group, mode, ACLs and hard links. If that in-place write fails, for example
/// because the SSH user cannot write the destination itself, the temp file is moved over it
/// anyway and the destination ends up owned by the SSH user. The permission bits are applied
/// after the ownership change, because changing ownership clears the setuid and setgid bits.
///
/// ### Arguments
/// - `ops`: SFTP primitives used to inspect, change, rename, delete, and write.
/// - `tmp_path`: Temporary file holding the complete new content.
/// - `dest_path`: Final destination path.
/// - `backup_path`: Unused sibling path that receives the original while swapping.
/// - `data`: New content, used by the in-place write paths.
/// - `dest`: Attributes of the destination to carry over.
///
/// ### Returns
/// - `Ok(())`: The destination holds the new content and no temp or backup file is left.
/// - `Err(String)`: The replacement failed. The message names any temp or backup file left
///   behind because it holds the only complete copy of the new or original content.
fn install_temp(
    ops: &impl RemoteReplaceOps,
    tmp_path: &Path,
    dest_path: &Path,
    backup_path: &Path,
    data: &[u8],
    dest: DestAttributes,
) -> Result<(), String> {
    if let Some(owner) = dest.owner
        && !temp_matches_owner(ops, tmp_path, owner)
    {
        match ops.write_truncating(dest_path, data, dest.mode) {
            Ok(()) => {
                log::info!(
                    "Wrote {} in place to keep its owner (uid {}, gid {})",
                    dest_path.display(),
                    owner.uid,
                    owner.gid
                );
                let _ = ops.unlink(tmp_path);
                return Ok(());
            }
            Err(write_err) => log::warn!(
                "Cannot write {} in place ({write_err}); replacing it, which changes its owner to the SSH user",
                dest_path.display()
            ),
        }
    }

    if let Err(mode_err) = ops.set_mode(tmp_path, dest.mode) {
        log::debug!(
            "Cannot set mode {:o} on {} ({mode_err})",
            dest.mode,
            tmp_path.display()
        );
    }
    replace_with_temp(ops, tmp_path, dest_path, backup_path, data, dest.mode)
}

/// Make sure the temp file has the destination's owner and group, changing them if needed.
///
/// ### Arguments
/// - `ops`: SFTP primitives used to inspect and change the ownership.
/// - `tmp_path`: Temporary file holding the new content.
/// - `owner`: Owner and group of the destination.
///
/// ### Returns
/// - `true`: The temp file is owned by `owner`, as confirmed by the server.
/// - `false`: The ownership differs and could not be changed or confirmed.
fn temp_matches_owner(ops: &impl RemoteReplaceOps, tmp_path: &Path, owner: FileOwner) -> bool {
    if ops.owner(tmp_path) == Some(owner) {
        return true;
    }
    if let Err(chown_err) = ops.set_owner(tmp_path, owner) {
        log::debug!(
            "Cannot give {} uid {} and gid {} ({chown_err})",
            tmp_path.display(),
            owner.uid,
            owner.gid
        );
        return false;
    }
    ops.owner(tmp_path) == Some(owner)
}

#[cfg(test)]
mod tests {
    use super::install_temp;
    use crate::fulgur::sync::ssh::sftp::write::attributes::{DestAttributes, FileOwner};
    use crate::fulgur::sync::ssh::sftp::write::mock::{
        BACKUP, DEST, OTHER_USER, SHARED_GROUP, SSH_USER, SftpV3Mock, TMP, UPDATED,
    };
    use crate::fulgur::sync::ssh::sftp::write::ops::RemoteReplaceOps;
    use std::path::Path;

    /// Run `install_temp` against the mock with the shared test paths.
    ///
    /// ### Arguments
    /// - `mock`: Mock remote filesystem to operate on.
    /// - `dest_owner`: Owner of the destination to preserve.
    ///
    /// ### Returns
    /// - `Result<(), String>`: The result of `install_temp`.
    fn install(mock: &SftpV3Mock, dest_owner: FileOwner) -> Result<(), String> {
        install_temp(
            mock,
            Path::new(TMP),
            Path::new(DEST),
            Path::new(BACKUP),
            UPDATED,
            DestAttributes {
                owner: Some(dest_owner),
                mode: 0o660,
            },
        )
    }

    #[test]
    fn install_with_matching_owner_swaps_without_owner_change() {
        let mock = SftpV3Mock::with_dest_and_tmp().owned_by(SSH_USER, SSH_USER);

        install(&mock, SSH_USER).expect("install should succeed");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.owner(Path::new(DEST)), Some(SSH_USER));
        assert_eq!(*mock.attribute_changes.borrow(), ["mode"]);
        assert_eq!(mock.truncating_writes.get(), 0);
    }

    #[test]
    fn install_gives_temp_the_destination_group_before_its_mode() {
        let mock = SftpV3Mock::with_dest_and_tmp().owned_by(SHARED_GROUP, SSH_USER);

        install(&mock, SHARED_GROUP).expect("install should succeed");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.owner(Path::new(DEST)), Some(SHARED_GROUP));
        assert_eq!(*mock.attribute_changes.borrow(), ["owner", "mode"]);
        assert_eq!(mock.truncating_writes.get(), 0);
    }

    #[test]
    fn install_writes_in_place_when_owner_cannot_be_matched() {
        let mock = SftpV3Mock {
            refuse_owner_changes: true,
            ..SftpV3Mock::with_dest_and_tmp()
        }
        .owned_by(OTHER_USER, SSH_USER);

        install(&mock, OTHER_USER).expect("in-place write should succeed");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.owner(Path::new(DEST)), Some(OTHER_USER));
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.content(BACKUP), None);
        assert_eq!(mock.truncating_writes.get(), 1);
    }

    #[test]
    fn install_replaces_destination_when_in_place_write_fails() {
        let mock = SftpV3Mock {
            refuse_owner_changes: true,
            fail_truncating_writes: true,
            ..SftpV3Mock::with_dest_and_tmp()
        }
        .owned_by(OTHER_USER, SSH_USER);

        install(&mock, OTHER_USER).expect("replacing should recover the save");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.owner(Path::new(DEST)), Some(SSH_USER));
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.content(BACKUP), None);
    }

    #[test]
    fn install_keeps_temp_when_every_write_path_fails() {
        let mock = SftpV3Mock {
            refuse_owner_changes: true,
            fail_truncating_writes: true,
            refuse_all_renames: true,
            ..SftpV3Mock::with_dest_and_tmp()
        }
        .owned_by(OTHER_USER, SSH_USER);

        let err = install(&mock, OTHER_USER).expect_err("install should fail");

        assert_eq!(mock.content(TMP).as_deref(), Some(UPDATED));
        assert!(err.contains(TMP));
    }
}
