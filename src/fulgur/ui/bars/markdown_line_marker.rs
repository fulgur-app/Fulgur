use super::markdown_format::{MarkdownEdit, last_selected_offset, line_bounds, line_start};
use std::ops::Range;

const MAX_HEADING_LEVEL: usize = 6;
const MAX_ORDERED_LIST_DIGITS: usize = 9;
const MAX_BLOCK_INDENT: usize = 3;
const TASK_CHECKBOXES: [&str; 3] = ["[ ]", "[x]", "[X]"];

/// A markdown block marker written at the start of a line
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineMarker {
    /// An ATX heading of the given level, from 1 to 6
    Heading(usize),
    /// A bullet list item, whichever of `-`, `*` or `+` introduces it
    Bullet,
    /// An ordered list item, whatever its number
    Numbered,
    /// A task list item, checked or not
    Task,
    /// A block quote
    Quote,
}

impl LineMarker {
    /// The text a line gets when it receives this marker
    ///
    /// ### Returns
    /// - `String`: The marker followed by its separating space
    fn prefix(self) -> String {
        match self {
            Self::Heading(level) => format!("{} ", "#".repeat(level)),
            Self::Bullet => "- ".to_string(),
            Self::Numbered => "1. ".to_string(),
            Self::Task => "- [ ] ".to_string(),
            Self::Quote => "> ".to_string(),
        }
    }

    /// Find the marker of the same family as this one that a line already starts with
    ///
    /// ### Arguments
    /// - `line`: The line to inspect, without its line terminator
    ///
    /// ### Returns
    /// - `Some(FoundMarker)`: The marker the line carries and where it sits
    /// - `None`: If the line carries no marker of this family
    fn find_in(self, line: &str) -> Option<FoundMarker> {
        let content = line.trim_start_matches([' ', '\t']);
        let (indent, _) = line.split_at(line.len() - content.len());
        let is_list = matches!(self, Self::Bullet | Self::Numbered | Self::Task);
        if !is_list && (indent.len() > MAX_BLOCK_INDENT || indent.contains('\t')) {
            return None;
        }

        let (marker, len) = match self {
            Self::Heading(_) => parse_heading(content),
            Self::Bullet | Self::Numbered | Self::Task => parse_list_item(content),
            Self::Quote => parse_quote(content),
        }?;
        Some(FoundMarker {
            marker,
            range: indent.len()..indent.len() + len,
        })
    }
}

/// A marker found at the start of a line
struct FoundMarker {
    /// The kind of marker
    marker: LineMarker,
    /// The UTF-8 byte range of the marker and its separating space, relative to the line
    range: Range<usize>,
}

/// The replacement of one line's marker
struct MarkerChange {
    /// The UTF-8 byte range of the original buffer the new marker takes the place of
    range: Range<usize>,
    /// The byte length of the new marker
    new_len: usize,
}

/// Plan giving a marker to the lines the selection touches, keeping the selection on the same text
///
/// ### Arguments
/// - `text`: The whole buffer
/// - `selection`: The selected UTF-8 byte range
/// - `marker`: The marker to give to each line
///
/// ### Returns
/// - `MarkdownEdit`: The planned replacement
pub(super) fn plan_line_marker(
    text: &str,
    selection: Range<usize>,
    marker: LineMarker,
) -> MarkdownEdit {
    let block_start = line_start(text, selection.start);
    let block_end = line_bounds(text, last_selected_offset(text, &selection)).end;
    let block = &text[block_start..block_end];
    let lines: Vec<&str> = if block.is_empty() {
        vec![""]
    } else {
        block.split_inclusive('\n').collect()
    };

    let removes = all_lines_carry(&lines, marker);
    let skips_blank_lines = marker != LineMarker::Quote && lines.iter().any(|line| !is_blank(line));
    let prefix = marker.prefix();
    let mut replacement = String::with_capacity(block.len() + prefix.len() * lines.len());
    let mut changes = Vec::with_capacity(lines.len());
    let mut offset = block_start;
    for line in lines {
        let (range, new_marker) = match marker.find_in(without_terminator(line)) {
            Some(found) if removes => (found.range, ""),
            Some(found) if marker != LineMarker::Quote => {
                let kept = &line[found.range.clone()];
                let new_marker = if found.marker == marker {
                    kept
                } else {
                    prefix.as_str()
                };
                (found.range, new_marker)
            }
            None if removes || (skips_blank_lines && is_blank(line)) => (0..0, ""),
            _ => (0..0, prefix.as_str()),
        };
        replacement.push_str(&line[..range.start]);
        replacement.push_str(new_marker);
        replacement.push_str(&line[range.end..]);
        changes.push(MarkerChange {
            range: offset + range.start..offset + range.end,
            new_len: new_marker.len(),
        });
        offset += line.len();
    }

    MarkdownEdit {
        range: block_start..block_end,
        replacement,
        selection: map_offset(selection.start, &changes)..map_offset(selection.end, &changes),
    }
}

