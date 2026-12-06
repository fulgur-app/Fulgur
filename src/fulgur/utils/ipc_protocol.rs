//! Line protocol spoken between Fulgur instances over the single-instance channel.
//!
//! Each message is one line. A `CMD:` prefix carries a command (`CMD:new-tab`),
//! anything else is a file path, prefixed with `RO:` when the file must open
//! read-only. The transport lives in `single_instance`; this module is
//! platform-neutral so its tests run on every OS.

use crate::fulgur::shared_state::ExternalOpenFile;
use parking_lot::Mutex;
use std::{
    borrow::Cow,
    io::BufRead,
    path::{Path, PathBuf},
};

/// Prefix used to distinguish command messages from file-path messages.
const CMD_PREFIX: &str = "CMD:";

/// Prefix marking a forwarded file path as read-only.
const READ_ONLY_PREFIX: &str = "RO:";

/// Prefix marking a forwarded file path sent as percent-encoded native bytes.
const ENCODED_PATH_PREFIX: &str = "ENC:";

/// A message received from another Fulgur instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcMessage {
    /// An in-process action such as `new-tab` or `new-window`
    Command(String),
    /// A file to open, with its read-only marker
    File(ExternalOpenFile),
}

/// Build the IPC line forwarding a file to the running instance.
///
/// ### Arguments
/// - `path`: The absolute path of the file
/// - `read_only`: Whether the file must open read-only
///
/// ### Returns
/// - `String`: The line to write, without its line terminator
#[must_use]
pub fn file_line(path: &Path, read_only: bool) -> String {
    let prefix = if read_only { READ_ONLY_PREFIX } else { "" };
    match path.to_str() {
        Some(text) if !text.contains(['\n', '\r']) => format!("{prefix}{text}"),
        _ => format!(
            "{prefix}{ENCODED_PATH_PREFIX}{}",
            urlencoding::encode_binary(&native_path_bytes(path))
        ),
    }
}

/// Build the IPC line sending a command to the running instance.
///
/// ### Arguments
/// - `cmd`: The command identifier (e.g. `"new-tab"`)
///
/// ### Returns
/// - `String`: The line to write, without its line terminator
#[must_use]
pub fn command_line(cmd: &str) -> String {
    format!("{CMD_PREFIX}{cmd}")
}

/// Turn a path into the native bytes `ENC:` lines carry.
///
/// ### Arguments
/// - `path`: The path to encode
///
/// ### Returns
/// - `Cow<[u8]>`: The raw path bytes on Unix, its UTF-16 units in little-endian
///   order on Windows, and its lossy UTF-8 form elsewhere
#[cfg(unix)]
fn native_path_bytes(path: &Path) -> Cow<'_, [u8]> {
    use std::os::unix::ffi::OsStrExt;
    Cow::Borrowed(path.as_os_str().as_bytes())
}

/// Turn a path into the native bytes `ENC:` lines carry.
///
/// ### Arguments
/// - `path`: The path to encode
///
/// ### Returns
/// - `Cow<[u8]>`: The raw path bytes on Unix, its UTF-16 units in little-endian
///   order on Windows, and its lossy UTF-8 form elsewhere
#[cfg(windows)]
fn native_path_bytes(path: &Path) -> Cow<'_, [u8]> {
    use std::os::windows::ffi::OsStrExt;
    Cow::Owned(
        path.as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect(),
    )
}

/// Turn a path into the native bytes `ENC:` lines carry.
///
/// ### Arguments
/// - `path`: The path to encode
///
/// ### Returns
/// - `Cow<[u8]>`: The raw path bytes on Unix, its UTF-16 units in little-endian
///   order on Windows, and its lossy UTF-8 form elsewhere
#[cfg(not(any(unix, windows)))]
fn native_path_bytes(path: &Path) -> Cow<'_, [u8]> {
    match path.to_string_lossy() {
        Cow::Borrowed(text) => Cow::Borrowed(text.as_bytes()),
        Cow::Owned(text) => Cow::Owned(text.into_bytes()),
    }
}

/// Rebuild a path from the native bytes of an `ENC:` line.
///
/// ### Arguments
/// - `bytes`: The decoded bytes, in the form `native_path_bytes` produces
///
/// ### Returns
/// - `Some(PathBuf)`: The path the bytes describe
/// - `None`: The bytes are not a valid native path encoding
#[cfg(unix)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "shares its signature with the Windows variant, which can fail"
)]
fn path_from_native_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

