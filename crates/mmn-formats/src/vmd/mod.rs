//! VMD 2.0 reader.
//!
//! Every count is validated against [`Limits`] and checked against the
//! remaining byte count before allocating, so malformed files fail cleanly.

mod types;
mod writer;

#[cfg(test)]
mod tests;

pub use types::*;
pub use writer::write;

use crate::error::{FormatError, FormatResult};
use crate::reader::{Limits, SafeReader};

/// Parses a VMD 2.0 motion from `bytes`.
pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<VmdModel> {
    VmdModel::parse(bytes, limits)
}

impl VmdModel {
    /// Parses a VMD motion, rejecting unsupported headers and oversized blocks.
    pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<Self> {
        let mut reader = SafeReader::new(bytes, limits)?;
        let header = reader.read_bytes(HEADER_BYTES, "VMD header")?;
        if !header.starts_with(SIGNATURE) {
            if header.starts_with(b"Vocaloid Motion Data") {
                return Err(FormatError::Unsupported("VMD version"));
            }
            return Err(FormatError::InvalidHeader);
        }
        let model_name = reader.read_fixed_sjis(MODEL_NAME_BYTES, "VMD model name")?;

        let bone_frames = parse_bone_frames(&mut reader, limits)?;
        let morph_frames = parse_morph_frames(&mut reader, limits)?;
        let camera_frames = parse_camera_frames(&mut reader, limits)?;
        let light_frames = parse_light_frames(&mut reader, limits)?;
        let self_shadow_frames = parse_self_shadow_frames(&mut reader, limits)?;

        let ik_frames = if reader.is_eof() {
            Vec::new()
        } else {
            parse_ik_frames(&mut reader, limits)?
        };

        Ok(Self {
            model_name,
            bone_frames,
            morph_frames,
            camera_frames,
            light_frames,
            self_shadow_frames,
            ik_frames,
        })
    }
}

fn parse_bone_frames(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
) -> FormatResult<Vec<VmdBoneFrame>> {
    let count = reader.read_count(limits.max_keyframes, "VMD bone frames")?;
    reader.ensure_elements(count, BONE_FRAME_BYTES, "VMD bone frames")?;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        frames.push(VmdBoneFrame {
            name: reader.read_fixed_sjis(BONE_NAME_BYTES, "VMD bone name")?,
            frame: reader.read_u32("VMD bone frame")?,
            position: reader.read_vec3("VMD bone position")?,
            rotation: reader.read_vec4("VMD bone rotation")?,
            interpolation: reader.read_array("VMD bone interpolation")?,
        });
    }
    Ok(frames)
}

fn parse_morph_frames(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
) -> FormatResult<Vec<VmdMorphFrame>> {
    let count = reader.read_count(limits.max_keyframes, "VMD morph frames")?;
    reader.ensure_elements(count, MORPH_FRAME_BYTES, "VMD morph frames")?;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        frames.push(VmdMorphFrame {
            name: reader.read_fixed_sjis(BONE_NAME_BYTES, "VMD morph name")?,
            frame: reader.read_u32("VMD morph frame")?,
            weight: reader.read_f32("VMD morph weight")?,
        });
    }
    Ok(frames)
}

fn parse_camera_frames(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
) -> FormatResult<Vec<VmdCameraFrame>> {
    let count = reader.read_count(limits.max_keyframes, "VMD camera frames")?;
    reader.ensure_elements(count, CAMERA_FRAME_BYTES, "VMD camera frames")?;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        frames.push(VmdCameraFrame {
            frame: reader.read_u32("VMD camera frame")?,
            distance: reader.read_f32("VMD camera distance")?,
            position: reader.read_vec3("VMD camera position")?,
            rotation: reader.read_vec3("VMD camera rotation")?,
            interpolation: reader.read_array("VMD camera interpolation")?,
            fov: reader.read_u32("VMD camera fov")?,
            perspective: reader.read_u8("VMD camera perspective")?,
        });
    }
    Ok(frames)
}

fn parse_light_frames(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
) -> FormatResult<Vec<VmdLightFrame>> {
    let count = reader.read_count(limits.max_keyframes, "VMD light frames")?;
    reader.ensure_elements(count, LIGHT_FRAME_BYTES, "VMD light frames")?;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        frames.push(VmdLightFrame {
            frame: reader.read_u32("VMD light frame")?,
            color: reader.read_vec3("VMD light color")?,
            position: reader.read_vec3("VMD light position")?,
        });
    }
    Ok(frames)
}

fn parse_self_shadow_frames(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
) -> FormatResult<Vec<VmdSelfShadowFrame>> {
    let count = reader.read_count(limits.max_keyframes, "VMD self-shadow frames")?;
    reader.ensure_elements(count, SELF_SHADOW_FRAME_BYTES, "VMD self-shadow frames")?;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        frames.push(VmdSelfShadowFrame {
            frame: reader.read_u32("VMD self-shadow frame")?,
            mode: reader.read_u8("VMD self-shadow mode")?,
            distance: reader.read_f32("VMD self-shadow distance")?,
        });
    }
    Ok(frames)
}

fn parse_ik_frames(reader: &mut SafeReader<'_>, limits: &Limits) -> FormatResult<Vec<VmdIkFrame>> {
    let count = reader.read_count(limits.max_keyframes, "VMD ik frames")?;
    reader.ensure_elements(count, IK_FRAME_HEADER_BYTES, "VMD ik frames")?;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        frames.push(VmdIkFrame {
            frame: reader.read_u32("VMD ik frame")?,
            display: reader.read_u8("VMD ik display")? != 0,
            ik_states: parse_ik_states(reader, limits)?,
        });
    }
    Ok(frames)
}

fn parse_ik_states(reader: &mut SafeReader<'_>, limits: &Limits) -> FormatResult<Vec<VmdIkState>> {
    let count = reader.read_count(limits.max_bones, "VMD ik states")?;
    reader.ensure_elements(count, IK_STATE_BYTES, "VMD ik states")?;
    let mut states = Vec::with_capacity(count);
    for _ in 0..count {
        states.push(VmdIkState {
            name: reader.read_fixed_sjis(IK_NAME_BYTES, "VMD ik state name")?,
            enabled: reader.read_u8("VMD ik state enabled")? != 0,
        });
    }
    Ok(states)
}