/// Whether every non-blank line already carries a marker, so applying it again removes it
///
/// ### Arguments
/// - `lines`: The lines to inspect
/// - `marker`: The requested marker
///
/// ### Returns
/// - `bool`: True if at least one line carries the marker and only blank lines do not
fn all_lines_carry(lines: &[&str], marker: LineMarker) -> bool {
    let carries = |line: &str| {
        marker
            .find_in(without_terminator(line))
            .is_some_and(|found| found.marker == marker)
    };
    lines.iter().any(|line| carries(line))
        && lines.iter().all(|line| is_blank(line) || carries(line))
}

/// Whether a line holds nothing but whitespace
///
/// ### Arguments
/// - `line`: The line to inspect, with or without its line terminator
///
/// ### Returns
/// - `bool`: True if the line has no text
fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Map an offset of the original buffer onto the same text once the markers have changed
///
/// ### Arguments
/// - `offset`: A UTF-8 byte offset into the original buffer
/// - `changes`: The marker changes, in buffer order
///
/// ### Returns
/// - `usize`: The offset in the edited buffer, just after the new marker when the original one
///   sat inside the old marker
fn map_offset(offset: usize, changes: &[MarkerChange]) -> usize {
    let (added, removed) = changes
        .iter()
        .take_while(|change| change.range.start <= offset)
        .fold((0, 0), |(added, removed), change| {
            let removed_before_offset = change.range.end.min(offset) - change.range.start;
            (added + change.new_len, removed + removed_before_offset)
        });
    offset + added - removed
}

/// Strip the line terminator from a line
///
/// ### Arguments
/// - `line`: A line, with or without its `\n` or `\r\n`
///
/// ### Returns
/// - `&str`: The line's content
fn without_terminator(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

/// Parse the ATX heading marker a line's content starts with
///
/// ### Arguments
/// - `content`: The line without its indentation
///
/// ### Returns
/// - `Some((LineMarker, usize))`: The heading and the byte length of its marker
/// - `None`: If the content is not a heading
fn parse_heading(content: &str) -> Option<(LineMarker, usize)> {
    let level = content.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=MAX_HEADING_LEVEL).contains(&level) {
        return None;
    }
    let separator = separator_len(&content[level..])?;
    Some((LineMarker::Heading(level), level + separator))
}

/// Parse the list item marker a line's content starts with, including its task checkbox
///
/// ### Arguments
/// - `content`: The line without its indentation
///
/// ### Returns
/// - `Some((LineMarker, usize))`: The kind of list item and the byte length of its marker
/// - `None`: If the content is not a list item
fn parse_list_item(content: &str) -> Option<(LineMarker, usize)> {
    let (marker, symbol_len) = if content.starts_with(['-', '*', '+']) {
        (LineMarker::Bullet, 1)
    } else {
        let digits = content.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=MAX_ORDERED_LIST_DIGITS).contains(&digits)
            || !content[digits..].starts_with(['.', ')'])
        {
            return None;
        }
        (LineMarker::Numbered, digits + 1)
    };
    let marker_len = symbol_len + separator_len(&content[symbol_len..])?;

    let item = &content[marker_len..];
    let after_checkbox = TASK_CHECKBOXES
        .iter()
        .find_map(|checkbox| item.strip_prefix(checkbox));
    if let Some(rest) = after_checkbox
        && let Some(separator) = separator_len(rest)
    {
        return Some((LineMarker::Task, content.len() - rest.len() + separator));
    }
    Some((marker, marker_len))
}

/// Parse the block quote marker a line's content starts with
///
/// ### Arguments
/// - `content`: The line without its indentation
///
/// ### Returns
/// - `Some((LineMarker, usize))`: The quote and the byte length of its outermost marker
/// - `None`: If the content is not quoted
fn parse_quote(content: &str) -> Option<(LineMarker, usize)> {
    let quoted = content.strip_prefix('>')?;
    Some((LineMarker::Quote, 1 + separator_len(quoted).unwrap_or(0)))
}

