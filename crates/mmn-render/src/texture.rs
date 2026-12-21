//! Texture decoding utilities supporting standard images (PNG/JPEG/TGA/BMP),
//! pure-Rust `.dds` (BC1–BC7 & uncompressed -> RGBA8), and animated `.gif` frames.

use std::io::Cursor;
use std::path::Path;

use bcndecode::{BcnDecoderFormat, BcnEncoding};
use ddsfile::{AlphaMode, D3DFormat, Dds, DxgiFormat};
use image::codecs::gif::GifDecoder;
use image::AnimationDecoder;
use thiserror::Error;

/// Decoded single-frame RGBA8 texture with alpha-presence metadata.
#[derive(Debug, Clone)]
pub struct DecodedTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub has_alpha: bool,
}

/// Decoded static or multi-frame animated texture.
#[derive(Debug, Clone)]
pub struct AnimatedTexture {
    pub frames: Vec<DecodedTexture>,
    pub durations_ms: Vec<u32>,
    pub total_duration_ms: u32,
}

impl AnimatedTexture {
    /// Wraps a single static frame.
    pub fn single(frame: DecodedTexture) -> Self {
        Self {
            frames: vec![frame],
            durations_ms: vec![0],
            total_duration_ms: 0,
        }
    }

    /// Returns whether any frame contains non-opaque alpha (`a < 255`).
    pub fn has_alpha(&self) -> bool {
        self.frames.iter().any(|f| f.has_alpha)
    }

    /// Returns the active frame index at `time_ms` (wrapping cleanly over total duration).
    pub fn frame_index_at(&self, time_ms: u64) -> usize {
        if self.frames.len() <= 1 || self.total_duration_ms == 0 {
            return 0;
        }
        let mut t = (time_ms % u64::from(self.total_duration_ms)) as u32;
        for (idx, &dur) in self.durations_ms.iter().enumerate() {
            if t < dur {
                return idx;
            }
            t = t.saturating_sub(dur);
        }
        self.frames.len() - 1
    }

    /// Returns the active frame at `time_ms`.
    pub fn frame_at(&self, time_ms: u64) -> &DecodedTexture {
        &self.frames[self.frame_index_at(time_ms)]
    }
}

