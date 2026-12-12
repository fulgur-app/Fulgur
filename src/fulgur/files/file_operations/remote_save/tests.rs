use super::{Fulgur, remote_write_guard};
use crate::fulgur::files::file_operations::DiskChangePolicy;
use crate::fulgur::sync::ssh::sftp::{RemoteBaseline, RemoteFileVersion, RemoteWriteGuard};
use parking_lot::Mutex;
use std::sync::atomic::AtomicBool;

#[test]
fn test_publish_remote_save_outcome_ignores_timeout_after_success() {
    let save_finished = AtomicBool::new(false);
    let pending_save = Mutex::new(None);

    let published_success =
        Fulgur::publish_remote_save_outcome(&save_finished, &pending_save, Ok(()));
    let published_timeout = Fulgur::publish_remote_save_outcome(
        &save_finished,
        &pending_save,
        Err("SSH save timed out (60 s)".to_string()),
    );

    assert!(published_success, "first save outcome should win");
    assert!(!published_timeout, "timeout must be ignored after success");
    let result = pending_save.lock();
    assert!(result.is_some(), "one save outcome should be queued");
    assert!(result.as_ref().is_some_and(Result::is_ok));
}

#[test]
fn test_publish_remote_save_outcome_ignores_success_after_timeout() {
    let save_finished = AtomicBool::new(false);
    let pending_save = Mutex::new(None);

    let published_timeout = Fulgur::publish_remote_save_outcome(
        &save_finished,
        &pending_save,
        Err("SSH save timed out (60 s)".to_string()),
    );
    let published_success =
        Fulgur::publish_remote_save_outcome(&save_finished, &pending_save, Ok(()));

    assert!(published_timeout, "first save outcome should win");
    assert!(
        !published_success,
        "late success must be ignored after timeout"
    );
    let result = pending_save.lock();
    assert!(result.is_some(), "one save outcome should be queued");
    assert!(result.as_ref().is_some_and(Result::is_err));
}

#[test]
fn test_prompting_save_requires_the_version_current_at_write_time() {
    let baseline = RemoteBaseline::new(None);
    let worker_baseline = baseline.clone();
    assert_eq!(
        remote_write_guard(DiskChangePolicy::Prompt, &worker_baseline, false),
        RemoteWriteGuard::Unchanged(None)
    );

    let written = RemoteFileVersion {
        size: Some(4),
        mtime: Some(1_000),
    };
    baseline.set(Some(written));

    assert_eq!(
        remote_write_guard(DiskChangePolicy::Prompt, &worker_baseline, false),
        RemoteWriteGuard::Unchanged(Some(written)),
        "a save queued behind another one must expect the version that one wrote"
    );
}

#[test]
fn test_retry_of_a_verified_save_does_not_conflict_with_its_own_write() {
    assert_eq!(
        remote_write_guard(DiskChangePolicy::Prompt, &RemoteBaseline::default(), true),
        RemoteWriteGuard::Overwrite
    );
}

#[test]
fn test_overwriting_save_ignores_the_baseline() {
    assert_eq!(
        remote_write_guard(
            DiskChangePolicy::Overwrite,
            &RemoteBaseline::default(),
            false
        ),
        RemoteWriteGuard::Overwrite
    );
}
