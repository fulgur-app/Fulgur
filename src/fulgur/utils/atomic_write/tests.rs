use super::atomic_write_file;
use super::temp_file::temp_file_name;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

#[test]
fn backup_path_for_appends_bak_extension() {
    let path = Path::new("/config/settings.json");
    assert_eq!(
        super::backup_path_for(path),
        PathBuf::from("/config/settings.json.bak")
    );
}

#[test]
fn atomic_write_creates_new_file_with_expected_contents() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join("settings.json");

    atomic_write_file(&file_path, br#"{"a":1}"#).expect("atomic write should succeed");

    let written = fs::read_to_string(&file_path).expect("file should exist after atomic write");
    assert_eq!(written, r#"{"a":1}"#);
}

#[test]
fn atomic_write_replaces_existing_file_contents() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join("state.json");
    fs::write(&file_path, "old contents").expect("failed to write initial file");

    atomic_write_file(&file_path, b"new contents").expect("atomic write should succeed");

    let written = fs::read_to_string(&file_path).expect("file should exist after replacement");
    assert_eq!(written, "new contents");
}

#[test]
fn atomic_write_saves_a_file_whose_name_is_close_to_the_length_limit() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join(format!("{}.txt", "a".repeat(246)));
    fs::write(&file_path, "old").expect("failed to write initial file");

    atomic_write_file(&file_path, b"new contents").expect("atomic write should succeed");

    let written = fs::read_to_string(&file_path).expect("file should exist after replacement");
    assert_eq!(written, "new contents");
}

#[test]
fn temp_file_name_keeps_a_short_name_whole() {
    let name = temp_file_name(OsStr::new("settings.json"));

    assert!(name.starts_with(".settings.json."), "{name}");
    assert_eq!(
        Path::new(&name).extension(),
        Some(OsStr::new("tmp")),
        "{name}"
    );
}

#[test]
fn temp_file_name_shortens_a_long_name_at_a_character_boundary() {
    let long_name = format!("a{}.txt", "é".repeat(122));

    let name = temp_file_name(OsStr::new(&long_name));

    assert!(
        name.starts_with(&format!(".a{}.", "é".repeat(31))),
        "the cut must not split a character: {name}"
    );
    assert_eq!(
        Path::new(&name).extension(),
        Some(OsStr::new("tmp")),
        "{name}"
    );
}

#[test]
fn atomic_write_returns_the_metadata_of_the_written_file() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join("written.txt");
    fs::write(&file_path, "old").expect("failed to write initial file");

    let written =
        atomic_write_file(&file_path, b"new contents").expect("atomic write should succeed");

    let on_disk = fs::metadata(&file_path).expect("file should exist after the write");
    assert_eq!(written.len(), on_disk.len());
    assert_eq!(
        written.modified().expect("mtime should be supported"),
        on_disk.modified().expect("mtime should be supported"),
        "the rename must not change the modification time captured before it"
    );
}

#[cfg(unix)]
#[test]
fn atomic_write_preserves_existing_unix_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join("private.txt");
    fs::write(&file_path, "secret").expect("failed to write initial file");
    fs::set_permissions(&file_path, fs::Permissions::from_mode(0o600))
        .expect("failed to set initial permissions");

    atomic_write_file(&file_path, b"new secret").expect("atomic write should succeed");

    let mode = fs::metadata(&file_path)
        .expect("file should exist")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "0600 permissions should survive the save");
}

#[cfg(unix)]
#[test]
fn atomic_write_private_file_is_owner_only_when_new_or_replaced() {
    use super::atomic_write_private_file;
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let new_file = temp_dir.path().join("new-secrets.json");
    let replaced_file = temp_dir.path().join("old-secrets.json");
    fs::write(&replaced_file, "{}").expect("failed to write initial file");
    fs::set_permissions(&replaced_file, fs::Permissions::from_mode(0o644))
        .expect("failed to set initial permissions");

    atomic_write_private_file(&new_file, b"{}").expect("atomic write should succeed");
    atomic_write_private_file(&replaced_file, b"{}").expect("atomic write should succeed");

    for path in [&new_file, &replaced_file] {
        let mode = fs::metadata(path)
            .expect("file should exist")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "{} must be owner-only", path.display());
    }
}

#[cfg(unix)]
#[test]
fn atomic_write_through_symlink_keeps_link_and_updates_target() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let target_path = temp_dir.path().join("real.txt");
    let link_path = temp_dir.path().join("link.txt");
    fs::write(&target_path, "original").expect("failed to write target");
    std::os::unix::fs::symlink(&target_path, &link_path).expect("failed to create symlink");

    atomic_write_file(&link_path, b"updated").expect("atomic write should succeed");

    let link_meta = fs::symlink_metadata(&link_path).expect("link should still exist");
    assert!(
        link_meta.file_type().is_symlink(),
        "the symlink must not be replaced by a regular file"
    );
    let target_contents = fs::read_to_string(&target_path).expect("target should exist");
    assert_eq!(
        target_contents, "updated",
        "the link target receives the write"
    );
}

