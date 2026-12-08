use age::{pq, secrecy::ExposeSecret, x25519};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::keychain::{load_private_key_from_keychain, save_private_key_to_keychain};
use crate::fulgur::settings::{ProfileId, ServerProfile, Settings};

/// Bech32 prefix of a hybrid post-quantum (ML-KEM-768 + X25519) age recipient.
///
/// A classical X25519 recipient (`age1...`) never starts with it: the data part
/// of a Bech32 string cannot contain a second `1`.
const POST_QUANTUM_PUBLIC_KEY_PREFIX: &str = "age1pq1";

/// Generate a matching pair of hybrid post-quantum private/public keys
///
/// ### Returns
/// - `(pq::Identity, pq::Recipient)`: The generated (private, public) key pair
#[must_use]
pub fn generate_key_pair() -> (pq::Identity, pq::Recipient) {
    let private_key = pq::Identity::generate();
    let public_key = private_key.to_public();
    log::info!("New post-quantum public and private keys generated!");
    (private_key, public_key)
}

/// Serializes the private key to a zeroizing string. The returned `Zeroizing<String>`
/// ensures the key material is overwritten with zeros when dropped.
///
/// ### Arguments
/// - `private_key`: the private key to serialize
///
/// ### Returns
/// - `Zeroizing<String>`: The serialized private key, zeroed on drop
#[must_use]
pub fn serialize(private_key: &pq::Identity) -> Zeroizing<String> {
    let secret = private_key.to_string();
    Zeroizing::new(secret.expose_secret().to_string())
}

/// One age identity held in a profile's keychain entry.
enum StoredIdentity {
    /// The hybrid ML-KEM-768 + X25519 identity used for new shares.
    PostQuantum(pq::Identity),
    /// A classical identity retired by the post-quantum rotation, kept to decrypt
    /// the shares encrypted to it before the rotation.
    Classical(x25519::Identity),
}

impl StoredIdentity {
    /// Parse one serialized age identity of either supported type.
    ///
    /// ### Arguments
    /// - `line`: The serialized identity (`AGE-SECRET-KEY-PQ-1...` or `AGE-SECRET-KEY-1...`)
    ///
    /// ### Errors
    /// - Returns an error if the line is neither a post-quantum nor an X25519 identity.
    ///
    /// ### Returns
    /// - `Ok(StoredIdentity)`: The parsed identity
    /// - `Err(anyhow::Error)`: The line is not a supported age identity
    fn parse(line: &str) -> anyhow::Result<Self> {
        line.parse::<pq::Identity>()
            .map(Self::PostQuantum)
            .or_else(|_| line.parse::<x25519::Identity>().map(Self::Classical))
            .map_err(|e| anyhow::anyhow!("Failed to parse stored private key: {e}"))
    }

    /// Serialize the identity, keeping the key material zeroized on drop.
    ///
    /// ### Returns
    /// - `Zeroizing<String>`: The serialized identity
    fn serialize(&self) -> Zeroizing<String> {
        let secret = match self {
            Self::PostQuantum(identity) => identity.to_string(),
            Self::Classical(identity) => identity.to_string(),
        };
        Zeroizing::new(secret.expose_secret().to_string())
    }

    /// View the identity through age's decryption trait.
    ///
    /// ### Returns
    /// - `&dyn age::Identity`: The identity, usable by an `age::Decryptor`
    fn as_age_identity(&self) -> &dyn age::Identity {
        match self {
            Self::PostQuantum(identity) => identity,
            Self::Classical(identity) => identity,
        }
    }
}

/// The age identities stored in a profile's keychain entry, one per line.
///
/// The current post-quantum identity comes first; any classical identity retired
/// by the post-quantum rotation follows it, so shares still pending on the server
/// from before the rotation stay decryptable.
struct ProfileIdentities(Vec<StoredIdentity>);

