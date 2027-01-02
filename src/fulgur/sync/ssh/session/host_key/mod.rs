mod append;
mod lookup;
#[cfg(test)]
pub(super) mod test_fixtures;

use super::super::error::{ConnectionProblem, SshError};
use super::super::url::{EndpointPort, format_ssh_endpoint};
use super::known_hosts::KnownHostsStore;
use super::paths::{ensure_ssh_dir, known_hosts_path, set_file_permissions_600};
use append::{append_known_hosts_entry, host_key_algorithm_name, known_hosts_entry_host};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use lookup::resolve_known_host_check_result_with_known_hosts_fallback;
use sha2::{Digest, Sha256};
use ssh2::Session;
use std::path::PathBuf;

use super::HostKeyDecision;

/// Verify the server's host key against `~/.ssh/known_hosts` and the system-wide files.
///
/// ### Arguments
/// - `session`: Active SSH session after handshake, used to retrieve the server's host key.
/// - `host`: Hostname string, used for `known_hosts` lookup and callback.
/// - `port`: SSH port, used for `known_hosts` lookup and callback.
/// - `known_hosts_store`: Entries parsed from every `known_hosts` file OpenSSH reads.
/// - `host_key_cb`: Called with `(fingerprint_sha256_hex, host, port)` when the key is not found.
///
/// ### Returns
/// - `Ok(())`: Host key verified or accepted by the user.
/// - `Err(SshError::HostKeyMismatch)`: A `known_hosts` entry does not match the server.
/// - `Err(SshError::ConnectionFailed)`: Key rejected by the user or I/O error on `known_hosts`.
pub(super) fn check_host_key(
    session: &Session,
    host: &str,
    port: u16,
    known_hosts_store: &KnownHostsStore,
    host_key_cb: impl FnOnce(&str, &str, u16) -> HostKeyDecision,
) -> Result<(), SshError> {
    let kh_path = known_hosts_path()?;
    let known_hosts = libssh2_known_hosts(session, known_hosts_store.files())?;
    let endpoint = format_ssh_endpoint("", host, port, EndpointPort::Always);

    let (key, _) = session
        .host_key()
        .ok_or(SshError::ConnectionFailed(ConnectionProblem::NoHostKey))?;

    match resolve_known_host_check_result_with_known_hosts_fallback(
        &known_hosts,
        host,
        port,
        key,
        known_hosts_store.entries(),
    ) {
        ssh2::CheckResult::Match => {
            log::debug!("Host key of {endpoint} matches known_hosts");
            Ok(())
        }
        ssh2::CheckResult::Mismatch => Err(SshError::HostKeyMismatch {
            host: host.to_string(),
            port,
        }),
        ssh2::CheckResult::NotFound | ssh2::CheckResult::Failure => {
            let fingerprint = sha256_fingerprint(key);
            log::debug!("Host key of {endpoint} is unknown, asking the user to trust it");
            match host_key_cb(&fingerprint, host, port) {
                HostKeyDecision::Reject => Err(SshError::ConnectionFailed(
                    ConnectionProblem::HostKeyRejected { endpoint },
                )),
                HostKeyDecision::Accept => {
                    ensure_ssh_dir()?;
                    let known_host = known_hosts_entry_host(host, port);
                    append_known_hosts_entry(&kh_path, &known_host, key)?;
                    set_file_permissions_600(&kh_path);
                    log::info!(
                        "Trusted the host key of {endpoint} ({fingerprint}) and added it to known_hosts"
                    );
                    Ok(())
                }
            }
        }
    }
}

/// Load `known_hosts` files into a libssh2 collection, which covers key types `ssh-key` cannot
/// parse.
///
/// ### Arguments
/// - `session`: Session owning the collection.
/// - `files`: Files to load, in lookup order. Missing files are skipped.
///
/// ### Errors
/// Returns `SshError::ConnectionFailed` if libssh2 cannot allocate, list or filter the collection.
///
/// ### Returns
/// - `Ok(ssh2::KnownHosts)`: Plain-key entries libssh2 could read from every existing file.
/// - `Err(SshError::ConnectionFailed)`: The collection could not be created or filtered.
fn libssh2_known_hosts(session: &Session, files: &[PathBuf]) -> Result<ssh2::KnownHosts, SshError> {
    let mut known_hosts = session
        .known_hosts()
        .map_err(|e| SshError::ConnectionFailed(ConnectionProblem::Ssh(e.to_string())))?;
    for path in files.iter().filter(|path| path.exists()) {
        if let Err(e) = known_hosts.read_file(path, ssh2::KnownHostFileKind::OpenSSH) {
            log::debug!(
                "libssh2 stopped reading known_hosts file {} early: {e}",
                path.display()
            );
        }
    }
    remove_pinned_certificates(&known_hosts)
        .map_err(|e| SshError::ConnectionFailed(ConnectionProblem::Ssh(e.to_string())))?;
    Ok(known_hosts)
}

/// Remove every entry whose key is an OpenSSH certificate from a libssh2 collection.
///
/// ### Arguments
/// - `known_hosts`: Collection to filter. The files it was read from are left untouched.
///
/// ### Errors
/// - Returns an `ssh2::Error` if libssh2 cannot list or remove the entries.
///
/// ### Returns
/// - `Ok(())`: No certificate is left in the collection.
/// - `Err(ssh2::Error)`: libssh2 failed to list or remove an entry.
fn remove_pinned_certificates(known_hosts: &ssh2::KnownHosts) -> Result<(), ssh2::Error> {
    for entry in known_hosts.hosts()? {
        if is_certificate_key(entry.key()) {
            known_hosts.remove(&entry)?;
        }
    }
    Ok(())
}

