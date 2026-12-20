//! Per-tab word counting, debounced and run off the UI thread.
//!
//! Every buffer change replaces the pending recount, and dropping a `Task`
//! cancels it, so a burst of keystrokes costs one count once typing pauses.
//! The count itself runs on the background executor over a rope snapshot,
//! which shares the buffer's tree instead of copying its text.

use super::EditorTab;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::shared_state::SharedAppState;
use crate::fulgur::ui::tabs::tab::Tab;
use gpui_kit::component::input::Rope;
use gpui_kit::{App, AppContext, Context, Task};
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

/// Typing pause after which the word count of an edited buffer is refreshed.
pub(crate) const WORD_COUNT_DEBOUNCE: Duration = Duration::from_millis(300);

/// The word counter of one editor tab
#[derive(Default)]
pub(crate) struct WordCounter {
    /// The choice made for this tab alone, `None` to follow the
    /// `show_word_count` setting. Never persisted, carried by window transfers.
    choice: Option<bool>,
    /// The last delivered count, kept while a recount runs so the label does
    /// not flicker between keystrokes.
    count: Option<usize>,
    /// The pending recount. Replacing it cancels the previous one.
    task: Option<Task<()>>,
}

impl WordCounter {
    /// Create a counter carrying a per-tab choice, with no count yet
    ///
    /// ### Arguments
    /// - `choice`: The tab's own choice, `None` to follow the setting
    ///
    /// ### Returns
    /// - `WordCounter`: The counter, idle until its tab schedules a count
    pub(crate) fn with_choice(choice: Option<bool>) -> Self {
        Self {
            choice,
            ..Self::default()
        }
    }

    /// Drop the count and cancel any pending recount
    fn clear(&mut self) {
        self.count = None;
        self.task = None;
    }
}

/// Count the words of a buffer with the Unicode word boundary rules (UAX #29),
/// so punctuation separates words (`a,b` is two) while `4.9` and `don't` stay
/// whole.
///
/// ### Arguments
/// - `text`: The buffer to count
/// - `cell_delimiter`: For a CSV buffer, its delimiter, which always ends a
///   word, even between two numbers (`4.9,39.0` is two). `None` otherwise.
///
/// ### Returns
/// - `usize`: The number of words
pub(crate) fn count_words(text: &Rope, cell_delimiter: Option<char>) -> usize {
    let mut words = 0;
    let mut unfinished_line = String::new();
    for chunk in text.chunks() {
        let Some(last_break) = chunk.rfind('\n') else {
            unfinished_line.push_str(chunk);
            continue;
        };
        let (complete_lines, rest) = chunk.split_at(last_break + 1);
        if unfinished_line.is_empty() {
            words += count_complete_words(complete_lines, cell_delimiter);
        } else {
            unfinished_line.push_str(complete_lines);
            words += count_complete_words(&unfinished_line, cell_delimiter);
            unfinished_line.clear();
        }
        unfinished_line.push_str(rest);
    }
    words + count_complete_words(&unfinished_line, cell_delimiter)
}

/// Count the words of a text that starts and ends on word boundaries.
///
/// ### Arguments
/// - `text`: The text to count
/// - `cell_delimiter`: A character that always ends a word, `None` for none
///
/// ### Returns
/// - `usize`: The number of words
fn count_complete_words(text: &str, cell_delimiter: Option<char>) -> usize {
    match cell_delimiter {
        Some(delimiter) => text
            .split(delimiter)
            .map(|cell| cell.unicode_words().count())
            .sum(),
        None => text.unicode_words().count(),
    }
}

/// Read whether new tabs count their words, from the `show_word_count` setting.
///
/// ### Arguments
/// - `cx`: The application context
///
/// ### Returns
/// - `bool`: The setting, `false` when the shared state is not installed
pub(crate) fn word_count_default(cx: &App) -> bool {
    cx.try_global::<SharedAppState>()
        .is_some_and(|shared| shared.settings.editor_settings.show_word_count)
}