impl ProfileIdentities {
    /// Parse a keychain entry holding one serialized identity per line.
    ///
    /// ### Arguments
    /// - `stored`: The keychain entry; blank lines are ignored
    ///
    /// ### Errors
    /// - Returns an error if a non-blank line is not a supported age identity.
    ///
    /// ### Returns
    /// - `Ok(ProfileIdentities)`: The parsed identities, in stored order
    /// - `Err(anyhow::Error)`: A line could not be parsed
    fn parse(stored: &str) -> anyhow::Result<Self> {
        stored
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(StoredIdentity::parse)
            .collect::<anyhow::Result<Vec<_>>>()
            .map(Self)
    }

    /// The post-quantum identity new shares are encrypted to.
    ///
    /// ### Returns
    /// - `Some(&pq::Identity)`: The first post-quantum identity of the entry
    /// - `None`: The entry only holds classical identities and needs a rotation
    fn current(&self) -> Option<&pq::Identity> {
        self.0.iter().find_map(|identity| match identity {
            StoredIdentity::PostQuantum(identity) => Some(identity),
            StoredIdentity::Classical(_) => None,
        })
    }

    /// Put a newly generated post-quantum identity in front of the stored ones,
    /// keeping the retired identities for decryption.
    ///
    /// ### Returns
    /// - `pq::Recipient`: The public key of the new identity
    fn rotate_to_post_quantum(&mut self) -> pq::Recipient {
        let (private_key, public_key) = generate_key_pair();
        self.0.insert(0, StoredIdentity::PostQuantum(private_key));
        public_key
    }

    /// Serialize the identities as a keychain entry, one per line.
    ///
    /// ### Returns
    /// - `Zeroizing<String>`: The keychain entry, zeroed on drop
    fn serialize(&self) -> Zeroizing<String> {
        let lines: Vec<Zeroizing<String>> = self.0.iter().map(StoredIdentity::serialize).collect();
        let mut entry = Zeroizing::new(String::new());
        for line in &lines {
            if !entry.is_empty() {
                entry.push('\n');
            }
            entry.push_str(line);
        }
        entry
    }
}

/// Ensure a single profile has a post-quantum keypair in the keychain and a paired `public_key` set on the profile struct.
///
/// A profile whose keychain entry only holds a classical X25519 identity is
/// rotated once: a post-quantum identity is generated and stored in front of
/// the classical one, which stays in the entry to decrypt the shares sent
/// before the rotation. The next synchronization publishes the new public key.
///
/// The function does not save settings:  the caller is responsible for
/// persistence so the new public key is broadcast atomically with any
/// other change.
///
/// ### Arguments
/// - `profile`: The profile that may need a keypair.
///
/// ### Errors
/// - Returns an error if reading from the keychain fails, if the stored private
///   key cannot be parsed, or if saving a newly generated key to the keychain fails.
///
/// ### Returns
/// - `Ok(true)`: The profile's `public_key` was updated (generated, rotated,
///   or recovered from the keychain); the caller must persist settings.
/// - `Ok(false)`: The keypair already exists in full; no change was made.
/// - `Err(anyhow::Error)`: A keychain operation or key parsing/generation
///   failed.
pub fn ensure_profile_keypair(profile: &mut ServerProfile) -> anyhow::Result<bool> {
    let Some(stored) = load_private_key_from_keychain(&profile.id)? else {
        log::debug!(
            "Profile '{}' has no keypair, generating a new one",
            profile.name
        );
        let (new_private_key, new_public_key) = generate_key_pair();
        save_private_key_to_keychain(&profile.id, Some(&serialize(&new_private_key)))?;
        profile.public_key = Some(new_public_key.to_string());
        return Ok(true);
    };
    let mut identities = ProfileIdentities::parse(&stored)?;
    let public_key = if let Some(current) = identities.current() {
        current.to_public().to_string()
    } else {
        let public_key = identities.rotate_to_post_quantum().to_string();
        save_private_key_to_keychain(&profile.id, Some(&identities.serialize()))?;
        log::info!(
            "Profile '{}': rotated its encryption key to a post-quantum key",
            profile.name
        );
        public_key
    };
    if profile.public_key.as_deref() == Some(public_key.as_str()) {
        log::debug!("Profile '{}' already has a keypair", profile.name);
        return Ok(false);
    }
    log::info!(
        "Profile '{}': public key set from the keychain's current private key",
        profile.name
    );
    profile.public_key = Some(public_key);
    Ok(true)
}

