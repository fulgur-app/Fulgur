//! Persisting the shares whose download acknowledgement never reached the server.

use super::StateDb;
use crate::fulgur::state::persistence::UnacknowledgedShares;
use anyhow::anyhow;
use rusqlite::{TransactionBehavior, params};
use std::collections::HashSet;

impl StateDb {
    /// Read the unacknowledged shares.
    ///
    /// ### Errors
    /// - Returns an error if the query fails or if a row cannot be decoded.
    ///
    /// ### Returns
    /// - `Ok(UnacknowledgedShares)`: The persisted shares
    /// - `Err(anyhow::Error)`: The shares could not be read
    pub fn load_unacknowledged_shares(&self) -> anyhow::Result<UnacknowledgedShares> {
        let mut stmt = self
            .conn
            .prepare("SELECT profile_id, share_id FROM unacknowledged_shares")
            .map_err(|e| anyhow!("Failed to prepare the unacknowledged shares query: {e}"))?;
        let entries = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| anyhow!("Failed to query the unacknowledged shares: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| anyhow!("Failed to decode an unacknowledged share: {e}"))?;
        Ok(UnacknowledgedShares::from_entries(entries))
    }

    /// Persist the unacknowledged shares, writing only the rows that differ.
    ///
    /// ### Arguments
    /// - `shares`: The shares to persist
    ///
    /// ### Errors
    /// - Returns an error if the transaction cannot be opened, if a statement
    ///   fails, or if the commit fails.
    ///
    /// ### Returns
    /// - `Ok(usize)`: Number of rows inserted or deleted
    /// - `Err(anyhow::Error)`: The shares could not be persisted
    pub fn apply_unacknowledged_shares(
        &mut self,
        shares: &UnacknowledgedShares,
    ) -> anyhow::Result<usize> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| anyhow!("Failed to begin the unacknowledged shares transaction: {e}"))?;
        let mut stored: HashSet<(String, String)> = {
            let mut stmt = tx
                .prepare("SELECT profile_id, share_id FROM unacknowledged_shares")
                .map_err(|e| {
                    anyhow!("Failed to prepare the stored unacknowledged shares query: {e}")
                })?;
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| anyhow!("Failed to query the stored unacknowledged shares: {e}"))?
                .collect::<Result<_, _>>()
                .map_err(|e| anyhow!("Failed to decode a stored unacknowledged share: {e}"))?
        };
        let mut rows_written = 0;
        for (profile_id, share_id) in shares.entries() {
            if stored.remove(&(profile_id.to_string(), share_id.to_string())) {
                continue;
            }
            tx.execute(
                "INSERT INTO unacknowledged_shares (profile_id, share_id) VALUES (?1, ?2)",
                params![profile_id, share_id],
            )
            .map_err(|e| anyhow!("Failed to write unacknowledged share: {e}"))?;
            rows_written += 1;
        }
        for (profile_id, share_id) in &stored {
            rows_written += tx
                .execute(
                    "DELETE FROM unacknowledged_shares WHERE profile_id = ?1 AND share_id = ?2",
                    params![profile_id, share_id],
                )
                .map_err(|e| anyhow!("Failed to delete unacknowledged share: {e}"))?;
        }
        tx.commit()
            .map_err(|e| anyhow!("Failed to commit the unacknowledged shares transaction: {e}"))?;
        Ok(rows_written)
    }
}
