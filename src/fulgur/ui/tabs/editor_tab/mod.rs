mod constructors;
mod csv_table;
mod folding;
pub mod hex_color_provider;
mod location;
mod multi_selection;
mod navigation;
mod operations;
mod soft_wrap;
mod title;
mod word_count;

#[cfg(all(test, feature = "gpui-test-support"))]
mod multi_cursor_interaction_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod read_only_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod soft_wrap_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod undo_grouping_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod word_count_tests;

pub use csv_table::CsvTableDelegate;
pub use folding::{FoldCommand, MAX_FOLD_LEVEL, apply_fold_command};
pub use location::TabLocation;
pub use multi_selection::{
    MAX_SELECTIONS, SelectionCommand, SelectionOutcome, apply_selection_command,
};
pub use navigation::{Jump, extract_line_number};
pub use operations::{
    WhitespaceCleanup, replace_editor_range, replace_editor_text, replace_editor_text_undoable,
};
pub use title::TabTitle;
pub(crate) use word_count::{WORD_COUNT_DEBOUNCE, WordCounter};

use crate::fulgur::i18n::tp;
use gpui_kit::component::input::{EditorState, Rope, TabSize};
use gpui_kit::component::table::TableState;
use gpui_kit::{App, AppContext, Context, Entity, FocusHandle, Focusable, SharedString, Window};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use crate::fulgur::files::csv_support::{DEFAULT_DELIMITER, detect_delimiter, parse_csv};
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::languages::supported_languages::{SupportedLanguage, language_registry_name};
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::sync::ssh::sftp::RemoteBaseline;
use crate::fulgur::ui::bars::color_picker_bar::{ColorPickerBar, ColorPickerBarSnapshot};
use crate::fulgur::ui::bars::owned_bar::OwnedBar;
use crate::fulgur::ui::bars::search_bar::{SearchBar, SearchBarSnapshot};
use crate::fulgur::ui::tabs::color_tag::ColorTag;
use crate::fulgur::ui::tabs::tab::TabId;

/// Byte-size threshold for large file mode.
pub const LARGE_FILE_THRESHOLD_BYTES: u64 = 50 * 1024 * 1024;

/// Typing pause after which the next edit starts a new undo step instead of
/// joining the previous one.
const UNDO_GROUP_INTERVAL: Duration = Duration::from_millis(500);

/// Whether a decoded buffer of the given byte length should open in large-file
/// mode.
///
/// ### Arguments
/// - `content_len`: Decoded content length in bytes
///
/// ### Returns
/// - `bool`: `true` when the length exceeds `LARGE_FILE_THRESHOLD_BYTES`
pub fn is_large_file(content_len: usize) -> bool {
    content_len as u64 > LARGE_FILE_THRESHOLD_BYTES
}

/// Derive the tab title of a local file from its path.
///
/// ### Arguments
/// - `path`: The local file path
///
/// ### Returns
/// - `TabTitle`: The file name, or the default title when the path
///   has no UTF-8 file name
pub(crate) fn local_file_title(path: &Path) -> TabTitle {
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or(TabTitle::Untitled, |name| TabTitle::named(name.to_string()))
}

/// How a session snapshot learns that a local tab's file is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMissingProbe {
    /// Trust the deletions the file watcher reported, without touching the disk.
    Reported,
    /// Also `stat` the file, for blocking snapshots taken while files are not watched.
    Stat,
}

/// Which surface a CSV-language tab is currently editing through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvViewMode {
    Table,
    Text,
}

/// Edit generation and byte length of a tab's buffer, used to reject stale
/// asynchronous work without reading the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContentRevision {
    generation: u64,
    len: usize,
}

