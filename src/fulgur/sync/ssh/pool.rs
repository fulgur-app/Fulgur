use super::auth::{CredentialPrompter, SshAuth};
use super::error::SshError;
use super::session::{HostKeyDecision, SshSession, connect};
use super::url::{EndpointPort, RemoteSpec, format_ssh_endpoint};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Time after which an idle SSH session is considered stale and discarded.
///
/// Kept short because idle pooled sessions exchange no traffic, so NAT idle timeouts and
/// server-side idle limits can silently kill them.
pub const SSH_SESSION_IDLE_TTL: Duration = Duration::from_mins(5);

/// Maximum number of idle sessions held by the pool at once.
const SSH_SESSION_POOL_CAPACITY: usize = 64;

/// Identifier for a pooled session, derived from connection coordinates and a credential digest.
///
/// Including a SHA-256 digest of the credentials ensures rotated credentials never
/// silently reuse a session authenticated under the previous ones.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SshSessionKey {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub credential_digest: [u8; 32],
}

impl SshSessionKey {
    /// Build a pool key from a `(host, port, user)` triple and the credentials used.
    ///
    /// ### Arguments
    /// - `host`: Hostname or IP of the remote server.
    /// - `port`: SSH port.
    /// - `user`: Username used for authentication.
    /// - `auth`: Credentials used for authentication; only their digest is stored.
    ///
    /// ### Returns
    /// - `Self`: The composite key used to look up cached sessions.
    pub fn new(
        host: impl Into<String>,
        port: u16,
        user: impl Into<String>,
        auth: &SshAuth,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            user: user.into(),
            credential_digest: auth.digest(),
        }
    }
}

/// Pool slot holding an idle SSH session and its last-used timestamp.
struct SlotEntry {
    session: SshSession,
    last_used: Instant,
}

/// Process-wide pool of authenticated SSH sessions keyed by `(host, port, user, credential-digest)`.
///
/// Idle sessions are checked out on demand and returned on guard drop. Stale entries are
/// evicted lazily on every `take`/`put` based on a configurable idle TTL.
pub struct SshSessionPool {
    entries: Mutex<HashMap<SshSessionKey, SlotEntry>>,
    idle_ttl: Duration,
}

impl SshSessionPool {
    /// Create an empty pool with the default idle TTL.
    ///
    /// ### Returns
    /// - `Self`: Empty pool ready to accept sessions.
    #[must_use]
    pub fn new() -> Self {
        Self::with_idle_ttl(SSH_SESSION_IDLE_TTL)
    }

