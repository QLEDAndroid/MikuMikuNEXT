//! Bounds-checked binary reader shared by every legacy format parser.
//!
//! `SafeReader` never panics on malformed input: every read is range-checked
//! and every length-prefixed count is validated against a [`Limits`] budget.

use crate::encoding::{decode_shift_jis_fixed, decode_utf16le, decode_utf8};
use crate::error::{FormatError, FormatResult};

/// Text encodings used by legacy MMD formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    /// UTF-16LE, used by PMX.
    Utf16Le,
    /// UTF-8, used by PMX 2.0+ files exported by newer tools.
    Utf8,
    /// Shift-JIS, used by PMD, VMD, VPD, and PMM.
    ShiftJis,
}

/// Resource ceilings applied while parsing untrusted input.
///
/// Defaults are generous enough for real MMD assets but stop decompression- and
/// allocation-style attacks before they can exhaust memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub max_file_bytes: usize,
    pub max_vertices: usize,
    pub max_indices: usize,
    pub max_bones: usize,
    pub max_morphs: usize,
    pub max_materials: usize,
    pub max_textures: usize,
    pub max_rigid_bodies: usize,
    pub max_joints: usize,
    pub max_keyframes: usize,
    pub max_string_bytes: usize,
    pub max_ik_links: usize,
    pub max_morph_offsets: usize,
    pub max_display_frames: usize,
    pub max_display_items: usize,
    pub max_soft_bodies: usize,
    pub max_anchors: usize,
    pub max_pins: usize,
    pub max_models: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 512 * 1024 * 1024,
            max_vertices: 2_000_000,
            max_indices: 6_000_000,
            max_bones: 16_384,
            max_morphs: 16_384,
            max_materials: 8_192,
            max_textures: 8_192,
            max_rigid_bodies: 16_384,
            max_joints: 16_384,
            max_keyframes: 2_000_000,
            max_string_bytes: 1024 * 1024,
            max_ik_links: 256,
            max_morph_offsets: 2_000_000,
            max_display_frames: 16_384,
            max_display_items: 16_384,
            max_soft_bodies: 4_096,
            max_anchors: 65_536,
            max_pins: 65_536,
            max_models: 256,
        }
    }
}

/// Sequential reader over an in-memory byte slice.
#[derive(Debug, Clone)]
pub struct SafeReader<'a> {
    buf: &'a [u8],
    pos: usize,
    limits: Limits,
}

