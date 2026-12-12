use super::{
    client::forward_files,
    listener::{IPC_WORKER_JOIN_TIMEOUT, spawn_ipc_listener},
};
use crate::fulgur::{
    shared_state::ExternalOpenFile,
    utils::{
        ipc_protocol::command_line,
        windows_pipe::{self, PipeListener},
    },
};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use parking_lot::Mutex;
use std::{
    io::{ErrorKind, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// Environment variable naming the pipe a re-executed test process forwards to.
const FORWARD_CHILD_PIPE_ENV: &str = "FULGUR_TEST_FORWARD_CHILD_PIPE";

/// Environment variable naming the file a re-executed test process forwards.
const FORWARD_CHILD_FILE_ENV: &str = "FULGUR_TEST_FORWARD_CHILD_FILE";

/// Build a pipe name unique to one test, so tests never collide with a running Fulgur.
///
/// ### Returns
/// - `String`: A fresh pipe name
fn test_pipe_name() -> String {
    format!(r"\\.\pipe\Fulgur-test-{}", uuid::Uuid::new_v4())
}

/// Wait until the listener signals that it has read a connection.
///
/// ### Arguments
/// - `wake_rx`: The listener's wake receiver
///
/// ### Returns
/// - `true`: A wake arrived within five seconds
/// - `false`: No wake arrived
fn wait_for_wake(wake_rx: &mut UnboundedReceiver<()>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if wake_rx.try_recv().is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn test_pipe_listener_queues_files_and_commands_despite_a_stuck_client() {
    let name = test_pipe_name();
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("existing.txt");
    std::fs::write(&existing, "content").unwrap();
    let listener = PipeListener::bind(&name).expect("failed to create test pipe");
    let pending_files = Arc::new(Mutex::new(Vec::new()));
    let pending_ipc_commands = Arc::new(Mutex::new(Vec::new()));
    let (wake_tx, mut wake_rx) = unbounded();
    let unblock_name = name.clone();
    let worker = spawn_ipc_listener(
        listener,
        move || {
            let _ = windows_pipe::connect(&unblock_name);
        },
        Arc::clone(&pending_files),
        Arc::clone(&pending_ipc_commands),
        wake_tx,
    );

    // A client that connects and never closes must not block later clients.
    let _stuck = windows_pipe::connect_trusted(&name).unwrap();
    forward_files(
        windows_pipe::connect_trusted(&name).unwrap(),
        std::slice::from_ref(&existing),
        true,
    )
    .unwrap();
    assert!(wait_for_wake(&mut wake_rx), "files were not read");
    let mut stream = windows_pipe::connect_trusted(&name).unwrap();
    writeln!(stream, "{}", command_line("new-window")).unwrap();
    drop(stream);
    assert!(wait_for_wake(&mut wake_rx), "command was not read");

    assert_eq!(
        *pending_files.lock(),
        vec![ExternalOpenFile {
            path: std::fs::canonicalize(&existing).unwrap(),
            read_only: true,
        }]
    );
    assert_eq!(*pending_ipc_commands.lock(), vec!["new-window".to_string()]);

    let started = Instant::now();
    drop(worker);
    assert!(
        started.elapsed() < IPC_WORKER_JOIN_TIMEOUT,
        "the wakeup must unblock the pending connect so the worker joins"
    );
}

/// Forward one file and exit, when run as the child of
/// `test_pipe_listener_accepts_a_client_that_already_exited`; a no-op otherwise.
#[test]
fn forward_child_process() {
    let (Ok(name), Some(file)) = (
        std::env::var(FORWARD_CHILD_PIPE_ENV),
        std::env::var_os(FORWARD_CHILD_FILE_ENV),
    ) else {
        return;
    };
    forward_files(
        windows_pipe::connect_trusted(&name).unwrap(),
        &[PathBuf::from(file)],
        false,
    )
    .unwrap();
}

#[test]
fn test_pipe_listener_accepts_a_client_that_already_exited() {
    let name = test_pipe_name();
    let dir = tempfile::tempdir().unwrap();
    let forwarded = dir.path().join("forwarded.txt");
    std::fs::write(&forwarded, "content").unwrap();
    let listener = PipeListener::bind(&name).expect("failed to create test pipe");

    // The child connects to the pending instance, writes and exits before the
    // listener accepts, as Explorer's one-process-per-file launches do. Whether
    // its process object is still there when the listener looks it up is up to
    // Windows; `peer_user` covers the case where it is gone.
    let child_test = module_path!()
        .split_once("::")
        .map(|(_, path)| format!("{path}::forward_child_process"))
        .unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([child_test.as_str(), "--exact", "--test-threads=1"])
        .env(FORWARD_CHILD_PIPE_ENV, &name)
        .env(FORWARD_CHILD_FILE_ENV, &forwarded)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "the forwarding child failed: {status}");

    let pending_files = Arc::new(Mutex::new(Vec::new()));
    let (wake_tx, mut wake_rx) = unbounded();
    let unblock_name = name.clone();
    let _worker = spawn_ipc_listener(
        listener,
        move || {
            let _ = windows_pipe::connect(&unblock_name);
        },
        Arc::clone(&pending_files),
        Arc::new(Mutex::new(Vec::new())),
        wake_tx,
    );

    assert!(
        wait_for_wake(&mut wake_rx),
        "the file of an exited client was not read"
    );
    assert_eq!(
        *pending_files.lock(),
        vec![ExternalOpenFile {
            path: std::fs::canonicalize(&forwarded).unwrap(),
            read_only: false,
        }]
    );
}

#[test]
fn test_pipe_listener_refuses_an_existing_pipe() {
    let name = test_pipe_name();
    let _first = PipeListener::bind(&name).unwrap();

    assert!(
        PipeListener::bind(&name).is_err(),
        "a pipe that already exists must not be joined"
    );
}

#[test]
fn test_connect_without_listener_reports_not_found() {
    let error = windows_pipe::connect_trusted(&test_pipe_name()).unwrap_err();

    assert_eq!(error.kind(), ErrorKind::NotFound);
}

#[test]
fn test_pipe_name_is_scoped_to_user_and_session() {
    let name = windows_pipe::pipe_name("0123456789abcdef").unwrap();

    assert!(name.starts_with(r"\\.\pipe\Fulgur-S-1-"), "got {name}");
    assert!(name.ends_with("-0123456789abcdef"), "got {name}");
}

#[test]
fn test_distinct_installations_get_distinct_pipe_names() {
    let base = std::env::temp_dir();
    let installed =
        crate::fulgur::utils::instance_key::instance_id(&base.join("profile").join("Fulgur"));
    let portable = crate::fulgur::utils::instance_key::instance_id(
        &base.join("stick").join("Fulgur").join("data"),
    );

    assert_ne!(
        windows_pipe::pipe_name(&installed).unwrap(),
        windows_pipe::pipe_name(&portable).unwrap()
    );
}