#[derive(Debug, Error)]
pub enum TextureDecodeError {
    #[error("I/O error reading texture: {0}")]
    Io(#[from] std::io::Error),
    #[error("image decode error: {0}")]
    Image(#[from] image::ImageError),
    #[error("DDS parse error: {0}")]
    DdsParse(#[from] ddsfile::Error),
    #[error("BCn decode error: {0}")]
    BcnDecode(#[from] bcndecode::BcnDecodeError),
    #[error("unsupported DDS format: {0}")]
    UnsupportedDds(String),
    #[error("invalid texture dimensions: {0}x{1}")]
    InvalidDimensions(u32, u32),
    #[error("texture buffer too short: expected {expected} bytes, got {actual}")]
    TruncatedData { expected: usize, actual: usize },
    #[error("GIF contains no frames")]
    EmptyGif,
}

/// Returns true if any RGBA8 pixel in `rgba` has alpha `< 255`.
pub fn compute_has_alpha(rgba: &[u8]) -> bool {
    let (chunks, _) = rgba.as_chunks::<4>();
    chunks.iter().any(|p| p[3] < 255)
}

/// Loads and decodes a texture file from disk (supports PNG/JPEG/TGA/BMP/DDS/GIF).
pub fn load_texture_file(path: &Path) -> Result<AnimatedTexture, TextureDecodeError> {
    let bytes = std::fs::read(path)?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    decode_texture_bytes(&bytes, &ext)
}

/// Decodes texture bytes using the lowercase file extension hint (`dds`, `gif`, etc.).
pub fn decode_texture_bytes(
    bytes: &[u8],
    ext: &str,
) -> Result<AnimatedTexture, TextureDecodeError> {
    match ext {
        "dds" => Ok(AnimatedTexture::single(decode_dds(bytes)?)),
        "gif" => decode_gif(bytes),
        _ => {
            let img = image::load_from_memory(bytes)?.to_rgba8();
            let (width, height) = img.dimensions();
            if width == 0 || height == 0 {
                return Err(TextureDecodeError::InvalidDimensions(width, height));
            }
            let rgba = img.into_raw();
            let has_alpha = compute_has_alpha(&rgba);
            Ok(AnimatedTexture::single(DecodedTexture {
                width,
                height,
                rgba,
                has_alpha,
            }))
        }
    }
}

/// Decodes a multi-frame GIF into RGBA8 frames and millisecond durations.
pub fn decode_gif(bytes: &[u8]) -> Result<AnimatedTexture, TextureDecodeError> {
    let decoder = GifDecoder::new(Cursor::new(bytes))?;
    let mut frames = Vec::new();
    let mut durations_ms = Vec::new();
    let mut total_duration_ms = 0u32;

    for frame_res in decoder.into_frames() {
        let frame = frame_res?;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let raw_ms = if denom == 0 {
            100
        } else {
            (numer / denom).max(1)
        };
        // Standard GIF fallback: 0ms/10ms quirks default to 100ms when unset.
        let dur_ms = if numer == 0 { 100 } else { raw_ms };

        let buf = frame.into_buffer();
        let (width, height) = buf.dimensions();
        if width == 0 || height == 0 {
            return Err(TextureDecodeError::InvalidDimensions(width, height));
        }
        let rgba = buf.into_raw();
        let has_alpha = compute_has_alpha(&rgba);
        frames.push(DecodedTexture {
            width,
            height,
            rgba,
            has_alpha,
        });
        durations_ms.push(dur_ms);
        total_duration_ms = total_duration_ms.saturating_add(dur_ms);
    }

    if frames.is_empty() {
        return Err(TextureDecodeError::EmptyGif);
    }

    Ok(AnimatedTexture {
        frames,
        durations_ms,
        total_duration_ms,
    })
}

/// Pure-Rust DDS decoder supporting BC1–BC7 and common uncompressed pixel formats.
pub fn decode_dds(bytes: &[u8]) -> Result<DecodedTexture, TextureDecodeError> {
    let dds = Dds::read(Cursor::new(bytes))?;
    let width = dds.get_width();
    let height = dds.get_height();
    if width == 0 || height == 0 {
        return Err(TextureDecodeError::InvalidDimensions(width, height));
    }

    let data = dds.get_data(0)?;
    let rgba = if let Some(bcn) = dds_bcn_encoding(&dds) {
        bcndecode::decode(
            data,
            width as usize,
            height as usize,
            bcn,
            BcnDecoderFormat::RGBA,
        )?
    } else {
        decode_uncompressed_dds(&dds, data, width as usize, height as usize)?
    };

    let has_alpha = compute_has_alpha(&rgba);
    Ok(DecodedTexture {
        width,
        height,
        rgba,
        has_alpha,
    })
}

fn dds_bcn_encoding(dds: &Dds) -> Option<BcnEncoding> {
    if let Some(dxgi) = dds.get_dxgi_format() {
        return match dxgi {
            DxgiFormat::BC1_Typeless | DxgiFormat::BC1_UNorm | DxgiFormat::BC1_UNorm_sRGB => {
                Some(BcnEncoding::Bc1)
            }
            DxgiFormat::BC2_Typeless | DxgiFormat::BC2_UNorm | DxgiFormat::BC2_UNorm_sRGB => {
                Some(BcnEncoding::Bc2)
            }
            DxgiFormat::BC3_Typeless | DxgiFormat::BC3_UNorm | DxgiFormat::BC3_UNorm_sRGB => {
                Some(BcnEncoding::Bc3)
            }
            DxgiFormat::BC4_Typeless | DxgiFormat::BC4_UNorm | DxgiFormat::BC4_SNorm => {
                Some(BcnEncoding::Bc4)
            }
            DxgiFormat::BC5_Typeless | DxgiFormat::BC5_UNorm | DxgiFormat::BC5_SNorm => {
                Some(BcnEncoding::Bc5)
            }
            DxgiFormat::BC6H_Typeless | DxgiFormat::BC6H_UF16 | DxgiFormat::BC6H_SF16 => {
                Some(BcnEncoding::Bc6H)
            }
            DxgiFormat::BC7_Typeless | DxgiFormat::BC7_UNorm | DxgiFormat::BC7_UNorm_sRGB => {
                Some(BcnEncoding::Bc7)
            }
            _ => None,
        };
    }

    if let Some(d3d) = dds.get_d3d_format() {
        return match d3d {
            D3DFormat::DXT1 => Some(BcnEncoding::Bc1),
            D3DFormat::DXT2 | D3DFormat::DXT3 => Some(BcnEncoding::Bc2),
            D3DFormat::DXT4 | D3DFormat::DXT5 => Some(BcnEncoding::Bc3),
            D3DFormat::ATI1 => Some(BcnEncoding::Bc4),
            D3DFormat::ATI2 => Some(BcnEncoding::Bc5),
            _ => None,
        };
    }

    if let Some(fourcc) = dds.header.spf.fourcc.as_ref() {
        return match &fourcc.0 {
            b"DXT1" => Some(BcnEncoding::Bc1),
            b"DXT2" | b"DXT3" => Some(BcnEncoding::Bc2),
            b"DXT4" | b"DXT5" => Some(BcnEncoding::Bc3),
            b"ATI1" | b"BC4U" | b"BC4S" => Some(BcnEncoding::Bc4),
            b"ATI2" | b"BC5U" | b"BC5S" => Some(BcnEncoding::Bc5),
            _ => None,
        };
    }

    None
}

fn decode_uncompressed_dds(
    dds: &Dds,
    data: &[u8],
    width: usize,
    height: usize,
) -> Result<Vec<u8>, TextureDecodeError> {
    let pixel_count = width.saturating_mul(height);

    if let Some(dxgi) = dds.get_dxgi_format() {
        return match dxgi {
            DxgiFormat::R8G8B8A8_UNorm | DxgiFormat::R8G8B8A8_UNorm_sRGB => {
                copy_rgba_bytes(data, pixel_count, false)
            }
            DxgiFormat::B8G8R8A8_UNorm | DxgiFormat::B8G8R8A8_UNorm_sRGB => {
                copy_rgba_bytes(data, pixel_count, true)
            }
            DxgiFormat::B8G8R8X8_UNorm | DxgiFormat::B8G8R8X8_UNorm_sRGB => {
                let mut out = copy_rgba_bytes(data, pixel_count, true)?;
                for px in out.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
                Ok(out)
            }
            DxgiFormat::R8_UNorm => expand_r8_bytes(data, pixel_count),
            other => Err(TextureDecodeError::UnsupportedDds(format!("{other:?}"))),
        };
    }

    if let Some(d3d) = dds.get_d3d_format() {
        return match d3d {
            D3DFormat::A8B8G8R8 | D3DFormat::X8B8G8R8 => {
                let mut out = copy_rgba_bytes(data, pixel_count, false)?;
                if matches!(d3d, D3DFormat::X8B8G8R8) {
                    for px in out.as_chunks_mut::<4>().0 {
                        px[3] = 255;
                    }
                }
                Ok(out)
            }
            D3DFormat::A8R8G8B8 | D3DFormat::X8R8G8B8 => {
                let mut out = copy_rgba_bytes(data, pixel_count, true)?;
                if matches!(d3d, D3DFormat::X8R8G8B8) {
                    for px in out.as_chunks_mut::<4>().0 {
                        px[3] = 255;
                    }
                }
                Ok(out)
            }
            D3DFormat::R8G8B8 => expand_bgr24_bytes(data, pixel_count),
            D3DFormat::L8 => expand_r8_bytes(data, pixel_count),
            other => Err(TextureDecodeError::UnsupportedDds(format!("{other:?}"))),
        };
    }

    // Fallback: inspect bit masks directly.
    let spf = &dds.header.spf;
    let bpp = spf.rgb_bit_count.unwrap_or(0);
    let _ = AlphaMode::Unknown;
    match bpp {
        32 => {
            let swap_rb = spf.b_bit_mask == Some(0x0000_00FF);
            let mut out = copy_rgba_bytes(data, pixel_count, swap_rb)?;
            if spf.a_bit_mask.unwrap_or(0) == 0 {
                for px in out.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            Ok(out)
        }
        24 => expand_bgr24_bytes(data, pixel_count),
        8 => expand_r8_bytes(data, pixel_count),
        _ => Err(TextureDecodeError::UnsupportedDds(format!(
            "unsupported uncompressed bpp={bpp}"
        ))),
    }
}

fn copy_rgba_bytes(
    data: &[u8],
    pixel_count: usize,
    swap_rb: bool,
) -> Result<Vec<u8>, TextureDecodeError> {
    let expected = pixel_count.saturating_mul(4);
    if data.len() < expected {
        return Err(TextureDecodeError::TruncatedData {
            expected,
            actual: data.len(),
        });
    }
    let mut out = data[..expected].to_vec();
    if swap_rb {
        for px in out.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
    }
    Ok(out)
}

fn expand_bgr24_bytes(data: &[u8], pixel_count: usize) -> Result<Vec<u8>, TextureDecodeError> {
    let expected = pixel_count.saturating_mul(3);
    if data.len() < expected {
        return Err(TextureDecodeError::TruncatedData {
            expected,
            actual: data.len(),
        });
    }
    let mut out = Vec::with_capacity(pixel_count.saturating_mul(4));
    for px in data[..expected].as_chunks::<3>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    Ok(out)
}

fn expand_r8_bytes(data: &[u8], pixel_count: usize) -> Result<Vec<u8>, TextureDecodeError> {
    if data.len() < pixel_count {
        return Err(TextureDecodeError::TruncatedData {
            expected: pixel_count,
            actual: data.len(),
        });
    }
    let mut out = Vec::with_capacity(pixel_count.saturating_mul(4));
    for &v in &data[..pixel_count] {
        out.extend_from_slice(&[v, v, v, 255]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, RgbaImage};

    #[test]
    fn dds_uncompressed_rgba8_decodes_cleanly() {
        let mut dds = Dds::new_dxgi(ddsfile::NewDxgiParams {
            height: 2,
            width: 2,
            depth: None,
            format: DxgiFormat::R8G8B8A8_UNorm,
            mipmap_levels: Some(1),
            array_layers: None,
            caps2: None,
            is_cubemap: false,
            resource_dimension: ddsfile::D3D10ResourceDimension::Texture2D,
            alpha_mode: AlphaMode::Straight,
        })
        .expect("create test dds");

        let pixels: [u8; 16] = [
            255, 0, 0, 255, // red opaque
            0, 255, 0, 128, // green semi-transparent
            0, 0, 255, 255, // blue opaque
            255, 255, 255, 255, // white opaque
        ];
        dds.data[..pixels.len()].copy_from_slice(&pixels);

        let mut buf = Vec::new();
        dds.write(&mut buf).expect("serialize test dds");

        let decoded = decode_dds(&buf).expect("decode test dds");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert!(
            decoded.has_alpha,
            "semi-transparent pixel should flag alpha"
        );
        assert_eq!(decoded.rgba, pixels);
    }

    #[test]
    fn gif_multiframe_selects_frames_by_time() {
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            let f0 = RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
            let f1 = RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]));
            let f2 = RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 255, 255]));
            enc.encode_frame(Frame::from_parts(
                f0,
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            ))
            .expect("encode frame 0");
            enc.encode_frame(Frame::from_parts(
                f1,
                0,
                0,
                Delay::from_numer_denom_ms(200, 1),
            ))
            .expect("encode frame 1");
            enc.encode_frame(Frame::from_parts(
                f2,
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            ))
            .expect("encode frame 2");
        }

        let anim = decode_gif(&out).expect("decode animated gif");
        assert_eq!(anim.frames.len(), 3);
        assert_eq!(anim.total_duration_ms, 400);
        assert_eq!(anim.frame_index_at(0), 0);
        assert_eq!(anim.frame_index_at(99), 0);
        assert_eq!(anim.frame_index_at(100), 1);
        assert_eq!(anim.frame_index_at(299), 1);
        assert_eq!(anim.frame_index_at(300), 2);
        assert_eq!(anim.frame_index_at(450), 0);
    }
}
