//! Constructors for tabs whose buffer has no file behind it.

use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::languages::supported_languages::{
    language_from_content, language_registry_name,
};
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::sync::share::ShareOrigin;
use crate::fulgur::sync::ssh::sftp::RemoteBaseline;
use crate::fulgur::ui::components_utils::UTF_8;
use crate::fulgur::ui::tabs::editor_tab::{
    CsvViewMode, EditorTab, FromDuplicateParams, TabLocation, TabTitle, WordCounter,
    content_fingerprint_from_str, initial_csv_state, is_large_file, make_input_state,
};
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, AppContext, Window};

impl EditorTab {
    /// Create a new tab
    ///
    /// ### Arguments
    /// - `id`: The ID of the tab
    /// - `title`: The title of the tab
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new tab
    pub fn new(
        id: TabId,
        title: TabTitle,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let language = crate::fulgur::languages::supported_languages::SupportedLanguage::Plain;
        let (original_content_hash, original_content_len) = content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            make_input_state(
                window,
                cx,
                language_registry_name(&language),
                None,
                settings,
                false,
            )
        });
        Self {
            id,
            title,
            content,
            location: TabLocation::Untitled,
            modified: false,
            original_content_hash,
            original_content_len,
            saved_baseline_known: true,
            encoding: UTF_8.to_string(),
            lossy_decode: false,
            line_ending: LineEnding::Lf,
            saved_line_ending: LineEnding::Lf,
            language,
            language_override: None,
            soft_wrap_override: None,
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: None,
            file_last_modified: None,
            file_missing: false,
            remote_baseline: RemoteBaseline::default(),
            large_file: false,
            csv_view_mode: CsvViewMode::Text,
            csv_delimiter: crate::fulgur::files::csv_support::DEFAULT_DELIMITER,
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
            highlight_colors: settings.highlight_colors,
            content_subscription: None,
        }
    }

    /// Create a new unsaved tab from a file received from another device.
    ///
    /// ### Arguments
    /// - `id`: The ID of the tab
    /// - `contents`: The decrypted contents of the file
    /// - `file_name`: The name of the file, read back as a default title when
    ///   the sender shared an untitled tab
    /// - `origin`: The sender, date and size of the share, kept until the file is saved
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new tab
    pub fn from_share(
        id: TabId,
        contents: &str,
        file_name: &str,
        origin: ShareOrigin,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let (contents, line_ending) = LineEnding::normalize(contents.to_string());
        let mut tab = Self::from_unsaved_content(
            id,
            contents,
            TabTitle::from_persisted(file_name),
            TabLocation::Shared(origin),
            window,
            cx,
            settings,
        );
        tab.adopt_line_ending(line_ending);
        tab
    }

    /// Create a modified tab whose content has never been saved to a file.
    ///
    /// ### Arguments
    /// - `id`: The ID of the tab
    /// - `contents`: The unsaved contents of the tab
    /// - `title`: The title of the tab, also used to detect the language
    /// - `location`: Where the content comes from (untitled buffer or received share)
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new tab
    pub fn from_unsaved_content(
        id: TabId,
        contents: String,
        title: TabTitle,
        location: TabLocation,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let language = language_from_content(&title.persisted(), &contents);
        let large_file = is_large_file(contents.len());
        let (csv_view_mode, csv_delimiter) = initial_csv_state(language, &contents);
        let (original_content_hash, original_content_len) = content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            make_input_state(
                window,
                cx,
                language_registry_name(&language),
                Some(contents),
                settings,
                large_file,
            )
        });
        Self {
            id,
            title,
            content,
            location,
            modified: true,
            original_content_hash,
            original_content_len,
            saved_baseline_known: true,
            encoding: UTF_8.to_string(),
            lossy_decode: false,
            line_ending: LineEnding::Lf,
            saved_line_ending: LineEnding::Lf,
            language,
            language_override: None,
            soft_wrap_override: None,
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: None,
            file_last_modified: None,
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
            color_picker_bar: None,
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }

    /// Create a new tab as a duplicate of an existing editor tab.
    ///
    /// The new tab has no file path (forcing "Save As..." on first save), is marked as modified,
    /// and inherits the language, encoding and soft wrap choice from the source tab.
    ///
    /// ### Arguments
    /// - `params`: The parameters collected from the source tab
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new duplicated tab
    pub fn from_duplicate(
        params: FromDuplicateParams,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let large_file = is_large_file(params.current_content.len());
        let (csv_view_mode, csv_delimiter) =
            initial_csv_state(params.language, &params.current_content);
        let (original_content_hash, original_content_len) = content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            make_input_state(
                window,
                cx,
                language_registry_name(&params.language),
                Some(params.current_content),
                &settings.with_soft_wrap_override(params.soft_wrap_override),
                large_file,
            )
        });
        Self {
            id: params.id,
            title: params.title,
            content,
            location: TabLocation::Untitled,
            modified: true,
            original_content_hash,
            original_content_len,
            saved_baseline_known: true,
            encoding: params.encoding,
            lossy_decode: params.lossy_decode,
            line_ending: params.line_ending,
            saved_line_ending: params.line_ending,
            language: params.language,
            language_override: params.language_override,
            soft_wrap_override: params.soft_wrap_override,
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: None,
            file_last_modified: None,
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
            color_picker_bar: None,
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }
}
