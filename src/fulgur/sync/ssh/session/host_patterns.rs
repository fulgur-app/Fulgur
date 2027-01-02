use crate::fulgur::sync::ssh::DEFAULT_SSH_PORT;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use ssh_key::known_hosts::{Entry as KnownHostEntry, HostPatterns};

/// Key type name of every RSA key in `known_hosts`, also the name of its SHA-1 signature.
const RSA_KEY_TYPE: &str = "ssh-rsa";

/// Signature algorithms an RSA host key can be negotiated with, strongest first.
const RSA_SIGNATURE_ALGORITHMS: [&str; 3] = ["rsa-sha2-512", "rsa-sha2-256", RSA_KEY_TYPE];

/// Build an SSH host-key algorithm preference from existing `known_hosts` entries.
///
/// ### Arguments
/// - `entries`: Entries parsed from every `known_hosts` file OpenSSH reads.
/// - `host`: Hostname or IP used for the SSH connection.
/// - `port`: SSH port used for the SSH connection.
///
/// ### Returns
/// - `String`: Comma-separated `MethodType::HostKey` preference, the algorithms known for this
///   target first, then the defaults.
pub(super) fn hostkey_method_preferences_from_known_hosts(
    entries: &[KnownHostEntry],
    host: &str,
    port: u16,
) -> String {
    let mut merged = known_host_algorithms_for_target(entries, host, port);
    for alg in default_hostkey_algorithms() {
        push_unique_hostkey_alg(&mut merged, alg);
    }
    merged.join(",")
}

/// Extract matching host-key algorithms from parsed `known_hosts` entries.
///
/// ### Arguments
/// - `entries`: Parsed `known_hosts` entries.
/// - `host`: Hostname or IP used for lookup.
/// - `port`: SSH port used for lookup.
///
/// ### Returns
/// - `Vec<String>`: Distinct algorithm names in first-seen order.
fn known_host_algorithms_for_target(
    entries: &[KnownHostEntry],
    host: &str,
    port: u16,
) -> Vec<String> {
    let mut algorithms: Vec<String> = Vec::new();
    for entry in entries {
        if entry.marker().is_some() || !known_host_entry_matches_target(entry, host, port) {
            continue;
        }
        let key_algorithm = entry.public_key().algorithm();
        let key_type = key_algorithm.as_ref();
        if key_type == RSA_KEY_TYPE {
            for alg in RSA_SIGNATURE_ALGORITHMS {
                push_unique_hostkey_alg(&mut algorithms, alg);
            }
        } else {
            push_unique_hostkey_alg(&mut algorithms, key_type);
        }
    }
    algorithms
}

/// Check whether a `known_hosts` entry matches a target host and port.
///
/// ### Arguments
/// - `entry`: Parsed `known_hosts` entry.
/// - `host`: Hostname or IP used for the SSH connection.
/// - `port`: SSH port used for the SSH connection.
///
/// ### Returns
/// - `true`: The entry host pattern matches the target.
/// - `false`: The entry does not apply to the target.
pub(super) fn known_host_entry_matches_target(
    entry: &KnownHostEntry,
    host: &str,
    port: u16,
) -> bool {
    known_host_patterns_match(entry.host_patterns(), host, port)
}

/// Evaluate known-host host-pattern matching for a target host and port.
///
/// ### Arguments
/// - `patterns`: Parsed host pattern set for one known-host entry.
/// - `host`: Hostname or IP used for the SSH connection.
/// - `port`: SSH port used for the SSH connection.
///
/// ### Returns
/// - `true`: Pattern set matches this target host.
/// - `false`: Pattern set does not match.
fn known_host_patterns_match(patterns: &HostPatterns, host: &str, port: u16) -> bool {
    let candidates = host_match_candidates(host, port);
    match patterns {
        HostPatterns::Patterns(patterns) => match_known_host_patterns(patterns, &candidates),
        HostPatterns::HashedName { salt, hash } => candidates
            .iter()
            .any(|candidate| hashed_host_matches(salt, hash, candidate)),
    }
}

/// Build candidate host strings used by OpenSSH known-host matching.
///
/// ### Arguments
/// - `host`: Hostname or IP used for the SSH connection.
/// - `port`: SSH port used for the SSH connection.
///
/// ### Returns
/// - `Vec<String>`: Candidate values to test against one pattern entry.
fn host_match_candidates(host: &str, port: u16) -> Vec<String> {
    if port == DEFAULT_SSH_PORT {
        vec![host.to_string(), format!("[{host}]:{DEFAULT_SSH_PORT}")]
    } else {
        vec![format!("[{host}]:{port}")]
    }
}

