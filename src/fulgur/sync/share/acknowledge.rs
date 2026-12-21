use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::sync::share;

/// Acknowledge the v2 shares decrypted in this pass, together with the earlier
/// shares whose acknowledgement failed, consuming them server-side.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
/// - `decrypted_ids`: IDs of shares decrypted successfully in this pass.
pub(super) fn acknowledge_downloaded_shares(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
    decrypted_ids: &[String],
) {
    let mut ids_to_ack = sync_state.ack_ledger.share_ids(&profile.id);
    {
        let pending_ack = sync_state.pending_ack_share_ids.lock();
        ids_to_ack.extend(
            decrypted_ids
                .iter()
                .filter(|id| pending_ack.contains(*id) && !ids_to_ack.contains(id))
                .cloned()
                .collect::<Vec<_>>(),
        );
    }
    acknowledge_shares(profile, sync_state, http_agent, &ids_to_ack);
}

/// Retry acknowledging the shares of a profile whose earlier acknowledgement failed.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
pub fn retry_unacknowledged_shares(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
) {
    let ids = sync_state.ack_ledger.share_ids(&profile.id);
    if !ids.is_empty() {
        log::info!(
            "Retrying the acknowledgement of {} share(s) for profile {}",
            ids.len(),
            profile.id
        );
    }
    acknowledge_shares(profile, sync_state, http_agent, &ids);
}

/// Acknowledge each share, recording the outcome in the claim set and the ack ledger.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
/// - `ids`: The share ids to acknowledge.
fn acknowledge_shares(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
    ids: &[String],
) {
    for id in ids {
        let result =
            share::acknowledge_share_download(profile, &sync_state.token_state, http_agent, id);
        record_acknowledgement(
            sync_state,
            &profile.id,
            id,
            result.map_err(|e| e.to_string()),
        );
    }
}

/// Record the outcome of one share acknowledgement.
///
/// ### Arguments
/// - `sync_state`: The shared sync state holding the claim set and the ack ledger.
/// - `profile_id`: The profile the share was received through.
/// - `id`: The share id.
/// - `result`: The acknowledgement outcome, with the failure reason on error.
fn record_acknowledgement(
    sync_state: &SyncState,
    profile_id: &str,
    id: &str,
    result: Result<(), String>,
) {
    match result {
        Ok(()) => {
            sync_state.pending_ack_share_ids.lock().remove(id);
            sync_state.ack_ledger.clear(profile_id, id);
        }
        Err(e) => {
            log::warn!(
                "Failed to acknowledge downloaded share {id}: {e}; it stays claimed and the acknowledgement will be retried"
            );
            sync_state
                .pending_ack_share_ids
                .lock()
                .insert(id.to_string());
            sync_state.ack_ledger.record(profile_id, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fulgur::sync::share::test_support::make_sync_state;

    #[test]
    fn a_failed_acknowledgement_keeps_the_share_claimed_and_records_it() {
        let sync_state = make_sync_state();
        record_acknowledgement(&sync_state, "home", "a", Err("offline".to_string()));
        assert!(sync_state.pending_ack_share_ids.lock().contains("a"));
        assert_eq!(sync_state.ack_ledger.share_ids("home"), ["a"]);
    }

    #[test]
    fn a_successful_acknowledgement_releases_the_claim_and_the_record() {
        let sync_state = make_sync_state();
        record_acknowledgement(&sync_state, "home", "a", Err("offline".to_string()));
        record_acknowledgement(&sync_state, "home", "a", Ok(()));
        assert!(!sync_state.pending_ack_share_ids.lock().contains("a"));
        assert_eq!(
            sync_state.ack_ledger.share_ids("home"),
            Vec::<String>::new()
        );
    }
}
