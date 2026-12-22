use super::super::{ContentRevision, EditorTab};
use super::text_replacement::replace_editor_text_undoable;
use crate::fulgur::files::{file_operations::DiskBaseline, line_ending::LineEnding};
use gpui_kit::{App, Window};
use std::time::SystemTime;

impl EditorTab {
    /// Record the size and modification time of the file version the buffer now matches.
    ///
    /// ### Arguments
    /// - `content_len`: File size in bytes
    /// - `last_modified`: The file's modification time for that version (see `file_last_modified`)
    pub fn record_file_metadata(&mut self, content_len: usize, last_modified: Option<SystemTime>) {
        self.file_size_bytes = Some(content_len as u64);
        self.record_disk_version(last_modified);
    }

    /// Record the modification time of the disk version the buffer is now based on.
    /// The buffer matching a disk version proves the file exists, so this also
    /// clears `file_missing`.
    ///
    /// ### Arguments
    /// - `last_modified`: The file's modification time for that version (see `file_last_modified`)
    pub fn record_disk_version(&mut self, last_modified: Option<SystemTime>) {
        self.file_last_modified = last_modified;
        self.file_missing = false;
    }

    /// Describe the disk state the buffer is based on, which a local save checks
    /// before it replaces the file.
    ///
    /// ### Returns
    /// - `DiskBaseline`: The recorded version, `Missing` when the file was gone
    ///   and no version is known, or `Any` when nothing was ever recorded
    pub(crate) fn disk_baseline(&self) -> DiskBaseline {
        match self.file_last_modified {
            Some(version) => DiskBaseline::Version(version),
            None if self.file_missing => DiskBaseline::Missing,
            None => DiskBaseline::Any,
        }
    }

    /// Check if the tab's content has been modified
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `True` if the tab's content has been modified, `False` otherwise
    pub fn check_modified(&mut self, cx: &mut App) -> bool {
        let is_modified = self.content_differs_from_original(cx);
        self.modified = is_modified;
        self.modified
    }

    /// Whether the saved baseline is tracked by byte length and the `modified`
    /// flag alone, without fingerprinting the buffer.
    ///
    /// ### Returns
    /// - `bool`: `true` when the baseline hash is not meaningful
    fn baseline_skips_fingerprint(&self) -> bool {
        self.large_file || self.log_view
    }

    /// Mark the tab as saved
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn mark_as_saved(&mut self, cx: &mut App) {
        let current_text = self.content.read(cx).text();
        let (hash, len) = if self.baseline_skips_fingerprint() {
            (0, current_text.len())
        } else {
            super::super::content_fingerprint_from_rope(current_text)
        };
        self.original_content_hash = hash;
        self.original_content_len = len;
        self.saved_baseline_known = true;
        self.saved_line_ending = self.line_ending;
        self.modified = false;
    }

    /// Advance the saved baseline to a snapshot that completed writing.
    ///
    /// ### Arguments
    /// - `saved_hash`: Fingerprint of the content dispatched to the writer
    /// - `saved_len`: Byte length of the content dispatched to the writer
    /// - `saved_revision`: Revision of the buffer when the snapshot was taken
    /// - `saved_line_ending`: Line-ending style the snapshot was written with
    /// - `cx`: The application context
    pub(crate) fn mark_snapshot_as_saved(
        &mut self,
        saved_hash: u64,
        saved_len: usize,
        saved_revision: ContentRevision,
        saved_line_ending: LineEnding,
        cx: &App,
    ) {
        self.original_content_hash = if self.large_file { 0 } else { saved_hash };
        self.original_content_len = saved_len;
        self.saved_baseline_known = true;
        self.saved_line_ending = saved_line_ending;
        self.modified =
            self.content_revision(cx) != saved_revision && self.content_differs_from_original(cx);
    }

    /// Establish a known original-content fingerprint from a string source,
    /// saved with the tab's current line-ending style.
    ///
    /// ### Arguments
    /// - `content`: Content to set as the new saved baseline
    pub fn set_original_content_from_str(&mut self, content: &str) {
        self.set_saved_baseline(content, self.line_ending);
    }

    /// Establish a known saved baseline from the buffer text a write sent and
    /// the line-ending style it was written with.
    ///
    /// ### Arguments
    /// - `content`: Buffer text of the saved version
    /// - `line_ending`: Line-ending style of the saved version
    pub fn set_saved_baseline(&mut self, content: &str, line_ending: LineEnding) {
        self.saved_line_ending = line_ending;
        let (hash, len) = if self.large_file {
            (0, content.len())
        } else {
            super::super::content_fingerprint_from_str(content)
        };
        self.original_content_hash = hash;
        self.original_content_len = len;
        self.saved_baseline_known = true;
    }

    /// Set the line-ending style of both the buffer and its saved version, for
    /// a tab whose content was just loaded or restored.
    ///
    /// ### Arguments
    /// - `line_ending`: The style of the loaded content
    pub fn adopt_line_ending(&mut self, line_ending: LineEnding) {
        self.line_ending = line_ending;
        self.saved_line_ending = line_ending;
    }

    /// Convert the tab's line endings, as a user edit.
    ///
    /// ### Arguments
    /// - `target`: The style to convert to; `Mixed` is not a conversion target
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The buffer or its line-ending style changed
    /// - `false`: Nothing changed, the target is `Mixed`, or the tab refuses edits
    pub fn convert_line_endings(
        &mut self,
        target: LineEnding,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if target == LineEnding::Mixed || self.blocks_user_edits() {
            return false;
        }
        let text = self.content.read(cx).text().to_string();
        let buffer_changed = text.contains("\r\n") && {
            let normalized = text.replace("\r\n", "\n");
            self.content.update(cx, |state, cx| {
                let (cursor, scroll_offset) = (state.cursor(), state.scroll_offset());
                let removed_before_cursor = text[..cursor].matches("\r\n").count();
                let changed = replace_editor_text_undoable(state, &normalized, window, cx);
                let cursor = cursor - removed_before_cursor;
                state.set_selected_range(cursor..cursor, cx);
                state.set_scroll_offset(scroll_offset, cx);
                changed
            })
        };
        let style_changed = self.line_ending != target;
        self.line_ending = target;
        self.check_modified(cx);
        buffer_changed || style_changed
    }

    /// Mark the saved-content baseline as unknown after recovering unsaved text
    /// or losing the file the baseline described.
    pub fn mark_saved_baseline_unknown(&mut self) {
        self.saved_baseline_known = false;
        self.modified = true;
    }

    /// Mark the file backing this tab as deleted, leaving the buffer as its only copy.
    pub fn mark_file_deleted(&mut self) {
        self.file_missing = true;
        self.mark_saved_baseline_unknown();
    }

    /// Check whether current buffer content differs from the saved baseline.
    /// An unknown baseline always reports the content as different.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `True` when content differs from baseline, `False` otherwise
    pub fn content_differs_from_original(&self, cx: &App) -> bool {
        if !self.saved_baseline_known || self.line_ending != self.saved_line_ending {
            return true;
        }
        let current_text = self.content.read(cx).text();
        if current_text.len() != self.original_content_len {
            return true;
        }
        if self.baseline_skips_fingerprint() {
            return self.modified;
        }
        let (current_hash, _) = super::super::content_fingerprint_from_rope(current_text);
        current_hash != self.original_content_hash
    }

    /// Whether a session snapshot must carry this tab's buffer.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the buffer holds changes that are not saved
    pub fn has_unsaved_changes_for_snapshot(&self, cx: &App) -> bool {
        self.modified
            || !self.saved_baseline_known
            || self.content.read(cx).text().len() != self.original_content_len
    }
}
