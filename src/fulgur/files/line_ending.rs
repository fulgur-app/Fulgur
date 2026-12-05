//! Line-ending model of editor buffers.
//!
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// How the lines of a document are terminated on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineEnding {
    /// Every line ends with `\n`. Also used for text without any line break.
    #[default]
    Lf,
    /// Every line ends with `\r\n`; the buffer holds `\n` only.
    Crlf,
    /// The file mixes both styles, so the buffer holds it unchanged.
    Mixed,
}

impl LineEnding {
    /// Detect the line-ending style of a whole document.
    ///
    /// ### Arguments
    /// - `text`: The document text, as read from its file
    ///
    /// ### Returns
    /// - `LineEnding::Crlf`: Every `\n` is preceded by a single `\r`
    /// - `LineEnding::Lf`: No `\n` is preceded by a `\r`
    /// - `LineEnding::Mixed`: Both kinds occur, or a `\r\r\n` sequence does,
    ///   which normalizing could not restore byte for byte
    #[must_use]
    pub fn detect(text: &str) -> Self {
        let bytes = text.as_bytes();
        let (mut crlf, mut lf) = (false, false);
        for (index, _) in text.match_indices('\n') {
            let after_cr = index > 0 && bytes[index - 1] == b'\r';
            if after_cr && index > 1 && bytes[index - 2] == b'\r' {
                return Self::Mixed;
            }
            if after_cr {
                crlf = true;
            } else {
                lf = true;
            }
            if crlf && lf {
                return Self::Mixed;
            }
        }
        if crlf { Self::Crlf } else { Self::Lf }
    }

    /// Detect the style of freshly read text and bring it to buffer form.
    ///
    /// ### Arguments
    /// - `text`: The document text, as read from its file
    ///
    /// ### Returns
    /// - `(String, LineEnding)`: The buffer text, with `\r\n` turned into `\n`
    ///   for a CRLF document and unchanged otherwise, and the detected style
    #[must_use]
    pub fn normalize(text: String) -> (String, Self) {
        let line_ending = Self::detect(&text);
        let text = match line_ending {
            Self::Crlf => text.replace("\r\n", "\n"),
            Self::Lf | Self::Mixed => text,
        };
        (text, line_ending)
    }

    /// Bring a buffer restored from the session database to buffer form.
    ///
    /// ### Arguments
    /// - `content`: The persisted buffer text
    /// - `persisted`: The style persisted with it; `None` for rows written
    ///   before line endings were tracked, which hold the text as read from disk
    ///
    /// ### Returns
    /// - `(String, LineEnding)`: The buffer text and its style
    #[must_use]
    pub fn restore(content: String, persisted: Option<Self>) -> (String, Self) {
        match persisted {
            Some(line_ending) => (content, line_ending),
            None => Self::normalize(content),
        }
    }

    /// Turn buffer text into the text a file with this style holds.
    ///
    /// Text pasted into the buffer can carry the other style, so the conversion
    /// does not assume the buffer is normalized.
    ///
    /// ### Arguments
    /// - `text`: The buffer text
    ///
    /// ### Returns
    /// - `Cow::Borrowed`: The text already has this style, or the style is `Mixed`
    /// - `Cow::Owned`: The text with every line break written in this style
    #[must_use]
    pub fn apply(self, text: &str) -> Cow<'_, str> {
        match self {
            Self::Lf if text.contains("\r\n") => Cow::Owned(text.replace("\r\n", "\n")),
            Self::Crlf => crlf_terminated(text).map_or(Cow::Borrowed(text), Cow::Owned),
            Self::Lf | Self::Mixed => Cow::Borrowed(text),
        }
    }

    /// Bring text read from a file with this style, such as lines appended to a
    /// tailed log, to buffer form.
    ///
    /// ### Arguments
    /// - `text`: Text as read from the file
    ///
    /// ### Returns
    /// - `Cow::Owned`: For a CRLF file, the text with `\r\n` turned into `\n`
    /// - `Cow::Borrowed`: The text unchanged, for any other style
    #[must_use]
    pub fn to_buffer_form(self, text: &str) -> Cow<'_, str> {
        match self {
            Self::Crlf if text.contains("\r\n") => Cow::Owned(text.replace("\r\n", "\n")),
            Self::Lf | Self::Crlf | Self::Mixed => Cow::Borrowed(text),
        }
    }

    /// Turn owned buffer text into the text a file with this style holds,
    /// reusing its allocation when nothing changes.
    ///
    /// ### Arguments
    /// - `text`: The buffer text
    ///
    /// ### Returns
    /// - `String`: The text with every line break written in this style
    #[must_use]
    pub fn apply_owned(self, text: String) -> String {
        match self.apply(&text) {
            Cow::Borrowed(_) => text,
            Cow::Owned(converted) => converted,
        }
    }

    /// The short label shown in the status bar.
    ///
    /// ### Returns
    /// - `&'static str`: `LF`, `CRLF` or `Mixed`
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
            Self::Mixed => "Mixed",
        }
    }

    /// The stable key persisted in the session database.
    ///
    /// ### Returns
    /// - `&'static str`: `lf`, `crlf` or `mixed`
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Lf => "lf",
            Self::Crlf => "crlf",
            Self::Mixed => "mixed",
        }
    }

    /// Parse a key written by [`LineEnding::key`].
    ///
    /// ### Arguments
    /// - `key`: The persisted key
    ///
    /// ### Returns
    /// - `Some(LineEnding)`: The style the key names
    /// - `None`: The key is unknown
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Lf, Self::Crlf, Self::Mixed]
            .into_iter()
            .find(|line_ending| line_ending.key() == key)
    }

    /// The style the status bar toggle converts a document to.
    ///
    /// ### Returns
    /// - `LineEnding`: `Crlf` for an LF document, `Lf` otherwise
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Lf => Self::Crlf,
            Self::Crlf | Self::Mixed => Self::Lf,
        }
    }
}

