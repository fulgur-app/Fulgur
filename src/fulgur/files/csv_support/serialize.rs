use super::dialect::{CsvDialect, UTF8_BOM};

/// The header fields to write back to the document: the first `header_len`
/// cells, extended to the last non-empty cell so a header typed into a padded
/// column is never dropped.
///
/// ### Arguments
/// - `headers`: The padded column headers
/// - `header_len`: The header record's field count in the source document
///
/// ### Returns
/// - `&[String]`: The leading slice of `headers` that forms the header record
#[must_use]
pub fn header_record(headers: &[String], header_len: usize) -> &[String] {
    let last_value_end = headers
        .iter()
        .rposition(|header| !header.is_empty())
        .map_or(0, |index| index + 1);
    &headers[..header_len.min(headers.len()).max(last_value_end)]
}

/// Serialize a [`CsvData`](super::CsvData) model back to CSV text.
///
/// ### Arguments
/// - `headers`: The column headers, written as the first record; pass a padded
///   header row through [`header_record`] first
/// - `rows`: The data rows
/// - `dialect`: The delimiter, BOM, line terminator, final newline, and
///   quoting style to write
///
/// ### Errors
/// Returns an `Err(String)` describing the failure if a record cannot be
/// written, the writer cannot be finalized, or the produced bytes are not valid
/// UTF-8. Callers must leave the source buffer untouched on error rather than
/// writing back a partial or empty result.
///
/// ### Returns
/// - `Ok(String)`: The serialized CSV text
/// - `Err(String)`: A description of the serialization failure
pub fn serialize_csv(
    headers: &[String],
    rows: &[Vec<String>],
    dialect: &CsvDialect,
) -> Result<String, String> {
    let terminator = if dialect.crlf {
        csv::Terminator::CRLF
    } else {
        csv::Terminator::Any(b'\n')
    };
    let quote_style = if dialect.quote_all {
        csv::QuoteStyle::Always
    } else {
        csv::QuoteStyle::Necessary
    };
    let mut output = Vec::new();
    if dialect.has_bom {
        output.extend_from_slice(UTF8_BOM.as_bytes());
    }
    let mut writer = csv::WriterBuilder::new()
        .delimiter(dialect.delimiter)
        .terminator(terminator)
        .quote_style(quote_style)
        .flexible(true)
        .from_writer(output);

    writer
        .write_record(headers)
        .map_err(|error| format!("failed to write CSV header record: {error}"))?;
    for row in rows {
        writer
            .write_record(row)
            .map_err(|error| format!("failed to write CSV data record: {error}"))?;
    }

    let bytes = writer
        .into_inner()
        .map_err(|error| format!("failed to finalize CSV writer: {error}"))?;
    let mut text = String::from_utf8(bytes)
        .map_err(|error| format!("CSV output is not valid UTF-8: {error}"))?;
    if !dialect.trailing_newline && text.ends_with(dialect.line_terminator()) {
        text.truncate(text.len() - dialect.line_terminator().len());
    }
    Ok(text)
}