/// A single editor tab with its content and file metadata
pub struct EditorTab {
    pub id: TabId,
    pub title: TabTitle,
    pub content: Entity<EditorState>,
    pub location: TabLocation,
    pub modified: bool,
    pub original_content_hash: u64,
    pub original_content_len: usize,
    /// Whether the original-content fingerprint represents a successfully
    /// saved or loaded version of this file.
    pub saved_baseline_known: bool,
    pub encoding: String,
    /// The line-ending style the buffer is written back with. The buffer of an
    /// `Lf` or `Crlf` tab holds `\n` terminators only (see `files::line_ending`).
    pub line_ending: LineEnding,
    /// The line-ending style of the saved version, so that converting the line
    /// endings alone makes the tab modified.
    pub(crate) saved_line_ending: LineEnding,
    /// Whether the file was decoded lossily (undecodable bytes replaced).
    pub lossy_decode: bool,
    pub language: SupportedLanguage,
    /// The language the user picked in the language sheet, which detection must
    /// not replace. `None` while the language follows the file.
    pub(crate) language_override: Option<SupportedLanguage>,
    /// The soft wrap choice made for this tab alone, `None` to follow the
    /// `soft_wrap` setting.
    pub(crate) soft_wrap_override: Option<bool>,
    pub show_markdown_toolbar: bool,
    pub show_markdown_preview: bool,
    pub file_size_bytes: Option<u64>,
    /// For a local file, the disk modification time of the version the buffer
    /// is based on (set on open, reload, save and conflict resolution, never by
    /// a later `stat`). For a remote file, the server's modification time of that
    /// version, informative only: saves compare `remote_baseline`.
    pub file_last_modified: Option<SystemTime>,
    /// Whether this local file was found missing (reported by the file watcher,
    /// or by the session restore) since the buffer last matched a disk version.
    /// Cleared by `record_disk_version`.
    pub file_missing: bool,
    /// For a remote file, the version the buffer is based on, which a save checks
    /// the server against. Unknown for recovered unsaved edits.
    pub remote_baseline: RemoteBaseline,
    pub large_file: bool,
    /// Whether the document color provider currently reports colors.
    pub highlight_colors: bool,
    /// Which surface a CSV tab edits through. Always `Text` for non-CSV tabs.
    pub csv_view_mode: CsvViewMode,
    /// The delimiter detected on open and preserved on save (CSV tabs only).
    pub csv_delimiter: u8,
    /// The lazily built table state. Dropped by the tab's content subscription
    /// when the buffer changes from outside the table, and rebuilt by
    /// `ensure_csv_table` on the next render.
    pub csv_table: Option<Entity<TableState<CsvTableDelegate>>>,
    /// Optional theme-relative color tag shown as the tab's border color.
    pub color_tag: Option<ColorTag>,
    /// Whether the log view (read-only live tail of `content`) is active for
    /// this tab.
    pub log_view: bool,
    /// Whether the log view auto-scrolls to follow newly appended lines.
    pub log_follow: bool,
    /// Whether this tab is locked against edits for its whole lifetime by the
    /// `--read-only` command-line flag. Set through `make_read_only`, and absent
    /// from `TabState` so that it is never persisted.
    pub read_only: bool,
    /// Whether this is a restored tab (local or remote) whose file has not been
    /// read yet, so its buffer says nothing about the file.
    pub awaiting_content: bool,
    /// The tab's own search bar, created on the first Find and dropped with the
    /// tab. Never persisted; a window transfer carries it as a `SearchBarSnapshot`.
    pub(crate) search_bar: Option<OwnedBar<SearchBar>>,
    /// The tab's own color picker bar.
    pub(crate) color_picker_bar: Option<OwnedBar<ColorPickerBar>>,
    /// The tab's word counter: its own on/off choice, the last count and the
    /// pending recount. Never persisted; a window transfer carries the choice.
    pub(crate) word_counter: WordCounter,
    /// Number of `InputEvent::Change` events the content subscription has seen,
    /// read through `content_revision`.
    edit_generation: u64,
    /// Subscription to the content entity keeping `modified` current. Owned by
    /// the tab entity, attached by `Tab::attach_content_subscription`, and
    /// replaced whenever the content entity is swapped.
    ///
    /// Kept private so `EditorTab` cannot be built with a struct literal outside
    /// this module: every tab must go through a constructor, and therefore
    /// through `make_input_state`, which owns the editor configuration.
    content_subscription: Option<gpui_kit::Subscription>,
}

/// Every selection of an editor as UTF-8 byte ranges with their direction
/// (`true` when the caret sits at the start), active selection first.
pub type EditorSelections = Vec<(Range<usize>, bool)>;

