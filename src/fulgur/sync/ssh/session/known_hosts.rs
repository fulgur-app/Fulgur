use super::paths::{global_known_hosts_paths, known_hosts_path};
use ssh_key::known_hosts::{Entry as KnownHostEntry, KnownHosts};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Host keys OpenSSH would consult for a connection, parsed once and shared by the host-key
/// algorithm preference and the host-key check.
pub(super) struct KnownHostsStore {
    files: Vec<PathBuf>,
    entries: Vec<KnownHostEntry>,
}

impl KnownHostsStore {
    /// Load the user's `~/.ssh/known_hosts` followed by the system-wide files.
    ///
    /// ### Returns
    /// - `KnownHostsStore`: Entries from every readable file, unparsable lines skipped.
    pub(super) fn load() -> Self {
        let mut files: Vec<PathBuf> = known_hosts_path().ok().into_iter().collect();
        files.extend(global_known_hosts_paths());
        Self::load_from(files)
    }

    /// Load and tolerantly parse the given `known_hosts` files.
    ///
    /// ### Arguments
    /// - `files`: Files to read, in lookup order. Missing or unreadable files are skipped.
    ///
    /// ### Returns
    /// - `KnownHostsStore`: Entries from every readable file, unparsable lines skipped.
    pub(super) fn load_from(files: Vec<PathBuf>) -> Self {
        let entries = files
            .iter()
            .flat_map(|path| parse_known_hosts_file(path))
            .collect();
        Self { files, entries }
    }

    /// Return the files this store was loaded from, in lookup order.
    ///
    /// ### Returns
    /// - `&[PathBuf]`: Every candidate file, including those that did not exist.
    pub(super) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Return the entries parsed from every file.
    ///
    /// ### Returns
    /// - `&[KnownHostEntry]`: Parsed entries, user file first.
    pub(super) fn entries(&self) -> &[KnownHostEntry] {
        &self.entries
    }
}

/// Read one `known_hosts` file and keep every line that parses.
///
/// ### Arguments
/// - `path`: File to read.
///
/// ### Returns
/// - `Vec<KnownHostEntry>`: Parsed entries, empty when the file is missing or unreadable.
fn parse_known_hosts_file(path: &Path) -> Vec<KnownHostEntry> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            log::warn!("Cannot read known_hosts file {}: {e}", path.display());
            return Vec::new();
        }
    };

    let contents = String::from_utf8_lossy(&bytes);
    let mut skipped_lines = 0usize;
    let entries = KnownHosts::new(&contents)
        .filter_map(|entry| entry.inspect_err(|_| skipped_lines += 1).ok())
        .collect();
    if skipped_lines > 0 {
        log::debug!(
            "Skipped {skipped_lines} unparsable line(s) in known_hosts file {}",
            path.display()
        );
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::KnownHostsStore;

    const ED25519_A: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const ED25519_B: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";

    #[test]
    fn a_malformed_line_does_not_hide_the_following_entries() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let path = dir.path().join("known_hosts");
        std::fs::write(
            &path,
            format!("# comment\nthis is not a valid entry\nexample.com {ED25519_A}\n"),
        )
        .expect("failed to seed known_hosts");

        let store = KnownHostsStore::load_from(vec![path]);

        assert_eq!(store.entries().len(), 1);
    }

    #[test]
    fn entries_from_every_file_are_kept_and_missing_files_are_skipped() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let user = dir.path().join("known_hosts");
        let global = dir.path().join("ssh_known_hosts");
        let missing = dir.path().join("ssh_known_hosts2");
        std::fs::write(&user, format!("example.com {ED25519_A}\n")).expect("failed to seed user");
        std::fs::write(&global, format!("example.org {ED25519_B}\n"))
            .expect("failed to seed global");

        let store = KnownHostsStore::load_from(vec![user, global, missing]);

        assert_eq!(store.entries().len(), 2);
        assert_eq!(store.files().len(), 3);
    }

    #[test]
    fn a_non_utf8_byte_does_not_discard_the_file() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let path = dir.path().join("known_hosts");
        let mut contents = b"caf\xe9.example ssh-ed25519 garbage\n".to_vec();
        contents.extend_from_slice(format!("example.com {ED25519_A}\n").as_bytes());
        std::fs::write(&path, contents).expect("failed to seed known_hosts");

        let store = KnownHostsStore::load_from(vec![path]);

        assert_eq!(store.entries().len(), 1);
    }
}
