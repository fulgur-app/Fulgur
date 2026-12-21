use super::identities::ProfileIdentities;
use age::secrecy::ExposeSecret;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::path::Path;

/// Domain label mixed into every deduplication id, so the profile's private key
/// used as HMAC key never produces a MAC that is meaningful in another context.
const DEDUPLICATION_DOMAIN: &[u8] = b"fulgur-share-deduplication-v1\0";

/// Compute the server-side deduplication id of a shared file path.
///
/// ### Arguments
/// - `stored_identities`: The profile's keychain entry (one age identity per line)
/// - `path`: The local path of the shared file
///
/// ### Errors
/// - Returns an error if the entry cannot be parsed or holds no post-quantum identity.
///
/// ### Returns
/// - `Ok(String)`: The lowercase hex-encoded deduplication id
/// - `Err(anyhow::Error)`: No usable key was found in the entry
pub fn path_deduplication_id(stored_identities: &str, path: &Path) -> anyhow::Result<String> {
    let identities = ProfileIdentities::parse(stored_identities)?;
    let current = identities
        .current()
        .ok_or_else(|| anyhow::anyhow!("No post-quantum identity to key the deduplication id"))?;
    let secret = current.to_string();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.expose_secret().as_bytes())
        .map_err(|e| anyhow::anyhow!("Failed to key the deduplication HMAC: {e}"))?;
    mac.update(DEDUPLICATION_DOMAIN);
    mac.update(path.as_os_str().as_encoded_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}