impl<'a> SafeReader<'a> {
    /// Creates a reader, rejecting files larger than the configured budget.
    pub fn new(buf: &'a [u8], limits: &Limits) -> FormatResult<Self> {
        if buf.len() > limits.max_file_bytes {
            return Err(FormatError::CountLimitExceeded {
                what: "file bytes",
                count: buf.len() as u64,
                max: limits.max_file_bytes,
            });
        }
        Ok(Self {
            buf,
            pos: 0,
            limits: limits.clone(),
        })
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    pub fn is_eof(&self) -> bool {
        self.pos >= self.buf.len()
    }

    /// Caps a pre-allocation hint by the bytes left, since every element is at
    /// least one byte. Prevents hostile counts from reserving huge buffers.
    pub fn bounded_capacity(&self, count: usize) -> usize {
        count.min(self.remaining())
    }

    /// Fails fast when a length-prefixed block cannot fit in the remaining bytes.
    pub fn ensure_remaining(&self, len: usize, what: &'static str) -> FormatResult<()> {
        if len > self.remaining() {
            return Err(FormatError::UnexpectedEof(what));
        }
        Ok(())
    }

    /// Fails fast when `count` fixed-size elements cannot fit, before allocating.
    pub fn ensure_elements(
        &self,
        count: usize,
        element_size: usize,
        what: &'static str,
    ) -> FormatResult<()> {
        let needed = count
            .checked_mul(element_size)
            .ok_or(FormatError::SizeOverflow(what))?;
        self.ensure_remaining(needed, what)
    }

    pub fn read_bytes(&mut self, len: usize, what: &'static str) -> FormatResult<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(FormatError::SizeOverflow(what))?;
        if end > self.buf.len() {
            return Err(FormatError::UnexpectedEof(what));
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub fn skip(&mut self, len: usize, what: &'static str) -> FormatResult<()> {
        self.read_bytes(len, what).map(|_| ())
    }

    pub fn read_array<const N: usize>(&mut self, what: &'static str) -> FormatResult<[u8; N]> {
        let bytes = self.read_bytes(N, what)?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    pub fn read_u8(&mut self, what: &'static str) -> FormatResult<u8> {
        Ok(self.read_bytes(1, what)?[0])
    }

    pub fn read_i8(&mut self, what: &'static str) -> FormatResult<i8> {
        Ok(self.read_u8(what)? as i8)
    }

    pub fn read_u16(&mut self, what: &'static str) -> FormatResult<u16> {
        Ok(u16::from_le_bytes(self.read_array::<2>(what)?))
    }

    pub fn read_i16(&mut self, what: &'static str) -> FormatResult<i16> {
        Ok(i16::from_le_bytes(self.read_array::<2>(what)?))
    }

    pub fn read_u32(&mut self, what: &'static str) -> FormatResult<u32> {
        Ok(u32::from_le_bytes(self.read_array::<4>(what)?))
    }

    pub fn read_i32(&mut self, what: &'static str) -> FormatResult<i32> {
        Ok(i32::from_le_bytes(self.read_array::<4>(what)?))
    }

    pub fn read_f32(&mut self, what: &'static str) -> FormatResult<f32> {
        Ok(f32::from_le_bytes(self.read_array::<4>(what)?))
    }

    pub fn read_vec2(&mut self, what: &'static str) -> FormatResult<[f32; 2]> {
        Ok([self.read_f32(what)?, self.read_f32(what)?])
    }

    pub fn read_vec3(&mut self, what: &'static str) -> FormatResult<[f32; 3]> {
        Ok([
            self.read_f32(what)?,
            self.read_f32(what)?,
            self.read_f32(what)?,
        ])
    }

    pub fn read_vec4(&mut self, what: &'static str) -> FormatResult<[f32; 4]> {
        Ok([
            self.read_f32(what)?,
            self.read_f32(what)?,
            self.read_f32(what)?,
            self.read_f32(what)?,
        ])
    }

    /// Reads a signed 32-bit element count and enforces `max`.
    pub fn read_count(&mut self, max: usize, what: &'static str) -> FormatResult<usize> {
        let raw = self.read_i32(what)?;
        if raw < 0 {
            return Err(FormatError::InvalidValue {
                context: what,
                value: i64::from(raw),
            });
        }
        let count = raw as usize;
        if count > max {
            return Err(FormatError::CountLimitExceeded {
                what,
                count: count as u64,
                max,
            });
        }
        Ok(count)
    }

    /// Reads an `i32`-length-prefixed string in the given PMX encoding.
    pub fn read_pmx_text(
        &mut self,
        encoding: TextEncoding,
        max_bytes: usize,
        what: &'static str,
    ) -> FormatResult<String> {
        let len_i32 = self.read_i32(what)?;
        let len = usize::try_from(len_i32).map_err(|_| FormatError::InvalidValue {
            context: what,
            value: i64::from(len_i32),
        })?;
        if len > max_bytes {
            return Err(FormatError::CountLimitExceeded {
                what,
                count: len as u64,
                max: max_bytes,
            });
        }
        let bytes = self.read_bytes(len, what)?;
        match encoding {
            TextEncoding::Utf16Le => decode_utf16le(bytes, what),
            TextEncoding::Utf8 => decode_utf8(bytes, what),
            TextEncoding::ShiftJis => Ok(crate::encoding::decode_shift_jis(bytes)),
        }
    }

    /// Reads a fixed-width Shift-JIS field, stopping at the first NUL.
    pub fn read_fixed_sjis(&mut self, len: usize, what: &'static str) -> FormatResult<String> {
        let bytes = self.read_bytes(len, what)?;
        Ok(decode_shift_jis_fixed(bytes))
    }

    /// Reads an unsigned PMX vertex index (`u8`/`u16`/`u32`, no sentinel).
    pub fn read_pmx_vertex_index(&mut self, size: u8, what: &'static str) -> FormatResult<u32> {
        match size {
            1 => Ok(u32::from(self.read_u8(what)?)),
            2 => Ok(u32::from(self.read_u16(what)?)),
            4 => {
                let raw = self.read_i32(what)?;
                u32::try_from(raw).map_err(|_| FormatError::InvalidValue {
                    context: what,
                    value: i64::from(raw),
                })
            }
            other => Err(FormatError::InvalidIndexSize(other)),
        }
    }

    /// Reads a signed PMX reference index where `-1` means "none".
    pub fn read_pmx_signed_index(
        &mut self,
        size: u8,
        what: &'static str,
    ) -> FormatResult<Option<u32>> {
        let raw: i32 = match size {
            1 => i32::from(self.read_i8(what)?),
            2 => i32::from(self.read_i16(what)?),
            4 => self.read_i32(what)?,
            other => return Err(FormatError::InvalidIndexSize(other)),
        };
        if raw < 0 {
            Ok(None)
        } else {
            Ok(Some(raw as u32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_reader_rejects_eof_and_limits() {
        let limits = Limits::default();
        let mut reader = SafeReader::new(&[1, 2, 3], &limits).unwrap();
        assert_eq!(reader.read_u16("head").unwrap(), 0x0201);
        assert_eq!(
            reader.read_u32("tail"),
            Err(FormatError::UnexpectedEof("tail"))
        );

        let too_small = Limits {
            max_file_bytes: 1,
            ..Limits::default()
        };
        assert!(matches!(
            SafeReader::new(&[1, 2], &too_small),
            Err(FormatError::CountLimitExceeded { .. })
        ));

        let mut reader = SafeReader::new(&[0xFF, 0xFF, 0xFF, 0xFF], &limits).unwrap();
        assert!(matches!(
            reader.read_count(4, "items"),
            Err(FormatError::InvalidValue { .. })
        ));
    }

    #[test]
    fn safe_reader_decodes_sjis_and_utf16le() {
        let limits = Limits::default();
        // Fixed-width Shift-JIS: bytes for "miku-like" katakana + NUL padding.
        let mut fixed = [0u8; 8];
        fixed[..4].copy_from_slice(&[0x83, 0x48, 0x83, 0x7E]);
        let mut reader = SafeReader::new(&fixed, &limits).unwrap();
        let decoded = reader.read_fixed_sjis(8, "name").unwrap();
        assert_eq!(decoded.chars().count(), 2);

        // PMX UTF-16LE string with an i32 byte-length prefix ("AB").
        let pmx = [0x04, 0x00, 0x00, 0x00, 0x41, 0x00, 0x42, 0x00];
        let mut reader = SafeReader::new(&pmx, &limits).unwrap();
        let text = reader
            .read_pmx_text(TextEncoding::Utf16Le, 64, "name")
            .unwrap();
        assert_eq!(text, "AB");
    }

    #[test]
    fn pmx_signed_index_treats_negative_as_none() {
        let limits = Limits::default();
        let mut reader = SafeReader::new(&[0xFF, 0xFF, 0x00, 0x00], &limits).unwrap();
        assert_eq!(reader.read_pmx_signed_index(2, "ref").unwrap(), None);
        let mut reader = SafeReader::new(&[0x02, 0x00], &limits).unwrap();
        assert_eq!(reader.read_pmx_signed_index(2, "ref").unwrap(), Some(2));
        let mut reader = SafeReader::new(&[0x05], &limits).unwrap();
        assert_eq!(reader.read_pmx_vertex_index(1, "v").unwrap(), 5);
    }
}
