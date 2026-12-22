use std::collections::BTreeSet;

/// Shares opened and saved whose download acknowledgement is still owed, per sync profile.
///
/// The server keeps announcing a share until it is acknowledged, so these ids
/// are remembered across launches to be acknowledged instead of delivered a
/// second time. A share id is only unique within one server, so entries are
/// keyed on the `(profile_id, share_id)` pair.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnacknowledgedShares {
    shares: BTreeSet<(String, String)>,
}

impl UnacknowledgedShares {
    /// Build the set from `(profile_id, share_id)` entries.
    ///
    /// ### Arguments
    /// - `entries`: The unacknowledged shares
    ///
    /// ### Returns
    /// - `UnacknowledgedShares`: The set holding every entry
    #[must_use]
    pub fn from_entries(entries: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            shares: entries.into_iter().collect(),
        }
    }

    /// The unacknowledged shares, ordered by profile then share id.
    ///
    /// ### Returns
    /// - `impl Iterator<Item = (&str, &str)>`: The `(profile_id, share_id)` entries
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.shares
            .iter()
            .map(|(profile_id, share_id)| (profile_id.as_str(), share_id.as_str()))
    }

    /// The unacknowledged share ids of one sync profile.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares are listed
    ///
    /// ### Returns
    /// - `Vec<String>`: The profile's share ids, sorted
    #[must_use]
    pub fn share_ids(&self, profile_id: &str) -> Vec<String> {
        self.shares
            .iter()
            .filter(|(owner, _)| owner == profile_id)
            .map(|(_, share_id)| share_id.clone())
            .collect()
    }

    /// Remember a share whose acknowledgement is owed.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the share was received through
    /// - `share_id`: The share id
    ///
    /// ### Returns
    /// - `bool`: `true` when the share was not remembered yet
    pub fn insert(&mut self, profile_id: &str, share_id: &str) -> bool {
        self.shares
            .insert((profile_id.to_string(), share_id.to_string()))
    }

    /// Forget a share once it is acknowledged.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile the share was received through
    /// - `share_id`: The share id
    ///
    /// ### Returns
    /// - `bool`: `true` when the share was remembered
    pub fn remove(&mut self, profile_id: &str, share_id: &str) -> bool {
        self.shares
            .remove(&(profile_id.to_string(), share_id.to_string()))
    }

    /// Forget the shares of a sync profile that its server no longer announces.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares are checked
    /// - `announced`: Every share id the profile's server currently announces
    ///
    /// ### Returns
    /// - `Vec<String>`: The forgotten share ids
    pub fn forget_unannounced(&mut self, profile_id: &str, announced: &[String]) -> Vec<String> {
        let unannounced: Vec<String> = self
            .share_ids(profile_id)
            .into_iter()
            .filter(|id| !announced.contains(id))
            .collect();
        for id in &unannounced {
            self.remove(profile_id, id);
        }
        unannounced
    }

    /// Forget every share of a sync profile.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile whose shares are dropped
    ///
    /// ### Returns
    /// - `bool`: `true` when at least one share was dropped
    pub fn forget_profile(&mut self, profile_id: &str) -> bool {
        let remembered = self.shares.len();
        self.shares.retain(|(owner, _)| owner != profile_id);
        self.shares.len() != remembered
    }
}

#[cfg(test)]
mod tests {
    use super::UnacknowledgedShares;

    #[test]
    fn share_ids_are_listed_per_profile() {
        let mut shares = UnacknowledgedShares::default();
        assert!(shares.insert("home", "b"));
        assert!(shares.insert("home", "a"));
        assert!(shares.insert("work", "a"));
        assert!(!shares.insert("home", "a"), "already remembered");
        assert_eq!(shares.share_ids("home"), ["a", "b"]);
        assert_eq!(shares.share_ids("work"), ["a"]);
        assert_eq!(shares.share_ids("other"), Vec::<String>::new());
    }

    #[test]
    fn removing_a_share_keeps_the_same_id_of_another_profile() {
        let mut shares = UnacknowledgedShares::from_entries([
            ("home".to_string(), "a".to_string()),
            ("work".to_string(), "a".to_string()),
        ]);
        assert!(shares.remove("home", "a"));
        assert!(!shares.remove("home", "a"));
        assert_eq!(shares.entries().collect::<Vec<_>>(), [("work", "a")]);
    }

    #[test]
    fn forget_unannounced_keeps_announced_shares_and_other_profiles() {
        let mut shares = UnacknowledgedShares::from_entries([
            ("home".to_string(), "expired".to_string()),
            ("home".to_string(), "pending".to_string()),
            ("work".to_string(), "expired".to_string()),
        ]);
        let forgotten = shares.forget_unannounced("home", &["pending".to_string()]);
        assert_eq!(forgotten, ["expired"]);
        assert_eq!(
            shares.entries().collect::<Vec<_>>(),
            [("home", "pending"), ("work", "expired")]
        );
    }

    #[test]
    fn forget_profile_drops_only_that_profile() {
        let mut shares = UnacknowledgedShares::from_entries([
            ("home".to_string(), "a".to_string()),
            ("home".to_string(), "b".to_string()),
            ("work".to_string(), "c".to_string()),
        ]);
        assert!(shares.forget_profile("home"));
        assert!(!shares.forget_profile("home"));
        assert_eq!(shares.entries().collect::<Vec<_>>(), [("work", "c")]);
    }
}
