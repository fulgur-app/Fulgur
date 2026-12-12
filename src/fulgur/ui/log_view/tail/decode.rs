//! Encoding-aware decoding of tailed bytes, holding back a split character.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

/// Resolve the encoding a log tab is tailed in from the tab's encoding label.
///
/// ### Arguments
/// - `label`: The tab's encoding label, as detected when the file was opened
///
/// ### Returns
/// - `Some(&'static Encoding)`: The encoding to decode the tailed bytes with
/// - `None`: The label is unknown or names an encoding that cannot be tailed
pub(in crate::fulgur::ui::log_view) fn tail_encoding(label: &str) -> Option<&'static Encoding> {
    let encoding = Encoding::for_label(label.as_bytes())?;
    let tailable = encoding == UTF_8
        || encoding == UTF_16LE
        || encoding == UTF_16BE
        || encoding.is_single_byte();
    tailable.then_some(encoding)
}

/// Return the length of an incomplete UTF-8 sequence at the end of a buffer.
///
/// ### Arguments
/// - `bytes`: The raw bytes read from the file
///
/// ### Returns
/// - `usize`: The number of trailing bytes (at most 3) that start a character
///   whose remaining bytes have not been read yet, or `0`
fn incomplete_utf8_suffix_len(bytes: &[u8]) -> usize {
    let Some(last) = bytes.utf8_chunks().last() else {
        return 0;
    };
    let tail = last.invalid();
    match std::str::from_utf8(tail) {
        Err(error) if error.error_len().is_none() => tail.len(),
        _ => 0,
    }
}

/// Return the length of an incomplete UTF-16 character at the end of a buffer.
///
/// ### Arguments
/// - `bytes`: The raw bytes read from the file, starting on a code unit boundary
/// - `big_endian`: Whether the code units are big-endian
///
/// ### Returns
/// - `usize`: The number of trailing bytes that do not complete a character
///   (the lone byte of a split code unit, plus a high surrogate still waiting
///   for its low half), or `0`
fn incomplete_utf16_suffix_len(bytes: &[u8], big_endian: bool) -> usize {
    let split_unit_len = bytes.len() % 2;
    let Some(last_unit) = bytes[..bytes.len() - split_unit_len].last_chunk::<2>() else {
        return split_unit_len;
    };
    let last_unit = if big_endian {
        u16::from_be_bytes(*last_unit)
    } else {
        u16::from_le_bytes(*last_unit)
    };
    let pending_high_surrogate = (0xD800..=0xDBFF).contains(&last_unit);
    split_unit_len + if pending_high_surrogate { 2 } else { 0 }
}

