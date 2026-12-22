//! CSV parsing and serialization helpers backing the table view.
//!

mod dialect;
mod parse;
mod serialize;

#[cfg(test)]
mod tests;

pub use dialect::{CsvDialect, DEFAULT_DELIMITER, detect_delimiter};
pub use parse::{CsvParseOutcome, parse_csv};
pub use serialize::{header_record, serialize_csv};

/// A rectangular view of a CSV file: a header row plus data rows.
///
/// `headers` is padded with empty cells to the widest row so every column has
/// a header; `header_len` keeps the field count of the header record as found
/// in the document, so the padding is not written back (see [`header_record`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CsvData {
    pub headers: Vec<String>,
    pub header_len: usize,
    pub rows: Vec<Vec<String>>,
}
