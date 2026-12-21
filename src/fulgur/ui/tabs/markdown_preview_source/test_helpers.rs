use super::MarkdownPreviewSource;
use gpui_kit::component::text::SelectionFormat;
use gpui_kit::{Entity, VisualTestContext};

/// Read back the Markdown source a preview currently holds, once it has settled.
///
/// ### Arguments
/// - `preview`: The preview to read
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `String`: The Markdown last pushed to the preview's text view
pub(crate) fn preview_source(
    preview: &Entity<MarkdownPreviewSource>,
    visual_cx: &mut VisualTestContext,
) -> String {
    visual_cx.run_until_parked();
    visual_cx.update(|_window, cx| {
        let view_state = preview.read(cx).view_state();
        view_state.update(cx, |state, cx| {
            state.set_selection_format(SelectionFormat::Source, cx);
            state.select_all(cx);
            state.selected_text()
        })
    })
}