impl EditorTab {
    /// Whether this tab can count its words at all: large files and log views
    /// never do, so they show no counter.
    ///
    /// ### Returns
    /// - `bool`: `true` when the counter may be shown and toggled
    pub(crate) fn word_count_available(&self) -> bool {
        !self.large_file && !self.log_view
    }

    /// The character that always ends a word in this tab: the delimiter of a
    /// CSV tab, so adjacent numeric cells are not counted as one number.
    ///
    /// ### Returns
    /// - `Some(char)`: The CSV delimiter
    /// - `None`: The tab is not a CSV tab
    fn word_count_cell_delimiter(&self) -> Option<char> {
        (self.language == SupportedLanguage::Csv).then(|| char::from(self.csv_delimiter))
    }

    /// Whether word counting is switched on for this tab, ignoring availability.
    ///
    /// ### Arguments
    /// - `default_enabled`: The `show_word_count` setting
    ///
    /// ### Returns
    /// - `bool`: The tab's own choice, or the setting without one
    fn word_count_enabled(&self, default_enabled: bool) -> bool {
        self.word_counter.choice.unwrap_or(default_enabled)
    }

    /// Whether this tab currently counts its words.
    ///
    /// ### Arguments
    /// - `default_enabled`: The `show_word_count` setting
    ///
    /// ### Returns
    /// - `bool`: `true` when the counter is available and switched on
    pub(crate) fn word_count_active(&self, default_enabled: bool) -> bool {
        self.word_count_available() && self.word_count_enabled(default_enabled)
    }

    /// Get the last delivered word count.
    ///
    /// ### Returns
    /// - `Some(usize)`: The count, possibly one typing pause behind the buffer
    /// - `None`: Counting is off, or the first count has not arrived yet
    pub(crate) fn word_count(&self) -> Option<usize> {
        self.word_counter.count
    }

    /// Get the choice made for this tab alone, for a window transfer.
    ///
    /// ### Returns
    /// - `Some(bool)`: The tab was toggled on or off explicitly
    /// - `None`: The tab follows the `show_word_count` setting
    pub(crate) fn word_count_choice(&self) -> Option<bool> {
        self.word_counter.choice
    }

    /// Switch word counting on or off for this tab alone.
    ///
    /// ### Arguments
    /// - `cx`: The tab entity context
    pub(crate) fn toggle_word_count(&mut self, cx: &mut Context<Tab>) {
        let enabled = !self.word_count_enabled(word_count_default(cx));
        self.word_counter.choice = Some(enabled);
        self.refresh_word_count(Duration::ZERO, cx);
        cx.notify();
    }

    /// Drop the count and cancel any pending recount, for a tab leaving the
    /// states that can count (large-file mode).
    pub(crate) fn clear_word_count(&mut self) {
        self.word_counter.clear();
    }

    /// Recount the words after `delay`, replacing any pending recount, or
    /// clear the counter when this tab does not count its words.
    ///
    /// ### Arguments
    /// - `delay`: How long to wait before counting, `Duration::ZERO` to count now
    /// - `cx`: The tab entity context
    pub(crate) fn refresh_word_count(&mut self, delay: Duration, cx: &mut Context<Tab>) {
        if !self.word_count_active(word_count_default(cx)) {
            self.word_counter.clear();
            return;
        }
        self.schedule_word_count(delay, cx);
    }

    /// Bring the counter in line with a new `show_word_count` setting, counting
    /// only when no count is known or pending.
    ///
    /// ### Arguments
    /// - `default_enabled`: The new `show_word_count` setting
    /// - `cx`: The tab entity context
    pub(crate) fn sync_word_count(&mut self, default_enabled: bool, cx: &mut Context<Tab>) {
        if !self.word_count_active(default_enabled) {
            self.word_counter.clear();
            return;
        }
        if self.word_counter.count.is_none() && self.word_counter.task.is_none() {
            self.schedule_word_count(Duration::ZERO, cx);
        }
    }

