use super::super::{
    CsvViewMode, EditorTab, Jump, TabLocation, TabTitle, hex_color_provider, initial_csv_state,
    local_file_title,
};
use crate::fulgur::files::csv_support::detect_delimiter;
use crate::fulgur::languages::supported_languages::{
    SupportedLanguage, language_from_filename, language_from_rope, language_registry_name,
};
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::ui::components_utils::UNTITLED;
use crate::fulgur::utils::sanitize::sanitize_filename;
use gpui_kit::component::input::{DocumentColorProvider, Position};
use gpui_kit::{App, Window};
use std::path::{Path, PathBuf};
use std::rc::Rc;

impl EditorTab {
    /// Update the editor's display settings. Tab size cannot be changed after `EditorState` creation.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    /// - `settings`: The settings for the input state
    pub fn update_settings(
        &mut self,
        window: &mut Window,
        cx: &mut App,
        settings: &EditorSettings,
    ) {
        let large_file = self.large_file;
        let soft_wrap = self.soft_wrap_active(settings.soft_wrap);
        self.content.update(cx, |input_state, cx| {
            input_state.set_line_number(settings.show_line_numbers, window, cx);
            input_state.set_indent_guides(settings.show_indent_guides && !large_file, window, cx);
            input_state.set_soft_wrap(soft_wrap, window, cx);
            input_state.set_show_whitespaces(settings.show_whitespaces && !large_file, window, cx);
            input_state.set_auto_close(settings.auto_close_pairs, window, cx);
            input_state.set_smart_indent(settings.smart_indent, window, cx);
        });
        self.set_highlight_colors(cx, settings.highlight_colors);
    }

