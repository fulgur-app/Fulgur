use crate::fulgur::ui::tabs::markdown_preview_source::MarkdownPreviewSource;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, Entity, SharedString};

/// Title shown by a preview whose source tab is gone.
const ORPHAN_PREVIEW_TITLE: &str = "Preview";

/// A read-only tab that renders a live Markdown preview for a linked editor tab.
pub struct MarkdownPreviewTab {
    pub id: TabId,
    pub source_tab_id: TabId,
    /// Preview text kept in step with the source editor tab. Retained across
    /// renders so that the scroll position survives switching to another tab
    /// and back within a session.
    pub preview: Entity<MarkdownPreviewSource>,
}

impl MarkdownPreviewTab {
    /// Derive the preview title from the current title of its source tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `SharedString`: `"Preview - <source title>"`, or `"Preview"` when the
    ///   source tab is gone
    pub fn title(&self, cx: &App) -> SharedString {
        match self.preview.read(cx).source_title(cx) {
            Some(source_title) => SharedString::from(format!("Preview - {source_title}")),
            None => SharedString::new_static(ORPHAN_PREVIEW_TITLE),
        }
    }
}
