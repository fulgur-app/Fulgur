use crate::fulgur::sync::share;
use std::time::Duration;

/// Longest silence accepted from the server while a share is downloading.
pub const SHARE_STALL_TIMEOUT: Duration = Duration::from_secs(10);

/// Time every share transfer gets on top of its size-dependent budget.
const SHARE_TRANSFER_BASE_TIMEOUT: Duration = Duration::from_secs(10);

/// Slowest transfer rate a share is given time for.
const MIN_SHARE_TRANSFER_BYTES_PER_SECOND: u64 = 16 * 1024;

/// Longest budget of a share transfer, reached when the server sets no size limit.
const MAX_SHARE_TRANSFER_TIMEOUT: Duration = Duration::from_hours(1);

/// Maximum number of bytes accepted from small JSON HTTP responses (token, ping).
pub const MAX_HTTP_SMALL_RESPONSE_BYTES: u64 = 64 * 1024;

/// Maximum number of bytes accepted from the devices listing response
/// (`GET /api/devices`).
pub const MAX_HTTP_DEVICES_RESPONSE_BYTES: u64 = 1024 * 1024;

/// Top-level JSON framing overhead allowance for a single-share response
/// (object braces, sibling fields like `id`, `file_name`, timestamps).
const SHARE_RESPONSE_FRAMING_BYTES: u64 = 4 * 1024;

/// Compute the wire-size cap for a single `GET /api/v2/shares/:id` fetch, derived from the server's advertised maximum file size.
///
/// ### Arguments
/// - `server_max_file_size`: The server-advertised max file size in bytes, or
///   `u64::MAX` when the server reports no limit.
///
/// ### Returns
/// - `u64`: The maximum number of bytes to accept from the single-share response,
///   or `u64::MAX` when the server reports no limit.
#[must_use]
pub fn max_http_single_share_response_bytes(server_max_file_size: u64) -> u64 {
    if server_max_file_size == u64::MAX {
        return u64::MAX;
    }
    server_max_file_size
        .saturating_mul(2)
        .saturating_add(share::JSON_OVERHEAD_PER_SHARE_BYTES as u64)
        .saturating_add(SHARE_RESPONSE_FRAMING_BYTES)
}

/// Compute how long a share upload or download may take in total.
///
/// ### Arguments
/// - `transfer_bytes`: The number of bytes to transfer, or an upper bound of it
///
/// ### Returns
/// - `Duration`: The time budget, growing with the size and never above
///   `MAX_SHARE_TRANSFER_TIMEOUT`
#[must_use]
pub fn share_transfer_timeout(transfer_bytes: u64) -> Duration {
    SHARE_TRANSFER_BASE_TIMEOUT
        .saturating_add(Duration::from_secs(
            transfer_bytes.div_ceil(MIN_SHARE_TRANSFER_BYTES_PER_SECOND),
        ))
        .min(MAX_SHARE_TRANSFER_TIMEOUT)
}

/// Resolve the server-advertised `max_file_size_bytes` into a concrete cap.
///
/// ### Arguments
/// - `advertised`: The `Option<u64>` received from the server's response
///
/// ### Returns
/// - `u64`: The resolved cap in bytes, or `u64::MAX` when unlimited
#[must_use]
pub fn resolve_server_max_file_size(advertised: Option<u64>) -> u64 {
    match advertised {
        None => u64::MAX,
        Some(0) => share::MAX_SYNC_SHARE_PAYLOAD_BYTES as u64,
        Some(n) => n,
    }
}