/// All state required to transfer an editor tab between windows
pub struct TabTransferData {
    pub title: TabTitle,
    pub content: String,
    pub location: TabLocation,
    pub modified: bool,
    pub original_content_hash: u64,
    pub original_content_len: usize,
    /// Whether the transferred fingerprint represents a successfully saved or
    /// loaded version of the file.
    pub saved_baseline_known: bool,
    pub encoding: String,
    pub line_ending: LineEnding,
    pub saved_line_ending: LineEnding,
    pub lossy_decode: bool,
    pub language: SupportedLanguage,
    pub language_override: Option<SupportedLanguage>,
    /// The tab's own soft wrap choice, `None` to follow the setting.
    pub soft_wrap_override: Option<bool>,
    pub show_markdown_toolbar: bool,
    pub show_markdown_preview: bool,
    pub file_size_bytes: Option<u64>,
    pub file_last_modified: Option<SystemTime>,
    pub file_missing: bool,
    pub remote_baseline: RemoteBaseline,
    /// Every caret and selection of the source editor.
    pub selections: EditorSelections,
    pub csv_view_mode: CsvViewMode,
    pub csv_delimiter: u8,
    pub color_tag: Option<ColorTag>,
    pub log_view: bool,
    pub read_only: bool,
    pub awaiting_content: bool,
    /// The search bar state, restored on arrival without moving the caret.
    pub search: Option<SearchBarSnapshot>,
    /// The color picker bar state, restored on arrival.
    pub color_picker: Option<ColorPickerBarSnapshot>,
    /// The tab's own word counter choice, `None` to follow the setting.
    pub word_count_choice: Option<bool>,
}

/// Parameters for creating an editor tab as a duplicate of another
pub struct FromDuplicateParams {
    pub id: TabId,
    pub title: TabTitle,
    pub current_content: String,
    pub encoding: String,
    pub line_ending: LineEnding,
    pub lossy_decode: bool,
    pub language: SupportedLanguage,
    pub language_override: Option<SupportedLanguage>,
    /// The tab's own soft wrap choice, `None` to follow the setting.
    pub soft_wrap_override: Option<bool>,
}

/// Compute the initial CSV view mode and delimiter for a freshly opened tab.
///
/// ### Arguments
/// - `language`: The detected language of the tab
/// - `content`: The file content, used to sniff the delimiter
///
/// ### Returns
/// - `(CsvViewMode, u8)`: The initial view mode and delimiter
pub(crate) fn initial_csv_state(language: SupportedLanguage, content: &str) -> (CsvViewMode, u8) {
    if language == SupportedLanguage::Csv {
        let mode = if is_large_file(content.len()) {
            CsvViewMode::Text
        } else {
            CsvViewMode::Table
        };
        (mode, detect_delimiter(content))
    } else {
        (CsvViewMode::Text, DEFAULT_DELIMITER)
    }
}

impl EditorTab {
    /// Capture the buffer's current revision, in constant time.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `ContentRevision`: A token that changes with every delivered buffer
    ///   change and every change of the buffer's byte length
    pub(crate) fn content_revision(&self, cx: &App) -> ContentRevision {
        ContentRevision {
            generation: self.edit_generation,
            len: self.content.read(cx).text().len(),
        }
    }

    /// Advance the edit generation after the content entity reported a change.
    /// Called by the tab's content subscription for every `InputEvent::Change`.
    pub(crate) fn record_content_change(&mut self) {
        self.edit_generation = self.edit_generation.wrapping_add(1);
    }