/// Rebuild a path from the native bytes of an `ENC:` line.
///
/// ### Arguments
/// - `bytes`: The decoded bytes, in the form `native_path_bytes` produces
///
/// ### Returns
/// - `Some(PathBuf)`: The path the bytes describe
/// - `None`: The bytes are not a valid native path encoding
#[cfg(windows)]
#[allow(
    clippy::needless_pass_by_value,
    reason = "shares its signature with the Unix variant, which consumes the bytes"
)]
fn path_from_native_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let (units, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let wide: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    Some(PathBuf::from(std::ffi::OsString::from_wide(&wide)))
}

/// Rebuild a path from the native bytes of an `ENC:` line.
///
/// ### Arguments
/// - `bytes`: The decoded bytes, in the form `native_path_bytes` produces
///
/// ### Returns
/// - `Some(PathBuf)`: The path the bytes describe
/// - `None`: The bytes are not a valid native path encoding
#[cfg(not(any(unix, windows)))]
fn path_from_native_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

/// Parse the path part of a file line, plain or `ENC:`-encoded.
///
/// ### Arguments
/// - `text`: The line with its `RO:` prefix already removed
///
/// ### Returns
/// - `Some(PathBuf)`: The forwarded path
/// - `None`: The encoded bytes are not a valid native path encoding
fn parse_forwarded_path(text: &str) -> Option<PathBuf> {
    match text.strip_prefix(ENCODED_PATH_PREFIX) {
        Some(encoded) => {
            path_from_native_bytes(urlencoding::decode_binary(encoded.as_bytes()).into_owned())
        }
        None => Some(PathBuf::from(text)),
    }
}

/// Parse an IPC line forwarding a file from another instance.
///
/// ### Arguments
/// - `line`: The received line, which is not a `CMD:` command
///
/// ### Returns
/// - `Some(ExternalOpenFile)`: The forwarded path and its read-only marker
/// - `None`: The line carries a malformed encoded path
fn parse_file_line(line: &str) -> Option<ExternalOpenFile> {
    let (text, read_only) = match line.strip_prefix(READ_ONLY_PREFIX) {
        Some(text) => (text, true),
        None => (line, false),
    };
    let Some(path) = parse_forwarded_path(text) else {
        log::warn!("IPC: dropping a forwarded file whose encoded path is malformed");
        return None;
    };
    Some(ExternalOpenFile { path, read_only })
}

/// Parse one line received from another instance.
///
/// ### Arguments
/// - `line`: The received line, without its line terminator
///
/// ### Returns
/// - `Some(IpcMessage)`: The command or file the line carries
/// - `None`: The line is empty, or carries a malformed encoded path
#[must_use]
pub fn parse_ipc_line(line: &str) -> Option<IpcMessage> {
    if line.is_empty() {
        return None;
    }
    match line.strip_prefix(CMD_PREFIX) {
        Some(cmd) => Some(IpcMessage::Command(cmd.to_string())),
        None => parse_file_line(line).map(IpcMessage::File),
    }
}

