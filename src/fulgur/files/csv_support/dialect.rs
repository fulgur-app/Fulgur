/// The delimiter used when none can be detected.
pub const DEFAULT_DELIMITER: u8 = b',';

/// Candidate delimiters considered by [`detect_delimiter`], in priority order.
const CANDIDATE_DELIMITERS: [u8; 3] = *b",;\t";

/// The UTF-8 byte order mark, as written by Excel's "CSV UTF-8" export.
pub(super) const UTF8_BOM: &str = "\u{feff}";

/// The byte-level conventions of a CSV document, recorded at parse time so a
/// table edit writes the file back the way it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvDialect {
    pub delimiter: u8,
    pub has_bom: bool,
    pub crlf: bool,
    pub trailing_newline: bool,
    pub quote_all: bool,
}

impl Default for CsvDialect {
    fn default() -> Self {
        Self::with_delimiter(DEFAULT_DELIMITER)
    }
}

impl CsvDialect {
    /// Build the dialect of a freshly written CSV document: no BOM, `\n` line
    /// endings, a final newline, and fields quoted only when needed.
    ///
    /// ### Arguments
    /// - `delimiter`: The field delimiter byte
    ///
    /// ### Returns
    /// - `CsvDialect`: The default dialect using `delimiter`
    #[must_use]
    pub const fn with_delimiter(delimiter: u8) -> Self {
        Self {
            delimiter,
            has_bom: false,
            crlf: false,
            trailing_newline: true,
            quote_all: false,
        }
    }

    /// Detect the BOM, dominant line terminator, final newline, and quoting
    /// style of a document.
    ///
    /// ### Arguments
    /// - `text`: The full CSV document text
    /// - `delimiter`: The field delimiter byte the document is parsed with
    ///
    /// ### Returns
    /// - `CsvDialect`: The dialect observed in `text`; CRLF wins when at least
    ///   half of the line feeds are preceded by a carriage return, and
    ///   `quote_all` is set only when every field of every record is quoted
    #[must_use]
    pub fn detect(text: &str, delimiter: u8) -> Self {
        let line_feeds = text.matches('\n').count();
        let crlf_line_feeds = text.matches("\r\n").count();
        let body = text.strip_prefix(UTF8_BOM).unwrap_or(text);
        Self {
            delimiter,
            has_bom: text.starts_with(UTF8_BOM),
            crlf: line_feeds > 0 && crlf_line_feeds * 2 >= line_feeds,
            trailing_newline: text.is_empty() || text.ends_with('\n'),
            quote_all: every_field_quoted(body.as_bytes(), delimiter),
        }
    }

    /// The record terminator written between records.
    ///
    /// ### Returns
    /// - `&'static str`: `"\r\n"` for CRLF documents, `"\n"` otherwise
    #[must_use]
    pub const fn line_terminator(&self) -> &'static str {
        if self.crlf { "\r\n" } else { "\n" }
    }
}

/// Whether every field of every record in a CSV document is enclosed in
/// double quotes, as written by `QUOTE_ALL` style exports.
///
/// ### Arguments
/// - `bytes`: The document bytes, without a byte order mark
/// - `delimiter`: The field delimiter byte
///
/// ### Returns
/// - `true`: The document has at least one field and all of them are quoted
/// - `false`: A field is unquoted, a quote is unterminated, or there is no field
fn every_field_quoted(bytes: &[u8], delimiter: u8) -> bool {
    let mut index = 0;
    let mut saw_field = false;
    let mut expecting_field = false;
    while index < bytes.len() {
        if !expecting_field && matches!(bytes[index], b'\r' | b'\n') {
            index += 1;
            continue;
        }
        if bytes[index] != b'"' {
            return false;
        }
        index += 1;
        loop {
            match bytes.get(index) {
                None => return false,
                Some(b'"') if bytes.get(index + 1) == Some(&b'"') => index += 2,
                Some(b'"') => break,
                Some(_) => index += 1,
            }
        }
        index += 1;
        saw_field = true;
        match bytes.get(index) {
            None | Some(b'\r' | b'\n') => expecting_field = false,
            Some(&byte) if byte == delimiter => {
                index += 1;
                expecting_field = true;
            }
            Some(_) => return false,
        }
    }
    saw_field && !expecting_field
}

/// Detect the most likely delimiter of a CSV document.
///
/// ### Arguments
/// - `text`: The full CSV document text
///
/// ### Returns
/// - `u8`: The detected delimiter byte, or [`DEFAULT_DELIMITER`] when no
///   candidate separates fields on the first non-blank record
#[must_use]
pub fn detect_delimiter(text: &str) -> u8 {
    let body = text.strip_prefix(UTF8_BOM).unwrap_or(text);
    let mut counts = [0usize; CANDIDATE_DELIMITERS.len()];
    let mut record_has_content = false;
    let mut at_field_start = true;
    let mut in_quotes = false;
    for byte in body.bytes() {
        if in_quotes {
            // An escaped quote closes the field and reopens it right away.
            in_quotes = byte != b'"';
            at_field_start = !in_quotes;
            continue;
        }
        if matches!(byte, b'\r' | b'\n') {
            if record_has_content {
                break;
            }
            counts = Default::default();
            at_field_start = true;
            continue;
        }
        record_has_content |= !byte.is_ascii_whitespace();
        if let Some(index) = CANDIDATE_DELIMITERS
            .iter()
            .position(|&candidate| candidate == byte)
        {
            counts[index] += 1;
            at_field_start = true;
        } else {
            in_quotes = byte == b'"' && at_field_start;
            at_field_start = false;
        }
    }

    let mut best = DEFAULT_DELIMITER;
    let mut best_count = 0usize;
    for (&candidate, &count) in CANDIDATE_DELIMITERS.iter().zip(&counts) {
        if count > best_count {
            best_count = count;
            best = candidate;
        }
    }
    best
}
