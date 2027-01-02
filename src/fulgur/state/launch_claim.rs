//! Decides which of several launches owns the session.
//!
//! Launches started at the same moment all find nobody listening. The session
//! lock separates them: the one that takes it keeps it and starts, the others
//! wait for its listener and hand their launch over.

use super::db::{SessionLock, SessionLockOutcome, try_acquire_session_lock};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// Pause between two attempts while the process owning the session starts or quits.
const CLAIM_RETRY_INTERVAL: Duration = Duration::from_millis(100);

/// What a launch must do once the ownership of the session is settled.
#[derive(Debug)]
#[must_use]
pub enum LaunchClaim {
    /// The running instance received the launch, this process must exit.
    HandedOver,
    /// This process must start. It owns the session when it holds the lock,
    /// which must then be passed to `WindowsState::load_with_db`.
    Start(Option<SessionLock>),
}

/// Hand a launch to the running instance, or claim the session database at `db_path`.
///
/// ### Arguments
/// - `db_path`: Path of the session database
/// - `grace`: Longest wait for an owner that does not receive the launch
/// - `hand_over`: Tries to give the launch to the running instance, returns whether it did
///
/// ### Returns
/// - `LaunchClaim::HandedOver`: `hand_over` succeeded
/// - `LaunchClaim::Start`: Nobody received the launch, with the lock if it was free
pub(super) fn claim_or_hand_over(
    db_path: &Path,
    grace: Duration,
    mut hand_over: impl FnMut() -> bool,
) -> LaunchClaim {
    let mut deadline = None;
    loop {
        if hand_over() {
            return LaunchClaim::HandedOver;
        }
        match try_acquire_session_lock(db_path) {
            SessionLockOutcome::Acquired(lock) => return LaunchClaim::Start(Some(lock)),
            SessionLockOutcome::Failed(e) => {
                log::warn!("Could not claim the session before starting: {e}");
                return LaunchClaim::Start(None);
            }
            SessionLockOutcome::HeldElsewhere => {}
        }
        let deadline = *deadline.get_or_insert_with(|| {
            log::info!("Another Fulgur process owns the session, waiting for its listener");
            Instant::now() + grace
        });
        if Instant::now() >= deadline {
            log::warn!("The Fulgur process owning the session never answered, starting normally");
            return LaunchClaim::Start(None);
        }
        thread::sleep(CLAIM_RETRY_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::{LaunchClaim, claim_or_hand_over};
    use crate::fulgur::state::{StateDb, db::STATE_DB_FILE_NAME};
    use std::{
        sync::{
            Barrier,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };
    use tempfile::TempDir;

    /// Grace that a passing test never reaches.
    const LONG_GRACE: Duration = Duration::from_secs(30);

    #[test]
    fn simultaneous_launches_leave_a_single_instance() {
        const LAUNCHES: usize = 8;
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join(STATE_DB_FILE_NAME);
        let listening = AtomicBool::new(false);
        let received = AtomicUsize::new(0);
        // Every launch makes its first attempt before any of them can claim the session.
        let nobody_found = Barrier::new(LAUNCHES);

        let owners: Vec<StateDb> = thread::scope(|scope| {
            let launches: Vec<_> = (0..LAUNCHES)
                .map(|_| {
                    scope.spawn(|| {
                        let mut first_attempt = true;
                        let claim = claim_or_hand_over(&db_path, LONG_GRACE, || {
                            if std::mem::take(&mut first_attempt) {
                                nobody_found.wait();
                                return false;
                            }
                            let delivered = listening.load(Ordering::SeqCst);
                            if delivered {
                                received.fetch_add(1, Ordering::SeqCst);
                            }
                            delivered
                        });
                        let LaunchClaim::Start(lock) = claim else {
                            return None;
                        };
                        assert!(lock.is_some(), "a launch started without the session");
                        let db = StateDb::open_claimed_or_fallback(&db_path, lock).unwrap();
                        listening.store(true, Ordering::SeqCst);
                        Some(db)
                    })
                })
                .collect();
            launches
                .into_iter()
                .filter_map(|launch| launch.join().unwrap())
                .collect()
        });

        assert_eq!(owners.len(), 1);
        assert!(!owners[0].is_ephemeral());
        assert_eq!(received.load(Ordering::SeqCst), LAUNCHES - 1);
    }

    #[test]
    fn a_launch_takes_over_the_session_of_an_owner_that_quits() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join(STATE_DB_FILE_NAME);
        let mut quitting_owner = Some(StateDb::open_or_fallback(&db_path).unwrap());
        let mut attempts = 0;

        let claim = claim_or_hand_over(&db_path, LONG_GRACE, || {
            attempts += 1;
            if attempts == 2 {
                quitting_owner.take();
            }
            false
        });

        assert!(matches!(claim, LaunchClaim::Start(Some(_))), "{claim:?}");
        assert_eq!(attempts, 2);
    }

    #[test]
    fn a_launch_starts_without_the_session_when_its_owner_never_answers() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join(STATE_DB_FILE_NAME);
        let _owner = StateDb::open_or_fallback(&db_path).unwrap();

        let claim = claim_or_hand_over(&db_path, Duration::ZERO, || false);

        assert!(matches!(claim, LaunchClaim::Start(None)), "{claim:?}");
    }
}