    /// Spawn a recount: wait `delay`, snapshot the buffer, count it on the
    /// background executor, then store the result and notify the tab.
    ///
    /// ### Arguments
    /// - `delay`: How long to wait before taking the snapshot
    /// - `cx`: The tab entity context
    fn schedule_word_count(&mut self, delay: Duration, cx: &mut Context<Tab>) {
        let task = cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let Ok(Some((text, cell_delimiter))) = this.update(cx, |tab, cx| {
                tab.as_editor().map(|editor_tab| {
                    let text = editor_tab.content.read(cx).text().clone();
                    (text, editor_tab.word_count_cell_delimiter())
                })
            }) else {
                return;
            };
            let count = cx
                .background_spawn(async move { count_words(&text, cell_delimiter) })
                .await;
            // A newer edit would have replaced, and so cancelled, this task.
            let _ = this.update(cx, |tab, cx| {
                if let Tab::Editor(editor_tab) = tab
                    && editor_tab.word_count_available()
                {
                    editor_tab.word_counter.count = Some(count);
                    cx.notify();
                }
            });
        });
        self.word_counter.task = Some(task);
    }
}

#[cfg(test)]
mod tests {
    use super::count_words;
    use gpui_kit::component::input::Rope;

    #[test]
    fn counts_nothing_in_an_empty_or_blank_buffer() {
        assert_eq!(count_words(&Rope::from(""), None), 0);
        assert_eq!(count_words(&Rope::from(" \t\n\r\n "), None), 0);
    }

    #[test]
    fn counts_words_separated_by_whitespace() {
        assert_eq!(count_words(&Rope::from("hello"), None), 1);
        assert_eq!(count_words(&Rope::from("  hello   world  "), None), 2);
        assert_eq!(count_words(&Rope::from("one\ttwo\r\nthree\nfour"), None), 4);
    }

    #[test]
    fn splits_words_at_punctuation_but_not_inside_numbers_or_contractions() {
        assert_eq!(count_words(&Rope::from("alpha,beta;gamma"), None), 3);
        assert_eq!(count_words(&Rope::from("fn main() {}\n"), None), 2);
        assert_eq!(
            count_words(&Rope::from("don't stop, it's 3,141.5"), None),
            4
        );
        assert_eq!(count_words(&Rope::from("-- ... !!"), None), 0);
    }

    #[test]
    fn splits_csv_cells_at_the_delimiter_even_between_numbers() {
        let csv_row = "T001,Silver Birch,Betula pendula,Deciduous,4.9,39.0,69,Good";
        assert_eq!(count_words(&Rope::from(csv_row), None), 8);
        assert_eq!(count_words(&Rope::from(csv_row), Some(',')), 10);
        assert_eq!(count_words(&Rope::from("1,5;2,5\n3;4"), Some(';')), 4);
        assert_eq!(count_words(&Rope::from("a\tb c\t1\t2"), Some('\t')), 5);
    }

    #[test]
    fn treats_unicode_whitespace_as_a_separator() {
        assert_eq!(
            count_words(&Rope::from("un\u{a0}deux\u{2003}trois"), None),
            3
        );
        assert_eq!(count_words(&Rope::from("café naïve"), None), 2);
    }

    #[test]
    fn keeps_a_word_whole_across_chunk_boundaries() {
        let text = "word ".repeat(10_000) + &"x".repeat(5_000);
        let rope = Rope::from(text.as_str());
        assert!(rope.chunks().count() > 1, "the test needs several chunks");
        assert_eq!(count_words(&rope, None), 10_001);
    }

    #[test]
    fn counts_every_line_once_across_chunk_boundaries() {
        let rope = Rope::from("alpha,beta\n".repeat(5_000).as_str());
        assert!(rope.chunks().count() > 1, "the test needs several chunks");
        assert_eq!(count_words(&rope, None), 10_000);
    }
}
