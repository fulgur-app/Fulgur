use super::{
    DeviceKeySource, MAX_REFRESH_BUFFER, MAX_TOKEN_LIFETIME, TokenStateManager, is_token_valid,
    refresh_deadline,
};
use crate::fulgur::sync::synchronization::SynchronizationError;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const ONE_HOUR: Duration = Duration::from_hours(1);

#[test]
fn an_unsaved_key_is_used_as_typed() {
    let source = DeviceKeySource::Unsaved(Zeroizing::new("typed-key".to_string()));
    let key = source.resolve("unused-profile").expect("typed key");
    assert_eq!(key.as_str(), "typed-key");
}

#[test]
fn a_removed_key_is_reported_missing_without_reading_the_keychain() {
    let result = DeviceKeySource::Removed.resolve("unused-profile");
    assert!(matches!(
        result,
        Err(SynchronizationError::DeviceKeyMissing)
    ));
}

#[test]
fn a_panicking_refresh_releases_the_refresh_flag() {
    let manager = TokenStateManager::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _refresh = manager.begin_refresh(manager.state.lock());
        assert!(manager.state.lock().is_refreshing_token);
        panic!("simulated panic inside the token request");
    }));
    assert!(result.is_err());
    assert!(
        !manager.state.lock().is_refreshing_token,
        "A panic during a refresh must not wedge every later token request"
    );
}

#[test]
fn a_long_lived_token_is_refreshed_five_minutes_before_expiry() {
    let minted_at = Instant::now();
    let deadline = refresh_deadline(minted_at, ONE_HOUR);
    assert_eq!(deadline + MAX_REFRESH_BUFFER, minted_at + ONE_HOUR);
}

#[test]
fn a_short_lived_token_keeps_three_quarters_of_its_lifetime() {
    let minted_at = Instant::now();
    let lifetime = Duration::from_secs(60);
    let deadline = refresh_deadline(minted_at, lifetime);
    assert_eq!(deadline, minted_at + Duration::from_secs(45));
    assert!(is_token_valid(
        deadline,
        minted_at + Duration::from_secs(44)
    ));
    assert!(!is_token_valid(
        deadline,
        minted_at + Duration::from_secs(45)
    ));
}

#[test]
fn a_token_at_the_five_minute_boundary_is_still_reused() {
    let minted_at = Instant::now();
    let lifetime = MAX_REFRESH_BUFFER;
    let deadline = refresh_deadline(minted_at, lifetime);
    assert!(
        is_token_valid(deadline, minted_at),
        "A 5-minute token must not be stale as soon as it is minted"
    );
}

#[test]
fn a_token_with_no_lifetime_is_immediately_stale() {
    let minted_at = Instant::now();
    let deadline = refresh_deadline(minted_at, Duration::ZERO);
    assert!(!is_token_valid(deadline, minted_at));
}

#[test]
fn an_oversized_lifetime_is_capped_instead_of_overflowing() {
    let minted_at = Instant::now();
    let capped = refresh_deadline(minted_at, MAX_TOKEN_LIFETIME);
    for lifetime in [Duration::from_secs(i64::MAX.unsigned_abs()), Duration::MAX] {
        assert_eq!(refresh_deadline(minted_at, lifetime), capped);
    }
    assert!(is_token_valid(capped, minted_at));
}

#[test]
fn a_token_is_valid_until_its_deadline_and_stale_from_it() {
    let minted_at = Instant::now();
    let deadline = refresh_deadline(minted_at, ONE_HOUR);
    assert!(is_token_valid(deadline, minted_at));
    assert!(is_token_valid(
        deadline,
        minted_at + Duration::from_secs(55 * 60 - 1)
    ));
    assert!(!is_token_valid(deadline, deadline));
    assert!(!is_token_valid(deadline, deadline + Duration::from_secs(1)));
}
