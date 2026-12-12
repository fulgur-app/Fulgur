//! Pure path, text, and file helpers for the log view (no UI or `Fulgur`).

mod decode;
mod extension;
mod position;
mod read;
#[cfg(test)]
mod test_support;

pub(super) use decode::tail_encoding;
pub use extension::{log_toggle_available, opens_as_log_by_default};
pub(super) use position::log_file_position;
pub use position::{LogFileIdentity, LogFilePosition};
#[cfg(test)]
pub(super) use read::MAX_TAIL_READ_BYTES;
pub(super) use read::{LogTailChunk, read_new_log_bytes, read_whole_log};
