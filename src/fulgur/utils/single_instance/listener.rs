//! Listener side of the single-instance IPC: the running instance accepts
//! forwarded launches and queues them for delivery.

use super::transport::{IpcListener, accept, bind, unblock_own_listener};
use crate::fulgur::{
    shared_state::ExternalOpenFile,
    utils::{ipc_protocol::read_ipc_connection, worker::Worker},
};
use futures::channel::mpsc::UnboundedSender;
use parking_lot::Mutex;
use std::{
    io::{BufReader, Read},
    sync::{Arc, atomic::Ordering},
    thread,
    time::Duration,
};

/// Pause after a failed accept, so a persistent error cannot spin the listener.
const IPC_ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

/// Maximum time a dropped IPC listener worker is joined before being detached.
/// The wakeup self-connect unblocks `accept` immediately, so this is short.
pub(super) const IPC_WORKER_JOIN_TIMEOUT: Duration = Duration::from_secs(2);

/// Start listening for messages from new Fulgur processes.
///
/// File-path lines are appended to `pending_files`, mirroring the macOS
/// "Open With" path. Lines prefixed with `CMD:` are appended to
/// `pending_ipc_commands` for in-process actions such as opening a new tab or
/// window. After each connection is read, a message is sent on `wake` so the
/// app delivers both queues to the last focused window.
///
/// ### Arguments
/// - `pending_files`: Shared queue to receive file paths forwarded by other instances
/// - `pending_ipc_commands`: Shared queue to receive command strings forwarded by other instances
/// - `wake`: Channel signalled once a forwarded message has been queued
///
/// ### Returns
/// - `Some(Worker)`: The Drop-owned listener worker; dropping it stops the
///   listener (the wakeup self-connects to unblock the pending `accept`).
/// - `None`: The listener could not be bound.
#[must_use]
pub fn start_ipc_listener(
    pending_files: Arc<Mutex<Vec<ExternalOpenFile>>>,
    pending_ipc_commands: Arc<Mutex<Vec<String>>>,
    wake: UnboundedSender<()>,
) -> Option<Worker> {
    let listener = match bind() {
        Ok(l) => l,
        Err(e) => {
            log::warn!("Could not start single-instance IPC listener: {e}");
            return None;
        }
    };
    Some(spawn_ipc_listener(
        listener,
        unblock_own_listener,
        pending_files,
        pending_ipc_commands,
        wake,
    ))
}

/// Spawn the worker thread accepting connections on a bound listener.
///
/// ### Arguments
/// - `listener`: The bound listener, moved into the worker
/// - `unblock_accept`: Connects to `listener` so a pending `accept` returns on shutdown
/// - `pending_files`: Shared queue to receive file paths forwarded by other instances
/// - `pending_ipc_commands`: Shared queue to receive command strings forwarded by other instances
/// - `wake`: Channel signalled after each connection has been read
///
/// ### Returns
/// - `Worker`: The Drop-owned listener worker
pub(super) fn spawn_ipc_listener(
    mut listener: IpcListener,
    unblock_accept: impl Fn() + Send + Sync + 'static,
    pending_files: Arc<Mutex<Vec<ExternalOpenFile>>>,
    pending_ipc_commands: Arc<Mutex<Vec<String>>>,
    wake: UnboundedSender<()>,
) -> Worker {
    Worker::spawn(
        "fulgur-ipc-listener",
        IPC_WORKER_JOIN_TIMEOUT,
        move |shutdown| {
            loop {
                let stream = accept(&mut listener);
                if shutdown.load(Ordering::Relaxed) {
                    log::info!("IPC listener shutdown requested, stopping");
                    break;
                }
                match stream {
                    Ok(stream) => spawn_connection_reader(
                        stream,
                        Arc::clone(&pending_files),
                        Arc::clone(&pending_ipc_commands),
                        wake.clone(),
                    ),
                    Err(e) => {
                        log::warn!("IPC listener accept error: {e}");
                        thread::sleep(IPC_ACCEPT_ERROR_BACKOFF);
                    }
                }
            }
        },
    )
    .with_wakeup(unblock_accept)
}

/// Read one accepted connection on its own thread, then signal `wake`.
///
/// Reading off the listener thread means a client that connects and never
/// closes only ties up its own reader, never the accept loop.
///
/// ### Arguments
/// - `stream`: The accepted connection
/// - `pending_files`: Shared queue to receive the forwarded file paths
/// - `pending_ipc_commands`: Shared queue to receive the forwarded commands
/// - `wake`: Channel signalled once the connection has been read
fn spawn_connection_reader(
    stream: impl Read + Send + 'static,
    pending_files: Arc<Mutex<Vec<ExternalOpenFile>>>,
    pending_ipc_commands: Arc<Mutex<Vec<String>>>,
    wake: UnboundedSender<()>,
) {
    let spawned = thread::Builder::new()
        .name("fulgur-ipc-connection".to_string())
        .spawn(move || {
            read_ipc_connection(
                BufReader::new(stream),
                &pending_files,
                &pending_ipc_commands,
            );
            let _ = wake.unbounded_send(());
        });
    if let Err(e) = spawned {
        log::warn!("Could not spawn an IPC connection reader: {e}");
    }
}
