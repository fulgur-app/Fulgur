//! Constructors for tabs holding a remote file.

use crate::fulgur::files::file_operations::RemoteFileResult;
use crate::fulgur::languages::supported_languages::{
    language_from_content, language_registry_name,
};
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::sync::ssh::sftp::RemoteBaseline;
use crate::fulgur::ui::tabs::editor_tab::{
    EditorTab, TabLocation, TabTitle, WordCounter, content_fingerprint_from_str, initial_csv_state,
    is_large_file, make_input_state,
};
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, AppContext, Window};

impl EditorTab {
    /// Create a new tab from a successfully loaded remote file.
    ///
    /// ### Arguments
    /// - `id`: The ID of the tab
    /// - `result`: The successfully loaded remote file result
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new tab with remote file content
    pub fn from_remote_loaded(
        id: TabId,
        result: RemoteFileResult,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let file_name = result.spec.file_name().to_string();
        let language = language_from_content(&file_name, &result.content);
        let (csv_view_mode, csv_delimiter) = initial_csv_state(language, &result.content);
        let (original_content_hash, original_content_len) =
            content_fingerprint_from_str(&result.content);
        let large_file = is_large_file(original_content_len);
        let content = cx.new(|cx| {
            make_input_state(
                window,
                cx,
                language_registry_name(&language),
                Some(result.content),
                settings,
                large_file,
            )
        });
        Self {
            id,
            title: TabTitle::named(file_name),
            content,
            location: TabLocation::Remote(result.spec),
            modified: false,
            original_content_hash,
            original_content_len,
            saved_baseline_known: true,
            encoding: result.encoding,
            lossy_decode: result.lossy,
            line_ending: result.line_ending,
            saved_line_ending: result.line_ending,
            language,
            language_override: None,
            soft_wrap_override: None,
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: Some(result.file_size as u64),
            file_last_modified: result.version.and_then(|version| version.modified()),
            file_missing: false,
            remote_baseline: RemoteBaseline::new(result.version),
            large_file,
            csv_view_mode,
            csv_delimiter,
            csv_table: None,
            color_tag: None,
            log_view: false,
            log_follow: true,
            read_only: false,
            awaiting_content: false,
            search_bar: None,
            color_picker_bar: None,
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }
}
