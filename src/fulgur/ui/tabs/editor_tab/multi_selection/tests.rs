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
