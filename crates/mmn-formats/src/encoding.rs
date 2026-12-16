//! Text decoding helpers for MMD's mixed encodings.
//!
//! PMD/VMD/VPD/PMM store Shift-JIS strings. PMX stores UTF-16LE strings with
//! an explicit byte length. `encoding_rs` handles both without extra crates.

use crate::error::{FormatError, FormatResult};
use encoding_rs::SHIFT_JIS;

/// Decodes Shift-JIS bytes, replacing invalid sequences (MMD assets are not
/// guaranteed to be valid).
pub fn decode_shift_jis(bytes: &[u8]) -> String {
    let (text, _) = SHIFT_JIS.decode_without_bom_handling(bytes);
    text.into_owned()
}

/// Decodes a fixed-size Shift-JIS field, truncating at the first NUL byte.
///
/// Legacy files frequently contain garbage after the terminator; only bytes
/// before the first `0x00` are meaningful.
pub fn decode_shift_jis_fixed(bytes: &[u8]) -> String {
    decode_shift_jis(truncate_at_nul(bytes))
}

/// Decodes UTF-16LE bytes produced by a PMX length-prefixed string field.
pub fn decode_utf16le(bytes: &[u8], context: &'static str) -> FormatResult<String> {
    if !bytes.len().is_multiple_of(2) {
        return Err(FormatError::InvalidUtf16(context));
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16(&units).map_err(|_| FormatError::InvalidUtf16(context))
}

/// Decodes UTF-8 bytes, rejecting invalid sequences.
pub fn decode_utf8(bytes: &[u8], context: &'static str) -> FormatResult<String> {
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| FormatError::InvalidUtf8(context))
}

/// Decodes a fixed-size UTF-16LE field, truncating at the first NUL code unit.
pub fn decode_utf16le_fixed(bytes: &[u8], context: &'static str) -> FormatResult<String> {
    if !bytes.len().is_multiple_of(2) {
        return Err(FormatError::InvalidUtf16(context));
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let end = pairs
        .iter()
        .position(|pair| *pair == [0, 0])
        .map(|index| index * 2)
        .unwrap_or(bytes.len());
    decode_utf16le(&bytes[..end], context)
}

fn truncate_at_nul(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&byte| byte == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_shift_jis_names() {
        // Shift-JIS bytes [0x83,0x48,0x89,0xB9,0x83,0x7E,0x83,0x4E]
        // decode to U+30A9 U+97F3 U+30DF U+30AF.
        let bytes = [0x83, 0x48, 0x89, 0xB9, 0x83, 0x7E, 0x83, 0x4E];
        let expected = "\u{30A9}\u{97F3}\u{30DF}\u{30AF}";
        assert_eq!(decode_shift_jis(&bytes), expected);
        let padded = [bytes.as_slice(), &[0, 0xAA]].concat();
        assert_eq!(decode_shift_jis_fixed(&padded), expected);
    }

    #[test]
    fn decodes_utf16le_and_rejects_odd_lengths() {
        let bytes = [0x1D, 0x30, 0x4A, 0x30];
        assert_eq!(decode_utf16le(&bytes, "name").unwrap(), "\u{301D}\u{304A}");
        assert_eq!(
            decode_utf16le(&bytes[..3], "name"),
            Err(FormatError::InvalidUtf16("name"))
        );
    }

    #[test]
    fn fixed_utf16_stops_at_nul_code_unit() {
        let bytes = [0x41, 0x00, 0x42, 0x00, 0x00, 0x00, 0x43, 0x00];
        assert_eq!(decode_utf16le_fixed(&bytes, "label").unwrap(), "AB");
    }

    #[test]
    fn utf8_is_strict() {
        assert_eq!(decode_utf8(b"ok", "text").unwrap(), "ok");
        assert_eq!(
            decode_utf8(&[0xFF], "text"),
            Err(FormatError::InvalidUtf8("text"))
        );
    }
}
