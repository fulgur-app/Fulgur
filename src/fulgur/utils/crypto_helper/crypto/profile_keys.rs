use super::identities::{ProfileIdentities, generate_key_pair, serialize};
use crate::fulgur::settings::{ProfileId, ServerProfile, Settings};
use crate::fulgur::utils::crypto_helper::keychain::{
    load_private_key_from_keychain, save_private_key_to_keychain,
};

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
pub(super) fn check_private_public_keys_with(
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
