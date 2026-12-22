use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::SyncState;
use crate::fulgur::state::SaveReceipt;
use crate::fulgur::sync::share;
use std::sync::Arc;
use std::thread;

/// Acknowledge shares whose tabs are open, once the session holding them is on disk.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
/// - `opened_ids`: The ids of the shares opened in tabs.
/// - `session_saved`: Answered once the session including those tabs is written.
pub fn acknowledge_opened_shares(
    profile: &ServerProfile,
    sync_state: &Arc<SyncState>,
    http_agent: &Arc<ureq::Agent>,
    opened_ids: Vec<String>,
    session_saved: SaveReceipt,
) {
    let profile = profile.clone();
    let sync_state = Arc::clone(sync_state);
    let http_agent = Arc::clone(http_agent);
    thread::spawn(move || {
        acknowledge_once_saved(
            &profile,
            &sync_state,
            &http_agent,
            &opened_ids,
            session_saved,
        );
    });
}

/// Wait for the session save, then record and acknowledge the opened shares.
///
/// ### Arguments
/// - `profile`: The server profile to acknowledge against.
/// - `sync_state`: The shared sync state holding the claim set, the ack ledger
///   and the token manager.
/// - `http_agent`: Shared HTTP agent for connection pooling.
/// - `opened_ids`: The ids of the shares opened in tabs.
/// - `session_saved`: Answered once the session including those tabs is written.
fn acknowledge_once_saved(
    profile: &ServerProfile,
    sync_state: &SyncState,
    http_agent: &ureq::Agent,
    opened_ids: &[String],
    session_saved: SaveReceipt,
) {
    if let Err(e) = session_saved.wait() {
        log::warn!(
            "Not acknowledging {} opened share(s) of profile {}: {e}. \
             They stay on the server and will be delivered again by the next launch.",
            opened_ids.len(),
            profile.id
        );
        return;
    }
    for id in opened_ids {
        sync_state.ack_ledger.record(&profile.id, id);
    }
    acknowledge_shares(profile, sync_state, http_agent, opened_ids);
}

/// Retry the acknowledgements a profile still owes for shares it already opened.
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
    use crate::fulgur::state::{StateDb, StateWriter, WindowsState};
    use crate::fulgur::sync::share::test_support::{SHARE_ID, make_http_agent, make_sync_state};
    use crate::test_support::serve_responses;
    use futures::channel::mpsc::unbounded;
    use std::time::Duration;

    /// Hand an empty session to a writer and return its receipt.
    ///
    /// ### Arguments
    /// - `db`: The state database, absent to make the save fail.
    ///
    /// ### Returns
    /// - `SaveReceipt`: The answered receipt, the writer having exited
    fn save_receipt(db: Option<StateDb>) -> SaveReceipt {
        let (notification_tx, _notification_rx) = unbounded();
        let writer = StateWriter::new(db, notification_tx);
        writer.save_async_with_receipt(WindowsState { windows: vec![] })
    }

    /// Open a state database that lives only as long as the test's directory.
    ///
    /// ### Arguments
    /// - `dir`: The directory holding the database.
    ///
    /// ### Returns
    /// - `StateDb`: The opened database
    fn open_db(dir: &tempfile::TempDir) -> StateDb {
        StateDb::open(&dir.path().join("state.db")).expect("open database")
    }

    #[test]
    fn shares_are_neither_acknowledged_nor_recorded_when_the_session_is_not_saved() {
        let sync_state = make_sync_state();
        let profile = ServerProfile::new("Server");
        acknowledge_once_saved(
            &profile,
            &sync_state,
            &make_http_agent(),
            &["a".to_string()],
            save_receipt(None),
        );
        assert_eq!(
            sync_state.ack_ledger.share_ids(&profile.id),
            Vec::<String>::new(),
            "a recorded share would never be delivered again"
        );
    }

    #[test]
    fn saved_shares_are_acknowledged_and_leave_no_record() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (base, server) =
            serve_responses(vec!["HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n"]);
        let sync_state = make_sync_state();
        sync_state
            .token_state
            .inject_token_for_test("token".to_string(), Duration::from_hours(1));
        sync_state
            .pending_ack_share_ids
            .lock()
            .insert(SHARE_ID.to_string());
        let mut profile = ServerProfile::new("Server");
        profile.server_url = Some(base);
        acknowledge_once_saved(
            &profile,
            &sync_state,
            &make_http_agent(),
            &[SHARE_ID.to_string()],
            save_receipt(Some(open_db(&dir))),
        );
        let heads = server.join().expect("server thread");
        assert!(heads[0].starts_with(&format!("POST /api/v2/shares/{SHARE_ID}/successful ")));
        assert_eq!(
            sync_state.ack_ledger.share_ids(&profile.id),
            Vec::<String>::new()
        );
        assert!(!sync_state.pending_ack_share_ids.lock().contains(SHARE_ID));
    }

    #[test]
    fn a_saved_share_the_server_did_not_hear_about_is_recorded() {
        let dir = tempfile::tempdir().expect("temp dir");
        let sync_state = make_sync_state();
        let profile = ServerProfile::new("No server URL");
        acknowledge_once_saved(
            &profile,
            &sync_state,
            &make_http_agent(),
            &[SHARE_ID.to_string()],
            save_receipt(Some(open_db(&dir))),
        );
        assert_eq!(sync_state.ack_ledger.share_ids(&profile.id), [SHARE_ID]);
    }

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
