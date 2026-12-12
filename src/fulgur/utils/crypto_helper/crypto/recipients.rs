use age::{pq, x25519};
use sha2::{Digest, Sha256};

/// Bech32 prefix of a hybrid post-quantum (ML-KEM-768 + X25519) age recipient.
///
/// A classical X25519 recipient (`age1...`) never starts with it: the data part
/// of a Bech32 string cannot contain a second `1`.
const POST_QUANTUM_PUBLIC_KEY_PREFIX: &str = "age1pq1";

/// Parse a device public key of either supported type into an age recipient.
///
/// ### Arguments
/// - `public_key`: A post-quantum (`age1pq1...`) or classical X25519 (`age1...`) recipient
///
/// ### Errors
/// Returns an error if the key is neither a post-quantum nor an X25519 recipient.
///
/// ### Returns
/// - `Ok(Box<dyn age::Recipient>)`: The recipient to encrypt to
/// - `Err(anyhow::Error)`: The key is not a supported age recipient
pub(super) fn parse_recipient(public_key: &str) -> anyhow::Result<Box<dyn age::Recipient>> {
    if public_key.starts_with(POST_QUANTUM_PUBLIC_KEY_PREFIX) {
        return public_key
            .parse::<pq::Recipient>()
            .map(|recipient| Box::new(recipient) as Box<dyn age::Recipient>)
            .map_err(|e| anyhow::anyhow!("Failed to parse post-quantum public key: {e}"));
    }
    parse_classical_recipient(public_key)
}

/// Parse a classical X25519 recipient, still published by devices that have
/// not rotated to a post-quantum key (releases older than age 0.13 support).
///
/// ### Arguments
/// - `public_key`: The X25519 recipient (`age1...`)
///
/// ### Errors
/// - Returns an error if the key is not an X25519 recipient.
///
/// ### Returns
/// - `Ok(Box<dyn age::Recipient>)`: The recipient to encrypt to
/// - `Err(anyhow::Error)`: The key is not an X25519 recipient
#[allow(
    deprecated,
    reason = "devices running a release without post-quantum keys still publish X25519 recipients"
)]
fn parse_classical_recipient(public_key: &str) -> anyhow::Result<Box<dyn age::Recipient>> {
    public_key
        .parse::<x25519::Recipient>()
        .map(|recipient| Box::new(recipient) as Box<dyn age::Recipient>)
        .map_err(|e| anyhow::anyhow!("Failed to parse X25519 public key: {e}"))
}

/// Checks whether a string is a valid age public key, post-quantum or classical X25519.
///
/// ### Arguments
/// - `key`: The string to validate (expected format: `age1pq1...` or `age1...`)
///
/// ### Returns
/// - `bool`: `true` if the string parses as a supported age recipient, `false` otherwise
#[must_use]
pub fn is_valid_public_key(key: &str) -> bool {
    parse_recipient(key).is_ok()
}

/// Checks whether a public key change moves a device from a classical X25519
/// key to a post-quantum one, as the one-time rotation of an upgraded device does.
///
/// The check only classifies the change for display: the user must still
/// confirm the new key, since a server substituting its own post-quantum key
/// would look the same.
///
/// ### Arguments
/// - `pinned_key`: The key trusted for the device so far
/// - `reported_key`: The key the server now reports for the device
///
/// ### Returns
/// - `bool`: `true` when the pinned key is classical and the reported one post-quantum
#[must_use]
pub fn is_post_quantum_key_upgrade(pinned_key: &str, reported_key: &str) -> bool {
    !pinned_key.starts_with(POST_QUANTUM_PUBLIC_KEY_PREFIX)
        && reported_key.starts_with(POST_QUANTUM_PUBLIC_KEY_PREFIX)
}

/// Number of SHA-256 bytes kept in a public key fingerprint.
const FINGERPRINT_BYTES: usize = 8;

/// Short, human-comparable fingerprint of a public key.
///
/// ### Arguments
/// - `public_key`: The age recipient (`age1...`)
///
/// ### Returns
/// - `String`: The grouped fingerprint
#[must_use]
pub fn public_key_fingerprint(public_key: &str) -> String {
    let digest = Sha256::digest(public_key.trim().as_bytes());
    let hex = hex::encode_upper(&digest[..FINGERPRINT_BYTES]);
    hex.as_bytes()
        .chunks(4)
        .map(|group| String::from_utf8_lossy(group).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}
