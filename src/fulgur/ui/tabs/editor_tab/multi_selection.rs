//! Multi-selection commands: add the next occurrence of the selection, select every
//! occurrence, and split a multi-line selection into one caret per line.
//!
//! Matching is case-sensitive. It is whole-word when the selected text is itself a
//! whole word, which is what a selection grown from a caret always is.

use super::{CsvViewMode, EditorTab};
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use gpui_kit::component::input::EditorState;
use gpui_kit::{Context, Entity};
use std::ops::Range;

/// The most selections one command creates, so selecting every occurrence of a common
/// word in a very large buffer cannot stall the editor.
pub const MAX_SELECTIONS: usize = 10_000;

/// A command acting on the set of selections of an editor buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectionCommand {
    /// Select the word under each caret, or add the next occurrence of the selection.
    AddNextOccurrence,
    /// Select every occurrence of the selection, or of the word under the caret.
    SelectAllOccurrences,
    /// Replace each multi-line selection with a caret at the end of every line it covers.
    SplitIntoLines,
}

/// What a selection command did to the buffer's selections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOutcome {
    /// Nothing to select, the selections are untouched.
    Unchanged,
    /// The selections were updated.
    Applied,
    /// The selections were updated, but only the first `MAX_SELECTIONS` of `total` were kept.
    Capped { total: usize },
}

impl EditorTab {
    /// Get the content entity of this tab when its selections can be changed.
    ///
    /// ### Returns
    /// - `Some(Entity<EditorState>)`: The buffer, shown as text
    /// - `None`: The tab shows its CSV table, so the buffer is hidden
    #[must_use]
    pub fn selectable_content(&self) -> Option<Entity<EditorState>> {
        let shows_csv_table = self.language == SupportedLanguage::Csv
            && self.csv_view_mode == CsvViewMode::Table
            && self.csv_table.is_some();
        (!shows_csv_table).then(|| self.content.clone())
    }
}

/// Apply a selection command to a buffer.
///
/// ### Arguments
/// - `state`: The buffer whose selections to change
/// - `command`: The selection command to apply
/// - `cx`: The buffer's context
///
/// ### Returns
/// - `SelectionOutcome`: Whether the selections changed, and whether they were capped
pub fn apply_selection_command(
    state: &mut EditorState,
    command: SelectionCommand,
    cx: &mut Context<EditorState>,
) -> SelectionOutcome {
    let selections: Vec<Range<usize>> = state
        .selections()
        .into_iter()
        .map(|(range, _)| range)
        .collect();
    let text = state.text().to_string();

    match command {
        SelectionCommand::AddNextOccurrence => {
            if selections.first().is_some_and(Range::is_empty) {
                let words = words_at_carets(&text, &selections);
                replace_selections(state, words, cx)
            } else if let Some(next) = next_occurrence(&text, &selections) {
                state.add_selection(next, cx);
                SelectionOutcome::Applied
            } else {
                SelectionOutcome::Unchanged
            }
        }
        SelectionCommand::SelectAllOccurrences => {
            let Some(active) = selections.first() else {
                return SelectionOutcome::Unchanged;
            };
            replace_selections(state, all_occurrences(&text, active), cx)
        }
        SelectionCommand::SplitIntoLines => {
            replace_selections(state, line_end_carets(&text, &selections), cx)
        }
    }
}

/// Replace every selection of a buffer, keeping at most `MAX_SELECTIONS` of them.
///
/// ### Arguments
/// - `state`: The buffer whose selections to replace
/// - `selections`: The new selections, the active one first; empty leaves the buffer untouched
/// - `cx`: The buffer's context
///
/// ### Returns
/// - `SelectionOutcome`: `Unchanged` for no selections, `Capped` when some were dropped,
///   `Applied` otherwise
fn replace_selections(
    state: &mut EditorState,
    mut selections: Vec<Range<usize>>,
    cx: &mut Context<EditorState>,
) -> SelectionOutcome {
    if selections.is_empty() {
        return SelectionOutcome::Unchanged;
    }
    let total = selections.len();
    selections.truncate(MAX_SELECTIONS);
    state.set_selections(
        selections.into_iter().map(|range| (range, false)).collect(),
        cx,
    );
    cx.notify();
    if total > MAX_SELECTIONS {
        SelectionOutcome::Capped { total }
    } else {
        SelectionOutcome::Applied
    }
}

/// Check whether a character can be part of a word.
///
/// ### Arguments
/// - `ch`: The character to check
///
/// ### Returns
/// - `bool`: Whether `ch` is alphanumeric or an underscore
fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Find the word touching a caret.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `offset`: The caret's char-boundary byte offset
///
/// ### Returns
/// - `Some(Range<usize>)`: The byte range of the word the caret is in or next to
/// - `None`: The caret sits between two non-word characters
fn word_range_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let offset = offset.min(text.len());
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| is_word_char(ch))
        .last()
        .map_or(offset, |(index, _)| index);
    let end = text[offset..]
        .char_indices()
        .find(|&(_, ch)| !is_word_char(ch))
        .map_or(text.len(), |(index, _)| offset + index);
    (start < end).then_some(start..end)
}

