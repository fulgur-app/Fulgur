use super::{DeviceKeySource, TokenStateManager, get_valid_token, mint_access_token};
use crate::fulgur::sync::access_token::with_valid_token;
use crate::fulgur::sync::share::test_support::{
    CACHED_TOKEN, DEVICE_KEY, EMAIL, make_http_agent, make_server_profile, make_token_state,
    token_response,
};
use crate::fulgur::sync::synchronization::SynchronizationError;
use crate::test_support::{http_response, serve_requests, serve_responses};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

#[test]
fn minting_authenticates_with_the_typed_key_and_the_profile_email() {
    let (base, server) = serve_responses(vec![token_response("minted")]);
    let token = mint_access_token(
        &make_server_profile(base),
        &DeviceKeySource::Unsaved(Zeroizing::new("typed-key".to_string())),
        &make_http_agent(),
    )
    .expect("mint");
    assert_eq!(token, "minted");
    let request = server.join().expect("server").remove(0);
    assert!(request.is("POST /api/token"));
    assert_eq!(request.header("authorization"), Some("Bearer typed-key"));
    assert_eq!(request.header("x-user-email"), Some(EMAIL));
}

#[test]
fn a_minted_token_is_reused_until_it_must_be_refreshed() {
    let (base, server) = serve_responses(vec![token_response("minted")]);
    let profile = make_server_profile(base);
    let token_state = Arc::new(TokenStateManager::new());
    for _ in 0..2 {
        let token = get_valid_token(&profile, &token_state, &make_http_agent()).expect("token");
        assert_eq!(token, "minted");
    }
    let request = server.join().expect("server").remove(0);
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {DEVICE_KEY}").as_str())
    );
}

#[test]
fn a_stale_token_is_replaced() {
    let (base, server) = serve_responses(vec![token_response("minted")]);
    let token_state = Arc::new(TokenStateManager::new());
    token_state.inject_token_for_test("stale".to_string(), Duration::ZERO);
    let token = get_valid_token(&make_server_profile(base), &token_state, &make_http_agent());
    assert_eq!(token.expect("token"), "minted");
    server.join().expect("server");
}

#[test]
fn a_failed_mint_does_not_block_the_next_one() {
    let (base, server) = serve_responses(vec![
        http_response("401 Unauthorized", &[], ""),
        http_response("200 OK", &[], "not json"),
        token_response("minted"),
    ]);
    let profile = make_server_profile(base);
    let token_state = Arc::new(TokenStateManager::new());
    let mint = || get_valid_token(&profile, &token_state, &make_http_agent());
    assert!(matches!(
        mint(),
        Err(SynchronizationError::AuthenticationFailed)
    ));
    assert!(matches!(mint(), Err(SynchronizationError::Other(_))));
    assert_eq!(mint().expect("token"), "minted");
    server.join().expect("server");
}

#[test]
fn concurrent_requests_share_one_mint() {
    const THREADS: usize = 4;
    // The delay keeps the refresh in flight while the other threads ask for a token.
    let (base, server) = serve_requests(1, |_| {
        thread::sleep(Duration::from_millis(200));
        token_response("minted")
    });
    let profile = make_server_profile(base);
    let token_state = Arc::new(TokenStateManager::new());
    let start = Barrier::new(THREADS);
    thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                start.wait();
                let token = get_valid_token(&profile, &token_state, &make_http_agent());
                assert_eq!(token.expect("token"), "minted");
            });
        }
    });
    server.join().expect("server");
}

#[test]
fn a_rejected_cached_token_is_replaced_and_the_request_retried() {
    let (base, server) = serve_responses(vec![token_response("minted")]);
    let mut tokens = Vec::new();
    let result = with_valid_token(
        &make_server_profile(base),
        &make_token_state(),
        &make_http_agent(),
        |token| {
            tokens.push(token.to_string());
            if token == CACHED_TOKEN {
                Err(SynchronizationError::AuthenticationFailed)
            } else {
                Ok(())
            }
        },
    );
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(tokens, [CACHED_TOKEN, "minted"]);
    server.join().expect("server");
}

#[test]
fn a_rejected_fresh_token_is_not_retried() {
    let (base, server) = serve_responses(vec![token_response("minted")]);
    let mut attempts = 0;
    let result = with_valid_token(
        &make_server_profile(base),
        &Arc::new(TokenStateManager::new()),
        &make_http_agent(),
        |_| -> Result<(), SynchronizationError> {
            attempts += 1;
            Err(SynchronizationError::AuthenticationFailed)
        },
    );
    assert!(matches!(
        result,
        Err(SynchronizationError::AuthenticationFailed)
    ));
    assert_eq!(attempts, 1);
    server.join().expect("server");
}
