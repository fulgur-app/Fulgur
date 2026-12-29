use std::fs::{self, Metadata};
use std::io;
use std::path::Path;

/// Move a complete temporary file over an existing file, keeping what the system
/// attaches to that file besides its content.
///
/// ### Arguments
/// - `tmp_path`: the temporary file, closed
/// - `target`: the existing file to replace
/// - `written`: the metadata of the temporary file
///
/// ### Errors
/// - Returns the I/O error raised by the rename. Losing the ACL is only logged.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file
/// - `Err(std::io::Error)`: the file could not be replaced
#[cfg(target_os = "macos")]
pub(super) fn replace_existing(
    tmp_path: &Path,
    target: &Path,
    written: Metadata,
) -> io::Result<Metadata> {
    use super::attributes::copy_with_copyfile;
    use std::fs::File;

    let replaced = File::open(target);
    fs::rename(tmp_path, target)?;
    let acl_copy = replaced.and_then(|replaced| {
        copy_with_copyfile(&replaced, &File::open(target)?, libc::COPYFILE_ACL)
    });
    if let Err(e) = acl_copy {
        log::warn!("Could not keep the ACL of '{}': {}", target.display(), e);
    }
    Ok(written)
}

/// Move a complete temporary file over an existing file, keeping what the system
/// attaches to that file besides its content.
///
/// ### Arguments
/// - `tmp_path`: the temporary file, closed
/// - `target`: the existing file to replace
/// - `written`: the metadata of the temporary file
///
/// ### Errors
/// - Returns the I/O error raised by the rename. `target` may then be missing, as
///   `ReplaceFileW` can fail after removing it.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file
/// - `Err(std::io::Error)`: the file could not be replaced
#[cfg(windows)]
#[allow(unsafe_code, reason = "ReplaceFileW has no safe wrapper")]
pub(super) fn replace_existing(
    tmp_path: &Path,
    target: &Path,
    written: Metadata,
) -> io::Result<Metadata> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use windows::{
        Win32::Storage::FileSystem::{
            FILE_READ_ATTRIBUTES, REPLACEFILE_IGNORE_ACL_ERRORS, REPLACEFILE_IGNORE_MERGE_ERRORS,
            ReplaceFileW,
        },
        core::{HSTRING, PCWSTR},
    };

    // `ReplaceFileW` opens this file without sharing it, so any handle with read access
    // makes it fail. One limited to the attributes is exempt from the sharing checks.
    let replacement = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .open(tmp_path)?;
    let target_name = HSTRING::from(target);
    let tmp_name = HSTRING::from(tmp_path);
    // SAFETY: both names are null-terminated and outlive the call.
    let replaced = unsafe {
        ReplaceFileW(
            &target_name,
            &tmp_name,
            PCWSTR::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS | REPLACEFILE_IGNORE_ACL_ERRORS,
            None,
            None,
        )
    };
    if let Err(e) = replaced {
        log::warn!(
            "Could not keep the ACL and streams of '{}': {}",
            target.display(),
            e
        );
        drop(replacement);
        fs::rename(tmp_path, target)?;
        return Ok(written);
    }
    // Merging the streams may change the modification time. Reading it through the
    // handle never adopts another file, and a length change reveals another writer.
    Ok(replacement
        .metadata()
        .ok()
        .filter(|merged| merged.len() == written.len())
        .unwrap_or(written))
}

/// Move a complete temporary file over an existing file.
///
/// ### Arguments
/// - `tmp_path`: the temporary file, closed
/// - `target`: the existing file to replace
/// - `written`: the metadata of the temporary file
///
/// ### Errors
/// - Returns the I/O error raised by the rename.
///
/// ### Returns
/// - `Ok(Metadata)`: the metadata of the written file
/// - `Err(std::io::Error)`: the file could not be replaced
#[cfg(not(any(target_os = "macos", windows)))]
pub(super) fn replace_existing(
    tmp_path: &Path,
    target: &Path,
    written: Metadata,
) -> io::Result<Metadata> {
    fs::rename(tmp_path, target)?;
    Ok(written)
}