/// Check whether a range of the buffer covers exactly one whole word.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `range`: A char-boundary byte range of `text`
///
/// ### Returns
/// - `bool`: Whether the range is made of word characters and bordered by non-word ones
fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    !range.is_empty()
        && text[range.clone()].chars().all(is_word_char)
        && !text[..range.start]
            .chars()
            .next_back()
            .is_some_and(is_word_char)
        && !text[range.end..].chars().next().is_some_and(is_word_char)
}

/// Find the non-overlapping occurrences of a needle that start at or after an offset.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `from`: The char-boundary byte offset the scan starts at
/// - `needle`: The text to look for, never empty
/// - `whole_word`: Whether an occurrence must be bordered by non-word characters
///
/// ### Returns
/// - `impl Iterator<Item = Range<usize>>`: The byte ranges of the occurrences, in text order
fn occurrences_from<'a>(
    text: &'a str,
    from: usize,
    needle: &'a str,
    whole_word: bool,
) -> impl Iterator<Item = Range<usize>> + 'a {
    text[from..]
        .match_indices(needle)
        .map(move |(index, found)| from + index..from + index + found.len())
        .filter(move |range| !whole_word || is_whole_word(text, range))
}

/// Find the next occurrence of the active selection that is not selected yet.
///
/// The search starts after the last selection in the text and wraps to the start,
/// so repeated calls walk forward through the buffer.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `selections`: The selections, the active one first
///
/// ### Returns
/// - `Some(Range<usize>)`: The byte range of the occurrence to add
/// - `None`: The active selection is empty, or every occurrence is already selected
fn next_occurrence(text: &str, selections: &[Range<usize>]) -> Option<Range<usize>> {
    let active = selections.first().filter(|range| !range.is_empty())?;
    let needle = &text[active.clone()];
    let whole_word = is_whole_word(text, active);
    let search_from = selections.iter().map(|range| range.end).max()?;
    let is_unselected = |candidate: &Range<usize>| {
        !selections
            .iter()
            .any(|range| candidate.start < range.end && range.start < candidate.end)
    };

    occurrences_from(text, search_from, needle, whole_word)
        .chain(
            occurrences_from(text, 0, needle, whole_word)
                .take_while(|range| range.start < search_from),
        )
        .find(is_unselected)
}

/// Select the word under every caret, leaving non-empty selections as they are.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `selections`: The selections, the active one first
///
/// ### Returns
/// - `Vec<Range<usize>>`: The new selections, the active one first; empty when the
///   active caret is not on a word
fn words_at_carets(text: &str, selections: &[Range<usize>]) -> Vec<Range<usize>> {
    let Some(active) = selections.first() else {
        return Vec::new();
    };
    if word_range_at(text, active.start).is_none() {
        return Vec::new();
    }
    selections
        .iter()
        .map(|range| {
            if range.is_empty() {
                word_range_at(text, range.start).unwrap_or_else(|| range.clone())
            } else {
                range.clone()
            }
        })
        .collect()
}

/// Find every occurrence of the active selection, or of the word under an empty caret.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `active`: The active selection
///
/// ### Returns
/// - `Vec<Range<usize>>`: The occurrences, the one at the active selection first and the
///   others in text order; empty when there is nothing to look for
fn all_occurrences(text: &str, active: &Range<usize>) -> Vec<Range<usize>> {
    let target = if active.is_empty() {
        word_range_at(text, active.start)
    } else {
        Some(active.clone())
    };
    let Some(target) = target else {
        return Vec::new();
    };
    let whole_word = is_whole_word(text, &target);
    let mut occurrences: Vec<_> =
        occurrences_from(text, 0, &text[target.clone()], whole_word).collect();
    if let Some(index) = occurrences.iter().position(|range| *range == target) {
        occurrences[..=index].rotate_right(1);
    }
    occurrences
}

/// Replace each multi-line selection with a caret at the end of every line it covers.
///
/// ### Arguments
/// - `text`: The buffer text
/// - `selections`: The selections, the active one first
///
/// ### Returns
/// - `Vec<Range<usize>>`: The new selections, the active one first; empty when no
///   selection spans more than one line
fn line_end_carets(text: &str, selections: &[Range<usize>]) -> Vec<Range<usize>> {
    if !selections
        .iter()
        .any(|range| text[range.clone()].contains('\n'))
    {
        return Vec::new();
    }

    let mut carets = Vec::new();
    for range in selections {
        if !text[range.clone()].contains('\n') {
            carets.push(range.clone());
            continue;
        }
        for (index, _) in text[range.clone()].match_indices('\n') {
            let line_end = range.start + index;
            carets.push(line_end..line_end);
        }
        let ends_at_line_start = text[..range.end].ends_with('\n');
        if !ends_at_line_start {
            carets.push(range.end..range.end);
        }
    }
    carets
}

#[cfg(test)]
mod tests {
    use super::{
        all_occurrences, is_whole_word, line_end_carets, next_occurrence, word_range_at,
        words_at_carets,
    };
    use core::prelude::v1::test;

