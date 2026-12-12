use super::super::{
    decrypt_bytes, encrypt_bytes, generate_key_pair, is_post_quantum_key_upgrade,
    is_valid_public_key, public_key_fingerprint, serialize,
};
use super::classical_key_pair;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};

/// Check whether an encrypted share carries a recipient stanza with the given tag.
///
/// ### Arguments
/// - `encrypted_b64`: The base64-encoded age file
/// - `tag`: The recipient stanza tag to look for
///
/// ### Returns
/// - `bool`: `true` if the header holds a stanza with that tag
fn has_stanza(encrypted_b64: &str, tag: &str) -> bool {
    let encrypted = BASE64.decode(encrypted_b64).unwrap();
    age::Decryptor::new(&encrypted[..])
        .unwrap()
        .has_recipient_stanza_tag(tag)
        .unwrap()
}

#[test]
fn test_encrypt_decrypt_bytes() {
    // Generate a key pair for testing
    let (private_key, public_key) = generate_key_pair();
    let public_key_str = public_key.to_string();
    let private_key_str = serialize(&private_key);

    let original_bytes = b"This is a test file content with some data!";
    let encrypted =
        encrypt_bytes(original_bytes, &public_key_str).expect("Encryption should succeed");
    assert_ne!(encrypted, String::from_utf8_lossy(original_bytes));
    let decrypted = decrypt_bytes(&encrypted, &private_key_str).expect("Decryption should succeed");
    assert_eq!(decrypted, original_bytes);
}

#[test]
fn test_encrypt_produces_different_ciphertext() {
    // Generate a key pair for testing
    let (private_key, public_key) = generate_key_pair();
    let public_key_str = public_key.to_string();
    let private_key_str = serialize(&private_key);

    let content_bytes = b"Same content";
    let encrypted1 = encrypt_bytes(content_bytes, &public_key_str).unwrap();
    let encrypted2 = encrypt_bytes(content_bytes, &public_key_str).unwrap();
    // Age encryption uses random nonces, so ciphertexts should differ
    assert_ne!(encrypted1, encrypted2);
    assert_eq!(
        decrypt_bytes(&encrypted1, &private_key_str).unwrap(),
        content_bytes
    );
    assert_eq!(
        decrypt_bytes(&encrypted2, &private_key_str).unwrap(),
        content_bytes
    );
}

#[test]
fn test_decrypt_with_wrong_key_fails() {
    // Generate two different key pairs
    let (_private_key1, public_key1) = generate_key_pair();
    let (private_key2, _public_key2) = generate_key_pair();
    let public_key1_str = public_key1.to_string();
    let private_key2_str = serialize(&private_key2);

    let content_bytes = b"Secret data";
    // Encrypt with public_key1
    let encrypted = encrypt_bytes(content_bytes, &public_key1_str).unwrap();
    // Try to decrypt with private_key2 (should fail)
    let result = decrypt_bytes(&encrypted, &private_key2_str);
    assert!(result.is_err());
}

#[test]
fn test_is_valid_public_key_accepts_generated_key() {
    let (_, public_key) = generate_key_pair();
    assert!(is_valid_public_key(&public_key.to_string()));
}

#[test]
fn test_public_key_fingerprint_is_stable_grouped_and_key_specific() {
    let (_, first) = generate_key_pair();
    let (_, second) = generate_key_pair();
    let first = first.to_string();
    let fingerprint = public_key_fingerprint(&first);
    assert_eq!(fingerprint, public_key_fingerprint(&first));
    assert_eq!(
        fingerprint.len(),
        19,
        "four groups of four plus three spaces"
    );
    assert!(fingerprint.split(' ').all(|group| {
        group.len() == 4
            && group
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
    }));
    assert_ne!(fingerprint, public_key_fingerprint(&second.to_string()));
}

#[test]
fn test_is_valid_public_key_rejects_garbage() {
    assert!(!is_valid_public_key("not-a-valid-age-key"));
    assert!(!is_valid_public_key(""));
    assert!(!is_valid_public_key("age1invalidchars!!!"));
}

#[test]
fn test_is_valid_public_key_rejects_private_key() {
    let (private_key, _) = generate_key_pair();
    let private_str = serialize(&private_key);
    assert!(!is_valid_public_key(&private_str));
}

#[test]
fn test_generated_keys_encrypt_with_the_hybrid_post_quantum_stanza() {
    let (private_key, public_key) = generate_key_pair();
    let public_key = public_key.to_string();
    assert!(public_key.starts_with("age1pq1"));
    let encrypted = encrypt_bytes(b"secret", &public_key).unwrap();
    assert!(has_stanza(&encrypted, "mlkem768x25519"));
    assert!(!has_stanza(&encrypted, "X25519"));
    assert_eq!(
        decrypt_bytes(&encrypted, &serialize(&private_key)).unwrap(),
        b"secret"
    );
}

#[test]
fn test_a_classical_device_key_is_still_valid_and_encrypted_to() {
    let (private_key, public_key) = classical_key_pair();
    assert!(is_valid_public_key(&public_key));
    let encrypted = encrypt_bytes(b"for an old release", &public_key).unwrap();
    assert!(has_stanza(&encrypted, "X25519"));
    assert_eq!(
        decrypt_bytes(&encrypted, &private_key).unwrap(),
        b"for an old release"
    );
}

#[test]
fn test_decrypt_bytes_rejects_an_empty_key_entry() {
    let (_, public_key) = generate_key_pair();
    let encrypted = encrypt_bytes(b"data", &public_key.to_string()).unwrap();
    assert!(decrypt_bytes(&encrypted, "\n").is_err());
}

#[test]
fn test_is_post_quantum_key_upgrade_only_matches_classical_to_post_quantum() {
    let classical = classical_key_pair().1;
    let other_classical = classical_key_pair().1;
    let post_quantum = generate_key_pair().1.to_string();
    let other_post_quantum = generate_key_pair().1.to_string();
    assert!(is_post_quantum_key_upgrade(&classical, &post_quantum));
    assert!(!is_post_quantum_key_upgrade(&classical, &other_classical));
    assert!(!is_post_quantum_key_upgrade(&post_quantum, &classical));
    assert!(!is_post_quantum_key_upgrade(
        &post_quantum,
        &other_post_quantum
    ));
}