    /// Create an empty pool with a custom idle TTL (used by tests).
    ///
    /// ### Arguments
    /// - `idle_ttl`: Maximum time an idle session may remain in the pool.
    ///
    /// ### Returns
    /// - `Self`: Empty pool with the supplied TTL.
    #[must_use]
    pub fn with_idle_ttl(idle_ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            idle_ttl,
        }
    }

    /// Try to remove and return a session for the given key, evicting stale entries first.
    ///
    /// ### Arguments
    /// - `key`: Composite key identifying the session.
    ///
    /// ### Returns
    /// - `Some(SshSession)`: A fresh enough idle session was available.
    /// - `None`: No session is cached for this key, or the cached one had expired.
    fn take(&self, key: &SshSessionKey) -> Option<SshSession> {
        let (session, stale) = {
            let mut entries = self.entries.lock();
            let stale = Self::evict_stale(&mut entries, self.idle_ttl);
            (entries.remove(key).map(|slot| slot.session), stale)
        };
        drop(stale);
        session
    }

    /// Insert a session into the pool, evicting the oldest entry if capacity is reached.
    ///
    /// ### Arguments
    /// - `key`: Composite key identifying the session.
    /// - `session`: Session to cache.
    fn put(&self, key: SshSessionKey, session: SshSession) {
        let evicted = {
            let mut entries = self.entries.lock();
            let mut evicted = Self::evict_stale(&mut entries, self.idle_ttl);
            if entries.len() >= SSH_SESSION_POOL_CAPACITY
                && let Some(oldest_key) = entries
                    .iter()
                    .min_by_key(|(_, slot)| slot.last_used)
                    .map(|(k, _)| k.clone())
            {
                evicted.extend(entries.remove(&oldest_key));
            }
            evicted.extend(entries.insert(
                key,
                SlotEntry {
                    session,
                    last_used: Instant::now(),
                },
            ));
            evicted
        };
        drop(evicted);
    }

    /// Remove entries whose last-used timestamp is older than `idle_ttl`.
    ///
    /// ### Arguments
    /// - `entries`: Locked pool map to mutate in place.
    /// - `idle_ttl`: Maximum allowed idle duration.
    ///
    /// ### Returns
    /// - `Vec<SlotEntry>`: The removed entries, still holding their sessions.
    #[must_use = "drop the stale sessions after releasing the pool lock"]
    fn evict_stale(
        entries: &mut HashMap<SshSessionKey, SlotEntry>,
        idle_ttl: Duration,
    ) -> Vec<SlotEntry> {
        let now = Instant::now();
        let stale: Vec<SlotEntry> = entries
            .extract_if(|_, slot| now.saturating_duration_since(slot.last_used) >= idle_ttl)
            .map(|(_, slot)| slot)
            .collect();
        if !stale.is_empty() {
            log::debug!("Closing {} idle SSH sessions", stale.len());
        }
        stale
    }

    /// Reuse a cached session if one is available, otherwise establish a new one.
    ///
    /// ### Arguments
    /// - `spec`: Parsed remote specification supplying host and port.
    /// - `user`: Resolved username; must not be empty.
    /// - `cached_auth`: Credentials that authenticated this target before. They select the
    ///   pooled session and, on cache miss, are tried first.
    /// - `host_key_cb`: Called only on cache miss when the host key is unknown.
    /// - `prompter`: Called only on cache miss when automatic authentication fails.
    ///
    /// ### Errors
    /// Returns an `SshError` on connect, handshake, host-key check, authentication,
    /// or SFTP initialization failures when establishing a new session.
    ///
    /// ### Returns
    /// - `Ok((PooledSession, SshAuth))`: The checked-out session, and the credentials it is
    ///   authenticated with. `PooledSession::run` returns the session to the pool unless its
    ///   operation failed in a way that may have broken it. The session records whether it
    ///   came from the pool, which `retry_once_on_reused_session` relies on.
    /// - `Err(SshError)`: Any failure during connect, handshake, host-key check,
    ///   auth, or SFTP init when establishing a new session.
    pub fn checkout_or_connect(
        self: &Arc<Self>,
        spec: &RemoteSpec,
        user: &str,
        cached_auth: Option<&SshAuth>,
        host_key_cb: impl FnOnce(&str, &str, u16) -> HostKeyDecision,
        prompter: &mut dyn CredentialPrompter,
    ) -> Result<(PooledSession, SshAuth), SshError> {
        if let Some(auth) = cached_auth {
            let key = SshSessionKey::new(&spec.host, spec.port, user, auth);
            match self.take(&key) {
                Some(session) if session.is_authenticated() => {
                    log::debug!(
                        "Reusing the pooled SSH session of {}",
                        format_ssh_endpoint(user, &spec.host, spec.port, EndpointPort::Always)
                    );
                    return Ok((self.guard(key, session, true), auth.clone()));
                }
                Some(_) => log::debug!(
                    "Discarding the pooled SSH session of {}, no longer authenticated",
                    format_ssh_endpoint(user, &spec.host, spec.port, EndpointPort::Always)
                ),
                None => {}
            }
        }

        let (session, auth) = connect(spec, user, cached_auth, host_key_cb, prompter)?;
        let key = SshSessionKey::new(&spec.host, spec.port, user, &auth);
        Ok((self.guard(key, session, false), auth))
    }

    /// Wrap a checked-out session so `PooledSession::run` can return it to this pool.
    ///
    /// ### Arguments
    /// - `key`: Key the session is returned under.
    /// - `session`: Authenticated session.
    /// - `reused`: Whether the session was taken from the pool rather than freshly connected.
    ///
    /// ### Returns
    /// - `PooledSession`: The session, bound to this pool.
    fn guard(
        self: &Arc<Self>,
        key: SshSessionKey,
        session: SshSession,
        reused: bool,
    ) -> PooledSession {
        PooledSession {
            key,
            session,
            pool: Arc::clone(self),
            reused,
        }
    }
}