    /// Lock this tab against edits for the rest of its lifetime.
    ///
    /// The buffer is locked here and not only by the rendered `Editor`, because a
    /// tab that is not active is not rendered.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn make_read_only(&mut self, cx: &mut App) {
        self.read_only = true;
        self.content.update(cx, |state, cx| {
            state.set_readonly(true, cx);
        });
    }

    /// Flag this tab as a placeholder for a file that has not been read yet.
    ///
    /// The buffer is locked here and not only by the rendered `Editor`, because a
    /// tab that is not active, or a CSV tab in table view, does not render one.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn mark_awaiting_content(&mut self, cx: &mut App) {
        self.awaiting_content = true;
        self.content.update(cx, |state, cx| {
            state.set_readonly(true, cx);
        });
    }

    /// Clear the placeholder state once the file's content is in the buffer.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn finish_awaiting_content(&mut self, cx: &mut App) {
        self.awaiting_content = false;
        let stays_locked = self.blocks_user_edits();
        self.content.update(cx, |state, cx| {
            state.set_readonly(stays_locked, cx);
        });
    }

    /// Whether the user is currently prevented from editing this tab's buffer.
    ///
    /// ### Returns
    /// - `true`: The tab is read-only, in log view, or awaiting its file content
    /// - `false`: The buffer can be edited
    pub fn blocks_user_edits(&self) -> bool {
        self.read_only || self.log_view || self.awaiting_content
    }

    /// Whether the tab shows its buffer as a text the user can edit.
    ///
    /// ### Returns
    /// - `true`: The text is on screen and accepts edits
    /// - `false`: The buffer is locked, or shown as a CSV table
    pub fn shows_editable_text(&self) -> bool {
        !self.blocks_user_edits() && !self.is_in_table_view()
    }

    /// Whether this tab is an untitled tab holding nothing but whitespace.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The tab has no location and no meaningful content
    /// - `false`: The tab holds a file or meaningful content
    pub fn is_blank_scratch(&self, cx: &App) -> bool {
        self.location.is_untitled()
            && self
                .content
                .read(cx)
                .text()
                .chunks()
                .all(|chunk| chunk.chars().all(char::is_whitespace))
    }

    /// Whether this tab is a blank scratch tab the user neither renamed nor colored.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The tab is as good as a new one, so nothing is lost by replacing it
    /// - `false`: The tab holds a file, meaningful content, a name or a color
    pub fn is_pristine_scratch(&self, cx: &App) -> bool {
        self.title.is_untitled() && self.color_tag.is_none() && self.is_blank_scratch(cx)
    }

    /// Return the local filesystem path, if this tab holds a local file.
    ///
    /// ### Returns
    /// - `Some(&PathBuf)`: The local path.
    /// - `None`: If the tab is remote or untitled.
    pub fn file_path(&self) -> Option<&PathBuf> {
        self.location.local_path()
    }

    /// Build the CSV table state from the current text if it is not built yet.
    ///
    /// Cheap when the table exists: staleness is handled by
    /// `invalidate_csv_table_on_external_change`, not by re-reading the buffer.
    ///
    /// ### Arguments
    /// - `window`: The window the table is created in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(SharedString)`: A warning to surface when the table could not be built
    ///   safely and the tab fell back to text mode
    /// - `None`: When the table was built (or already current)
    pub fn ensure_csv_table(&mut self, window: &mut Window, cx: &mut App) -> Option<SharedString> {
        if self.large_file {
            log::warn!("csv table requested for a large-file tab, falling back to text mode");
            self.csv_view_mode = CsvViewMode::Text;
            self.csv_table = None;
            return None;
        }
        if self.csv_table.is_some() {
            return None;
        }
        let source = self.content.read(cx).text().clone();

        let outcome = parse_csv(&source.to_string(), self.csv_delimiter);
        if outcome.dropped_records > 0 {
            self.csv_view_mode = CsvViewMode::Text;
            self.csv_table = None;
            return Some(tp!(
                "notification.csv.malformed_rows",
                outcome.dropped_records
            ));
        }

        let content = self.content.clone();
        let dialog_input = CsvTableDelegate::new_edit_input(window, cx);
        let delegate =
            CsvTableDelegate::new(outcome.data, outcome.dialect, content, source, dialog_input);
        let columns_movable = !self.blocks_user_edits();
        let table = cx.new(|cx| {
            TableState::new(delegate, window, cx)
                .col_movable(columns_movable)
                .cell_selectable(true)
                .row_selectable(true)
                .row_header(false)
        });
        CsvTableDelegate::attach_selection_tracking(&table, cx);

        self.csv_table = Some(table);
        None
    }

    /// Whether this tab is a CSV document displayed as a table, its text editor hidden
    ///
    /// ### Returns
    /// - `bool`: `true` for a CSV tab in table view, `false` for any other tab
    #[must_use]
    pub fn is_in_table_view(&self) -> bool {
        self.language == SupportedLanguage::Csv && self.csv_view_mode == CsvViewMode::Table
    }

    /// Resolve the focus handle of the view this tab currently shows
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `FocusHandle`: The table's handle in table view once the table is built, the
    ///   editor's otherwise
    #[must_use]
    pub fn shown_view_focus_handle(&self, cx: &App) -> FocusHandle {
        self.csv_table
            .as_ref()
            .filter(|_| self.is_in_table_view())
            .map_or_else(
                || self.content.focus_handle(cx),
                |table| table.focus_handle(cx),
            )
    }

    /// Drop the CSV table when the buffer changed from outside it, so the next
    /// `ensure_csv_table` rebuilds it from the new text. The table's own
    /// commits keep it, preserving its selection and scroll state.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The table was dropped
    /// - `false`: There was no table, or the change was the table's own commit
    pub(crate) fn invalidate_csv_table_on_external_change(&mut self, cx: &mut App) -> bool {
        let Some(table) = &self.csv_table else {
            return false;
        };
        let own_commit = table.update(cx, |state, _| state.delegate_mut().take_own_commit());
        if own_commit {
            return false;
        }
        self.csv_table = None;
        true
    }
}

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Build a lightweight content fingerprint from a UTF-8 string.
///
/// ### Arguments
/// - `content`: The content string to fingerprint
///
/// ### Returns
/// - `(u64, usize)`: `(hash, byte_len)` for the content
pub(crate) fn content_fingerprint_from_str(content: &str) -> (u64, usize) {
    let hash = fnv1a_update(FNV_OFFSET_BASIS, content.as_bytes());
    (hash, content.len())
}