    #[test]
    fn test_word_range_at_finds_the_word_around_or_beside_a_caret() {
        let text = "let foo_bar = 1;";

        assert_eq!(word_range_at(text, 6), Some(4..11), "inside the word");
        assert_eq!(word_range_at(text, 4), Some(4..11), "at the word start");
        assert_eq!(word_range_at(text, 11), Some(4..11), "at the word end");
        assert_eq!(
            word_range_at(text, 12),
            None,
            "between two non-word characters"
        );
        assert_eq!(word_range_at(text, text.len()), None);
    }

    #[test]
    fn test_word_range_at_handles_multibyte_words() {
        let text = "un été chaud";

        assert_eq!(word_range_at(text, 5), Some(3..8));
    }

    #[test]
    fn test_is_whole_word_needs_word_boundaries_on_both_sides() {
        let text = "foo foobar foo_1";

        assert!(is_whole_word(text, &(0..3)));
        assert!(
            !is_whole_word(text, &(4..7)),
            "followed by a word character"
        );
        assert!(!is_whole_word(text, &(3..7)), "contains a space");
        assert!(!is_whole_word(text, &(1..1)), "empty");
    }

    #[test]
    fn test_next_occurrence_walks_forward_and_wraps() {
        let text = "ab ab ab";

        assert_eq!(
            next_occurrence(text, std::slice::from_ref(&(3..5))),
            Some(6..8)
        );
        assert_eq!(
            next_occurrence(text, &[3..5, 6..8]),
            Some(0..2),
            "wraps to the start of the buffer"
        );
        assert_eq!(
            next_occurrence(text, &[3..5, 0..2, 6..8]),
            None,
            "every occurrence is already selected"
        );
    }

    #[test]
    fn test_next_occurrence_matches_whole_words_only_for_a_whole_word() {
        let text = "id idx id";

        assert_eq!(
            next_occurrence(text, std::slice::from_ref(&(0..2))),
            Some(7..9),
            "a selected whole word skips longer words containing it"
        );
        assert_eq!(
            next_occurrence("idx idy", std::slice::from_ref(&(0..2))),
            Some(4..6),
            "a selection inside a word matches inside other words"
        );
    }

    #[test]
    fn test_next_occurrence_is_case_sensitive() {
        assert_eq!(
            next_occurrence("Foo foo Foo", std::slice::from_ref(&(0..3))),
            Some(8..11)
        );
    }

    #[test]
    fn test_next_occurrence_needs_a_non_empty_active_selection() {
        assert_eq!(
            next_occurrence("ab ab", std::slice::from_ref(&(1..1))),
            None
        );
    }

    #[test]
    fn test_words_at_carets_selects_the_word_under_every_empty_caret() {
        let text = "one two\nthree";

        assert_eq!(
            words_at_carets(text, &[1..1, 9..9, 4..7]),
            vec![0..3, 8..13, 4..7]
        );
    }

    #[test]
    fn test_words_at_carets_selects_nothing_when_the_active_caret_is_off_a_word() {
        assert_eq!(
            words_at_carets("a  b", &[2..2, 0..0]),
            Vec::<std::ops::Range<usize>>::new()
        );
    }

    #[test]
    fn test_all_occurrences_puts_the_active_one_first() {
        let text = "x = x + x";

        assert_eq!(all_occurrences(text, &(4..5)), vec![4..5, 0..1, 8..9]);
    }

    #[test]
    fn test_all_occurrences_grows_an_empty_caret_to_its_word() {
        let text = "val value val";

        assert_eq!(
            all_occurrences(text, &(11..11)),
            vec![10..13, 0..3],
            "the word under the caret matches whole words only"
        );
    }

    #[test]
    fn test_all_occurrences_does_not_overlap() {
        assert_eq!(all_occurrences("aaaa", &(0..2)), vec![0..2, 2..4]);
    }

    #[test]
    fn test_all_occurrences_is_empty_off_a_word() {
        assert_eq!(
            all_occurrences("a  b", &(2..2)),
            Vec::<std::ops::Range<usize>>::new()
        );
    }

    #[test]
    fn test_line_end_carets_puts_a_caret_at_each_line_end() {
        let text = "aaa\nbbb\nccc";

        assert_eq!(
            line_end_carets(text, std::slice::from_ref(&(1..9))),
            vec![3..3, 7..7, 9..9],
            "the last line's caret stays where the selection ends"
        );
    }

    #[test]
    fn test_line_end_carets_skips_a_last_line_the_selection_only_touches() {
        let text = "aaa\nbbb\nccc";

        assert_eq!(
            line_end_carets(text, std::slice::from_ref(&(0..8))),
            vec![3..3, 7..7]
        );
    }

    #[test]
    fn test_line_end_carets_keeps_single_line_selections() {
        let text = "aaa\nbbb\nccc";

        assert_eq!(
            line_end_carets(text, &[0..5, 9..10]),
            vec![3..3, 5..5, 9..10]
        );
    }

    #[test]
    fn test_line_end_carets_is_empty_without_a_multi_line_selection() {
        assert_eq!(
            line_end_carets("aaa\nbbb", &[0..2, 5..5]),
            Vec::<std::ops::Range<usize>>::new()
        );
    }
}
