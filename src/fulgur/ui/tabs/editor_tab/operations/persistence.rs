use super::super::{EditorTab, FileMissingProbe, TabLocation};
use gpui_kit::App;

impl EditorTab {
    /// Whether this tab is a local file that is known to be gone from disk.
    ///
    /// ### Arguments
    /// - `probe`: Whether a reported deletion is enough or the file must also be stat'ed
    ///
    /// ### Returns
    /// - `bool`: `true` for a local tab whose file was reported deleted, or
    ///   found missing by `FileMissingProbe::Stat`
    pub fn local_file_missing(&self, probe: FileMissingProbe) -> bool {
        match &self.location {
            TabLocation::Local(path) => {
                self.file_missing || (probe == FileMissingProbe::Stat && !path.exists())
            }
            TabLocation::Remote(_) | TabLocation::Untitled | TabLocation::Shared(_) => false,
        }
    }

    /// Whether this tab's content is too large to embed in the persisted state file.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the content must not be persisted
    pub fn content_too_large_to_persist(&self, cx: &App) -> bool {
        self.large_file || super::super::is_large_file(self.content.read(cx).text().len())
    }

    /// Whether a session snapshot would embed this tab's buffer if its size allowed it.
    ///
    /// ### Arguments
    /// - `persist_unsaved`: The value of the `persist_unsaved_buffers` setting
    /// - `probe`: How a missing local file is detected
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the buffer is the only copy of content worth restoring
    fn snapshot_wants_buffer(
        &self,
        persist_unsaved: bool,
        probe: FileMissingProbe,
        cx: &App,
    ) -> bool {
        if !persist_unsaved {
            return false;
        }
        match &self.location {
            TabLocation::Local(_) => {
                // The empty buffer of a placeholder is not a copy of its file.
                self.has_unsaved_changes_for_snapshot(cx)
                    || (!self.awaiting_content && self.local_file_missing(probe))
            }
            TabLocation::Remote(_) => self.has_unsaved_changes_for_snapshot(cx),
            TabLocation::Untitled | TabLocation::Shared(_) => true,
        }
    }

    /// Whether a session snapshot embeds this tab's buffer.
    ///
    /// ### Arguments
    /// - `persist_unsaved`: The value of the `persist_unsaved_buffers` setting
    /// - `probe`: How a missing local file is detected
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the snapshot must carry the buffer text
    pub fn snapshot_keeps_buffer(
        &self,
        persist_unsaved: bool,
        probe: FileMissingProbe,
        cx: &App,
    ) -> bool {
        self.snapshot_wants_buffer(persist_unsaved, probe, cx)
            && !self.content_too_large_to_persist(cx)
    }

    /// Whether closing would silently drop this tab's buffer because it is too
    /// large to persist, so the close flows must offer to save it first.
    ///
    /// ### Arguments
    /// - `persist_unsaved`: The value of the `persist_unsaved_buffers` setting
    /// - `probe`: How a missing local file is detected
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the snapshot would keep the buffer but for its size
    pub fn needs_large_file_close_warning(
        &self,
        persist_unsaved: bool,
        probe: FileMissingProbe,
        cx: &App,
    ) -> bool {
        self.snapshot_wants_buffer(persist_unsaved, probe, cx)
            && self.content_too_large_to_persist(cx)
    }
}
