use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::{Context, Window};
use std::ops::Range;

/// Replace the whole text of an editor buffer without recording undo history.
///
/// `set_value` alone emits no `InputEvent::Change`, which would leave content
/// subscribers (modified tracking, Markdown previews) on the old text, so every
/// programmatic full replacement of an editor buffer that must not be undoable
/// (loading or reloading a file) goes through here. Replacements the user should
/// be able to undo go through [`replace_editor_text_undoable`].
///
/// ### Arguments
/// - `state`: The editor buffer to replace
/// - `text`: The new buffer text
/// - `window`: The window context
/// - `cx`: The editor buffer context
pub fn replace_editor_text(
    state: &mut EditorState,
    text: &str,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    state.set_value(text, window, cx);
    cx.emit(InputEvent::Change);
}

/// Bring an editor buffer to `text` as a single undoable edit, keeping the earlier
/// undo history.
///
/// Only the span between the common prefix and the common suffix is replaced, so
/// the undo entry holds the changed span instead of two copies of the whole buffer.
/// The edit emits one `InputEvent::Change`; an unchanged buffer emits none.
///
/// ### Arguments
/// - `state`: The editor buffer to update
/// - `text`: The new buffer text
/// - `window`: The window context
/// - `cx`: The editor buffer context
///
/// ### Returns
/// - `true`: The buffer changed and an `InputEvent::Change` was emitted
/// - `false`: The buffer already held `text`, nothing was recorded or emitted
pub fn replace_editor_text_undoable(
    state: &mut EditorState,
    text: &str,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> bool {
    let current = state.text().to_string();
    let Some((range, replacement)) = changed_span(&current, text) else {
        return false;
    };
    replace_editor_range(state, range, replacement, window, cx);
    true
}

/// Replace a byte range of an editor buffer as a single undoable edit.
///
/// The edit lands in undo history and emits one `InputEvent::Change`, and the
/// caret ends after the replacement. The buffer lock is not checked: callers
/// acting for the user must check `EditorState::is_editable()` first.
///
/// ### Arguments
/// - `state`: The editor buffer to edit
/// - `range`: The byte range to replace, on character boundaries
/// - `replacement`: The text to put in its place
/// - `window`: The window context
/// - `cx`: The editor buffer context
pub fn replace_editor_range(
    state: &mut EditorState,
    range: Range<usize>,
    replacement: &str,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    state.set_selected_range(range, cx);
    state.replace(replacement.to_string(), window, cx);
}

/// Locate the smallest byte span of `old` that must be replaced to obtain `new`.
///
/// ### Arguments
/// - `old`: The current text
/// - `new`: The target text
///
/// ### Returns
/// - `Some((Range<usize>, &str))`: The span of `old` to replace, on character
///   boundaries and never between the `\r` and `\n` of a line break, which the
///   editor treats as one grapheme and would not split, and the slice of `new`
///   to put there
/// - `None`: Both texts are identical
fn changed_span<'a>(old: &str, new: &'a str) -> Option<(Range<usize>, &'a str)> {
    if old == new {
        return None;
    }
    let (old_bytes, new_bytes) = (old.as_bytes(), new.as_bytes());
    let mut prefix = old_bytes
        .iter()
        .zip(new_bytes)
        .take_while(|(a, b)| a == b)
        .count();
    // Identical bytes up to `prefix`, so a boundary in `old` is one in `new` too.
    while !old.is_char_boundary(prefix) {
        prefix -= 1;
    }
    if splits_crlf(old_bytes, prefix) {
        prefix -= 1;
    }
    let max_suffix = old.len().min(new.len()) - prefix;
    let mut suffix = old_bytes
        .iter()
        .rev()
        .zip(new_bytes.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suffix) {
        suffix -= 1;
    }
    if splits_crlf(old_bytes, old.len() - suffix) {
        suffix -= 1;
    }
    Some((prefix..old.len() - suffix, &new[prefix..new.len() - suffix]))
}

/// Whether a byte offset falls between the `\r` and `\n` of a line break.
///
/// ### Arguments
/// - `bytes`: The text
/// - `offset`: The byte offset to check
///
/// ### Returns
/// - `bool`: `true` when `bytes[offset - 1]` is `\r` and `bytes[offset]` is `\n`
fn splits_crlf(bytes: &[u8], offset: usize) -> bool {
    offset > 0 && bytes.get(offset - 1) == Some(&b'\r') && bytes.get(offset) == Some(&b'\n')
}

#[cfg(test)]
mod tests {
    use super::changed_span;

    #[test]
    fn test_changed_span_is_none_for_identical_texts() {
        assert_eq!(changed_span("a,b\n1,2", "a,b\n1,2"), None);
    }

    #[test]
    fn test_changed_span_keeps_only_the_differing_middle() {
        assert_eq!(
            changed_span("a,b\n1,2\n3,4", "a,b\n1,9\n3,4"),
            Some((6..7, "9"))
        );
    }

    #[test]
    fn test_changed_span_handles_pure_insertion_and_deletion() {
        assert_eq!(changed_span("aaa", "aaaa"), Some((3..3, "a")));
        assert_eq!(changed_span("abc", "ac"), Some((1..2, "")));
        assert_eq!(changed_span("", "x"), Some((0..0, "x")));
        assert_eq!(changed_span("x", ""), Some((0..1, "")));
    }

    #[test]
    fn test_changed_span_never_splits_a_crlf_line_break() {
        assert_eq!(changed_span("a\r\nb", "a\nb"), Some((1..3, "\n")));
        assert_eq!(changed_span("x\r\n", "y\n"), Some((0..3, "y\n")));
    }

    #[test]
    fn test_changed_span_widens_to_character_boundaries() {
        // `é` and `è` share their lead byte, `é` and `ũ` their continuation byte.
        assert_eq!(changed_span("aé", "aè"), Some((1..3, "è")));
        assert_eq!(changed_span("é", "ũ"), Some((0..2, "ũ")));
    }
}
