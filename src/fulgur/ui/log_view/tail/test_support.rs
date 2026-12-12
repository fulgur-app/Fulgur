//! UTF-16 encoding helpers shared by the decode and read tests.

/// Encode text as UTF-16 code units, independently of the code under test.
///
/// ### Arguments
/// - `text`: The text to encode
/// - `big_endian`: Whether to write big-endian code units
///
/// ### Returns
/// - `Vec<u8>`: The encoded code units, without a byte order mark
pub(super) fn utf16_bytes(text: &str, big_endian: bool) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|unit| {
            if big_endian {
                unit.to_be_bytes()
            } else {
                unit.to_le_bytes()
            }
        })
        .collect()
}

/// Encode text as UTF-16LE preceded by a byte order mark.
///
/// ### Arguments
/// - `text`: The text to encode
///
/// ### Returns
/// - `Vec<u8>`: The BOM followed by the UTF-16LE code units
pub(super) fn utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(utf16_bytes(text, false));
    bytes
}