/// Decode log bytes in the tab's encoding, holding back an incomplete
/// trailing character so the next read completes it.
///
/// ### Arguments
/// - `bytes`: The raw bytes read from the file
/// - `encoding`: The encoding to decode with, as returned by `tail_encoding`
/// - `at_file_start`: Whether `bytes` starts at offset 0, where a UTF-16 byte
///   order mark is skipped, as the editor does when it opens the file
///
/// ### Returns
/// - `(String, u64)`: The decoded text and the number of bytes it consumed
pub(super) fn decode_log_bytes(
    bytes: &[u8],
    encoding: &'static Encoding,
    at_file_start: bool,
) -> (String, u64) {
    if encoding == UTF_8 {
        let consumed = bytes.len() - incomplete_utf8_suffix_len(bytes);
        return (
            String::from_utf8_lossy(&bytes[..consumed]).into_owned(),
            consumed as u64,
        );
    }
    let is_utf16 = encoding == UTF_16LE || encoding == UTF_16BE;
    let bom_len = match Encoding::for_bom(bytes) {
        Some((bom_encoding, bom_len)) if is_utf16 && at_file_start && bom_encoding == encoding => {
            bom_len
        }
        _ => 0,
    };
    let held_back = if is_utf16 {
        incomplete_utf16_suffix_len(&bytes[bom_len..], encoding == UTF_16BE)
    } else {
        0
    };
    let consumed = bytes.len() - held_back;
    let (text, _) = encoding.decode_without_bom_handling(&bytes[bom_len..consumed]);
    (text.into_owned(), consumed as u64)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{utf16_bytes, utf16le_with_bom};
    use super::{decode_log_bytes, tail_encoding};
    use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

    #[test]
    fn test_tail_encoding_accepts_encodings_with_detectable_character_boundaries() {
        assert_eq!(tail_encoding("UTF-8"), Some(UTF_8));
        assert_eq!(tail_encoding("UTF-16LE"), Some(UTF_16LE));
        assert_eq!(tail_encoding("UTF-16BE"), Some(UTF_16BE));
        assert_eq!(tail_encoding("windows-1252"), Some(WINDOWS_1252));
        assert!(tail_encoding("ISO-8859-2").is_some());
        assert!(tail_encoding("KOI8-R").is_some());
    }

    #[test]
    fn test_tail_encoding_refuses_multibyte_legacy_and_unknown_encodings() {
        for label in [
            "Shift_JIS",
            "GBK",
            "gb18030",
            "Big5",
            "EUC-JP",
            "EUC-KR",
            "ISO-2022-JP",
        ] {
            assert_eq!(tail_encoding(label), None, "{label} must not be tailed");
        }
        assert_eq!(tail_encoding("not-an-encoding"), None);
    }

    #[test]
    fn test_decode_utf16_skips_the_bom_only_at_file_start() {
        let bytes = utf16le_with_bom("caf\u{e9}\n");
        let (decoded, consumed) = decode_log_bytes(&bytes, UTF_16LE, true);
        assert_eq!(decoded, "caf\u{e9}\n");
        assert_eq!(consumed, bytes.len() as u64);

        let (decoded, _) = decode_log_bytes(&bytes, UTF_16LE, false);
        assert_eq!(
            decoded, "\u{feff}caf\u{e9}\n",
            "past the file start, FF FE is text"
        );

        let (decoded, consumed) = decode_log_bytes(&[0xFF], UTF_16LE, true);
        assert_eq!(decoded, "");
        assert_eq!(consumed, 0, "half a BOM waits for its second byte");
    }

    #[test]
    fn test_decode_utf16_holds_back_every_split_of_a_character() {
        for big_endian in [false, true] {
            let encoding = if big_endian { UTF_16BE } else { UTF_16LE };
            for character in ["\u{e9}", "\u{1f600}"] {
                let head = utf16_bytes("before ", big_endian);
                let text = utf16_bytes(&format!("before {character}\n"), big_endian);
                let char_len = character.encode_utf16().count() * 2;
                for split in 1..char_len {
                    let (decoded, consumed) =
                        decode_log_bytes(&text[..head.len() + split], encoding, false);
                    assert_eq!(decoded, "before ", "split {split} of {character:?}");
                    assert_eq!(
                        consumed,
                        head.len() as u64,
                        "split {split} of {character:?}"
                    );
                }
                let (decoded, consumed) = decode_log_bytes(&text, encoding, false);
                assert_eq!(decoded, format!("before {character}\n"));
                assert_eq!(consumed, text.len() as u64);
            }
        }
    }

    #[test]
    fn test_decode_single_byte_encoding_consumes_every_byte() {
        let (decoded, consumed) = decode_log_bytes(b"caf\xe9 \x80\n", WINDOWS_1252, true);
        assert_eq!(decoded, "caf\u{e9} \u{20ac}\n");
        assert_eq!(consumed, 7);
    }

    #[test]
    fn test_decode_holds_back_every_split_of_multibyte_characters() {
        for character in ["\u{e9}", "\u{20ac}", "\u{1f600}"] {
            let bytes = character.as_bytes();
            let text = format!("before {character} after\n");
            let text_bytes = text.as_bytes();
            let char_start = text.find(character).expect("character present");
            for split in 1..bytes.len() {
                let (head, consumed) =
                    decode_log_bytes(&text_bytes[..char_start + split], UTF_8, false);
                assert_eq!(head, "before ", "split {split} of {character}");
                assert_eq!(consumed, char_start as u64, "split {split} of {character}");
                let (rest, rest_consumed) =
                    decode_log_bytes(&text_bytes[char_start..], UTF_8, false);
                assert_eq!(rest, format!("{character} after\n"));
                assert_eq!(rest_consumed, (text_bytes.len() - char_start) as u64);
            }
        }
    }

    #[test]
    fn test_decode_consumes_complete_text_fully() {
        let text = "caf\u{e9} \u{20ac} \u{1f600}\n";
        let (decoded, consumed) = decode_log_bytes(text.as_bytes(), UTF_8, false);
        assert_eq!(decoded, text);
        assert_eq!(consumed, text.len() as u64);
        assert_eq!(decode_log_bytes(b"", UTF_8, false), (String::new(), 0));
    }

    #[test]
    fn test_decode_replaces_invalid_bytes_without_holding_them() {
        let (decoded, consumed) = decode_log_bytes(b"ok\xff", UTF_8, false);
        assert_eq!(decoded, "ok\u{fffd}");
        assert_eq!(consumed, 3);

        let (decoded, consumed) = decode_log_bytes(b"\xe2Ab", UTF_8, false);
        assert_eq!(decoded, "\u{fffd}Ab");
        assert_eq!(consumed, 3);

        // A truncated sequence that is already ill-formed (lone surrogate) is
        // replaced immediately rather than waiting for more bytes.
        let (decoded, consumed) = decode_log_bytes(b"x\xed\xa0", UTF_8, false);
        assert_eq!(decoded, "x\u{fffd}\u{fffd}");
        assert_eq!(consumed, 3);
    }
}
