use std::fs::File;
use std::path::Path;

#[cfg(target_os = "linux")]
const POSIX_ACL_ATTRIBUTE: &[u8] = b"system.posix_acl_access";

/// Attributes describing the previous content, which are wrong for the new one.
#[cfg(target_os = "linux")]
const CONTENT_BOUND_ATTRIBUTES: [&[u8]; 3] =
    [b"security.capability", b"security.evm", b"security.ima"];

/// Copy the extended attributes of the file being replaced to its replacement.
///
/// ### Arguments
/// - `source`: the path of the file being replaced
/// - `replacement`: the newly created file
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn copy_extended_attributes(source: &Path, replacement: &File) {
    let result = File::open(source).and_then(|file| {
        #[cfg(target_os = "macos")]
        return copy_with_copyfile(&file, replacement, libc::COPYFILE_XATTR);
        #[cfg(target_os = "linux")]
        return copy_linux_attributes(source, &file, replacement);
    });
    if let Err(e) = result {
        log::warn!(
            "Could not keep the extended attributes of '{}': {}",
            source.display(),
            e
        );
    }
}

/// Copy the extended attributes of the file being replaced to its replacement.
///
/// ### Arguments
/// - `_source`: the path of the file being replaced
/// - `_replacement`: the newly created file
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn copy_extended_attributes(_source: &Path, _replacement: &File) {}

/// Copy a kind of metadata between two open files with the system `fcopyfile`.
///
/// ### Arguments
/// - `source`: the file to read the metadata from
/// - `destination`: the file receiving the metadata
/// - `flags`: the `COPYFILE_*` kinds to copy; `COPYFILE_STAT` would also copy the
///   modification time, which a save must not keep
///
/// ### Errors
/// - Returns the I/O error reported by the system, except for a file system that
///   does not support this metadata.
///
/// ### Returns
/// - `Ok(())`: the metadata was copied, or is not supported by the file system
/// - `Err(std::io::Error)`: the metadata could not be copied
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "fcopyfile has no safe wrapper")]
pub(super) fn copy_with_copyfile(
    source: &File,
    destination: &File,
    flags: libc::copyfile_flags_t,
) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;

    // SAFETY: both descriptors stay open for the call, and a null state is allowed.
    let status = unsafe {
        libc::fcopyfile(
            source.as_raw_fd(),
            destination.as_raw_fd(),
            std::ptr::null_mut(),
            flags,
        )
    };
    if status >= 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ENOTSUP) {
        return Ok(());
    }
    Err(error)
}

/// Copy the extended attributes and the ACL between two open files.
///
/// ### Arguments
/// - `path`: the path of the source, for the log
/// - `source`: the file to read the attributes from
/// - `replacement`: the file receiving the attributes
///
/// ### Errors
/// - Returns an error if the attributes of the source cannot be listed.
///
/// ### Returns
/// - `Ok(())`: every attribute was copied or skipped, or the file system has none
/// - `Err(std::io::Error)`: the attributes could not be listed
#[cfg(target_os = "linux")]
fn copy_linux_attributes(path: &Path, source: &File, replacement: &File) -> std::io::Result<()> {
    use rustix::fs::{flistxattr, flistxattr_query, fremovexattr};
    use rustix::io::Errno;

    let mut names = match flistxattr_query(source) {
        Ok(size) => vec![0_u8; size],
        Err(Errno::NOTSUP) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let length = flistxattr(source, &mut names[..])?;
    names.truncate(length);

    let mut has_acl = false;
    for name in names.split(|byte| *byte == 0) {
        if name.is_empty() || CONTENT_BOUND_ATTRIBUTES.contains(&name) {
            continue;
        }
        has_acl |= name == POSIX_ACL_ATTRIBUTE;
        match copy_linux_attribute(name, source, replacement) {
            Ok(()) => {}
            Err(e @ (Errno::PERM | Errno::ACCESS | Errno::NOTSUP)) => log::debug!(
                "Skipped the attribute '{}' of '{}': {}",
                String::from_utf8_lossy(name),
                path.display(),
                e
            ),
            Err(e) => log::warn!(
                "Could not keep the attribute '{}' of '{}': {}",
                String::from_utf8_lossy(name),
                path.display(),
                e
            ),
        }
    }
    if !has_acl {
        match fremovexattr(replacement, POSIX_ACL_ATTRIBUTE) {
            Ok(()) | Err(Errno::NODATA | Errno::NOTSUP) => {}
            Err(e) => log::warn!(
                "Could not remove the inherited ACL from the new version of '{}': {}",
                path.display(),
                e
            ),
        }
    }
    Ok(())
}

/// Copy one extended attribute between two open files.
///
/// ### Arguments
/// - `name`: the name of the attribute, with its namespace
/// - `source`: the file to read the attribute from
/// - `replacement`: the file receiving the attribute
///
/// ### Errors
/// - Returns the system error raised while reading or setting the attribute.
///
/// ### Returns
/// - `Ok(())`: the attribute was copied
/// - `Err(rustix::io::Errno)`: the attribute could not be read or set
#[cfg(target_os = "linux")]
fn copy_linux_attribute(name: &[u8], source: &File, replacement: &File) -> rustix::io::Result<()> {
    use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, fsetxattr};

    let mut value = vec![0_u8; fgetxattr_query(source, name)?];
    let length = fgetxattr(source, name, &mut value[..])?;
    value.truncate(length);
    fsetxattr(replacement, name, &value, XattrFlags::empty())
}
