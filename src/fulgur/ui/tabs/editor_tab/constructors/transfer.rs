//! Constructor for a tab transferred from another window.

use crate::fulgur::languages::supported_languages::language_registry_name;
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::ui::tabs::editor_tab::{
    EditorTab, TabTransferData, WordCounter, is_large_file, make_input_state,
};
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, AppContext, Window};

impl EditorTab {
    /// Recreate a tab in a new window from transferred state.
    ///
    /// Preserves text content, file path, unsaved-change state, language, encoding,
    /// markdown panel visibility, and cursor position. Called by the target window
    /// through `Fulgur::receive_transferred_tab`.
    ///
    /// ### Arguments
    /// - `id`: The new tab ID, allocated by the receiving window
    /// - `data`: All state captured from the source tab
    /// - `window`: The target window context
    /// - `cx`: The application context
    /// - `settings`: The receiving window's editor settings
    ///
    /// ### Returns
    /// - `EditorTab`: The newly created tab, ready to be pushed onto the tab list
    pub fn from_transfer(
        id: TabId,
        data: TabTransferData,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let selections = data.selections;
        let read_only = data.read_only;
        let awaiting_content = data.awaiting_content;
        let large_file = is_large_file(data.content.len());
        let content = cx.new(|cx| {
            make_input_state(
                window,
                cx,
                language_registry_name(&data.language),
                Some(data.content),
                &settings.with_soft_wrap_override(data.soft_wrap_override),
                large_file,
            )
        });
        content.update(cx, |state, cx| state.set_selections(selections, cx));
        let mut tab = Self {
            id,
            title: data.title,
            content,
            location: data.location,
            modified: data.modified,
            original_content_hash: data.original_content_hash,
            original_content_len: data.original_content_len,
            saved_baseline_known: data.saved_baseline_known,
            encoding: data.encoding,
            lossy_decode: data.lossy_decode,
            line_ending: data.line_ending,
            saved_line_ending: data.saved_line_ending,
            language: data.language,
            language_override: data.language_override,
            soft_wrap_override: data.soft_wrap_override,
            show_markdown_toolbar: data.show_markdown_toolbar,
            show_markdown_preview: data.show_markdown_preview,
            file_size_bytes: data.file_size_bytes,
            file_last_modified: data.file_last_modified,
            file_missing: data.file_missing,
            remote_baseline: data.remote_baseline,
            large_file,
            csv_view_mode: data.csv_view_mode,
            csv_delimiter: data.csv_delimiter,
            csv_table: None,
            color_tag: data.color_tag,
            log_view: data.log_view,
            log_follow: true,
            read_only: false,
            awaiting_content: false,
            search_bar: None,
            color_picker_bar: None,
            word_counter: WordCounter::with_choice(data.word_count_choice),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        };
        if read_only {
            tab.make_read_only(cx);
        }
        if awaiting_content {
            tab.mark_awaiting_content(cx);
        }
        tab
    }
}
