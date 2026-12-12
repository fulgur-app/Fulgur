use super::ops::RemoteReplaceOps;
use std::path::Path;

/// Move a fully written temp file over the destination without ever losing a complete copy.
///
/// ### Description
/// Tries an overwriting rename first, which succeeds on SFTP v5+ servers and whenever the
/// destination does not exist yet. Otherwise (SFTP v3, e.g. OpenSSH) the original is moved
/// aside to `backup_path`, the temp file is moved into place, and the backup is deleted. If
/// moving the temp file into place fails, the original is restored from the backup. When the
/// server refuses every rename, the destination is written in place as a last resort, and the
/// temp file is kept unless that write succeeds.
///
/// ### Arguments
/// - `ops`: SFTP primitives used to rename, delete, and write.
/// - `tmp_path`: Temporary file holding the complete new content.
/// - `dest_path`: Final destination path.
/// - `backup_path`: Unused sibling path that receives the original while swapping.
/// - `data`: New content, used only by the direct-write fallback.
/// - `mode`: Permission bits applied if the direct-write fallback creates the file.
///
/// ### Returns
/// - `Ok(())`: The destination holds the new content and no temp or backup file is left.
/// - `Err(String)`: The replacement failed. The message names any temp or backup file left
///   behind because it holds the only complete copy of the new or original content.
pub(super) fn replace_with_temp(
    ops: &impl RemoteReplaceOps,
    tmp_path: &Path,
    dest_path: &Path,
    backup_path: &Path,
    data: &[u8],
    mode: u32,
) -> Result<(), String> {
    let Err(overwrite_err) = ops.rename(tmp_path, dest_path) else {
        return Ok(());
    };
    log::debug!(
        "Overwriting rename to {} failed ({overwrite_err}); swapping through backup {}",
        dest_path.display(),
        backup_path.display()
    );

    if let Err(aside_err) = ops.rename(dest_path, backup_path) {
        log::warn!(
            "SFTP server refused to rename {} ({aside_err}); trying direct write fallback (non-atomic)",
            dest_path.display()
        );
        return match ops.write_truncating(dest_path, data, mode) {
            Ok(()) => {
                let _ = ops.unlink(tmp_path);
                Ok(())
            }
            Err(write_err) => Err(format!(
                "rename refused ({aside_err}); direct write failed ({write_err}); new content kept in {}",
                tmp_path.display()
            )),
        };
    }

    match ops.rename(tmp_path, dest_path) {
        Ok(()) => {
            let _ = ops.unlink(backup_path);
            Ok(())
        }
        Err(swap_err) => match ops.rename(backup_path, dest_path) {
            Ok(()) => {
                let _ = ops.unlink(tmp_path);
                Err(format!("cannot move temp file into place: {swap_err}"))
            }
            Err(restore_err) => Err(format!(
                "cannot move temp file into place ({swap_err}) nor restore the original ({restore_err}); original kept in {}, new content kept in {}",
                backup_path.display(),
                tmp_path.display()
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::replace_with_temp;
    use crate::fulgur::sync::ssh::sftp::write::mock::{
        BACKUP, DEST, ORIGINAL, SftpV3Mock, TMP, UPDATED,
    };
    use std::path::Path;

    /// Run `replace_with_temp` against the mock with the shared test paths.
    ///
    /// ### Arguments
    /// - `mock`: Mock remote filesystem to operate on.
    ///
    /// ### Returns
    /// - `Result<(), String>`: The result of `replace_with_temp`.
    fn replace(mock: &SftpV3Mock) -> Result<(), String> {
        replace_with_temp(
            mock,
            Path::new(TMP),
            Path::new(DEST),
            Path::new(BACKUP),
            UPDATED,
            0o644,
        )
    }

    #[test]
    fn replace_existing_destination_on_v3_swaps_without_truncating() {
        let mock = SftpV3Mock::with_dest_and_tmp();

        replace(&mock).expect("replace should succeed");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.content(BACKUP), None);
        assert_eq!(mock.truncating_writes.get(), 0);
    }

    #[test]
    fn replace_missing_destination_renames_directly() {
        let mock = SftpV3Mock::with_dest_and_tmp();
        mock.files.borrow_mut().remove(Path::new(DEST));

        replace(&mock).expect("replace should succeed");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.truncating_writes.get(), 0);
    }

    #[test]
    fn replace_restores_original_when_temp_cannot_move_into_place() {
        let mock = SftpV3Mock::with_dest_and_tmp().refusing(TMP, DEST);

        assert!(replace(&mock).is_err());

        assert_eq!(mock.content(DEST).as_deref(), Some(ORIGINAL));
        assert_eq!(mock.content(BACKUP), None);
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.truncating_writes.get(), 0);
    }

    #[test]
    fn replace_keeps_backup_and_temp_when_restore_fails() {
        let mock = SftpV3Mock::with_dest_and_tmp()
            .refusing(TMP, DEST)
            .refusing(BACKUP, DEST);

        let err = replace(&mock).expect_err("replace should fail");

        assert_eq!(mock.content(BACKUP).as_deref(), Some(ORIGINAL));
        assert_eq!(mock.content(TMP).as_deref(), Some(UPDATED));
        assert!(err.contains(BACKUP) && err.contains(TMP));
        assert_eq!(mock.truncating_writes.get(), 0);
    }

    #[test]
    fn replace_falls_back_to_direct_write_when_server_refuses_renames() {
        let mock = SftpV3Mock {
            refuse_all_renames: true,
            ..SftpV3Mock::with_dest_and_tmp()
        };

        replace(&mock).expect("direct write fallback should succeed");

        assert_eq!(mock.content(DEST).as_deref(), Some(UPDATED));
        assert_eq!(mock.content(TMP), None);
        assert_eq!(mock.truncating_writes.get(), 1);
    }

    #[test]
    fn replace_keeps_temp_when_direct_write_fallback_fails() {
        let mock = SftpV3Mock {
            refuse_all_renames: true,
            fail_truncating_writes: true,
            ..SftpV3Mock::with_dest_and_tmp()
        };

        let err = replace(&mock).expect_err("replace should fail");

        assert_eq!(mock.content(TMP).as_deref(), Some(UPDATED));
        assert!(err.contains(TMP));
    }
}
