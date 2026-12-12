use base64::{Engine, engine::general_purpose::STANDARD as BASE64};

use super::identities::{ProfileIdentities, StoredIdentity};
use super::recipients::parse_recipient;

/// Encrypt bytes (e.g., compressed data) for file sharing using age encryption
///
/// ### Arguments
/// - `content_bytes`: The bytes to encrypt
/// - `recipient_public_key`: The recipient's age public key, post-quantum
///   (`age1pq1...`) or, for a device that has not rotated yet, X25519 (`age1...`)
///
/// ### Errors
/// - Returns an error if the recipient public key cannot be parsed, the
///   encryptor cannot be created, or writing the encrypted payload fails.
///
/// ### Returns
/// - `Ok(String)`: The base64-encoded encrypted content
/// - `Err(anyhow::Error)`: If the encryption failed
pub fn encrypt_bytes(content_bytes: &[u8], recipient_public_key: &str) -> anyhow::Result<String> {
    let recipient = parse_recipient(recipient_public_key)?;
    let encryptor = age::Encryptor::with_recipients(std::iter::once(recipient.as_ref()))
        .map_err(|e| anyhow::anyhow!("Failed to create encryptor: {e}"))?;
    let mut encrypted = vec![];
    let mut writer = encryptor
        .wrap_output(&mut encrypted)
        .map_err(|e| anyhow::anyhow!("Failed to create encryption writer: {e}"))?;
    std::io::Write::write_all(&mut writer, content_bytes)
        .map_err(|e| anyhow::anyhow!("Failed to write encrypted data: {e}"))?;
    writer
        .finish()
        .map_err(|e| anyhow::anyhow!("Failed to finish encryption: {e}"))?;
    // Encode to base64 for transmission
    Ok(BASE64.encode(encrypted))
}

/// Decrypt bytes (e.g., compressed data) received from another device using age decryption
///
/// ### Arguments
/// - `encrypted_b64`: Base64-encoded encrypted content
/// - `private_keys`: The recipient's keychain entry: one age private key per
///   line, post-quantum or retired X25519; every one is tried
///
/// ### Errors
/// - Returns an error if the input is not valid base64, a private key cannot
///   be parsed, the entry holds no key, the decryptor cannot be created, or
///   reading the decrypted payload fails.
///
/// ### Returns
/// - `Ok(Vec<u8>)`: The decrypted bytes
/// - `Err(anyhow::Error)`: If the decryption failed
pub fn decrypt_bytes(encrypted_b64: &str, private_keys: &str) -> anyhow::Result<Vec<u8>> {
    let encrypted = BASE64
        .decode(encrypted_b64)
        .map_err(|e| anyhow::anyhow!("Failed to decode base64: {e}"))?;
    let identities = ProfileIdentities::parse(private_keys)?;
    if identities.0.is_empty() {
        return Err(anyhow::anyhow!(
            "Failed to decrypt: no private key available"
        ));
    }
    let decryptor = age::Decryptor::new(&encrypted[..])
        .map_err(|e| anyhow::anyhow!("Failed to create decryptor: {e}"))?;
    let mut decrypted = vec![];
    let mut reader = decryptor
        .decrypt(identities.0.iter().map(StoredIdentity::as_age_identity))
        .map_err(|e| anyhow::anyhow!("Failed to decrypt: {e}"))?;
    std::io::Read::read_to_end(&mut reader, &mut decrypted)
        .map_err(|e| anyhow::anyhow!("Failed to read decrypted data: {e}"))?;
    Ok(decrypted)
}
