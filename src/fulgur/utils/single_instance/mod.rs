//! Single-instance coordination for Windows, Linux and macOS.
//!
//! When a new Fulgur process is launched while another one runs, this module
//! detects the already-running instance, forwards the launch to it, and lets
//! the caller exit early: file paths (taskbar jump list on Windows, double-click /
//! "Open with" on Linux, a terminal launch anywhere), jump list tasks, or a
//! `focus` command for a launch without files, so the session is never restored
//! by a second process. On macOS, Finder and the Dock already route a launch to
//! the running app through open events; the socket covers the launches they do
//! not route, such as `open -n` or the binary started from a terminal.
//!
//! Windows uses a named pipe scoped to the user and logon session, with a
//! user-only DACL and peer-user checks on both ends (see `windows_pipe`); Linux
//! and macOS use a private Unix domain socket. Both channels are keyed by a hash
//! of the configuration directory (see `instance_key`), so an installed Fulgur, a
//! portable Fulgur and a dev instance started with `-d` stay isolated from each
//! other.
//!
//! Each accepted connection is read on its own short-lived thread, so a client
//! that connects and never closes cannot block the listener.
//!
//! The listening instance receives the path, appends it to the shared
//! `pending_files` queue and signals the `wake` channel so the app opens /
//! focuses the file in the last focused window - the same queue and channel
//! used by the macOS "Open With" handler.
//!
//! Files forwarded by a `--read-only` launch are prefixed with `RO:` so that
//! only those files open read-only in the running instance.
//!
//! Jump list Tasks ("New Tab", "New Window") send a `CMD:new-tab` /
//! `CMD:new-window` line instead of a file path. The listener pushes these into
//! `pending_ipc_commands`, and the same wake delivers them in-process.

mod client;
mod listener;
mod transport;

#[cfg(all(test, unix))]
mod tests;
#[cfg(all(test, target_os = "windows"))]
mod windows_tests;

pub use client::{try_forward_to_existing_instance, try_send_command_to_existing_instance};
pub use listener::start_ipc_listener;