/// Match an OpenSSH host pattern list (known-host entry or `ssh_config` `Host` line) with
/// negation semantics.
///
/// ### Arguments
/// - `patterns`: Host patterns from one known-host entry or one `Host` line.
/// - `candidates`: Candidate host representations for the current connection.
///
/// ### Returns
/// - `true`: At least one positive pattern matched and no negated match rejected it.
/// - `false`: No positive match, or a negated pattern matched.
pub(super) fn match_known_host_patterns(patterns: &[String], candidates: &[String]) -> bool {
    let mut matched = false;
    for pattern in patterns {
        let (negated, token) = if let Some(stripped) = pattern.strip_prefix('!') {
            (true, stripped)
        } else {
            (false, pattern.as_str())
        };

        if candidates
            .iter()
            .any(|candidate| wildcard_pattern_matches(token, candidate))
        {
            if negated {
                return false;
            }
            matched = true;
        }
    }
    matched
}

/// Match a target string against a known-host wildcard pattern.
///
/// ### Arguments
/// - `pattern`: Wildcard pattern using `*` and `?`.
/// - `target`: Candidate host string.
///
/// ### Returns
/// - `true`: Pattern matches the target.
/// - `false`: Pattern does not match.
fn wildcard_pattern_matches(pattern: &str, target: &str) -> bool {
    let pattern_chars: Vec<char> = pattern.chars().collect();
    let target_chars: Vec<char> = target.chars().collect();
    let mut pattern_index = 0usize;
    let mut target_index = 0usize;
    let mut star_pattern_index = None;
    let mut star_target_index = 0usize;

    while target_index < target_chars.len() {
        if pattern_index < pattern_chars.len()
            && (pattern_chars[pattern_index] == '?'
                || pattern_chars[pattern_index] == target_chars[target_index])
        {
            pattern_index += 1;
            target_index += 1;
        } else if pattern_index < pattern_chars.len() && pattern_chars[pattern_index] == '*' {
            star_pattern_index = Some(pattern_index);
            pattern_index += 1;
            star_target_index = target_index;
        } else if let Some(star_idx) = star_pattern_index {
            pattern_index = star_idx + 1;
            star_target_index += 1;
            target_index = star_target_index;
        } else {
            return false;
        }
    }

    while pattern_index < pattern_chars.len() && pattern_chars[pattern_index] == '*' {
        pattern_index += 1;
    }

    pattern_index == pattern_chars.len()
}

/// Validate a hashed known-host entry against a candidate host string.
///
/// ### Arguments
/// - `salt`: HMAC salt from the known-hosts hashed entry.
/// - `expected_hash`: SHA-1 HMAC output from the known-hosts hashed entry.
/// - `candidate`: Candidate host representation to verify.
///
/// ### Returns
/// - `true`: Candidate matches the hashed entry.
/// - `false`: Candidate does not match.
fn hashed_host_matches(salt: &[u8], expected_hash: &[u8; 20], candidate: &str) -> bool {
    type HmacSha1 = Hmac<Sha1>;
    let Ok(mut mac) = HmacSha1::new_from_slice(salt) else {
        return false;
    };
    mac.update(candidate.as_bytes());
    mac.verify_slice(expected_hash).is_ok()
}

/// Append a host-key algorithm to a list if it is not already present.
///
/// ### Arguments
/// - `list`: Ordered host-key algorithm list to mutate.
/// - `alg`: Candidate algorithm name.
fn push_unique_hostkey_alg(list: &mut Vec<String>, alg: &str) {
    if !alg.is_empty() && !list.iter().any(|existing| existing == alg) {
        list.push(alg.to_string());
    }
}

/// Return default host-key algorithms in preferred order, without any certificate algorithm.
///
/// ### Returns
/// - `&'static [&'static str]`: Built-in fallback algorithms.
fn default_hostkey_algorithms() -> &'static [&'static str] {
    &[
        "ssh-ed25519",
        "ecdsa-sha2-nistp256",
        "ecdsa-sha2-nistp384",
        "ecdsa-sha2-nistp521",
        RSA_SIGNATURE_ALGORITHMS[0],
        RSA_SIGNATURE_ALGORITHMS[1],
        RSA_SIGNATURE_ALGORITHMS[2],
    ]
}

#[cfg(test)]
mod tests {
    use super::super::host_key::test_fixtures::HOST_CERTIFICATE_OPENSSH;
    use super::super::known_hosts::KnownHostsStore;
    use super::{
        default_hostkey_algorithms, hostkey_method_preferences_from_known_hosts,
        known_host_algorithms_for_target, push_unique_hostkey_alg, wildcard_pattern_matches,
    };

