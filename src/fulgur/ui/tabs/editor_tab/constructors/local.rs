//! Constructors for tabs holding a local file.

use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::languages::supported_languages::{
    language_from_content, language_registry_name,
};
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::sync::ssh::sftp::RemoteBaseline;
use crate::fulgur::ui::components_utils::UTF_8;
use crate::fulgur::ui::tabs::editor_tab::{
    EditorTab, FromFileParams, LARGE_FILE_THRESHOLD_BYTES, TabLocation, WordCounter,
    content_fingerprint_from_str, initial_csv_state, is_large_file, local_file_title,
    make_input_state,
};
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, AppContext, Window};
use std::path::PathBuf;

impl EditorTab {
    /// Create a new tab from a file
    ///
    /// ### Arguments
    /// - `params`: The parameters for creating the tab
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new tab
    pub fn from_file(
        params: FromFileParams,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let content_len = params.contents.len();
        let large_file = is_large_file(content_len);
        // Large-file tabs never consult the content hash (modified tracking is
        // sticky), so skip the full-buffer pass at open.
        let (original_content_hash, original_content_len) = if large_file {
            (0, content_len)
        } else {
            content_fingerprint_from_str(&params.contents)
        };
        let title = local_file_title(&params.path);
        let language = language_from_content(&title.persisted(), &params.contents);
        let (csv_view_mode, csv_delimiter) = initial_csv_state(language, &params.contents);
        let content = cx.new(|cx| {
            make_input_state(
                window,
                cx,
                language_registry_name(&language),
                Some(params.contents),
                settings,
                large_file,
            )
        });
        Self {
            id: params.id,
            title,
            content,
            location: TabLocation::Local(params.path),
            modified: params.is_modified,
            original_content_hash,
            original_content_len,
            saved_baseline_known: !params.is_modified,
            encoding: params.encoding,
            lossy_decode: false,
            line_ending: params.line_ending,
            saved_line_ending: params.line_ending,
            language,
            language_override: None,
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: Some(content_len as u64),
            file_last_modified: params.file_last_modified,
            file_missing: false,
            remote_baseline: RemoteBaseline::default(),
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
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }

    /// Create a placeholder tab for a local file whose content is read later.
    ///
    /// The tab starts empty, locked and awaiting its content, already in
    /// large-file mode when the file on disk is large, so that it renders as the
    /// loaded file will until the read lands.
    ///
    /// ### Arguments
    /// - `id`: The ID of the tab
    /// - `path`: The local file the tab holds
    /// - `disk_len`: The current size of the file on disk, in bytes
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The placeholder tab
    pub fn from_file_awaiting_content(
        id: TabId,
        path: PathBuf,
        disk_len: u64,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let mut tab = Self::from_file(
            FromFileParams {
                id,
                path,
                contents: String::new(),
                encoding: UTF_8.to_string(),
                line_ending: LineEnding::Lf,
                is_modified: false,
                file_last_modified: None,
            },
            window,
            cx,
            settings,
        );
        if disk_len > LARGE_FILE_THRESHOLD_BYTES {
            tab.enter_large_file_mode(window, cx);
        }
        tab.file_size_bytes = Some(disk_len);
        tab.mark_awaiting_content(cx);
        tab
    }
}