/// Byte length of the whitespace separating a marker from the text it introduces
///
/// ### Arguments
/// - `rest`: What follows the marker on its line
///
/// ### Returns
/// - `Some(usize)`: 1 for a space or a tab, 0 when the marker ends the line
/// - `None`: If text directly follows, so the characters before it are not a marker
fn separator_len(rest: &str) -> Option<usize> {
    match rest.bytes().next() {
        None => Some(0),
        Some(b' ' | b'\t') => Some(1),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{LineMarker, plan_line_marker};
    use std::ops::Range;

    /// Plan a marker change and apply it to a copy of `text`
    ///
    /// ### Arguments
    /// - `text`: The buffer before the edit
    /// - `selection`: The selected UTF-8 byte range
    /// - `marker`: The marker to apply
    ///
    /// ### Returns
    /// - `(String, String)`: The edited buffer, and the text selected afterwards
    fn apply(text: &str, selection: Range<usize>, marker: LineMarker) -> (String, String) {
        let edit = plan_line_marker(text, selection, marker);
        let mut edited = text.to_string();
        edited.replace_range(edit.range, &edit.replacement);
        let selected = edited[edit.selection].to_string();
        (edited, selected)
    }

    /// Apply a marker to a fully selected buffer
    ///
    /// ### Arguments
    /// - `text`: The buffer before the edit
    /// - `marker`: The marker to apply
    ///
    /// ### Returns
    /// - `String`: The edited buffer
    fn apply_to_all(text: &str, marker: LineMarker) -> String {
        apply(text, 0..text.len(), marker).0
    }

    #[test]
    fn test_heading_changes_level_instead_of_stacking() {
        assert_eq!(apply_to_all("# Title", LineMarker::Heading(2)), "## Title");
        assert_eq!(
            apply_to_all("###### Title", LineMarker::Heading(1)),
            "# Title"
        );
        assert_eq!(
            apply_to_all("  # Title", LineMarker::Heading(3)),
            "  ### Title"
        );
    }

    #[test]
    fn test_same_heading_level_toggles_off() {
        assert_eq!(apply_to_all("## Title", LineMarker::Heading(2)), "Title");
    }

    #[test]
    fn test_text_that_only_looks_like_a_marker_is_kept() {
        assert_eq!(apply_to_all("#tag", LineMarker::Heading(1)), "# #tag");
        assert_eq!(
            apply_to_all("####### seven", LineMarker::Heading(1)),
            "# ####### seven"
        );
        assert_eq!(
            apply_to_all("    # code", LineMarker::Heading(1)),
            "#     # code"
        );
        assert_eq!(
            apply_to_all("-5 degrees", LineMarker::Bullet),
            "- -5 degrees"
        );
        assert_eq!(apply_to_all("3.14", LineMarker::Numbered), "1. 3.14");
        assert_eq!(
            apply_to_all("- [link](url)", LineMarker::Task),
            "- [ ] [link](url)"
        );
    }

    #[test]
    fn test_list_kinds_replace_each_other() {
        assert_eq!(apply_to_all("- item", LineMarker::Task), "- [ ] item");
        assert_eq!(apply_to_all("- item", LineMarker::Numbered), "1. item");
        assert_eq!(apply_to_all("12) item", LineMarker::Bullet), "- item");
        assert_eq!(apply_to_all("- [x] item", LineMarker::Bullet), "- item");
        assert_eq!(apply_to_all("1. [ ] item", LineMarker::Numbered), "1. item");
    }

    #[test]
    fn test_same_list_kind_toggles_off_whatever_its_spelling() {
        assert_eq!(apply_to_all("- a\n* b\n+ c", LineMarker::Bullet), "a\nb\nc");
        assert_eq!(apply_to_all("1. a\n2. b", LineMarker::Numbered), "a\nb");
        assert_eq!(apply_to_all("- [ ] a\n- [x] b", LineMarker::Task), "a\nb");
    }

    #[test]
    fn test_nested_list_items_keep_their_indentation() {
        assert_eq!(
            apply_to_all("- a\n    - b\n\t- c", LineMarker::Task),
            "- [ ] a\n    - [ ] b\n\t- [ ] c"
        );
        assert_eq!(apply_to_all("- a\n  - b", LineMarker::Bullet), "a\n  b");
    }

    #[test]
    fn test_mixed_selection_marks_only_the_lines_missing_the_marker() {
        assert_eq!(apply_to_all("- a\nb", LineMarker::Bullet), "- a\n- b");
        assert_eq!(
            apply_to_all("- [x] done\ntodo", LineMarker::Task),
            "- [x] done\n- [ ] todo"
        );
        assert_eq!(
            apply_to_all("# a\n## b\nc", LineMarker::Heading(2)),
            "## a\n## b\n## c"
        );
    }

    #[test]
    fn test_blank_lines_do_not_prevent_toggling_off() {
        assert_eq!(apply_to_all("- a\n\n- b", LineMarker::Bullet), "a\n\nb");
    }

    #[test]
    fn test_bullet_skips_blank_lines_between_text() {
        assert_eq!(apply_to_all("a\n\nb", LineMarker::Bullet), "- a\n\n- b");
        assert_eq!(
            apply_to_all("a\r\n  \r\nb", LineMarker::Bullet),
            "- a\r\n  \r\n- b"
        );
    }

    #[test]
    fn test_numbered_skips_blank_lines_between_text() {
        assert_eq!(apply_to_all("a\n\nb", LineMarker::Numbered), "1. a\n\n1. b");
    }

    #[test]
    fn test_task_skips_blank_lines_between_text() {
        assert_eq!(
            apply_to_all("a\n\nb", LineMarker::Task),
            "- [ ] a\n\n- [ ] b"
        );
    }

    #[test]
    fn test_heading_skips_blank_lines_between_text() {
        assert_eq!(
            apply_to_all("a\n\nb", LineMarker::Heading(2)),
            "## a\n\n## b"
        );
    }

    #[test]
    fn test_quote_marks_blank_lines_between_text() {
        assert_eq!(apply_to_all("a\n\nb", LineMarker::Quote), "> a\n> \n> b");
    }

    #[test]
    fn test_single_blank_line_receives_the_marker() {
        assert_eq!(apply_to_all("", LineMarker::Bullet), "- ");
        assert_eq!(apply_to_all("", LineMarker::Numbered), "1. ");
        assert_eq!(apply_to_all("", LineMarker::Task), "- [ ] ");
        assert_eq!(apply_to_all("", LineMarker::Heading(1)), "# ");
        assert_eq!(apply("a\n\nb", 2..2, LineMarker::Bullet).0, "a\n- \nb");
    }

    #[test]
    fn test_selection_spanning_a_skipped_blank_line_stays_on_the_same_text() {
        assert_eq!(
            apply("one\n\ntwo", 1..8, LineMarker::Bullet),
            ("- one\n\n- two".to_string(), "ne\n\n- two".to_string())
        );
    }

    #[test]
    fn test_quote_toggles_off_one_level_when_every_line_is_quoted() {
        assert_eq!(apply_to_all("> a\n>\n>b", LineMarker::Quote), "a\n\nb");
        assert_eq!(apply_to_all("> > a", LineMarker::Quote), "> a");
    }

    #[test]
    fn test_quote_nests_when_some_lines_are_not_quoted() {
        assert_eq!(apply_to_all("> a\nb", LineMarker::Quote), "> > a\n> b");
    }

    #[test]
    fn test_toggling_twice_restores_crlf_text() {
        let marked = apply_to_all("a\r\nb", LineMarker::Bullet);
        assert_eq!(marked, "- a\r\n- b");
        assert_eq!(apply_to_all(&marked, LineMarker::Bullet), "a\r\nb");
    }

    #[test]
    fn test_selection_stays_on_the_same_text() {
        assert_eq!(
            apply("# Title", 2..7, LineMarker::Heading(3)),
            ("### Title".to_string(), "Title".to_string())
        );
        assert_eq!(
            apply("- one\n- two", 4..11, LineMarker::Bullet),
            ("one\ntwo".to_string(), "e\ntwo".to_string())
        );
        assert_eq!(
            apply("- one\n- two", 4..9, LineMarker::Task),
            ("- [ ] one\n- [ ] two".to_string(), "e\n- [ ] t".to_string())
        );
    }

    #[test]
    fn test_cursor_inside_the_old_marker_lands_after_the_new_one() {
        for cursor in 0..=3 {
            let edit = plan_line_marker("## Title", cursor..cursor, LineMarker::Heading(1));
            assert_eq!(edit.selection, 2..2);
            let edit = plan_line_marker("## Title", cursor..cursor, LineMarker::Heading(2));
            assert_eq!(edit.selection, 0..0);
        }
    }
}
