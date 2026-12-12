use super::{
    client::forward_files,
    listener::{IPC_WORKER_JOIN_TIMEOUT, spawn_ipc_listener},
    transport::bind_socket,
};
use crate::fulgur::{
    shared_state::ExternalOpenFile,
    utils::{ipc_protocol::command_line, worker::Worker},
};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use parking_lot::Mutex;
use std::{
    io::{ErrorKind, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// Queues and wake receiver of a listener started on a test socket.
struct TestListener {
    worker: Worker,
    pending_files: Arc<Mutex<Vec<ExternalOpenFile>>>,
    pending_ipc_commands: Arc<Mutex<Vec<String>>>,
    wake_rx: UnboundedReceiver<()>,
}

/// Bind `socket` and start a listener on it, as `start_ipc_listener` does on the real socket.
///
/// ### Arguments
/// - `socket`: The socket path to listen on
///
/// ### Returns
/// - `TestListener`: The running worker with its queues and wake receiver
fn start_test_listener(socket: &Path) -> TestListener {
    let listener = bind_socket(socket).expect("failed to bind test socket");
    let pending_files = Arc::new(Mutex::new(Vec::new()));
    let pending_ipc_commands = Arc::new(Mutex::new(Vec::new()));
    let (wake_tx, wake_rx) = unbounded();
    let unblock_socket = socket.to_path_buf();
    let worker = spawn_ipc_listener(
        listener,
        move || {
            let _ = UnixStream::connect(&unblock_socket);
        },
        Arc::clone(&pending_files),
        Arc::clone(&pending_ipc_commands),
        wake_tx,
    );
    TestListener {
        worker,
        pending_files,
        pending_ipc_commands,
        wake_rx,
    }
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
fn test_listener_queues_forwarded_files_and_commands() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fulgur.sock");
    let existing = dir.path().join("existing.txt");
    std::fs::write(&existing, "content").unwrap();
    let missing = dir.path().join("missing.txt");
    let mut listener = start_test_listener(&socket);

    forward_files(
        UnixStream::connect(&socket).unwrap(),
        &[existing.clone(), missing],
        false,
    )
    .unwrap();
    assert!(wait_for_wake(&mut listener.wake_rx), "files were not read");
    let mut stream = UnixStream::connect(&socket).unwrap();
    writeln!(stream, "{}", command_line("new-tab")).unwrap();
    drop(stream);
    assert!(wait_for_wake(&mut listener.wake_rx), "command was not read");

    assert_eq!(
        *listener.pending_files.lock(),
        vec![ExternalOpenFile {
            path: std::fs::canonicalize(&existing).unwrap(),
            read_only: false,
        }]
    );
    assert_eq!(
        *listener.pending_ipc_commands.lock(),
        vec!["new-tab".to_string()]
    );
}

#[test]
fn test_bind_socket_replaces_a_stale_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fulgur.sock");
    drop(UnixListener::bind(&socket).unwrap());
    assert!(socket.exists(), "a dropped listener leaves its socket file");

    let listener = bind_socket(&socket).expect("a stale socket must be replaced");

    assert!(UnixStream::connect(&socket).is_ok());
    drop(listener);
}

#[test]
fn test_bind_socket_keeps_a_live_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fulgur.sock");
    let _live = UnixListener::bind(&socket).unwrap();

    let error = bind_socket(&socket).expect_err("a live socket must not be taken over");

    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    assert!(UnixStream::connect(&socket).is_ok());
}

#[test]
fn test_dropping_the_listener_worker_joins_and_closes_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fulgur.sock");
    let listener = start_test_listener(&socket);

    let started = Instant::now();
    drop(listener.worker);

    assert!(
        started.elapsed() < IPC_WORKER_JOIN_TIMEOUT,
        "the wakeup must unblock accept so the worker joins instead of timing out"
    );
    assert!(
        UnixStream::connect(&socket).is_err(),
        "the listener socket must be closed once the worker has exited"
    );
}