    const RSA_KEY_OPENSSH: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQC3rCrc1gTMrKrY1gHhm1YneAjovr/9ojJIF6RTY7x0nIcK/cn5xjWnI/EBF5NY0RMA4njWOBiLIeCATcL3uOzxjUWVFaFg4KS28M2QGpYYCVa3f7S0/fVvCGXgF/QgLLdRYI3ppvRFCjZxgIRNTNlWezCFHNQ0edSU63K7TuMoaZJL7n04d/VFJKJlI8o1jxGZxRsMgk0NTVJkJ5qlx2gbEWrWlH9dxokoFMbyCSbzF8J94B+ZtMcZbwsGL5lvVoGnkROoAd+krqwJkGLDlUBK2S9pdk+aecDAwbCg/W3NS/VbAxYDjVhw7KvFU3Ba/kuzf5+kUB5VfF351R2jk9RT";

    /// Write `contents` to a temporary `known_hosts` file and load it through the shared loader.
    ///
    /// ### Arguments
    /// - `contents`: File contents to seed.
    ///
    /// ### Returns
    /// - `KnownHostsStore`: The parsed store.
    fn store_with(contents: &str) -> KnownHostsStore {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let path = dir.path().join("known_hosts");
        std::fs::write(&path, contents).expect("failed to write known_hosts");
        KnownHostsStore::load_from(vec![path])
    }

    #[test]
    fn wildcard_pattern_matches_supports_globs() {
        assert!(wildcard_pattern_matches("*.example.com", "dev.example.com"));
        assert!(wildcard_pattern_matches("srv-??", "srv-01"));
        assert!(!wildcard_pattern_matches("srv-??", "srv-001"));
    }

    #[test]
    fn known_host_algorithms_for_target_deduplicates_preserving_order() {
        let store = store_with(
            "\
example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ
example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X",
        );

        let key_types = known_host_algorithms_for_target(store.entries(), "example.com", 22);
        assert_eq!(key_types, vec!["ssh-ed25519".to_string()]);
    }

    #[test]
    fn a_malformed_line_keeps_the_host_key_preference() {
        let store = store_with(
            "this is not a valid entry\n\
example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ\n",
        );

        let preferences =
            hostkey_method_preferences_from_known_hosts(store.entries(), "example.com", 22);

        assert!(preferences.starts_with("ssh-ed25519,"));
    }

    #[test]
    fn a_host_known_by_its_rsa_key_prefers_every_rsa_signature_strongest_first() {
        let store = store_with(&format!("example.com {RSA_KEY_OPENSSH}\n"));

        let preferences =
            hostkey_method_preferences_from_known_hosts(store.entries(), "example.com", 22);

        assert_eq!(
            preferences,
            "rsa-sha2-512,rsa-sha2-256,ssh-rsa,ssh-ed25519,\
             ecdsa-sha2-nistp256,ecdsa-sha2-nistp384,ecdsa-sha2-nistp521"
        );
    }

    #[test]
    fn a_marked_line_does_not_steer_the_host_key_preference() {
        for marker in ["@revoked", "@cert-authority"] {
            let store = store_with(&format!(
                "{marker} * {RSA_KEY_OPENSSH}\n\
example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ\n"
            ));

            let algorithms = known_host_algorithms_for_target(store.entries(), "example.com", 22);

            assert_eq!(algorithms, vec!["ssh-ed25519".to_string()], "{marker}");
        }
    }

    #[test]
    fn an_unknown_host_prefers_the_default_algorithms() {
        let store = store_with("");

        let preferences =
            hostkey_method_preferences_from_known_hosts(store.entries(), "example.com", 22);

        assert_eq!(preferences, default_hostkey_algorithms().join(","));
    }

    #[test]
    fn a_certificate_algorithm_is_never_preferred() {
        for contents in [
            String::new(),
            format!("example.com {HOST_CERTIFICATE_OPENSSH}\n"),
        ] {
            let store = store_with(&contents);

            let preferences =
                hostkey_method_preferences_from_known_hosts(store.entries(), "example.com", 22);

            assert!(!preferences.contains("-cert-"), "{preferences}");
        }
    }

    #[test]
    fn push_unique_hostkey_alg_deduplicates() {
        let mut list = vec!["ssh-ed25519".to_string()];
        push_unique_hostkey_alg(&mut list, "ssh-ed25519");
        push_unique_hostkey_alg(&mut list, "rsa-sha2-256");
        assert_eq!(
            list,
            vec!["ssh-ed25519".to_string(), "rsa-sha2-256".to_string()]
        );
    }

    #[test]
    fn default_hostkey_algorithms_is_not_empty() {
        assert_ne!(default_hostkey_algorithms(), [] as [&str; 0]);
    }
}
