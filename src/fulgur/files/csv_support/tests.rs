use super::{
    CsvDialect, CsvParseOutcome, detect_delimiter, header_record, parse_csv, serialize_csv,
};

#[test]
fn test_detect_delimiter_comma() {
    assert_eq!(detect_delimiter("a,b,c\n1,2,3\n"), b',');
}

#[test]
fn test_detect_delimiter_semicolon() {
    assert_eq!(detect_delimiter("a;b;c\n1;2;3\n"), b';');
}

#[test]
fn test_detect_delimiter_tab() {
    assert_eq!(detect_delimiter("a\tb\tc\n1\t2\t3\n"), b'\t');
}

#[test]
fn test_detect_delimiter_defaults_to_comma_when_none() {
    assert_eq!(detect_delimiter("single_column\nvalue\n"), b',');
}

#[test]
fn test_detect_delimiter_skips_blank_leading_lines() {
    assert_eq!(detect_delimiter("\n\na;b;c\n"), b';');
}

#[test]
fn test_detect_delimiter_ignores_quoted_text() {
    let cases = [
        ("\"a, b, c\";x\n1;2\n", b';'),
        ("\u{feff}\"a, b, c\";x\n1;2\n", b';'),
        ("\"say \"\"a, b, c\"\" twice\";x\n1;2\n", b';'),
        ("\"a, b,\nc, d\";x\r\n1;2\r\n", b';'),
        ("x\t\"a;b;c\"\n1\t2\n", b'\t'),
        ("\"a;b;c\"\n1\n", b','),
    ];
    for (text, expected) in cases {
        assert_eq!(detect_delimiter(text), expected, "{text:?}");
    }
}

#[test]
fn test_detect_delimiter_keeps_counting_after_a_stray_quote() {
    assert_eq!(detect_delimiter("5\" pipe;size;price\n1,5;2;3\n"), b';');
}

#[test]
fn test_parse_simple() {
    let outcome = parse_csv("name,age\nAlice,30\nBob,25\n", b',');
    assert_eq!(outcome.dropped_records, 0);
    assert_eq!(outcome.data.headers, vec!["name", "age"]);
    assert_eq!(
        outcome.data.rows,
        vec![vec!["Alice", "30"], vec!["Bob", "25"]]
    );
}

#[test]
fn test_parse_empty() {
    assert_eq!(parse_csv("", b','), CsvParseOutcome::default());
}

#[test]
fn test_parse_keeps_short_rows_unpadded() {
    let outcome = parse_csv("a,b,c\n1,2\n3\n", b',');
    assert_eq!(outcome.data.headers, vec!["a", "b", "c"]);
    assert_eq!(outcome.data.rows, vec![vec!["1", "2"], vec!["3"]]);
}

#[test]
fn test_parse_extends_width_for_long_rows() {
    let outcome = parse_csv("a,b\n1,2,3\n", b',');
    assert_eq!(outcome.data.headers, vec!["a", "b", ""]);
    assert_eq!(outcome.data.header_len, 2);
    assert_eq!(outcome.data.rows, vec![vec!["1", "2", "3"]]);
}

#[test]
fn test_header_record_drops_padding_but_keeps_values() {
    let headers = vec!["a".to_string(), String::new(), String::new()];
    assert_eq!(header_record(&headers, 1), &headers[..1]);
    assert_eq!(header_record(&headers, 3), &headers[..]);

    let headers = vec!["a".to_string(), String::new(), "c".to_string()];
    assert_eq!(header_record(&headers, 1), &headers[..]);
}

#[test]
fn test_parse_does_not_count_ragged_rows_as_dropped() {
    // Ragged rows are recovered by padding, not dropped, so they must not
    // trip the lossy-parse guard that forces a fallback to text mode.
    let outcome = parse_csv("a,b,c\n1,2\n3\n", b',');
    assert_eq!(outcome.dropped_records, 0);
    assert_eq!(outcome.data.rows.len(), 2);
}

#[test]
fn test_roundtrip_simple() {
    let text = "name,age\nAlice,30\nBob,25\n";
    let outcome = parse_csv(text, b',');
    assert_eq!(
        serialize_csv(&outcome.data.headers, &outcome.data.rows, &outcome.dialect),
        Ok(text.to_string())
    );
}

#[test]
fn test_roundtrip_quoted_embedded_comma() {
    let text = "name,note\n\"Doe, John\",hello\n";
    let outcome = parse_csv(text, b',');
    assert_eq!(outcome.data.rows, vec![vec!["Doe, John", "hello"]]);
    assert_eq!(
        serialize_csv(&outcome.data.headers, &outcome.data.rows, &outcome.dialect),
        Ok(text.to_string())
    );
}