#[test]
fn atomic_write_errors_when_parent_directory_is_missing() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let missing_parent = temp_dir.path().join("missing");
    let file_path = missing_parent.join("settings.json");

    let result = atomic_write_file(&file_path, b"content");

    assert!(
        result.is_err(),
        "write should fail when parent directory is missing"
    );
    assert!(
        !file_path.exists(),
        "destination should not be created on failure"
    );
}

#[test]
fn atomic_write_errors_with_empty_path() {
    let result = atomic_write_file(Path::new(""), b"content");
    assert!(result.is_err(), "empty destination path should fail");
}

/// Set or clear a file's write protection.
///
/// ### Arguments
/// - `path`: The file to change
/// - `read_only`: `true` to write-protect the file, `false` to make it writable
fn set_read_only(path: &Path, read_only: bool) {
    let mut permissions = fs::metadata(path).expect("file should exist").permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(if read_only { 0o444 } else { 0o644 });
    }
    #[cfg(not(unix))]
    #[allow(
        clippy::permissions_set_readonly_false,
        reason = "only clears the Windows read-only attribute"
    )]
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions).expect("failed to change the file permissions");
}

#[test]
fn atomic_write_refuses_a_read_only_file() {
    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join("protected.txt");
    fs::write(&file_path, "original").expect("failed to write initial file");
    set_read_only(&file_path, true);

    let result = atomic_write_file(&file_path, b"replaced");
    let contents = fs::read_to_string(&file_path).expect("file should still exist");
    set_read_only(&file_path, false);

    let error = result.expect_err("a read-only file must not be replaced");
    assert!(
        error.to_string().contains("read-only"),
        "the error must name the cause: {error}"
    );
    assert_eq!(contents, "original");
}

#[cfg(unix)]
#[test]
fn atomic_write_keeps_hard_links_to_the_file() {
    use std::os::unix::fs::MetadataExt;

    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let file_path = temp_dir.path().join("original.txt");
    let link_path = temp_dir.path().join("link.txt");
    fs::write(&file_path, "old").expect("failed to write initial file");
    fs::hard_link(&file_path, &link_path).expect("failed to create hard link");
    let inode = fs::metadata(&file_path).expect("file should exist").ino();

    let written = atomic_write_file(&file_path, b"new contents").expect("write should succeed");

    let on_disk = fs::metadata(&file_path).expect("file should exist");
    assert_eq!(on_disk.ino(), inode, "the file must keep its inode");
    assert_eq!(on_disk.nlink(), 2, "the hard link must survive the save");
    assert_eq!(
        fs::read_to_string(&link_path).expect("link should exist"),
        "new contents"
    );
    assert_eq!(written.len(), on_disk.len());
    assert_eq!(
        written.modified().expect("mtime should be supported"),
        on_disk.modified().expect("mtime should be supported")
    );
}

#[cfg(unix)]
#[test]
fn atomic_write_private_file_does_not_write_into_a_hard_link() {
    use super::atomic_write_private_file;

    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let secrets_path = temp_dir.path().join("secrets.json");
    let link_path = temp_dir.path().join("exposed.json");
    fs::write(&secrets_path, "{}").expect("failed to write initial file");
    fs::hard_link(&secrets_path, &link_path).expect("failed to create hard link");

    atomic_write_private_file(&secrets_path, b"secret").expect("write should succeed");

    assert_eq!(
        fs::read_to_string(&link_path).expect("link should exist"),
        "{}",
        "secrets must not reach an inode another path shares"
    );
    assert_eq!(
        fs::read_to_string(&secrets_path).expect("file should exist"),
        "secret"
    );
}

#[cfg(unix)]
#[test]
fn atomic_write_saves_a_writable_file_in_a_non_writable_directory() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = TempDir::new().expect("failed to create temp dir");
    let locked_dir = temp_dir.path().join("locked");
    fs::create_dir(&locked_dir).expect("failed to create directory");
    let file_path = locked_dir.join("shared.txt");
    fs::write(&file_path, "old").expect("failed to write initial file");
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555))
        .expect("failed to lock the directory");

    let result = atomic_write_file(&file_path, b"new contents");
    let entries = fs::read_dir(&locked_dir)
        .expect("directory should be readable")
        .count();
    let contents = fs::read_to_string(&file_path).expect("file should exist");
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755))
        .expect("failed to unlock the directory");

    result.expect("a writable file must be saved in place");
    assert_eq!(contents, "new contents");
    assert_eq!(entries, 1, "no temporary file may be left behind");
}
