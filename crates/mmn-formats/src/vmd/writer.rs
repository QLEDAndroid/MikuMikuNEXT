//! VMD 2.0 writer.

use crate::error::{FormatError, FormatResult};
use crate::writer::SafeWriter;

use super::types::*;

/// Serializes a VMD 2.0 motion to bytes.
pub fn write(model: &VmdModel) -> FormatResult<Vec<u8>> {
    let mut writer = SafeWriter::with_capacity(estimate_size(model));
    let mut header = [0u8; HEADER_BYTES];
    header[..SIGNATURE.len()].copy_from_slice(SIGNATURE);
    writer.write_bytes(&header);
    writer.write_fixed_sjis(&model.model_name, MODEL_NAME_BYTES, "VMD model name")?;

    writer.write_u32(u32_len(model.bone_frames.len(), "VMD bone frames")?);
    for frame in &model.bone_frames {
        writer.write_fixed_sjis(&frame.name, BONE_NAME_BYTES, "VMD bone name")?;
        writer.write_u32(frame.frame);
        writer.write_vec3(frame.position);
        writer.write_vec4(frame.rotation);
        writer.write_bytes(&frame.interpolation);
    }

    writer.write_u32(u32_len(model.morph_frames.len(), "VMD morph frames")?);
    for frame in &model.morph_frames {
        writer.write_fixed_sjis(&frame.name, BONE_NAME_BYTES, "VMD morph name")?;
        writer.write_u32(frame.frame);
        writer.write_f32(frame.weight);
    }

    writer.write_u32(u32_len(model.camera_frames.len(), "VMD camera frames")?);
    for frame in &model.camera_frames {
        writer.write_u32(frame.frame);
        writer.write_f32(frame.distance);
        writer.write_vec3(frame.position);
        writer.write_vec3(frame.rotation);
        writer.write_bytes(&frame.interpolation);
        writer.write_u32(frame.fov);
        writer.write_u8(frame.perspective);
    }

    writer.write_u32(u32_len(model.light_frames.len(), "VMD light frames")?);
    for frame in &model.light_frames {
        writer.write_u32(frame.frame);
        writer.write_vec3(frame.color);
        writer.write_vec3(frame.position);
    }

    writer.write_u32(u32_len(
        model.self_shadow_frames.len(),
        "VMD self-shadow frames",
    )?);
    for frame in &model.self_shadow_frames {
        writer.write_u32(frame.frame);
        writer.write_u8(frame.mode);
        writer.write_f32(frame.distance);
    }

    writer.write_u32(u32_len(model.ik_frames.len(), "VMD ik frames")?);
    for frame in &model.ik_frames {
        writer.write_u32(frame.frame);
        writer.write_u8(u8::from(frame.display));
        write_ik_states(&mut writer, &frame.ik_states)?;
    }

    Ok(writer.into_bytes())
}

impl VmdModel {
    /// Serializes this motion to VMD bytes.
    pub fn write(&self) -> FormatResult<Vec<u8>> {
        write(self)
    }
}

fn write_ik_states(writer: &mut SafeWriter, states: &[VmdIkState]) -> FormatResult<()> {
    writer.write_u32(u32_len(states.len(), "VMD ik states")?);
    for state in states {
        writer.write_fixed_sjis(&state.name, IK_NAME_BYTES, "VMD ik state name")?;
        writer.write_u8(u8::from(state.enabled));
    }
    Ok(())
}

fn u32_len(len: usize, what: &'static str) -> FormatResult<u32> {
    u32::try_from(len).map_err(|_| FormatError::InvalidValue {
        context: what,
        value: len as i64,
    })
}

fn estimate_size(model: &VmdModel) -> usize {
    let mut size = HEADER_BYTES + MODEL_NAME_BYTES;
    size += 4 + model.bone_frames.len() * BONE_FRAME_BYTES;
    size += 4 + model.morph_frames.len() * MORPH_FRAME_BYTES;
    size += 4 + model.camera_frames.len() * CAMERA_FRAME_BYTES;
    size += 4 + model.light_frames.len() * LIGHT_FRAME_BYTES;
    size += 4 + model.self_shadow_frames.len() * SELF_SHADOW_FRAME_BYTES;
    size += 4 + model
        .ik_frames
        .iter()
        .map(|frame| IK_FRAME_HEADER_BYTES + ik_states_size(&frame.ik_states))
        .sum::<usize>();
    size
}

fn ik_states_size(states: &[VmdIkState]) -> usize {
    states.len() * IK_STATE_BYTES
}
