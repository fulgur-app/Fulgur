use super::*;
use zeroize::Zeroizing;

#[test]
fn key_includes_credential_digest() {
    let auth_a = SshAuth::Password(Zeroizing::new("hunter2".to_string()));
    let auth_b = SshAuth::Password(Zeroizing::new("trustno1".to_string()));
    let key_a = SshSessionKey::new("example.com", 22, "alice", &auth_a);
    let key_b = SshSessionKey::new("example.com", 22, "alice", &auth_b);
    assert_ne!(key_a, key_b);
    assert_ne!(key_a.credential_digest, [0u8; 32]);
}

#[test]
fn key_is_stable_for_same_credentials() {
    let auth = SshAuth::Password(Zeroizing::new("hunter2".to_string()));
    let key_a = SshSessionKey::new("example.com", 22, "alice", &auth);
    let key_b = SshSessionKey::new("example.com", 22, "alice", &auth);
    assert_eq!(key_a, key_b);
}

/// Build a session attempt with the given result.
///
/// ### Arguments
/// - `result`: Outcome of the operation.
/// - `broke_reused_session`: Whether the attempt broke a session reused from the pool.
///
/// ### Returns
/// - `SessionAttempt<u32, &'static str>`: The attempt.
fn attempt(
    result: Result<u32, &'static str>,
    broke_reused_session: bool,
) -> SessionAttempt<u32, &'static str> {
    SessionAttempt {
        result,
        broke_reused_session,
    }
}

#[test]
fn retry_once_on_reused_session_retries_a_failure_that_broke_a_reused_session() {
    let mut attempts = 0;
    let result = retry_once_on_reused_session(
        || {
            attempts += 1;
            if attempts == 1 {
                attempt(Err("stale session"), true)
            } else {
                attempt(Ok(7), false)
            }
        },
        || true,
    );
    assert_eq!(result, Ok(7));
    assert_eq!(attempts, 2);
}

#[test]
fn retry_once_on_reused_session_keeps_a_failure_on_a_fresh_session() {
    let mut attempts = 0;
    let result = retry_once_on_reused_session(
        || {
            attempts += 1;
            attempt(Err("permission denied"), false)
        },
        || true,
    );
    assert_eq!(result, Err("permission denied"));
    assert_eq!(attempts, 1);
}

#[test]
fn retry_once_on_reused_session_keeps_a_failure_that_left_the_session_usable() {
    let mut attempts = 0;
    let result = retry_once_on_reused_session(
        || {
            attempts += 1;
            attempt(Err("permission denied"), false)
        },
        || true,
    );
    assert_eq!(result, Err("permission denied"));
    assert_eq!(attempts, 1);
}

#[test]
fn map_err_keeps_the_retry_decision() {
    let mapped = attempt(Err("stale session"), true).map_err(str::to_uppercase);
    assert!(mapped.broke_reused_session);
    assert_eq!(mapped.result, Err("STALE SESSION".to_string()));
}

#[test]
fn retry_once_on_reused_session_keeps_a_checkout_failure() {
    let mut attempts = 0;
    let result: Result<u32, _> = retry_once_on_reused_session(
        || {
            attempts += 1;
            SessionAttempt::checkout_failed("connection refused")
        },
        || true,
    );
    assert_eq!(result, Err("connection refused"));
    assert_eq!(attempts, 1);
}

#[test]
fn retry_once_on_reused_session_skips_the_retry_when_not_allowed() {
    let mut attempts = 0;
    let result = retry_once_on_reused_session(
        || {
            attempts += 1;
            attempt(Err("stale session"), true)
        },
        || false,
    );
    assert_eq!(result, Err("stale session"));
    assert_eq!(attempts, 1);
}

#[test]
fn retry_once_on_reused_session_retries_at_most_once() {
    let mut attempts = 0;
    let result = retry_once_on_reused_session(
        || {
            attempts += 1;
            attempt(Err(if attempts == 1 { "first" } else { "second" }), true)
        },
        || true,
    );
    assert_eq!(result, Err("second"));
    assert_eq!(attempts, 2);
}

#[test]
fn retry_once_on_reused_session_does_not_repeat_a_success() {
    let mut attempts = 0;
    let result = retry_once_on_reused_session(
        || {
            attempts += 1;
            attempt(Ok(3), true)
        },
        || true,
    );
    assert_eq!(result, Ok(3));
    assert_eq!(attempts, 1);
}
