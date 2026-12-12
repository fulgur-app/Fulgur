//! Reading new bytes from a tailed file, detecting truncation and rotation.

use super::decode::decode_log_bytes;
use super::position::{LogFileIdentity, LogFilePosition};
use encoding_rs::Encoding;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

/// The most bytes one poll reads from a tailed file.
pub(in crate::fulgur::ui::log_view) const MAX_TAIL_READ_BYTES: u64 = 32 * 1024 * 1024;

/// Read the rest of an opened file from its current position as a chunk,
/// at most `MAX_TAIL_READ_BYTES` of it.
///
/// ### Arguments
/// - `file`: The opened file, positioned where reading should start
/// - `start_offset`: The file offset that position corresponds to
/// - `identity`: The identity of the file object
/// - `reset`: Whether the chunk replaces the display rather than extending it
/// - `encoding`: The encoding to decode the bytes with
/// - `modified`: The file's modification time, read before its bytes
///
/// ### Returns
/// - `Ok(LogTailChunk)`: The decoded text, the consumed position, and whether
///   the read stopped at the cap
/// - `Err(std::io::Error)`: If the file could not be read
fn read_chunk_to_end(
    file: &mut File,
    start_offset: u64,
    identity: Option<LogFileIdentity>,
    reset: bool,
    encoding: &'static Encoding,
    modified: Option<SystemTime>,
) -> std::io::Result<LogTailChunk> {
    let mut bytes = Vec::new();
    file.take(MAX_TAIL_READ_BYTES).read_to_end(&mut bytes)?;
    let more_pending = bytes.len() as u64 == MAX_TAIL_READ_BYTES;
    let (text, consumed) = decode_log_bytes(&bytes, encoding, start_offset == 0);
    Ok(LogTailChunk {
        text,
        position: LogFilePosition {
            byte_offset: start_offset + consumed,
            identity,
        },
        reset,
        modified,
        more_pending,
    })
}

/// A chunk of newly read log bytes and the position it advanced to.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::fulgur::ui::log_view) struct LogTailChunk {
    /// The decoded new text
    pub text: String,
    /// The consumed position after this read
    pub position: LogFilePosition,
    /// Whether the file was truncated or replaced, so `text` is a full reread
    pub reset: bool,
    /// The file's modification time, read before its bytes so a write racing
    /// the read reads as a later change
    pub modified: Option<SystemTime>,
    /// Whether the read stopped at `MAX_TAIL_READ_BYTES` with bytes possibly
    /// left in the file, so the buffer does not yet match `modified`'s version
    pub more_pending: bool,
}

/// Read a whole file from its start as a chunk that replaces the display.
///
/// ### Arguments
/// - `path`: The file to read
/// - `encoding`: The encoding to decode the file with
///
/// ### Returns
/// - `Some(LogTailChunk)`: The full text, the position it reaches, and `reset` set
/// - `None`: If the file could not be opened or read
pub(in crate::fulgur::ui::log_view) fn read_whole_log(
    path: &Path,
    encoding: &'static Encoding,
) -> Option<LogTailChunk> {
    let mut file = File::open(path).ok()?;
    let identity = LogFileIdentity::from_file(&file);
    let modified = file.metadata().ok().and_then(|meta| meta.modified().ok());
    read_chunk_to_end(&mut file, 0, identity, true, encoding, modified).ok()
}

