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
mod tests;