/// An active profile whose keypair could not be ensured.
#[derive(Debug)]
pub struct ProfileKeyFailure {
    /// Id of the failing profile.
    pub profile_id: ProfileId,
    /// Display name of the failing profile.
    pub profile_name: String,
    /// The keychain or key parsing error.
    pub error: anyhow::Error,
}

/// Ensure each active profile has a valid X25519 keypair available in the
/// keychain and a paired public key in settings.
///
/// Every active profile is checked: a failing profile is reported and skipped,
/// never stopping the check of the others.
///
/// ### Arguments
/// - `settings`: The application settings; profiles whose keys had to be
///   generated will be mutated to carry the new public key.
///
/// ### Errors
/// - Returns an error if persisting the updated settings fails.
///
/// ### Returns
/// - `Ok(Vec<ProfileKeyFailure>)`: The active profiles whose keypair could not
///   be ensured, empty when every active profile has valid keys.
/// - `Err(anyhow::Error)`: Persisting the updated settings failed.
pub fn check_private_public_keys(
    settings: &mut Settings,
) -> anyhow::Result<Vec<ProfileKeyFailure>> {
    check_private_public_keys_with(settings, ensure_profile_keypair, Settings::save)
}

/// Ensure each active profile has a keypair without persisting settings, for
/// callers that persist them right after through `SettingsWriter`.
///
/// Every active profile is checked: a failing profile is reported and skipped,
/// never stopping the check of the others.
///
/// ### Arguments
/// - `settings`: The application settings; active profiles missing a public
///   key are mutated to carry one.
///
/// ### Returns
/// - `Vec<ProfileKeyFailure>`: The active profiles whose keypair could not be
///   ensured, empty when every active profile has valid keys.
pub fn ensure_active_profile_keypairs(settings: &mut Settings) -> Vec<ProfileKeyFailure> {
    ensure_active_profile_keypairs_with(settings, ensure_profile_keypair).failures
}

/// Build the user-facing message reporting profiles whose keypair could not be ensured.
///
/// ### Arguments
/// - `failures`: The failing profiles, expected to be non-empty.
///
/// ### Returns
/// - `String`: The message naming each failing profile with its error.
#[must_use]
pub fn describe_key_failures(failures: &[ProfileKeyFailure]) -> String {
    let details = failures
        .iter()
        .map(|failure| format!("{}: {}", failure.profile_name, failure.error))
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "Failed to initialize encryption keys. The affected servers stay disconnected until you reconnect them or restart Fulgur. Error: {details}"
    )
}

/// Outcome of ensuring the keypairs of the active profiles.
struct ActiveKeypairsCheck {
    /// Whether at least one profile's public key changed and settings need persisting.
    settings_changed: bool,
    /// The active profiles whose keypair could not be ensured.
    failures: Vec<ProfileKeyFailure>,
}

/// Ensure each active profile has a keypair through `ensure_keypair`, without
/// persisting settings. Does nothing while synchronization is off.
///
/// ### Arguments
/// - `settings`: The application settings; active profiles missing a public
///   key are mutated to carry one.
/// - `ensure_keypair`: Ensures one profile has a keypair, called once per active profile.
///
/// ### Returns
/// - `ActiveKeypairsCheck`: Whether settings changed, and the failing profiles.
fn ensure_active_profile_keypairs_with(
    settings: &mut Settings,
    mut ensure_keypair: impl FnMut(&mut ServerProfile) -> anyhow::Result<bool>,
) -> ActiveKeypairsCheck {
    let mut check = ActiveKeypairsCheck {
        settings_changed: false,
        failures: Vec::new(),
    };
    if !settings
        .app_settings
        .synchronization_settings
        .is_synchronization_activated
    {
        return check;
    }
    let active_profiles = settings
        .app_settings
        .synchronization_settings
        .profiles
        .iter_mut()
        .filter(|p| p.is_active);
    for profile in active_profiles {
        match ensure_keypair(profile) {
            Ok(changed) => check.settings_changed |= changed,
            Err(error) => {
                log::error!(
                    "Profile '{}': failed to ensure its encryption keypair: {error}",
                    profile.name
                );
                check.failures.push(ProfileKeyFailure {
                    profile_id: profile.id.clone(),
                    profile_name: profile.name.clone(),
                    error,
                });
            }
        }
    }
    check
}

