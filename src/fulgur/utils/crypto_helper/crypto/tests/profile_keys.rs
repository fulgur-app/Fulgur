use super::super::profile_keys::check_private_public_keys_with;
use super::super::{
    ProfileKeyFailure, decrypt_bytes, describe_key_failures, encrypt_bytes,
    ensure_active_profile_keypairs, ensure_profile_keypair, generate_key_pair, is_valid_public_key,
    serialize,
};
use super::classical_key_pair;
use crate::fulgur::settings::{ServerProfile, Settings};
use crate::fulgur::utils::crypto_helper::keychain::{
    load_private_key_from_keychain, private_key_user, save_or_remove_to_keychain,
    save_private_key_to_keychain,
};
use std::cell::Cell;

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
    let failures = check_private_public_keys_with(&mut settings, ensure_profile_keypair, |saved| {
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
    let failures = check_private_public_keys_with(&mut settings, ensure_profile_keypair, |_| {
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