/// Read newly appended bytes from a file beyond a known position.
///
/// ### Arguments
/// - `path`: The file to read
/// - `consumed`: The position already consumed
/// - `encoding`: The encoding to decode the new bytes with
///
/// ### Returns
/// - `Some(LogTailChunk)`: The new text, the new position, and whether the
///   file was reset (truncated or replaced)
/// - `None`: If the file could not be opened, stat-ed, or read
pub(in crate::fulgur::ui::log_view) fn read_new_log_bytes(
    path: &Path,
    consumed: LogFilePosition,
    encoding: &'static Encoding,
) -> Option<LogTailChunk> {
    let mut file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let len = metadata.len();
    let modified = metadata.modified().ok();
    let identity = LogFileIdentity::from_file(&file);
    let replaced = match (consumed.identity, identity) {
        (Some(known), Some(current)) => known != current,
        _ => false,
    };
    let offset = consumed.byte_offset;
    if replaced || len < offset {
        return read_chunk_to_end(&mut file, 0, identity, true, encoding, modified).ok();
    }
    if len == offset {
        return Some(LogTailChunk {
            text: String::new(),
            position: LogFilePosition {
                byte_offset: offset,
                identity,
            },
            reset: false,
            modified,
            more_pending: false,
        });
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    read_chunk_to_end(&mut file, offset, identity, false, encoding, modified).ok()
}

#[cfg(test)]
mod tests {
    use super::super::position::{LogFilePosition, log_file_position};
    use super::super::test_support::{utf16_bytes, utf16le_with_bom};
    use super::{read_new_log_bytes, read_whole_log};
    use encoding_rs::{UTF_8, UTF_16LE};
    use std::io::Write;
    use std::path::Path;

    #[test]
    fn test_read_whole_log_decodes_utf16_without_its_bom() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("utf16.log");
        let bytes = utf16le_with_bom("line1\n");
        std::fs::write(&path, &bytes).expect("write log");

        let chunk = read_whole_log(&path, UTF_16LE).expect("read whole log");
        assert_eq!(chunk.text, "line1\n");
        assert_eq!(chunk.position.byte_offset, bytes.len() as u64);
        assert!(chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_tails_utf16_across_a_split_surrogate_pair() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("utf16.log");
        let seed = utf16le_with_bom("line1\n");
        std::fs::write(&path, &seed).expect("write log");
        let consumed = log_file_position(&path).expect("seed position");

        let appended = utf16_bytes("\u{1f600}\n", false);
        append_log(&path, &appended[..3]);
        let first = read_new_log_bytes(&path, consumed, UTF_16LE).expect("read first part");
        assert_eq!(first.text, "");
        assert_eq!(first.position.byte_offset, consumed.byte_offset);

        append_log(&path, &appended[3..]);
        let second = read_new_log_bytes(&path, first.position, UTF_16LE).expect("read rest");
        assert_eq!(second.text, "\u{1f600}\n");
        assert_eq!(
            second.position.byte_offset,
            (seed.len() + appended.len()) as u64
        );
        assert!(!second.reset);
    }

    /// Write a seed file and return its consumed position.
    fn seed_log(path: &Path, content: &str) -> LogFilePosition {
        std::fs::write(path, content).expect("write seed");
        log_file_position(path).expect("seed position")
    }

    /// Append raw bytes to the file at `path`.
    fn append_log(path: &Path, bytes: &[u8]) {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .expect("open append");
        file.write_all(bytes).expect("append");
    }

    /// Atomically replace the file at `path` with a new file holding `content`
    /// (rename-based rotation, so the path points at a different file object).
    fn replace_log(path: &Path, content: &str) {
        let staged = path.with_extension("staged");
        std::fs::write(&staged, content).expect("write replacement");
        std::fs::rename(&staged, path).expect("rename replacement over log");
    }

    #[test]
    fn test_read_new_log_bytes_returns_only_appended_text() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("tail.log");
        let consumed = seed_log(&path, "line1\n");

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open append");
        file.write_all(b"line2\n").expect("append");
        drop(file);

        let chunk = read_new_log_bytes(&path, consumed, UTF_8).expect("read new bytes");
        assert_eq!(chunk.text, "line2\n");
        assert_eq!(chunk.position.byte_offset, consumed.byte_offset + 6);
        assert_eq!(chunk.position.identity, consumed.identity);
        assert!(!chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_completes_character_split_across_polls() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("split.log");
        let consumed = seed_log(&path, "line1\n");

        append_log(&path, b"\xe2");
        let first = read_new_log_bytes(&path, consumed, UTF_8).expect("read first half");
        assert_eq!(first.text, "");
        assert_eq!(first.position.byte_offset, consumed.byte_offset);
        assert!(!first.reset);

        // Nothing new: the held-back byte is re-read but still not emitted.
        let idle = read_new_log_bytes(&path, first.position, UTF_8).expect("read idle");
        assert_eq!(idle.text, "");
        assert_eq!(idle.position, first.position);

        append_log(&path, b"\x82\xac\n");
        let second = read_new_log_bytes(&path, idle.position, UTF_8).expect("read second half");
        assert_eq!(second.text, "\u{20ac}\n");
        assert_eq!(second.position.byte_offset, consumed.byte_offset + 4);
        assert!(!second.reset);
    }

    #[test]
    fn test_read_new_log_bytes_holds_back_incomplete_suffix_on_reset() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("rotated.log");
        let consumed = seed_log(&path, "old long content\n");

        std::fs::write(&path, b"new\xf0\x9f").expect("truncate");
        let reset = read_new_log_bytes(&path, consumed, UTF_8).expect("read reset");
        assert_eq!(reset.text, "new");
        assert_eq!(reset.position.byte_offset, 3);
        assert!(reset.reset);

        append_log(&path, b"\x98\x80\n");
        let chunk = read_new_log_bytes(&path, reset.position, UTF_8).expect("read completion");
        assert_eq!(chunk.text, "\u{1f600}\n");
        assert_eq!(chunk.position.byte_offset, 8);
        assert!(!chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_reports_no_change_when_unchanged() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("idle.log");
        let consumed = seed_log(&path, "content\n");

        let chunk = read_new_log_bytes(&path, consumed, UTF_8).expect("read new bytes");
        assert_eq!(chunk.text, "");
        assert_eq!(chunk.position, consumed);
        assert!(!chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_resets_on_truncation() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("rotated.log");
        let consumed = seed_log(&path, "old long content\n");

        // Truncate in place: same file object, now shorter than the offset.
        std::fs::write(&path, "fresh\n").expect("truncate");

        let chunk = read_new_log_bytes(&path, consumed, UTF_8).expect("read new bytes");
        assert_eq!(chunk.text, "fresh\n");
        assert_eq!(chunk.position.byte_offset, 6);
        assert_eq!(chunk.position.identity, consumed.identity);
        assert!(chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_resets_on_equal_size_replacement() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("rotated.log");
        let consumed = seed_log(&path, "old\n");

        replace_log(&path, "new\n");

        let chunk = read_new_log_bytes(&path, consumed, UTF_8).expect("read new bytes");
        assert_eq!(chunk.text, "new\n");
        assert_eq!(chunk.position.byte_offset, 4);
        assert_ne!(chunk.position.identity, consumed.identity);
        assert!(chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_resets_on_larger_replacement() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("rotated.log");
        let consumed = seed_log(&path, "old\n");

        replace_log(&path, "replacement line 1\nreplacement line 2\n");

        let chunk = read_new_log_bytes(&path, consumed, UTF_8).expect("read new bytes");
        assert_eq!(chunk.text, "replacement line 1\nreplacement line 2\n");
        assert_eq!(chunk.position.byte_offset, chunk.text.len() as u64);
        assert_ne!(chunk.position.identity, consumed.identity);
        assert!(chunk.reset);
    }

    #[test]
    fn test_read_new_log_bytes_appends_after_replacement_is_consumed() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("rotated.log");
        let consumed = seed_log(&path, "old\n");

        replace_log(&path, "new\n");
        let rotated = read_new_log_bytes(&path, consumed, UTF_8).expect("read rotation");
        assert!(rotated.reset);

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open append");
        file.write_all(b"more\n").expect("append");
        drop(file);

        let chunk = read_new_log_bytes(&path, rotated.position, UTF_8).expect("read new bytes");
        assert_eq!(chunk.text, "more\n");
        assert_eq!(chunk.position.byte_offset, 9);
        assert!(!chunk.reset);
    }
}
