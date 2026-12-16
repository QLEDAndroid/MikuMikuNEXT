//! Bounds-checked binary writer shared by legacy format writers.

use crate::error::{FormatError, FormatResult};
use encoding_rs::SHIFT_JIS;

/// Small growable writer used for MMD binary formats.
#[derive(Debug, Default)]
pub struct SafeWriter {
    buf: Vec<u8>,
}

impl SafeWriter {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn write_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub fn write_i8(&mut self, value: i8) {
        self.buf.push(value as u8);
    }

    pub fn write_u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_i16(&mut self, value: i16) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_f32(&mut self, value: f32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_vec2(&mut self, values: [f32; 2]) {
        for value in values {
            self.write_f32(value);
        }
    }

    pub fn write_vec3(&mut self, values: [f32; 3]) {
        for value in values {
            self.write_f32(value);
        }
    }

    pub fn write_vec4(&mut self, values: [f32; 4]) {
        for value in values {
            self.write_f32(value);
        }
    }

    /// Writes a fixed-width, NUL-padded Shift-JIS field.
    ///
    /// Rejects text that is not representable or does not fit instead of
    /// silently truncating it.
    pub fn write_fixed_sjis(
        &mut self,
        text: &str,
        width: usize,
        what: &'static str,
    ) -> FormatResult<()> {
        if text.contains('\0') {
            return Err(FormatError::UnencodableText(what));
        }
        let (encoded, _, had_errors) = SHIFT_JIS.encode(text);
        if had_errors {
            return Err(FormatError::UnencodableText(what));
        }
        if encoded.len() > width {
            return Err(FormatError::TextTooLong {
                what,
                bytes: encoded.len(),
                max: width,
            });
        }
        self.buf.extend_from_slice(&encoded);
        self.buf.resize(self.buf.len() + (width - encoded.len()), 0);
        Ok(())
    }

    /// Writes a fixed-width block, rejecting values that do not fit.
    pub fn write_fixed_bytes(
        &mut self,
        bytes: &[u8],
        width: usize,
        what: &'static str,
    ) -> FormatResult<()> {
        if bytes.len() > width {
            return Err(FormatError::TextTooLong {
                what,
                bytes: bytes.len(),
                max: width,
            });
        }
        self.buf.extend_from_slice(bytes);
        self.buf.resize(self.buf.len() + (width - bytes.len()), 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_sjis_pads_and_rejects_overflow() {
        let mut writer = SafeWriter::new();
        writer.write_fixed_sjis("abc", 5, "name").unwrap();
        assert_eq!(writer.into_bytes(), b"abc\0\0");

        let mut writer = SafeWriter::new();
        assert!(matches!(
            writer.write_fixed_sjis("abcdef", 5, "name"),
            Err(FormatError::TextTooLong { .. })
        ));
    }

    #[test]
    fn primitives_are_little_endian() {
        let mut writer = SafeWriter::new();
        writer.write_u16(0x0201);
        writer.write_u32(0x0403_0201);
        writer.write_f32(1.0);
        assert_eq!(writer.into_bytes(), [1, 2, 1, 2, 3, 4, 0, 0, 128, 63]);
    }
}