/// Check whether a `known_hosts` key field holds an OpenSSH certificate instead of a plain key.
///
/// ### Arguments
/// - `encoded_key`: Base64 key field of a `known_hosts` line.
///
/// ### Returns
/// - `true`: The key blob names a certificate algorithm.
/// - `false`: The key is a plain key, or its algorithm name cannot be read.
fn is_certificate_key(encoded_key: &str) -> bool {
    BASE64.decode(encoded_key).is_ok_and(|key| {
        host_key_algorithm_name(&key).is_some_and(|name| name.contains("-cert-v01@"))
    })
}

/// Compute a colon-separated SHA-256 hex fingerprint from raw host-key bytes.
///
/// ### Arguments
/// - `key`: Raw bytes of the server's host key.
///
/// ### Returns
/// - `String`: Hex pairs joined by colons, e.g. `"ab:cd:ef:…"`.
fn sha256_fingerprint(key: &[u8]) -> String {
    let hash = Sha256::digest(key);
    hash.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::super::known_hosts::KnownHostsStore;
    use super::test_fixtures::{HOST_CERTIFICATE_OPENSSH, SERVER_KEY_OPENSSH, server_key_bytes};
    use super::{libssh2_known_hosts, resolve_known_host_check_result_with_known_hosts_fallback};
    use ssh2::Session;

    const OTHER_KEY_OPENSSH: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";

    /// Check the server key for `example.com:22` against a seeded `known_hosts` file.
    ///
    /// ### Arguments
    /// - `contents`: Contents of the `known_hosts` file.
    ///
    /// ### Returns
    /// - `ssh2::CheckResult`: The verdict `check_host_key` would act on.
    fn check_server_key_against(contents: &str) -> ssh2::CheckResult {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let path = dir.path().join("known_hosts");
        std::fs::write(&path, contents).expect("failed to seed known_hosts");
        let session = Session::new().expect("failed to create session");
        let store = KnownHostsStore::load_from(vec![path]);
        let known_hosts =
            libssh2_known_hosts(&session, store.files()).expect("failed to load known_hosts");
        resolve_known_host_check_result_with_known_hosts_fallback(
            &known_hosts,
            "example.com",
            22,
            &server_key_bytes(),
            store.entries(),
        )
    }

    #[test]
    fn a_host_known_only_by_a_pinned_certificate_is_unknown() {
        let result = check_server_key_against(&format!("example.com {HOST_CERTIFICATE_OPENSSH}\n"));

        assert!(matches!(result, ssh2::CheckResult::NotFound));
    }

    #[test]
    fn a_pinned_certificate_does_not_hide_a_changed_plain_key() {
        let result = check_server_key_against(&format!(
            "example.com {HOST_CERTIFICATE_OPENSSH}\nexample.com {OTHER_KEY_OPENSSH}\n"
        ));

        assert!(matches!(result, ssh2::CheckResult::Mismatch));
    }

    #[test]
    fn a_pinned_certificate_does_not_hide_a_trusted_plain_key() {
        let key = SERVER_KEY_OPENSSH.trim_end_matches(" server");

        let result = check_server_key_against(&format!(
            "example.com {HOST_CERTIFICATE_OPENSSH}\nexample.com {key}\n"
        ));

        assert!(matches!(result, ssh2::CheckResult::Match));
    }

    #[test]
    fn a_wildcard_marked_line_with_another_key_leaves_a_new_host_unknown() {
        for marker in ["@revoked", "@cert-authority"] {
            let result = check_server_key_against(&format!("{marker} * {OTHER_KEY_OPENSSH}\n"));

            assert!(matches!(result, ssh2::CheckResult::NotFound), "{marker}");
        }
    }

    #[test]
    fn a_wildcard_marked_line_does_not_hide_a_changed_plain_key() {
        for marker in ["@revoked", "@cert-authority"] {
            let result = check_server_key_against(&format!(
                "{marker} * {OTHER_KEY_OPENSSH}\nexample.com {OTHER_KEY_OPENSSH}\n"
            ));

            assert!(matches!(result, ssh2::CheckResult::Mismatch), "{marker}");
        }
    }

    #[test]
    fn a_wildcard_revocation_of_the_server_key_is_refused() {
        let key = SERVER_KEY_OPENSSH.trim_end_matches(" server");

        let result = check_server_key_against(&format!("@revoked * {key}\n"));

        assert!(matches!(result, ssh2::CheckResult::Mismatch));
    }

    #[test]
    fn an_unreadable_file_does_not_stop_libssh2_from_loading_the_others() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let malformed = dir.path().join("known_hosts");
        let global = dir.path().join("ssh_known_hosts");
        let missing = dir.path().join("ssh_known_hosts2");
        std::fs::write(&malformed, "example.com ssh-ed25519 short\n")
            .expect("failed to seed malformed file");
        let key = SERVER_KEY_OPENSSH.trim_end_matches(" server");
        std::fs::write(&global, format!("example.com {key}\n")).expect("failed to seed global");
        let session = Session::new().expect("failed to create session");
        let mut probe = session.known_hosts().expect("failed to create probe");
        assert!(
            probe
                .read_file(&malformed, ssh2::KnownHostFileKind::OpenSSH)
                .is_err(),
            "precondition: libssh2 must reject the malformed file"
        );

        let known_hosts = libssh2_known_hosts(&session, &[malformed, global, missing])
            .expect("a malformed file must not fail the load");

        assert!(matches!(
            known_hosts.check_port("example.com", 22, &server_key_bytes()),
            ssh2::CheckResult::Match
        ));
    }
}
