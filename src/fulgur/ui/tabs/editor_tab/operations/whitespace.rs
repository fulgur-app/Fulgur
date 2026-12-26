use super::super::EditorTab;
use super::text_replacement::replace_editor_text_undoable;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use gpui_kit::{App, Window};
use std::ops::Range;

/// The Markdown hard line break written as trailing spaces.
const MARKDOWN_HARD_BREAK: &str = "  ";

/// A whitespace cleanup of a whole buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhitespaceCleanup {
    /// Remove the spaces and tabs at the end of every line.
    TrimTrailing,
    /// End the last line with a line break.
    EnsureFinalNewline,
    /// Rewrite the leading whitespace of every line with spaces only.
    IndentWithSpaces,
    /// Rewrite the leading whitespace of every line with as many tabs as fit.
    IndentWithTabs,
}

impl WhitespaceCleanup {
    /// Check whether this cleanup leaves the meaning of a document intact.
    ///
    /// The first column of a diff line is a marker and the rest is quoted content,
    /// and leading or trailing tabs of a tab-separated file are empty fields.
    ///
    /// ### Arguments
    /// - `language`: The language of the document
    ///
    /// ### Returns
    /// - `bool`: Whether the cleanup can be offered for `language`
    #[must_use]
    pub const fn applies_to(self, language: SupportedLanguage) -> bool {
        match self {
            Self::EnsureFinalNewline => true,
            Self::TrimTrailing | Self::IndentWithSpaces | Self::IndentWithTabs => {
                !matches!(language, SupportedLanguage::Diff | SupportedLanguage::Csv)
            }
        }
    }

    /// Plan the edits this cleanup makes to a text.
    ///
    /// ### Arguments
    /// - `text`: The text to clean up
    /// - `language`: The language of the text
    /// - `tab_size`: The number of columns between two tab stops
    ///
    /// ### Returns
    /// - `Vec<TextEdit>`: The edits, in text order and without overlap; empty when
    ///   the text is already clean
    fn plan(self, text: &str, language: SupportedLanguage, tab_size: usize) -> Vec<TextEdit> {
        match self {
            Self::TrimTrailing => {
                let keeps_hard_breaks = matches!(
                    language,
                    SupportedLanguage::Markdown | SupportedLanguage::MarkdownInline
                );
                line_edits(text, |line| trim_line(line, keeps_hard_breaks))
            }
            Self::EnsureFinalNewline => final_newline_edit(text).into_iter().collect(),
            Self::IndentWithSpaces => line_edits(text, |line| {
                reindent_line(line, tab_size, |columns| " ".repeat(columns))
            }),
            Self::IndentWithTabs => line_edits(text, |line| {
                reindent_line(line, tab_size, |columns| {
                    "\t".repeat(columns / tab_size) + &" ".repeat(columns % tab_size)
                })
            }),
        }
    }
}

/// The replacement of one byte range of a text.
#[derive(Debug, PartialEq, Eq)]
struct TextEdit {
    range: Range<usize>,
    replacement: String,
}

/// Collect the edits of every line of a text.
///
/// ### Arguments
/// - `text`: The text to go through
/// - `edit_line`: Plans the edit of one line, given without its line break and with
///   offsets relative to its start
///
/// ### Returns
/// - `Vec<TextEdit>`: The edits, with offsets relative to the text
fn line_edits(text: &str, edit_line: impl Fn(&str) -> Option<TextEdit>) -> Vec<TextEdit> {
    let mut line_start = 0;
    let mut edits = Vec::new();
    for line in text.split_inclusive('\n') {
        // A buffer with mixed line endings holds its `\r\n` unchanged.
        let content = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        if let Some(edit) = edit_line(content) {
            edits.push(TextEdit {
                range: line_start + edit.range.start..line_start + edit.range.end,
                replacement: edit.replacement,
            });
        }
        line_start += line.len();
    }
    edits
}

/// Plan the removal of a line's trailing spaces and tabs.
///
/// ### Arguments
/// - `line`: The line, without its line break
/// - `keeps_hard_breaks`: Whether two or more trailing spaces after some content are
///   a Markdown hard line break, reduced to two spaces instead of removed
///
/// ### Returns
/// - `Some(TextEdit)`: The edit of the trailing whitespace
/// - `None`: The line is already clean
fn trim_line(line: &str, keeps_hard_breaks: bool) -> Option<TextEdit> {
    let content_len = line.trim_end_matches([' ', '\t']).len();
    let trailing = &line[content_len..];
    let replacement =
        if keeps_hard_breaks && content_len > 0 && trailing.ends_with(MARKDOWN_HARD_BREAK) {
            MARKDOWN_HARD_BREAK
        } else {
            ""
        };
    (trailing != replacement).then(|| TextEdit {
        range: content_len..line.len(),
        replacement: replacement.to_string(),
    })
}