/// Ensure each active profile has a keypair through `ensure_keypair`, persisting
/// settings through `save` only when at least one profile's public key changed.
///
/// ### Arguments
/// - `settings`: The application settings; active profiles missing a public
///   key are mutated to carry one.
/// - `ensure_keypair`: Ensures one profile has a keypair, called once per active profile.
/// - `save`: Persists the updated settings, called at most once.
///
/// ### Errors
/// - Returns an error if `save` fails.
///
/// ### Returns
/// - `Ok(Vec<ProfileKeyFailure>)`: The active profiles for which `ensure_keypair`
///   failed, empty when it succeeded for all of them.
/// - `Err(anyhow::Error)`: Persisting the settings failed.
fn check_private_public_keys_with(
    settings: &mut Settings,
    ensure_keypair: impl FnMut(&mut ServerProfile) -> anyhow::Result<bool>,
    save: impl FnOnce(&Settings) -> anyhow::Result<()>,
) -> anyhow::Result<Vec<ProfileKeyFailure>> {
    let check = ensure_active_profile_keypairs_with(settings, ensure_keypair);
    if check.settings_changed {
        log::debug!("Saving updated settings after key generation");
        save(settings)?;
    }
    Ok(check.failures)
}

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
fn parse_recipient(public_key: &str) -> anyhow::Result<Box<dyn age::Recipient>> {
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

#[cfg(test)]
mod tests {
    use super::super::keychain::{
        load_private_key_from_keychain, private_key_user, save_or_remove_to_keychain,
        save_private_key_to_keychain,
    };
    use super::{
        BASE64, ProfileKeyFailure, check_private_public_keys_with, decrypt_bytes,
        describe_key_failures, encrypt_bytes, ensure_active_profile_keypairs,
        ensure_profile_keypair, generate_key_pair, is_post_quantum_key_upgrade,
        is_valid_public_key, public_key_fingerprint, serialize,
    };
    use crate::fulgur::settings::{ServerProfile, Settings};
    use age::secrecy::ExposeSecret;
    use base64::Engine;
    use std::cell::Cell;
    use zeroize::Zeroizing;

    /// Generate a classical X25519 keypair, as releases without post-quantum keys did.
    ///
    /// ### Returns
    /// - `(Zeroizing<String>, String)`: The serialized (private, public) key pair
    #[allow(
        deprecated,
        reason = "tests the rotation and the decryption of shares sent to pre-rotation keys"
    )]
    fn classical_key_pair() -> (Zeroizing<String>, String) {
        let identity = age::x25519::Identity::generate();
        let public_key = identity.to_public().to_string();
        let private_key = Zeroizing::new(identity.to_string().expose_secret().to_string());
        (private_key, public_key)
    }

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

    /// Build settings holding the given profiles, with the synchronization master switch set.
    ///
    /// ### Arguments
    /// - `sync_activated`: The value of the synchronization master switch.
    /// - `profiles`: The server profiles to store.
    ///
    /// ### Returns
    /// - `Settings`: Default settings carrying the profiles and master switch.
    fn settings_with_profiles(sync_activated: bool, profiles: Vec<ServerProfile>) -> Settings {
        let mut settings = Settings::new();
        let sync = &mut settings.app_settings.synchronization_settings;
        sync.is_synchronization_activated = sync_activated;
        sync.profiles = profiles;
        settings
    }

    /// Build a profile with the given activation flag.
    ///
    /// ### Arguments
    /// - `name`: The profile name.
    /// - `is_active`: Whether the profile takes part in synchronization.
    ///
    /// ### Returns
    /// - `ServerProfile`: A fresh profile without a public key.
    fn profile(name: &str, is_active: bool) -> ServerProfile {
        let mut profile = ServerProfile::new(name);
        profile.is_active = is_active;
        profile
    }

    /// Remove the keychain entry of every profile in `settings`.
    ///
    /// ### Arguments
    /// - `settings`: The settings whose profiles' private keys are removed.
    fn remove_profile_keys(settings: &Settings) {
        for profile in &settings.app_settings.synchronization_settings.profiles {
            let _ = save_or_remove_to_keychain(&private_key_user(&profile.id), None);
        }
    }

    #[test]
    fn test_check_keys_is_noop_when_synchronization_is_off() {
        let mut settings = settings_with_profiles(false, vec![profile("Active", true)]);
        let saves = Cell::new(0);
        check_private_public_keys_with(&mut settings, ensure_profile_keypair, |_| {
            saves.set(saves.get() + 1);
            Ok(())
        })
        .expect("an inactive master switch must not fail");

        let active = &settings.app_settings.synchronization_settings.profiles[0];
        assert!(active.public_key.is_none(), "no key may be generated");
        assert!(
            load_private_key_from_keychain(&active.id)
                .unwrap()
                .is_none()
        );
        assert_eq!(saves.get(), 0, "settings must not be saved");
    }

    #[test]
    fn test_check_keys_only_touches_active_profiles_and_saves_once() {
        let mut settings = settings_with_profiles(
            true,
            vec![
                profile("Active", true),
                profile("Inactive", false),
                profile("Also-Active", true),
            ],
        );
        let saves = Cell::new(0);
        let failures =
            check_private_public_keys_with(&mut settings, ensure_profile_keypair, |saved| {
                saves.set(saves.get() + 1);
                assert!(
                    saved.app_settings.synchronization_settings.profiles[0]
                        .public_key
                        .is_some(),
                    "the saved settings must carry the generated public key"
                );
                Ok(())
            })
            .expect("key generation should succeed with the in-memory keychain");

        assert!(failures.is_empty());

        let profiles = &settings.app_settings.synchronization_settings.profiles;
        assert!(profiles[0].public_key.is_some());
        assert!(profiles[2].public_key.is_some());
        assert!(
            profiles[1].public_key.is_none(),
            "an inactive profile must not gain a public key"
        );
        assert!(
            load_private_key_from_keychain(&profiles[1].id)
                .unwrap()
                .is_none()
        );
        assert_eq!(saves.get(), 1, "settings must be saved exactly once");
        remove_profile_keys(&settings);
    }

    #[test]
    fn test_check_keys_does_not_save_when_keys_already_present() {
        let mut existing = profile("Existing", true);
        let (private_key, public_key) = generate_key_pair();
        save_private_key_to_keychain(&existing.id, Some(&serialize(&private_key))).unwrap();
        existing.public_key = Some(public_key.to_string());
        let mut settings = settings_with_profiles(true, vec![existing]);
        let saves = Cell::new(0);
        let failures =
            check_private_public_keys_with(&mut settings, ensure_profile_keypair, |_| {
                saves.set(saves.get() + 1);
                Ok(())
            })
            .expect("an existing keypair must validate");

        assert!(failures.is_empty());
        assert_eq!(saves.get(), 0, "unchanged settings must not be saved");
        remove_profile_keys(&settings);
    }

    #[test]
    fn test_ensure_active_profile_keypairs_generates_keys_for_active_profiles_only() {
        let mut settings = settings_with_profiles(
            true,
            vec![profile("Active", true), profile("Inactive", false)],
        );

        let failures = ensure_active_profile_keypairs(&mut settings);

        assert!(failures.is_empty());
        let profiles = &settings.app_settings.synchronization_settings.profiles;
        assert!(profiles[0].public_key.is_some());
        assert!(
            profiles[1].public_key.is_none(),
            "an inactive profile must not gain a public key"
        );
        remove_profile_keys(&settings);
    }

    #[test]
    fn test_describe_key_failures_names_every_failing_profile() {
        let failures = vec![
            ProfileKeyFailure {
                profile_id: "one".to_string(),
                profile_name: "Work".to_string(),
                error: anyhow::anyhow!("keychain locked"),
            },
            ProfileKeyFailure {
                profile_id: "two".to_string(),
                profile_name: "Home".to_string(),
                error: anyhow::anyhow!("bad key"),
            },
        ];

        let message = describe_key_failures(&failures);

        assert!(
            message.contains("Work: keychain locked; Home: bad key"),
            "{message}"
        );
    }

    #[test]
    fn test_check_keys_propagates_save_failure() {
        let mut settings = settings_with_profiles(true, vec![profile("Unsaved", true)]);
        let result = check_private_public_keys_with(&mut settings, ensure_profile_keypair, |_| {
            Err(anyhow::anyhow!("disk full"))
        });

        let error = result.expect_err("a failed save must be reported");
        assert!(error.to_string().contains("disk full"));
        remove_profile_keys(&settings);
    }

    #[test]
    fn test_check_keys_reports_a_failing_profile_and_still_checks_the_others() {
        let mut settings = settings_with_profiles(
            true,
            vec![profile("Locked", true), profile("Healthy", true)],
        );
        let saves = Cell::new(0);
        let failures = check_private_public_keys_with(
            &mut settings,
            |profile| {
                if profile.name == "Locked" {
                    Err(anyhow::anyhow!("keychain locked"))
                } else {
                    ensure_profile_keypair(profile)
                }
            },
            |_| {
                saves.set(saves.get() + 1);
                Ok(())
            },
        )
        .expect("a profile key failure must not fail the whole check");

        let profiles = &settings.app_settings.synchronization_settings.profiles;
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].profile_id, profiles[0].id);
        assert_eq!(failures[0].profile_name, "Locked");
        assert!(failures[0].error.to_string().contains("keychain locked"));
        assert!(profiles[0].public_key.is_none());
        assert!(
            profiles[1].public_key.is_some(),
            "a profile after the failing one must still get its keypair"
        );
        assert_eq!(
            saves.get(),
            1,
            "the healthy profile's new public key must be saved"
        );
        remove_profile_keys(&settings);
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
        let decrypted =
            decrypt_bytes(&encrypted, &private_key_str).expect("Decryption should succeed");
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
    fn test_ensure_profile_keypair_generates_when_keychain_is_empty() {
        let mut profile = ServerProfile::new("Fresh");
        assert!(profile.public_key.is_none());
        let generated = ensure_profile_keypair(&mut profile)
            .expect("keypair generation should succeed when keychain is empty");
        assert!(generated, "must report that a keypair was created");
        let public_key = profile
            .public_key
            .as_deref()
            .expect("public_key should be set after generation");
        assert!(
            is_valid_public_key(public_key),
            "generated public_key should parse as a valid age recipient"
        );
        assert!(
            load_private_key_from_keychain(&profile.id)
                .unwrap()
                .is_some(),
            "private key must be persisted in the keychain after generation"
        );
        // Cleanup.
        let _ = save_or_remove_to_keychain(&private_key_user(&profile.id), None);
    }

    #[test]
    fn test_ensure_profile_keypair_is_noop_when_both_halves_present() {
        let mut profile = ServerProfile::new("Already-Has-Keys");
        // Seed both halves.
        let (private_key, public_key) = generate_key_pair();
        save_private_key_to_keychain(&profile.id, Some(&serialize(&private_key))).unwrap();
        let original_public = public_key.to_string();
        profile.public_key = Some(original_public.clone());

        let generated = ensure_profile_keypair(&mut profile)
            .expect("noop path should succeed when both halves are present");
        assert!(
            !generated,
            "no generation should happen when keypair is already set"
        );
        assert_eq!(
            profile.public_key.as_deref(),
            Some(original_public.as_str()),
            "public_key must remain unchanged"
        );
        // Cleanup.
        let _ = save_or_remove_to_keychain(&private_key_user(&profile.id), None);
    }

    #[test]
    fn test_ensure_profile_keypair_recovers_public_key_from_existing_private_key() {
        // Reproduces the Begin-Synchronization-then-Save flow: a prior call
        // wrote the private key to the keychain but the in-memory profile
        // does not carry a public_key. ensure_profile_keypair must recover
        // (not regenerate) so the originally registered public key is
        // preserved.
        let mut profile = ServerProfile::new("Recovery");
        let (private_key, public_key) = generate_key_pair();
        let expected_public = public_key.to_string();
        save_private_key_to_keychain(&profile.id, Some(&serialize(&private_key))).unwrap();
        assert!(profile.public_key.is_none());

        let updated = ensure_profile_keypair(&mut profile)
            .expect("recovery path should succeed when private key exists");
        assert!(updated, "must report that the profile was updated");
        assert_eq!(
            profile.public_key.as_deref(),
            Some(expected_public.as_str()),
            "public_key must be derived from the existing private key, not regenerated"
        );

        // Verify the keychain still holds the same private key (it was not
        // overwritten by a fresh generation).
        let stored = load_private_key_from_keychain(&profile.id)
            .unwrap()
            .expect("private key should still be in keychain");
        let stored_identity: age::pq::Identity = stored.parse().unwrap();
        assert_eq!(
            stored_identity.to_public().to_string(),
            expected_public,
            "stored private key must still match the recovered public key"
        );
        // Cleanup.
        let _ = save_or_remove_to_keychain(&private_key_user(&profile.id), None);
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
    fn test_ensure_profile_keypair_rotates_a_classical_key_and_keeps_it_for_pending_shares() {
        let mut profile = ServerProfile::new("Rotating");
        let (classical_private, classical_public) = classical_key_pair();
        save_private_key_to_keychain(&profile.id, Some(&classical_private)).unwrap();
        profile.public_key = Some(classical_public.clone());
        let pending_share = encrypt_bytes(b"sent before the upgrade", &classical_public).unwrap();

        let updated = ensure_profile_keypair(&mut profile).expect("rotation should succeed");

        assert!(updated, "the rotated public key must be persisted");
        let rotated_public = profile.public_key.clone().unwrap();
        assert!(rotated_public.starts_with("age1pq1"));
        let stored = load_private_key_from_keychain(&profile.id)
            .unwrap()
            .expect("the keychain must hold the rotated entry");
        let lines: Vec<&str> = stored.lines().collect();
        assert_eq!(lines.len(), 2, "new post-quantum key plus the retired one");
        assert!(lines[0].starts_with("AGE-SECRET-KEY-PQ-1"));
        assert_eq!(lines[1], classical_private.as_str());
        assert_eq!(
            decrypt_bytes(&pending_share, &stored).unwrap(),
            b"sent before the upgrade",
            "a share sent to the retired key must stay decryptable"
        );
        let new_share = encrypt_bytes(b"sent after the upgrade", &rotated_public).unwrap();
        assert_eq!(
            decrypt_bytes(&new_share, &stored).unwrap(),
            b"sent after the upgrade"
        );

        let again = ensure_profile_keypair(&mut profile).unwrap();
        assert!(!again, "a rotated profile must not rotate again");
        assert_eq!(
            load_private_key_from_keychain(&profile.id)
                .unwrap()
                .unwrap(),
            stored
        );
        let _ = save_or_remove_to_keychain(&private_key_user(&profile.id), None);
    }

    #[test]
    fn test_ensure_profile_keypair_replaces_a_public_key_not_matching_the_keychain() {
        // A crash after the keychain rotation but before settings were saved
        // leaves the retired classical key in settings.
        let mut profile = ServerProfile::new("Stale-Public-Key");
        let (private_key, public_key) = generate_key_pair();
        save_private_key_to_keychain(&profile.id, Some(&serialize(&private_key))).unwrap();
        profile.public_key = Some(classical_key_pair().1);

        let updated = ensure_profile_keypair(&mut profile).unwrap();

        assert!(updated);
        assert_eq!(profile.public_key, Some(public_key.to_string()));
        let _ = save_or_remove_to_keychain(&private_key_user(&profile.id), None);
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
}