#[test]
fn test_roundtrip_embedded_newline() {
    let text = "name,note\nAlice,\"line1\nline2\"\n";
    let outcome = parse_csv(text, b',');
    assert_eq!(outcome.data.rows, vec![vec!["Alice", "line1\nline2"]]);
    assert_eq!(
        serialize_csv(&outcome.data.headers, &outcome.data.rows, &outcome.dialect),
        Ok(text.to_string())
    );
}

#[test]
fn test_roundtrip_semicolon() {
    let text = "a;b\n1;2\n";
    let outcome = parse_csv(text, b';');
    assert_eq!(
        serialize_csv(&outcome.data.headers, &outcome.data.rows, &outcome.dialect),
        Ok(text.to_string())
    );
}

#[test]
fn test_roundtrip_tab() {
    let text = "a\tb\n1\t2\n";
    let outcome = parse_csv(text, b'\t');
    assert_eq!(
        serialize_csv(&outcome.data.headers, &outcome.data.rows, &outcome.dialect),
        Ok(text.to_string())
    );
}

/// Parse `text`, then serialize the unchanged model with the detected dialect.
fn roundtrip(text: &str) -> Result<String, String> {
    let outcome = parse_csv(text, detect_delimiter(text));
    let headers = header_record(&outcome.data.headers, outcome.data.header_len);
    serialize_csv(headers, &outcome.data.rows, &outcome.dialect)
}

#[test]
fn test_detect_dialect_of_excel_utf8_export() {
    assert_eq!(
        CsvDialect::detect("\u{feff}a,b\r\n1,2\r\n", b','),
        CsvDialect {
            delimiter: b',',
            has_bom: true,
            crlf: true,
            trailing_newline: true,
            quote_all: false,
        }
    );
}

#[test]
fn test_detect_quote_all() {
    let detect = |text: &str| CsvDialect::detect(text, b',').quote_all;
    assert!(detect("\"a\",\"b\"\n\"1\",\"\"\n"));
    assert!(detect(
        "\u{feff}\"a\",\"b\"\r\n\r\n\"say \"\"hi\"\"\",\"x,\ny\"\r\n"
    ));
    assert!(detect("\"a\",\"b\""));
    assert!(!detect("\"a\",b\n"));
    assert!(!detect("\"a\",\"b\"\n\"1\",\n"));
    assert!(!detect("\"a\",\"b\"\n,\"2\"\n"));
    assert!(!detect("\"a\" ,\"b\"\n"));
    assert!(!detect("\"a\",\"b\n"));
    assert!(!detect(""));
    assert!(!detect("\n\n"));
}

#[test]
fn test_roundtrip_quote_all() {
    let text = "\"name\",\"note\"\n\"Alice\",\"\"\n\"Bob\",\"say \"\"hi\"\"\"\n";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_quote_all_edit_quotes_new_cells() {
    let outcome = parse_csv("\"a\";\"b\"\r\n\"1\";\"2\"\r\n", b';');
    let mut rows = outcome.data.rows;
    rows[0][1] = "3".to_string();
    rows.push(vec!["4".to_string(), String::new()]);
    assert_eq!(
        serialize_csv(&outcome.data.headers, &rows, &outcome.dialect),
        Ok("\"a\";\"b\"\r\n\"1\";\"3\"\r\n\"4\";\"\"\r\n".to_string())
    );
}

#[test]
fn test_roundtrip_mixed_quoting_stays_minimal() {
    let text = "\"a\",\"b\"\n1,\"x,y\"\n";
    assert_eq!(roundtrip(text), Ok("a,b\n1,\"x,y\"\n".to_string()));
}

#[test]
fn test_parse_strips_bom_from_first_header() {
    let outcome = parse_csv("\u{feff}name,age\nAlice,30\n", b',');
    assert_eq!(outcome.data.headers, vec!["name", "age"]);
}

#[test]
fn test_roundtrip_bom_and_crlf() {
    let text = "\u{feff}name,age\r\nAlice,30\r\nBob,25\r\n";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_roundtrip_crlf_keeps_embedded_newline() {
    let text = "name,note\r\nAlice,\"line1\nline2\"\r\n";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_roundtrip_short_rows_are_not_padded() {
    let text = "a,b\n1\n2,\n";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_roundtrip_short_header_is_not_padded() {
    let text = "a,b\n1,2,3\n";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_roundtrip_keeps_empty_trailing_header_field() {
    let text = "a,b,\n1,2,3\n";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_roundtrip_without_final_newline() {
    let text = "a,b\n1,2";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_roundtrip_crlf_without_final_newline() {
    let text = "a;b\r\n1;2";
    assert_eq!(roundtrip(text), Ok(text.to_string()));
}

#[test]
fn test_serialize_default_dialect_ends_with_line_feed() {
    let headers = vec!["a".to_string()];
    let rows = vec![vec!["1".to_string()]];
    assert_eq!(
        serialize_csv(&headers, &rows, &CsvDialect::default()),
        Ok("a\n1\n".to_string())
    );
}
