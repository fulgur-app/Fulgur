mod append;
mod lookup;
#[cfg(test)]
mod test_fixtures;

use super::super::error::{ConnectionProblem, SshError};
use super::super::url::{EndpointPort, format_ssh_endpoint};
use super::known_hosts::KnownHostsStore;
use super::paths::{ensure_ssh_dir, known_hosts_path, set_file_permissions_600};
use append::{append_known_hosts_entry, known_hosts_entry_host};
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
/// Returns `SshError::ConnectionFailed` if libssh2 cannot allocate the collection.
///
/// ### Returns
/// - `Ok(ssh2::KnownHosts)`: Entries libssh2 could read from every existing file.
/// - `Err(SshError::ConnectionFailed)`: The collection could not be created.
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
    Ok(known_hosts)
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
    use super::libssh2_known_hosts;
    use super::test_fixtures::{SERVER_KEY_OPENSSH, server_key_bytes};
    use ssh2::Session;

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
