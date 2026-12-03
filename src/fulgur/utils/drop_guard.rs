//! Run cleanup code when a scope ends, including by panic

/// Run a closure exactly once, when the guard is dropped
///
/// ### Fields
/// - `cleanup`: The closure to run, taken on drop
pub struct DropGuard<F: FnOnce()> {
    cleanup: Option<F>,
}

impl<F: FnOnce()> DropGuard<F> {
    /// Arm a guard that runs `cleanup` when it goes out of scope
    ///
    /// ### Arguments
    /// - `cleanup`: The closure to run on drop, whether the scope returns or panics
    ///
    /// ### Returns
    /// - `DropGuard<F>`: The armed guard; bind it to a named variable such as
    ///   `_guard`, since `_` would drop it immediately
    #[must_use = "the cleanup runs as soon as the guard is dropped"]
    pub fn new(cleanup: F) -> Self {
        Self {
            cleanup: Some(cleanup),
        }
    }
}

impl<F: FnOnce()> Drop for DropGuard<F> {
    fn drop(&mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DropGuard;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn the_cleanup_runs_when_the_scope_returns() {
        let flag = AtomicBool::new(true);
        {
            let _guard = DropGuard::new(|| flag.store(false, Ordering::Release));
            assert!(flag.load(Ordering::Acquire));
        }
        assert!(!flag.load(Ordering::Acquire));
    }

    #[test]
    fn the_cleanup_runs_when_the_scope_panics() {
        let flag = AtomicBool::new(true);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _guard = DropGuard::new(|| flag.store(false, Ordering::Release));
            panic!("simulated failure while the flag is set");
        }));
        assert!(result.is_err());
        assert!(!flag.load(Ordering::Acquire));
    }
}