/// Write every bare `\n` of a text as `\r\n`.
///
/// ### Arguments
/// - `text`: The text to convert
///
/// ### Returns
/// - `Some(String)`: The converted text
/// - `None`: The text has no bare `\n`, so it is already CRLF-terminated
fn crlf_terminated(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let is_bare = |index: usize| index == 0 || bytes[index - 1] != b'\r';
    let bare_count = text
        .match_indices('\n')
        .filter(|(index, _)| is_bare(*index))
        .count();
    if bare_count == 0 {
        return None;
    }
    let mut converted = String::with_capacity(text.len() + bare_count);
    let mut copied_up_to = 0;
    for (index, _) in text.match_indices('\n') {
        if is_bare(index) {
            converted.push_str(&text[copied_up_to..index]);
            converted.push('\r');
            copied_up_to = index;
        }
    }
    converted.push_str(&text[copied_up_to..]);
    Some(converted)
}

#[cfg(test)]
mod tests {
    use super::LineEnding;
    use std::borrow::Cow;

    #[test]
    fn detect_classifies_uniform_and_mixed_documents() {
        assert_eq!(LineEnding::detect(""), LineEnding::Lf);
        assert_eq!(LineEnding::detect("no break"), LineEnding::Lf);
        assert_eq!(LineEnding::detect("a\nb\n"), LineEnding::Lf);
        assert_eq!(LineEnding::detect("a\r\nb\r\n"), LineEnding::Crlf);
        assert_eq!(LineEnding::detect("a\r\nb\n"), LineEnding::Mixed);
        assert_eq!(LineEnding::detect("\na\r\n"), LineEnding::Mixed);
    }

    #[test]
    fn detect_keeps_a_doubled_carriage_return_verbatim() {
        assert_eq!(LineEnding::detect("a\r\r\nb\r\n"), LineEnding::Mixed);
    }

    #[test]
    fn detect_ignores_lone_carriage_returns() {
        assert_eq!(LineEnding::detect("a\rb\r\n"), LineEnding::Crlf);
        assert_eq!(LineEnding::detect("a\rb\n"), LineEnding::Lf);
    }

    #[test]
    fn normalize_then_apply_round_trips_every_style() {
        for original in [
            "",
            "one line",
            "a\nb\n",
            "a\r\nb\r\n",
            "a\r\nb",
            "a\rb\r\nc",
            "a\r\nb\nc",
            "a\r\r\nb\r\n",
            "\r\n\r\n",
        ] {
            let (buffer, line_ending) = LineEnding::normalize(original.to_string());
            assert_eq!(
                line_ending.apply(&buffer),
                original,
                "{original:?} ({line_ending:?}) must be written back unchanged"
            );
        }
    }

    #[test]
    fn normalize_strips_carriage_returns_from_a_crlf_document() {
        let (buffer, line_ending) = LineEnding::normalize("a\r\nb\r\n".to_string());
        assert_eq!(line_ending, LineEnding::Crlf);
        assert_eq!(buffer, "a\nb\n");
    }

    #[test]
    fn restore_trusts_a_persisted_style_and_normalizes_legacy_rows() {
        assert_eq!(
            LineEnding::restore("a\nb".to_string(), Some(LineEnding::Crlf)),
            ("a\nb".to_string(), LineEnding::Crlf)
        );
        assert_eq!(
            LineEnding::restore("a\r\nb".to_string(), None),
            ("a\nb".to_string(), LineEnding::Crlf)
        );
    }

    #[test]
    fn crlf_apply_terminates_typed_and_pasted_lines_alike() {
        assert_eq!(
            LineEnding::Crlf.apply("typed\npasted\r\nend"),
            "typed\r\npasted\r\nend"
        );
    }

    #[test]
    fn lf_apply_strips_pasted_carriage_returns() {
        assert_eq!(LineEnding::Lf.apply("a\r\nb\n"), "a\nb\n");
    }

    #[test]
    fn apply_borrows_text_that_needs_no_conversion() {
        assert!(matches!(LineEnding::Lf.apply("a\nb"), Cow::Borrowed(_)));
        assert!(matches!(LineEnding::Crlf.apply("a\r\nb"), Cow::Borrowed(_)));
        assert!(matches!(
            LineEnding::Mixed.apply("a\r\nb\n"),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn to_buffer_form_only_strips_carriage_returns_for_crlf_files() {
        assert_eq!(LineEnding::Crlf.to_buffer_form("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(LineEnding::Lf.to_buffer_form("a\r\n"), "a\r\n");
        assert_eq!(LineEnding::Mixed.to_buffer_form("a\r\n"), "a\r\n");
    }

    #[test]
    fn key_round_trips_and_rejects_unknown_keys() {
        for line_ending in [LineEnding::Lf, LineEnding::Crlf, LineEnding::Mixed] {
            assert_eq!(LineEnding::from_key(line_ending.key()), Some(line_ending));
        }
        assert_eq!(LineEnding::from_key("cr"), None);
    }
}