/// Validate and persist the server-advertised `max_file_size_bytes`.
///
/// ### Arguments
/// - `atomic`: The shared atomic holding the current cap
/// - `advertised`: The `Option<u64>` received from the server's response
pub fn store_server_max_file_size(atomic: &std::sync::atomic::AtomicU64, advertised: Option<u64>) {
    match advertised {
        None => log::info!("Server max file size: no limit"),
        Some(0) => log::warn!(
            "Server advertised max_file_size_bytes = 0 (would disable sharing); falling back to {} bytes",
            share::MAX_SYNC_SHARE_PAYLOAD_BYTES
        ),
        Some(n) => log::info!("Server max file size: {n} bytes"),
    }
    let value = resolve_server_max_file_size(advertised);
    atomic.store(value, std::sync::atomic::Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_SHARE_TRANSFER_TIMEOUT, SHARE_TRANSFER_BASE_TIMEOUT,
        max_http_single_share_response_bytes, resolve_server_max_file_size, share_transfer_timeout,
        store_server_max_file_size,
    };
    use crate::fulgur::sync::share;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    #[test]
    fn transfer_timeout_grows_with_the_size() {
        assert_eq!(share_transfer_timeout(0), SHARE_TRANSFER_BASE_TIMEOUT);
        assert_eq!(
            share_transfer_timeout(1024 * 1024),
            SHARE_TRANSFER_BASE_TIMEOUT + Duration::from_secs(64)
        );
    }

    #[test]
    fn transfer_timeout_stays_bounded_when_the_server_is_unlimited() {
        assert_eq!(share_transfer_timeout(u64::MAX), MAX_SHARE_TRANSFER_TIMEOUT);
    }

    #[test]
    fn single_share_cap_is_lifted_when_the_server_is_unlimited() {
        assert_eq!(max_http_single_share_response_bytes(u64::MAX), u64::MAX);
    }

    #[test]
    fn single_share_cap_derives_from_server_limit() {
        let server_max = 5 * 1024 * 1024;
        let expected = server_max * 2 + share::JSON_OVERHEAD_PER_SHARE_BYTES as u64 + 4 * 1024;
        assert_eq!(max_http_single_share_response_bytes(server_max), expected);
    }

    #[test]
    fn single_share_cap_covers_incompressible_default_file() {
        let default_plaintext = share::MAX_SYNC_SHARE_PAYLOAD_BYTES as u64;
        let worst_case_wire = default_plaintext * 137 / 100;
        assert!(max_http_single_share_response_bytes(default_plaintext) >= worst_case_wire);
    }

    #[test]
    fn single_share_cap_saturates_instead_of_overflowing() {
        assert_eq!(max_http_single_share_response_bytes(u64::MAX - 1), u64::MAX);
    }

    #[test]
    fn resolve_maps_none_to_unlimited() {
        assert_eq!(resolve_server_max_file_size(None), u64::MAX);
    }

    #[test]
    fn resolve_maps_zero_to_safe_default() {
        assert_eq!(
            resolve_server_max_file_size(Some(0)),
            share::MAX_SYNC_SHARE_PAYLOAD_BYTES as u64
        );
    }

    #[test]
    fn resolve_trusts_positive_values() {
        assert_eq!(resolve_server_max_file_size(Some(7 * 1024)), 7 * 1024);
    }

    #[test]
    fn none_is_stored_as_unlimited() {
        let atomic = AtomicU64::new(0);
        store_server_max_file_size(&atomic, None);
        assert_eq!(atomic.load(Ordering::Acquire), u64::MAX);
    }

    #[test]
    fn zero_is_replaced_with_safe_default() {
        let atomic = AtomicU64::new(0);
        store_server_max_file_size(&atomic, Some(0));
        assert_eq!(
            atomic.load(Ordering::Acquire),
            share::MAX_SYNC_SHARE_PAYLOAD_BYTES as u64
        );
    }

    #[test]
    fn positive_values_are_accepted_verbatim() {
        let atomic = AtomicU64::new(0);
        store_server_max_file_size(&atomic, Some(5 * 1024 * 1024));
        assert_eq!(atomic.load(Ordering::Acquire), 5 * 1024 * 1024);
    }

    #[test]
    fn very_large_values_are_trusted_as_user_choice() {
        let atomic = AtomicU64::new(0);
        store_server_max_file_size(&atomic, Some(u64::MAX - 1));
        assert_eq!(atomic.load(Ordering::Acquire), u64::MAX - 1);
    }
}