/// Build a lightweight content fingerprint from a rope.
///
/// ### Arguments
/// - `content`: The rope buffer to fingerprint
///
/// ### Returns
/// - `(u64, usize)`: `(hash, byte_len)` for the content
pub(crate) fn content_fingerprint_from_rope(content: &Rope) -> (u64, usize) {
    let mut hash = FNV_OFFSET_BASIS;
    let mut byte_len = 0;
    for chunk in content.chunks() {
        hash = fnv1a_update(hash, chunk.as_bytes());
        byte_len += chunk.len();
    }
    (hash, byte_len)
}

/// Parameters for creating an editor tab from a file
pub struct FromFileParams {
    pub id: TabId,
    pub path: std::path::PathBuf,
    /// The buffer text, in the form `LineEnding::normalize` produces
    pub contents: String,
    pub encoding: String,
    /// The line-ending style the file is written back with
    pub line_ending: LineEnding,
    pub is_modified: bool,
    /// Disk modification time of the version `contents` is based on.
    pub file_last_modified: Option<SystemTime>,
}

/// Create a new editor state with syntax highlighting
///
/// ### Arguments
/// - `window`: The window to create the editor state in
/// - `cx`: The application context
/// - `language_name`: The language registry name for syntax highlighting
/// - `content`: The content of the editor state
/// - `settings`: The settings for the editor state
/// - `large_file`: Whether to open in large-file mode
///
/// ### Returns
/// - `EditorState`: The new editor state
fn make_input_state(
    window: &mut Window,
    cx: &mut Context<EditorState>,
    language_name: &str,
    content: Option<String>,
    settings: &EditorSettings,
    large_file: bool,
) -> EditorState {
    // In large-file mode, substitute a language with no registered grammar so
    // the background tree-sitter parser short-circuits and never runs.
    let language_name = if large_file {
        language_registry_name(&SupportedLanguage::Plain)
    } else {
        language_name
    };
    let mut state = EditorState::new(window, cx)
        .searchable(false)
        .language(language_name.to_string())
        .line_number(settings.show_line_numbers)
        .indent_guides(settings.show_indent_guides && !large_file)
        .tab_size(TabSize {
            tab_size: settings.tab_size,
            hard_tabs: !settings.use_spaces,
        })
        .soft_wrap(settings.soft_wrap && !large_file)
        .auto_close(settings.auto_close_pairs)
        .smart_indent(settings.smart_indent)
        .folding(!large_file)
        .show_whitespaces(settings.show_whitespaces && !large_file)
        .undo_group_interval(UNDO_GROUP_INTERVAL)
        .default_value(content.unwrap_or_default());

    if settings.highlight_colors && !large_file {
        state.lsp_mut().document_color_provider =
            Some(Rc::new(hex_color_provider::ColorHighlightProvider));
    }

    state
}
