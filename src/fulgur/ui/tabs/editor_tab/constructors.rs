use super::{
    EditorTab, FromDuplicateParams, FromFileParams, TabLocation, TabTitle, TabTransferData,
    WordCounter, initial_csv_state,
};
use crate::fulgur::files::file_operations::RemoteFileResult;
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::languages::supported_languages::{
    language_from_content, language_registry_name,
};
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::sync::share::ShareOrigin;
use crate::fulgur::sync::ssh::sftp::RemoteBaseline;
use crate::fulgur::sync::ssh::url::RemoteSpec;
use crate::fulgur::ui::components_utils::UTF_8;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::{App, AppContext, Window};
use std::path::PathBuf;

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
        let (original_content_hash, original_content_len) = super::content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            super::make_input_state(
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
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: None,
            file_last_modified: None,
            file_missing: false,
            remote_baseline: RemoteBaseline::default(),
            large_file: false,
            csv_view_mode: super::CsvViewMode::Text,
            csv_delimiter: crate::fulgur::files::csv_support::DEFAULT_DELIMITER,
            csv_table: None,
            color_tag: None,
            log_view: false,
            log_follow: true,
            read_only: false,
            awaiting_content: false,
            search_bar: None,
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
        let large_file = super::is_large_file(contents.len());
        let (csv_view_mode, csv_delimiter) = initial_csv_state(language, &contents);
        let (original_content_hash, original_content_len) = super::content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            super::make_input_state(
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
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }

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
        let large_file = super::is_large_file(content_len);
        // Large-file tabs never consult the content hash (modified tracking is
        // sticky), so skip the full-buffer pass at open.
        let (original_content_hash, original_content_len) = if large_file {
            (0, content_len)
        } else {
            super::content_fingerprint_from_str(&params.contents)
        };
        let title = super::local_file_title(&params.path);
        let language = language_from_content(&title.persisted(), &params.contents);
        let (csv_view_mode, csv_delimiter) = initial_csv_state(language, &params.contents);
        let content = cx.new(|cx| {
            super::make_input_state(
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
        if disk_len > super::LARGE_FILE_THRESHOLD_BYTES {
            tab.enter_large_file_mode(window, cx);
        }
        tab.file_size_bytes = Some(disk_len);
        tab.mark_awaiting_content(cx);
        tab
    }

    /// Create a new tab as a duplicate of an existing editor tab.
    ///
    /// The new tab has no file path (forcing "Save As..." on first save), is marked as modified,
    /// and inherits the language and encoding from the source tab.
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
        let large_file = super::is_large_file(params.current_content.len());
        let (csv_view_mode, csv_delimiter) =
            initial_csv_state(params.language, &params.current_content);
        let (original_content_hash, original_content_len) = super::content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            super::make_input_state(
                window,
                cx,
                language_registry_name(&params.language),
                Some(params.current_content),
                settings,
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
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }

    /// Create a new tab associated with a remote file.
    ///
    /// ### Arguments
    /// - `id`: The ID of the tab
    /// - `spec`: The parsed remote file specification
    /// - `window`: The window to create the tab in
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    ///
    /// ### Returns
    /// - `EditorTab`: The new tab
    pub fn from_remote(
        id: TabId,
        spec: RemoteSpec,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) -> Self {
        let file_name = spec.file_name().to_string();
        let language = language_from_content(&file_name, "");
        let (csv_view_mode, csv_delimiter) = initial_csv_state(language, "");
        let (original_content_hash, original_content_len) = super::content_fingerprint_from_str("");
        let content = cx.new(|cx| {
            super::make_input_state(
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
            title: TabTitle::named(file_name),
            content,
            location: TabLocation::Remote(spec),
            modified: false,
            original_content_hash,
            original_content_len,
            saved_baseline_known: true,
            encoding: UTF_8.to_string(),
            lossy_decode: false,
            line_ending: LineEnding::Lf,
            saved_line_ending: LineEnding::Lf,
            language,
            show_markdown_toolbar: settings.markdown_settings.show_markdown_toolbar,
            show_markdown_preview: settings.markdown_settings.show_markdown_preview,
            file_size_bytes: None,
            file_last_modified: None,
            file_missing: false,
            remote_baseline: RemoteBaseline::default(),
            large_file: false,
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
            highlight_colors: settings.highlight_colors,
            content_subscription: None,
        }
    }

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
            super::content_fingerprint_from_str(&result.content);
        let large_file = super::is_large_file(original_content_len);
        let content = cx.new(|cx| {
            super::make_input_state(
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
            word_counter: WordCounter::default(),
            edit_generation: 0,
            highlight_colors: settings.highlight_colors && !large_file,
            content_subscription: None,
        }
    }

    /// Recreate a tab in a new window from transferred state.
    ///
    /// Preserves text content, file path, unsaved-change state, language, encoding,
    /// markdown panel visibility, and cursor position. Called by the target window
    /// when processing a deferred `pending_tab_transfer`.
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
        let large_file = super::is_large_file(data.content.len());
        let content = cx.new(|cx| {
            super::make_input_state(
                window,
                cx,
                language_registry_name(&data.language),
                Some(data.content),
                settings,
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
