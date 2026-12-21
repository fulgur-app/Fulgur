use super::CsvData;
use super::dialect::{CsvDialect, UTF8_BOM};

/// The outcome of parsing CSV text: the table model, the dialect needed to
/// write it back unchanged, and the number of records that were dropped
/// because they could not be parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CsvParseOutcome {
    pub data: CsvData,
    pub dialect: CsvDialect,
    pub dropped_records: usize,
}

/// Parse CSV text into a [`CsvData`] model.
///
/// ### Arguments
/// - `text`: The CSV document text
/// - `delimiter`: The field delimiter byte
///
/// ### Returns
/// - `CsvParseOutcome`: The parsed headers and rows, the document's dialect,
///   and the count of records that failed to parse. Empty input yields empty
///   headers and no rows.
pub fn parse_csv(text: &str, delimiter: u8) -> CsvParseOutcome {
    let dialect = CsvDialect::detect(text, delimiter);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(text.strip_prefix(UTF8_BOM).unwrap_or(text).as_bytes());

    let mut records: Vec<Vec<String>> = Vec::new();
    let mut dropped_records = 0usize;
    for result in reader.records() {
        match result {
            Ok(record) => records.push(record.iter().map(str::to_string).collect()),
            Err(error) => {
                dropped_records += 1;
                log::warn!("Failed to parse CSV record: {error}");
            }
        }
    }

    if records.is_empty() {
        return CsvParseOutcome {
            data: CsvData::default(),
            dialect,
            dropped_records,
        };
    }

    let width = records.iter().map(Vec::len).max().unwrap_or(0);
    let mut headers = records.remove(0);
    let header_len = headers.len();
    headers.resize(width, String::new());
    CsvParseOutcome {
        data: CsvData {
            headers,
            header_len,
            rows: records,
        },
        dialect,
        dropped_records,
    }
}