/// Read every message of one connection and queue it for delivery.
///
/// Commands are appended to `pending_ipc_commands`. Files are appended to
/// `pending_files` only if they still exist, since the sender may have
/// forwarded a path that was deleted in the meantime.
///
/// ### Arguments
/// - `reader`: The connection, read line by line until it closes or fails
/// - `pending_files`: Queue receiving the forwarded files
/// - `pending_ipc_commands`: Queue receiving the forwarded commands
pub fn read_ipc_connection(
    reader: impl BufRead,
    pending_files: &Mutex<Vec<ExternalOpenFile>>,
    pending_ipc_commands: &Mutex<Vec<String>>,
) {
    for line in reader.lines().map_while(Result::ok) {
        match parse_ipc_line(&line) {
            Some(IpcMessage::Command(cmd)) => {
                log::info!("IPC: received command '{cmd}'");
                pending_ipc_commands.lock().push(cmd);
            }
            Some(IpcMessage::File(file)) if file.path.exists() => {
                log::info!(
                    "IPC: queuing file from another instance: {}",
                    file.path.display()
                );
                pending_files.lock().push(file);
            }
            Some(IpcMessage::File(file)) => {
                log::debug!(
                    "IPC: dropping forwarded file that no longer exists: {}",
                    file.path.display()
                );
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IpcMessage, command_line, file_line, parse_ipc_line, read_ipc_connection};
    use crate::fulgur::shared_state::ExternalOpenFile;
    use parking_lot::Mutex;
    use std::{
        io::Cursor,
        path::{Path, PathBuf},
    };

    #[test]
    fn test_file_line_round_trips_a_read_only_file() {
        let message = parse_ipc_line(&file_line(Path::new("/tmp/a.txt"), true));
        assert_eq!(
            message,
            Some(IpcMessage::File(ExternalOpenFile {
                path: PathBuf::from("/tmp/a.txt"),
                read_only: true,
            }))
        );
    }

    #[test]
    fn test_file_line_round_trips_an_editable_file() {
        let message = parse_ipc_line(&file_line(Path::new("/tmp/a.txt"), false));
        assert_eq!(
            message,
            Some(IpcMessage::File(ExternalOpenFile {
                path: PathBuf::from("/tmp/a.txt"),
                read_only: false,
            }))
        );
    }

    #[test]
    fn test_file_line_sends_a_unicode_path_as_plain_text() {
        let line = file_line(Path::new("/tmp/café.txt"), false);

        assert_eq!(line, "/tmp/café.txt");
    }

    #[cfg(windows)]
    #[test]
    fn test_parse_ipc_line_drops_an_encoded_path_with_an_odd_byte_count() {
        assert_eq!(parse_ipc_line("ENC:%41"), None);
    }

    #[cfg(unix)]
    #[test]
    fn test_file_line_round_trips_a_non_utf8_path() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let path = Path::new(OsStr::from_bytes(b"/tmp/caf\xe9.txt"));

        let line = file_line(path, true);

        assert!(line.starts_with("RO:ENC:"), "unexpected line {line:?}");
        assert_eq!(
            parse_ipc_line(&line),
            Some(IpcMessage::File(ExternalOpenFile {
                path: path.to_path_buf(),
                read_only: true,
            }))
        );
    }

    #[test]
    fn test_file_line_keeps_a_path_with_line_breaks_on_one_line() {
        let path = Path::new("/tmp/two\nlines\r.txt");

        let line = file_line(path, false);

        assert!(!line.contains(['\n', '\r']), "unexpected line {line:?}");
        assert_eq!(
            parse_ipc_line(&line),
            Some(IpcMessage::File(ExternalOpenFile {
                path: path.to_path_buf(),
                read_only: false,
            }))
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_read_ipc_connection_queues_a_file_whose_name_holds_a_newline() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("two\nlines.txt");
        std::fs::write(&file, "a").unwrap();
        let input = format!("{}\n", file_line(&file, false));
        let pending_files = Mutex::new(Vec::new());
        let pending_ipc_commands = Mutex::new(Vec::new());

        read_ipc_connection(Cursor::new(input), &pending_files, &pending_ipc_commands);

        assert_eq!(
            *pending_files.lock(),
            vec![ExternalOpenFile {
                path: file,
                read_only: false,
            }]
        );
    }

    #[test]
    fn test_command_line_round_trips() {
        assert_eq!(
            parse_ipc_line(&command_line("new-window")),
            Some(IpcMessage::Command("new-window".to_string()))
        );
    }

    #[test]
    fn test_parse_ipc_line_ignores_an_empty_line() {
        assert_eq!(parse_ipc_line(""), None);
    }

    #[test]
    fn test_read_ipc_connection_routes_commands_and_drops_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let editable = dir.path().join("editable.txt");
        let read_only = dir.path().join("read_only.txt");
        let missing = dir.path().join("missing.txt");
        std::fs::write(&editable, "a").unwrap();
        std::fs::write(&read_only, "b").unwrap();
        let input = [
            file_line(&editable, false),
            String::new(),
            file_line(&missing, false),
            command_line("new-tab"),
            file_line(&read_only, true),
        ]
        .join("\n");
        let pending_files = Mutex::new(Vec::new());
        let pending_ipc_commands = Mutex::new(Vec::new());

        read_ipc_connection(Cursor::new(input), &pending_files, &pending_ipc_commands);

        assert_eq!(
            *pending_files.lock(),
            vec![
                ExternalOpenFile {
                    path: editable,
                    read_only: false,
                },
                ExternalOpenFile {
                    path: read_only,
                    read_only: true,
                },
            ]
        );
        assert_eq!(*pending_ipc_commands.lock(), vec!["new-tab".to_string()]);
    }
}