/// Plan the rewrite of a line's leading spaces and tabs.
///
/// ### Arguments
/// - `line`: The line, without its line break
/// - `tab_size`: The number of columns between two tab stops
/// - `indentation`: Builds the whitespace covering a number of columns
///
/// ### Returns
/// - `Some(TextEdit)`: The edit of the leading whitespace
/// - `None`: The line is already indented that way
fn reindent_line(
    line: &str,
    tab_size: usize,
    indentation: impl Fn(usize) -> String,
) -> Option<TextEdit> {
    let content_start = line.len() - line.trim_start_matches([' ', '\t']).len();
    let leading = &line[..content_start];
    let columns = leading.bytes().fold(0, |column, byte| {
        if byte == b'\t' {
            column + tab_size - column % tab_size
        } else {
            column + 1
        }
    });
    let replacement = indentation(columns);
    (leading != replacement).then_some(TextEdit {
        range: 0..content_start,
        replacement,
    })
}

/// Plan the line break missing at the end of a text.
///
/// ### Arguments
/// - `text`: The text to complete
///
/// ### Returns
/// - `Some(TextEdit)`: The insertion of a line break, in the style of the last one
/// - `None`: The text is empty or already ends with a line break
fn final_newline_edit(text: &str) -> Option<TextEdit> {
    if text.is_empty() || text.ends_with('\n') {
        return None;
    }
    let follows_crlf = text
        .rfind('\n')
        .is_some_and(|line_feed| text[..line_feed].ends_with('\r'));
    Some(TextEdit {
        range: text.len()..text.len(),
        replacement: if follows_crlf { "\r\n" } else { "\n" }.to_string(),
    })
}

/// Apply planned edits to a text.
///
/// ### Arguments
/// - `text`: The text the edits were planned for
/// - `edits`: The edits, in text order and without overlap
///
/// ### Returns
/// - `String`: The edited text
fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let mut edited = String::with_capacity(text.len());
    let mut copied = 0;
    for edit in edits {
        edited.push_str(&text[copied..edit.range.start]);
        edited.push_str(&edit.replacement);
        copied = edit.range.end;
    }
    edited.push_str(&text[copied..]);
    edited
}

/// Find where an offset of a text lands once planned edits are applied.
///
/// ### Arguments
/// - `offset`: The byte offset in the original text
/// - `edits`: The edits, in text order and without overlap
///
/// ### Returns
/// - `usize`: The offset in the edited text. An offset inside a replaced range stays
///   within its replacement, and one at an insertion point stays before it
fn offset_after_edits(offset: usize, edits: &[TextEdit]) -> usize {
    let (mut removed, mut inserted) = (0, 0);
    for edit in edits {
        if offset <= edit.range.start {
            break;
        }
        if offset < edit.range.end {
            let within = (offset - edit.range.start).min(edit.replacement.len());
            return edit.range.start - removed + inserted + within;
        }
        removed += edit.range.len();
        inserted += edit.replacement.len();
    }
    offset - removed + inserted
}