/// Result of one attempt at running an operation on a pooled SSH session.
pub struct SessionAttempt<T, E> {
    result: Result<T, E>,
    /// The operation failed on a session reused from the pool, in a way that may have broken
    /// it, so a new connection may succeed where the stale one failed.
    broke_reused_session: bool,
}

impl<T, E> SessionAttempt<T, E> {
    /// Record an attempt that failed before any session was checked out.
    ///
    /// ### Arguments
    /// - `error`: Why no session could be checked out or connected.
    ///
    /// ### Returns
    /// - `Self`: A failed attempt that never ran on a reused session, so it is not retried.
    pub fn checkout_failed(error: E) -> Self {
        Self {
            result: Err(error),
            broke_reused_session: false,
        }
    }

    /// Convert the attempt's error, keeping whether it may be retried.
    ///
    /// ### Arguments
    /// - `convert`: Maps the operation's error.
    ///
    /// ### Returns
    /// - `SessionAttempt<T, F>`: The same attempt with the converted error.
    pub fn map_err<F>(self, convert: impl FnOnce(E) -> F) -> SessionAttempt<T, F> {
        SessionAttempt {
            result: self.result.map_err(convert),
            broke_reused_session: self.broke_reused_session,
        }
    }
}

/// Run an operation on a pooled SSH session, retrying once when it broke a reused one.
///
/// ### Arguments
/// - `attempt`: Checks out a session and runs the operation on it; may run twice, so the
///   operation must be safe to repeat.
/// - `may_retry`: Consulted before retrying; returns `false` once the caller no longer wants
///   a result, for example after a cancellation.
///
/// ### Errors
/// - Returns the error of the last attempt that ran.
///
/// ### Returns
/// - `Ok(T)`: The first attempt, or its retry, succeeded.
/// - `Err(E)`: The first attempt failed on a fresh session, did not break the reused one,
///   or could not be retried, or the retry failed too.
pub fn retry_once_on_reused_session<T, E: std::fmt::Display>(
    mut attempt: impl FnMut() -> SessionAttempt<T, E>,
    may_retry: impl Fn() -> bool,
) -> Result<T, E> {
    let SessionAttempt {
        result,
        broke_reused_session,
    } = attempt();
    match result {
        Err(error) if broke_reused_session && may_retry() => {
            log::info!("Reused SSH session failed, retrying on a new connection: {error}");
            attempt().result
        }
        result => result,
    }
}

impl Default for SshSessionPool {
    fn default() -> Self {
        Self::new()
    }
}

/// SSH session checked out from an `SshSessionPool`, consumed by `run`.
#[must_use = "a checked-out session is closed, not returned to the pool, unless it is run"]
pub struct PooledSession {
    key: SshSessionKey,
    session: SshSession,
    pool: Arc<SshSessionPool>,
    reused: bool,
}

impl PooledSession {
    /// Run an operation on the session, returning it to the pool unless it may be broken.
    ///
    /// ### Arguments
    /// - `operation`: SFTP work to run on the checked-out session.
    ///
    /// ### Returns
    /// - `SessionAttempt<T, SshError>`: The operation's result, tagged with whether it broke
    ///   a session reused from the pool, the only case `retry_once_on_reused_session` retries.
    pub fn run<T>(
        self,
        operation: impl FnOnce(&SshSession) -> Result<T, SshError>,
    ) -> SessionAttempt<T, SshError> {
        let Self {
            key,
            session,
            pool,
            reused,
        } = self;
        let result = operation(&session);
        let reusable = match &result {
            Ok(_) => true,
            Err(error) => session.is_reusable_after(error),
        };
        if reusable {
            pool.put(key, session);
        } else {
            log::debug!("Discarding the SSH session after a failure that may have broken it");
        }
        SessionAttempt {
            result,
            broke_reused_session: reused && !reusable,
        }
    }
}

#[cfg(test)]
mod tests {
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
}