    /// Switch a live tab into large-file mode, as if it had been opened large.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn enter_large_file_mode(&mut self, window: &mut Window, cx: &mut App) {
        if self.large_file {
            return;
        }
        self.set_highlight_colors(cx, false);
        self.large_file = true;
        self.clear_word_count();
        self.original_content_hash = 0;
        self.csv_view_mode = CsvViewMode::Text;
        self.csv_table = None;
        let plain_registry_name = language_registry_name(&SupportedLanguage::Plain).to_string();
        self.content.update(cx, |input_state, cx| {
            input_state.set_highlighter(plain_registry_name, cx);
            input_state.set_folding(false, window, cx);
            input_state.set_indent_guides(false, window, cx);
            input_state.set_soft_wrap(false, window, cx);
            input_state.set_show_whitespaces(false, window, cx);
            input_state.refresh(cx);
        });
    }

    /// Turn document color swatches on or off on the live `EditorState`.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    /// - `enabled`: Whether color swatches should be shown
    ///
    /// [`NoColorProvider`]: super::super::hex_color_provider::NoColorProvider
    pub(crate) fn set_highlight_colors(&mut self, cx: &mut App, enabled: bool) {
        let enabled = enabled && !self.large_file && !self.log_view;
        if enabled == self.highlight_colors {
            return;
        }
        self.highlight_colors = enabled;
        self.content.update(cx, |state, cx| {
            state.lsp_mut().document_color_provider = Some(if enabled {
                Rc::new(hex_color_provider::ColorHighlightProvider) as Rc<dyn DocumentColorProvider>
            } else {
                Rc::new(hex_color_provider::NoColorProvider)
            });
            state.refresh(cx);
        });
    }

    /// Replace the subscription that keeps `modified` in sync with the content entity.
    ///
    /// ### Arguments
    /// - `subscription`: The new subscription to the content entity
    pub(crate) fn set_content_subscription(&mut self, subscription: gpui_kit::Subscription) {
        self.content_subscription = Some(subscription);
    }

    /// Get suggested filename for "Save as..." dialog
    ///
    /// ### Returns
    /// - `Some(String)`: The suggested filename
    /// - `None`: If the title is a default or blank one
    pub fn get_suggested_filename(&self) -> Option<String> {
        self.title
            .name()
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map(sanitize_filename)
    }

    /// Get the file name proposed by the "Save as..." dialog, with the extension of
    /// the tab's language when the tab has no file yet
    ///
    /// ### Returns
    /// - `Some(String)`: The proposed file name
    /// - `None`: The tab has a default title and its language is plain text
    pub(crate) fn save_as_filename(&self) -> Option<String> {
        let suggested = self.get_suggested_filename();
        if self.location.has_backing_file() {
            return suggested;
        }
        let Some(extension) = self.language.default_extension() else {
            return suggested;
        };
        let Some(name) = suggested else {
            return Some(self.language.conventional_file_name().map_or_else(
                || format!("{}.{extension}", sanitize_filename(&self.title.display())),
                ToString::to_string,
            ));
        };
        let is_complete = name.starts_with('.')
            || Path::new(&name).extension().is_some()
            || language_from_filename(&name) == self.language;
        Some(if is_complete {
            name
        } else {
            format!("{name}.{extension}")
        })
    }

    /// Get the file name used when sharing this tab with another device
    ///
    /// ### Returns
    /// - `String`: The on-disk file name, the tab title, or the canonical
    ///   English default title (`UNTITLED`), which the receiving device reads
    ///   back as a default title worded in its own language
    pub fn share_file_name(&self) -> String {
        self.file_path()
            .and_then(|path| path.file_name())
            .and_then(std::ffi::OsStr::to_str)
            .map(ToString::to_string)
            .or_else(|| self.get_suggested_filename())
            .unwrap_or_else(|| UNTITLED.to_string())
    }

    /// Whether this tab's title can be renamed by the user.
    ///
    /// ### Returns
    /// - `bool`: `true` when the tab has no associated file
    pub fn is_renameable(&self) -> bool {
        !self.location.has_backing_file()
    }

    /// Give the tab a new name, forgetting the language the user picked when the
    /// new name stands for another language than the previous one
    ///
    /// ### Arguments
    /// - `title`: The new title of the tab
    pub(crate) fn rename_to(&mut self, title: TabTitle) {
        let named_language = |title: &TabTitle| language_from_filename(&title.persisted());
        if named_language(&title) != named_language(&self.title) {
            self.language_override = None;
        }
        self.title = title;
    }

    /// Point the tab at a local file, taking its name as title and
    /// re-detecting the language from it
    ///
    /// ### Arguments
    /// - `path`: The local file the tab now stands for
    /// - `cx`: The application context
    pub fn retarget_local(&mut self, path: PathBuf, cx: &mut App) {
        self.rename_to(local_file_title(&path));
        self.location = TabLocation::Local(path);
        self.update_language(cx);
    }

    /// Update the language/syntax highlighting from the tab's file name and content,
    /// unless the user picked the language
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn update_language(&mut self, cx: &mut App) {
        if self.language_override.is_some() {
            return;
        }
        let language = match &self.location {
            TabLocation::Local(path) => {
                let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                self.detect_language(file_name, cx)
            }
            TabLocation::Remote(spec) => self.detect_language(spec.file_name(), cx),
            TabLocation::Untitled | TabLocation::Shared(_) => {
                self.detect_language(&self.title.persisted(), cx)
            }
        };
        self.force_language(cx, language);
    }

    /// Apply the language the user picked, and keep it until the tab is renamed
    /// to a name standing for another language
    ///
    /// ### Arguments
    /// - `cx`: The application context
    /// - `language`: The picked language
    pub(crate) fn choose_language(&mut self, cx: &mut App, language: SupportedLanguage) {
        self.language_override = Some(language);
        self.force_language(cx, language);
    }

    /// Apply the language choice persisted with a restored tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    /// - `language`: The persisted choice, `None` to keep the detected language
    pub(crate) fn restore_language_choice(
        &mut self,
        cx: &mut App,
        language: Option<SupportedLanguage>,
    ) {
        if let Some(language) = language {
            self.choose_language(cx, language);
            self.sniff_csv_state(cx);
        }
    }

    /// Pick the view mode and delimiter of a CSV tab from its buffer. Does nothing
    /// for other languages and for large files, which stay in text view
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub(crate) fn sniff_csv_state(&mut self, cx: &App) {
        if self.language == SupportedLanguage::Csv && !self.large_file {
            let text = self.content.read(cx).text().to_string();
            (self.csv_view_mode, self.csv_delimiter) = initial_csv_state(self.language, &text);
        }
    }

    /// Pick the delimiter of a CSV tab from its buffer, keeping the view shown.
    /// Does nothing for other languages and for large files
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub(crate) fn sniff_csv_delimiter(&mut self, cx: &App) {
        if self.language != SupportedLanguage::Csv || self.large_file {
            return;
        }
        let delimiter = detect_delimiter(&self.content.read(cx).text().to_string());
        if delimiter != self.csv_delimiter {
            self.csv_delimiter = delimiter;
            self.csv_table = None;
        }
    }

    /// Detect the language for a file name, reading the buffer only when the extension is
    /// ambiguous and then only its leading bytes
    ///
    /// ### Arguments
    /// - `file_name`: The file name the language is detected from
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `SupportedLanguage`: The detected language
    fn detect_language(&self, file_name: &str, cx: &App) -> SupportedLanguage {
        language_from_rope(file_name, self.content.read(cx).text())
    }

    /// Switch the language/syntax highlighting, without recording it as the user's choice.
    /// A tab that becomes CSV gets the delimiter of its content, and keeps its view.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    /// - `language`: The language to force
    pub fn force_language(&mut self, cx: &mut App, language: SupportedLanguage) {
        if self.language == language {
            return;
        }
        self.language = language;
        if self.large_file {
            return;
        }
        let registry_name = language_registry_name(&language).to_string();
        self.content.update(cx, |state, cx| {
            state.set_highlighter(registry_name, cx);
            state.refresh(cx);
        });
        self.sniff_csv_delimiter(cx);
    }

    /// Jump to a specific line, unfolding any folded region that hides it and leaving the
    /// CSV table view, which has no text lines to jump to
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    /// - `jump`: The jump to perform
    pub fn jump_to_line(&mut self, window: &mut Window, cx: &mut App, jump: Jump) {
        let target = Position {
            line: jump.line,
            character: jump.character.unwrap_or(0),
        };
        if self.is_in_table_view() {
            self.csv_view_mode = CsvViewMode::Text;
        }
        self.content.update(cx, |input_state, cx| {
            input_state.unfold_at(target, cx);
            input_state.set_cursor_position(target, window, cx);
            input_state.focus(window, cx);
            cx.notify();
        });
    }
}