impl EditorTab {
    /// Clean up the whitespace of the whole buffer, as a single undoable user edit.
    ///
    /// Every caret and selection keeps its place in the text, and the view does not
    /// scroll.
    ///
    /// ### Arguments
    /// - `cleanup`: The cleanup to apply
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The buffer changed
    /// - `false`: The buffer was already clean, it is locked, or the cleanup does not
    ///   apply to the tab's language
    pub fn clean_whitespace(
        &self,
        cleanup: WhitespaceCleanup,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !self.content.read(cx).is_editable() || !cleanup.applies_to(self.language) {
            return false;
        }
        self.content.update(cx, |state, cx| {
            let text = state.text().to_string();
            let tab_size = state.indent_tab_size().tab_size.max(1);
            let edits = cleanup.plan(&text, self.language, tab_size);
            if edits.is_empty() {
                return false;
            }
            let scroll_offset = state.scroll_offset();
            let selections = state
                .selections()
                .into_iter()
                .map(|(range, reversed)| {
                    let start = offset_after_edits(range.start, &edits);
                    let end = offset_after_edits(range.end, &edits);
                    (start..end, reversed)
                })
                .collect();
            let changed =
                replace_editor_text_undoable(state, &apply_edits(&text, &edits), window, cx);
            state.set_selections(selections, cx);
            // Last: moving the caret also requests a scroll, and the last request wins.
            state.set_scroll_offset(scroll_offset, cx);
            changed
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{WhitespaceCleanup, apply_edits, offset_after_edits};
    use crate::fulgur::languages::supported_languages::SupportedLanguage;

    /// Apply a cleanup to a text with tab stops every four columns.
    ///
    /// ### Arguments
    /// - `cleanup`: The cleanup to apply
    /// - `language`: The language of the text
    /// - `text`: The text to clean up
    ///
    /// ### Returns
    /// - `String`: The cleaned text
    fn clean(cleanup: WhitespaceCleanup, language: SupportedLanguage, text: &str) -> String {
        apply_edits(text, &cleanup.plan(text, language, 4))
    }

    #[test]
    fn test_trim_removes_trailing_spaces_and_tabs_of_every_line() {
        let trim = |text| {
            clean(
                WhitespaceCleanup::TrimTrailing,
                SupportedLanguage::Plain,
                text,
            )
        };
        assert_eq!(trim("a  \n\tb\t \n \t\né "), "a\n\tb\n\né");
        assert_eq!(trim("a \r\nb\t\n"), "a\r\nb\n");
        assert_eq!(trim(""), "");
    }

    #[test]
    fn test_trim_keeps_markdown_hard_breaks() {
        for language in [
            SupportedLanguage::Markdown,
            SupportedLanguage::MarkdownInline,
        ] {
            let trim = |text| clean(WhitespaceCleanup::TrimTrailing, language, text);
            assert_eq!(trim("break  \nnext"), "break  \nnext");
            assert_eq!(trim("break     \nnext"), "break  \nnext");
            assert_eq!(trim("one \ntab\t\n   \nend"), "one\ntab\n\nend");
        }
    }

    #[test]
    fn test_final_newline_is_added_once_in_the_style_of_the_text() {
        let complete = |text| {
            clean(
                WhitespaceCleanup::EnsureFinalNewline,
                SupportedLanguage::Plain,
                text,
            )
        };
        assert_eq!(complete("a"), "a\n");
        assert_eq!(complete("a\nb"), "a\nb\n");
        assert_eq!(complete("a\nb\r\nc"), "a\nb\r\nc\r\n");
        assert_eq!(complete("a\n"), "a\n");
        assert_eq!(complete(""), "");
    }

    #[test]
    fn test_indentation_converts_leading_whitespace_only() {
        let to_spaces = |text| {
            clean(
                WhitespaceCleanup::IndentWithSpaces,
                SupportedLanguage::Plain,
                text,
            )
        };
        assert_eq!(to_spaces("\ta\tb\n\t\tc"), "    a\tb\n        c");
        // A tab reaches the next tab stop, whatever spaces precede it.
        assert_eq!(to_spaces("  \ta"), "    a");

        let to_tabs = |text| {
            clean(
                WhitespaceCleanup::IndentWithTabs,
                SupportedLanguage::Plain,
                text,
            )
        };
        assert_eq!(to_tabs("    a    b\n        c"), "\ta    b\n\t\tc");
        assert_eq!(to_tabs("     * aligned"), "\t * aligned");
        assert_eq!(to_tabs("  \ta"), "\ta");
    }

    #[test]
    fn test_cleanups_that_would_change_data_are_not_offered() {
        for language in [SupportedLanguage::Diff, SupportedLanguage::Csv] {
            assert!(!WhitespaceCleanup::TrimTrailing.applies_to(language));
            assert!(!WhitespaceCleanup::IndentWithSpaces.applies_to(language));
            assert!(!WhitespaceCleanup::IndentWithTabs.applies_to(language));
            assert!(WhitespaceCleanup::EnsureFinalNewline.applies_to(language));
        }
        assert!(WhitespaceCleanup::TrimTrailing.applies_to(SupportedLanguage::Markdown));
    }

    #[test]
    fn test_offsets_follow_the_text_around_them() {
        let text = "a  \n\tb";
        let trim = WhitespaceCleanup::TrimTrailing.plan(text, SupportedLanguage::Plain, 4);
        assert_eq!(offset_after_edits(1, &trim), 1);
        assert_eq!(offset_after_edits(2, &trim), 1);
        assert_eq!(offset_after_edits(3, &trim), 1);
        assert_eq!(offset_after_edits(text.len(), &trim), 4);

        let spaces = WhitespaceCleanup::IndentWithSpaces.plan(text, SupportedLanguage::Plain, 4);
        assert_eq!(offset_after_edits(4, &spaces), 4);
        assert_eq!(offset_after_edits(5, &spaces), 8);

        let newline = WhitespaceCleanup::EnsureFinalNewline.plan(text, SupportedLanguage::Plain, 4);
        assert_eq!(offset_after_edits(text.len(), &newline), text.len());
    }
}
