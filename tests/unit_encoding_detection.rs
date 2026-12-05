//! Unit tests for encoding detection
//!
//! These tests verify the `detect_encoding_and_decode()` function works correctly
//! for various character encodings and edge cases.

use fulgur::fulgur::files::file_operations::detect_encoding_and_decode;
use fulgur::fulgur::files::line_ending::LineEnding;
use std::fmt::Write;

#[test]
fn test_detect_encoding_utf8() {
    let content = "Hello, World! 你好世界";
    let result = detect_encoding_and_decode(content.as_bytes().to_vec());
    assert_eq!(result.encoding, "UTF-8", "Should detect UTF-8 encoding");
    assert_eq!(
        result.content, content,
        "Decoded content should match original"
    );
}

#[test]
fn test_detect_encoding_ascii() {
    let content = "Hello, World!";
    let result = detect_encoding_and_decode(content.as_bytes().to_vec());
    assert_eq!(
        result.encoding, "UTF-8",
        "ASCII should be detected as UTF-8"
    );
    assert_eq!(
        result.content, content,
        "Decoded content should match original"
    );
}

#[test]
fn test_detect_encoding_with_bom() {
    let bom = vec![0xEF, 0xBB, 0xBF];
    let content = "Hello, World!";
    let mut bytes = bom;
    bytes.extend_from_slice(content.as_bytes());
    let result = detect_encoding_and_decode(bytes);
    assert_eq!(result.encoding, "UTF-8", "Should detect UTF-8 with BOM");
    assert!(
        result.content.contains("Hello, World!"),
        "Decoded content should contain the text"
    );
}

#[test]
fn test_detect_encoding_latin1() {
    let bytes = vec![
        0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x20, // "Hello "
        0xE9, 0xE8, 0xE0, // "éèà" in Latin-1
    ];
    let result = detect_encoding_and_decode(bytes);
    assert!(
        !result.encoding.is_empty(),
        "Should detect some encoding for Latin-1"
    );
    assert!(!result.content.is_empty(), "Should decode to some content");
}

#[test]
fn test_detect_encoding_empty_file() {
    let bytes: Vec<u8> = Vec::new();
    let result = detect_encoding_and_decode(bytes);
    assert_eq!(
        result.encoding, "UTF-8",
        "Empty file should default to UTF-8"
    );
    assert_eq!(
        result.content, "",
        "Empty file should decode to empty string"
    );
}

#[test]
fn test_detect_encoding_binary_like_data() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"Text start ");
    bytes.extend_from_slice(&[0xFF, 0xFE, 0xFD]); // Invalid UTF-8 bytes
    bytes.extend_from_slice(b" text end");
    let result = detect_encoding_and_decode(bytes);
    assert!(
        !result.encoding.is_empty(),
        "Should detect some encoding for mixed data"
    );
    assert!(
        result.content.contains("Text start") || result.content.contains("text end"),
        "Should decode at least some valid parts"
    );
}

#[test]
fn test_detect_encoding_with_various_newlines() {
    let unix_content = "Line1\nLine2\nLine3";
    let windows_content = "Line1\r\nLine2\r\nLine3";
    let mac_content = "Line1\rLine2\rLine3";
    for (content, buffer, line_ending, name) in [
        (unix_content, unix_content, LineEnding::Lf, "Unix"),
        (windows_content, unix_content, LineEnding::Crlf, "Windows"),
        (mac_content, mac_content, LineEnding::Lf, "Mac"),
    ] {
        let result = detect_encoding_and_decode(content.as_bytes().to_vec());
        assert_eq!(result.encoding, "UTF-8", "{name} newlines should be UTF-8");
        assert_eq!(
            result.content, buffer,
            "{name} newlines should decode to buffer form"
        );
        assert_eq!(result.line_ending, line_ending, "{name} line-ending style");
    }
}

#[test]
fn test_detect_encoding_large_file() {
    let mut content = String::new();
    for i in 0..1000 {
        let _ = writeln!(content, "Line {i} with some content");
    }
    let result = detect_encoding_and_decode(content.as_bytes().to_vec());
    assert_eq!(
        result.encoding, "UTF-8",
        "Large file should be detected as UTF-8"
    );
    assert_eq!(
        result.content, content,
        "Large file should decode correctly"
    );
}

#[test]
fn test_detect_encoding_unicode_emoji() {
    let content = "Hello 👋 World 🌍 Rust 🦀";
    let result = detect_encoding_and_decode(content.as_bytes().to_vec());
    assert_eq!(
        result.encoding, "UTF-8",
        "Emoji should be detected as UTF-8"
    );
    assert_eq!(result.content, content, "Emoji should decode correctly");
}

#[test]
fn test_detect_encoding_roundtrip() {
    let original_content = "Test content with Unicode: 你好, مرحبا, Здравствуй";
    let first = detect_encoding_and_decode(original_content.as_bytes().to_vec());
    let second = detect_encoding_and_decode(first.content.as_bytes().to_vec());
    assert_eq!(first.encoding, second.encoding, "Encoding should be stable");
    assert_eq!(first.content, second.content, "Content should be stable");
    assert_eq!(second.content, original_content, "Should match original");
}
