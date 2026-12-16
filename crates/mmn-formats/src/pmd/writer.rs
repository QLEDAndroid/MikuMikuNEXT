//! PMD writer.
//!
//! Mirrors the reader's validate-before-write rules so that every emitted file
//! can be parsed again without hitting an index or length error.

use crate::error::{FormatError, FormatResult};
use crate::writer::SafeWriter;

use super::types::*;

/// Serializes a PMD model to its on-disk byte layout.
pub fn write(model: &PmdModel) -> FormatResult<Vec<u8>> {
    let mut writer = SafeWriter::with_capacity(estimate_size(model));
    write_header(&mut writer, model)?;
    write_vertices(&mut writer, model)?;
    write_faces(&mut writer, model)?;
    write_materials(&mut writer, model)?;
    write_bones(&mut writer, model)?;
    write_iks(&mut writer, model)?;
    write_morphs(&mut writer, model)?;
    write_morph_frames(&mut writer, model)?;
    write_bone_frame_names(&mut writer, model)?;
    write_bone_frames(&mut writer, model)?;
    write_english(&mut writer, model)?;
    write_toon_textures(&mut writer, model)?;
    write_rigid_bodies(&mut writer, model)?;
    write_constraints(&mut writer, model)?;
    Ok(writer.into_bytes())
}

impl PmdModel {
    /// Serializes this model to PMD bytes.
    pub fn write(&self) -> FormatResult<Vec<u8>> {
        write(self)
    }
}

fn estimate_size(model: &PmdModel) -> usize {
    let mut size = 283usize;
    size += 4 + model.vertices.len() * 38;
    size += 4 + model.faces.len() * 6;
    size += 4 + model.materials.len() * 70;
    size += 2 + model.bones.len() * 39;
    size += 2 + model
        .iks
        .iter()
        .map(|ik| 11 + ik.links.len() * 2)
        .sum::<usize>();
    size += 2 + model
        .morphs
        .iter()
        .map(|morph| 25 + morph.offsets.len() * 16)
        .sum::<usize>();
    size += 1 + model.morph_frames.len() * 2;
    size += 1 + model.bone_frame_names.len() * 50;
    size += 4 + model.bone_frames.len() * 3;
    size += 1;
    size += TOON_SLOT_COUNT * TOON_TEXTURE_BYTES;
    size += 4 + model.rigid_bodies.len() * 83;
    size += 4 + model.constraints.len() * 124;
    if let Some(english) = &model.english {
        size += NAME_BYTES
            + COMMENT_BYTES
            + english.bone_names.len() * NAME_BYTES
            + english.morph_names.len() * NAME_BYTES
            + english.frame_names.len() * FRAME_NAME_BYTES;
    }
    size
}

fn write_header(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    if (model.header.version - VERSION).abs() > 1e-3 {
        return Err(FormatError::Unsupported("PMD version"));
    }
    writer.write_bytes(&MAGIC);
    writer.write_f32(model.header.version);
    writer.write_fixed_sjis(&model.header.name, NAME_BYTES, "PMD model name")?;
    writer.write_fixed_sjis(&model.header.comment, COMMENT_BYTES, "PMD model comment")?;
    Ok(())
}

fn write_vertices(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    let count = u32_len(model.vertices.len(), "PMD vertices")?;
    writer.write_u32(count);
    for vertex in &model.vertices {
        if !(0.0..=1.0).contains(&vertex.weight) {
            return Err(FormatError::InvalidValue {
                context: "PMD vertex weight",
                value: i64::from((vertex.weight * 100.0).round() as i32),
            });
        }
        writer.write_vec3(vertex.position);
        writer.write_vec3(vertex.normal);
        writer.write_vec2(vertex.uv);
        writer.write_u16(vertex.bone_indices[0]);
        writer.write_u16(vertex.bone_indices[1]);
        writer.write_u8((vertex.weight * 100.0).round() as u8);
        writer.write_u8(vertex.edge);
    }
    Ok(())
}

fn write_faces(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    let index_count = model
        .faces
        .len()
        .checked_mul(3)
        .ok_or(FormatError::SizeOverflow("PMD face indices"))?;
    writer.write_u32(u32_len(index_count, "PMD face indices")?);
    for triangle in &model.faces {
        for &index in triangle {
            if usize::from(index) >= model.vertices.len() {
                return Err(FormatError::InvalidValue {
                    context: "PMD face vertex index",
                    value: i64::from(index),
                });
            }
            writer.write_u16(index);
        }
    }
    Ok(())
}

fn write_materials(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u32(u32_len(model.materials.len(), "PMD materials")?);
    let total_indices = (model.faces.len() as u64) * 3;
    let mut assigned = 0u64;
    for material in &model.materials {
        if !material.face_index_count.is_multiple_of(3) {
            return Err(FormatError::Malformed("PMD material face count"));
        }
        assigned += u64::from(material.face_index_count);
        if assigned > total_indices {
            return Err(FormatError::InvalidValue {
                context: "PMD material face indices",
                value: assigned as i64,
            });
        }
        writer.write_vec4(material.diffuse);
        writer.write_f32(material.shininess);
        writer.write_vec3(material.specular);
        writer.write_vec3(material.ambient);
        writer.write_i8(material.toon_index);
        writer.write_u8(material.edge);
        writer.write_u32(material.face_index_count);
        writer.write_fixed_sjis(&material.texture, TEXTURE_BYTES, "PMD material texture")?;
    }
    Ok(())
}

fn write_bones(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u16(u16_len(model.bones.len(), "PMD bones")?);
    for bone in &model.bones {
        check_optional_bone(bone.parent, model.bones.len(), "PMD bone parent")?;
        check_optional_bone(bone.tail, model.bones.len(), "PMD bone tail")?;
        if let Some(ik) = bone.ik {
            if usize::from(ik) >= model.iks.len() {
                return Err(FormatError::InvalidValue {
                    context: "PMD bone ik",
                    value: i64::from(ik),
                });
            }
        }
        writer.write_fixed_sjis(&bone.name, NAME_BYTES, "PMD bone name")?;
        writer.write_i16(optional_bone(bone.parent));
        writer.write_i16(optional_bone(bone.tail));
        writer.write_u8(bone.kind);
        writer.write_i16(optional_bone(bone.ik));
        writer.write_vec3(bone.position);
    }
    Ok(())
}

fn write_iks(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u16(u16_len(model.iks.len(), "PMD ik chains")?);
    for ik in &model.iks {
        if usize::from(ik.bone) >= model.bones.len() {
            return Err(FormatError::InvalidValue {
                context: "PMD ik bone",
                value: i64::from(ik.bone),
            });
        }
        if usize::from(ik.target) >= model.bones.len() {
            return Err(FormatError::InvalidValue {
                context: "PMD ik target",
                value: i64::from(ik.target),
            });
        }
        writer.write_u16(ik.bone);
        writer.write_u16(ik.target);
        writer.write_u8(u8_len(ik.links.len(), "PMD ik links")?);
        writer.write_u16(ik.iterations);
        writer.write_f32(ik.angle_limit);
        for &link in &ik.links {
            if usize::from(link) >= model.bones.len() {
                return Err(FormatError::InvalidValue {
                    context: "PMD ik link",
                    value: i64::from(link),
                });
            }
            writer.write_u16(link);
        }
    }
    Ok(())
}

fn write_morphs(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u16(u16_len(model.morphs.len(), "PMD morphs")?);
    for morph in &model.morphs {
        writer.write_fixed_sjis(&morph.name, NAME_BYTES, "PMD morph name")?;
        writer.write_u32(u32_len(morph.offsets.len(), "PMD morph offsets")?);
        writer.write_u8(morph.kind);
        for offset in &morph.offsets {
            if offset.vertex as usize >= model.vertices.len() {
                return Err(FormatError::InvalidValue {
                    context: "PMD morph vertex",
                    value: i64::from(offset.vertex),
                });
            }
            writer.write_u32(offset.vertex);
            writer.write_vec3(offset.offset);
        }
    }
    Ok(())
}

fn write_morph_frames(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u8(u8_len(model.morph_frames.len(), "PMD morph frames")?);
    for &morph in &model.morph_frames {
        if usize::from(morph) >= model.morphs.len() {
            return Err(FormatError::InvalidValue {
                context: "PMD morph frame",
                value: i64::from(morph),
            });
        }
        writer.write_u16(morph);
    }
    Ok(())
}

fn write_bone_frame_names(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u8(u8_len(
        model.bone_frame_names.len(),
        "PMD bone frame names",
    )?);
    for name in &model.bone_frame_names {
        writer.write_fixed_sjis(name, FRAME_NAME_BYTES, "PMD bone frame name")?;
    }
    Ok(())
}

fn write_bone_frames(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u32(u32_len(model.bone_frames.len(), "PMD bone frames")?);
    for frame in &model.bone_frames {
        check_optional_bone(frame.bone, model.bones.len(), "PMD bone frame bone")?;
        if usize::from(frame.frame) > model.bone_frame_names.len() {
            return Err(FormatError::InvalidValue {
                context: "PMD bone frame index",
                value: i64::from(frame.frame),
            });
        }
        writer.write_i16(optional_bone(frame.bone));
        writer.write_u8(frame.frame);
    }
    Ok(())
}

fn write_english(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    let Some(english) = &model.english else {
        writer.write_u8(0);
        return Ok(());
    };
    if english.bone_names.len() != model.bones.len() {
        return Err(FormatError::Malformed("PMD english bone names"));
    }
    if english.morph_names.len() != model.morphs.len().saturating_sub(1) {
        return Err(FormatError::Malformed("PMD english morph names"));
    }
    if english.frame_names.len() != model.bone_frame_names.len() {
        return Err(FormatError::Malformed("PMD english frame names"));
    }

    writer.write_u8(1);
    writer.write_fixed_sjis(&english.name, NAME_BYTES, "PMD english name")?;
    writer.write_fixed_sjis(&english.comment, COMMENT_BYTES, "PMD english comment")?;
    for name in &english.bone_names {
        writer.write_fixed_sjis(name, NAME_BYTES, "PMD english bone name")?;
    }
    for name in &english.morph_names {
        writer.write_fixed_sjis(name, NAME_BYTES, "PMD english morph name")?;
    }
    for name in &english.frame_names {
        writer.write_fixed_sjis(name, FRAME_NAME_BYTES, "PMD english frame name")?;
    }
    Ok(())
}

fn write_toon_textures(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    if model.toon_textures.len() != TOON_SLOT_COUNT {
        return Err(FormatError::Malformed("PMD toon textures"));
    }
    for texture in &model.toon_textures {
        writer.write_fixed_sjis(texture, TOON_TEXTURE_BYTES, "PMD toon texture")?;
    }
    Ok(())
}

fn write_rigid_bodies(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u32(u32_len(model.rigid_bodies.len(), "PMD rigid bodies")?);
    for body in &model.rigid_bodies {
        check_optional_bone(body.bone, model.bones.len(), "PMD rigid body bone")?;
        writer.write_fixed_sjis(&body.name, NAME_BYTES, "PMD rigid body name")?;
        writer.write_u16(body.bone.unwrap_or(u16::MAX));
        writer.write_u8(body.group);
        writer.write_u16(body.non_collision_mask);
        writer.write_u8(body.shape);
        writer.write_vec3(body.size);
        writer.write_vec3(body.position);
        writer.write_vec3(body.rotation);
        writer.write_f32(body.mass);
        writer.write_f32(body.linear_damping);
        writer.write_f32(body.angular_damping);
        writer.write_f32(body.restitution);
        writer.write_f32(body.friction);
        writer.write_u8(body.mode);
    }
    Ok(())
}

fn write_constraints(writer: &mut SafeWriter, model: &PmdModel) -> FormatResult<()> {
    writer.write_u32(u32_len(model.constraints.len(), "PMD constraints")?);
    for constraint in &model.constraints {
        check_u32_index(
            constraint.rigid_body_a,
            model.rigid_bodies.len(),
            "PMD constraint body a",
        )?;
        check_u32_index(
            constraint.rigid_body_b,
            model.rigid_bodies.len(),
            "PMD constraint body b",
        )?;
        writer.write_fixed_sjis(&constraint.name, NAME_BYTES, "PMD constraint name")?;
        writer.write_u32(constraint.rigid_body_a);
        writer.write_u32(constraint.rigid_body_b);
        writer.write_vec3(constraint.position);
        writer.write_vec3(constraint.rotation);
        writer.write_vec3(constraint.translation_min);
        writer.write_vec3(constraint.translation_max);
        writer.write_vec3(constraint.rotation_min);
        writer.write_vec3(constraint.rotation_max);
        writer.write_vec3(constraint.spring_position);
        writer.write_vec3(constraint.spring_rotation);
    }
    Ok(())
}

fn u8_len(len: usize, what: &'static str) -> FormatResult<u8> {
    u8::try_from(len).map_err(|_| FormatError::InvalidValue {
        context: what,
        value: len as i64,
    })
}

fn u16_len(len: usize, what: &'static str) -> FormatResult<u16> {
    u16::try_from(len).map_err(|_| FormatError::InvalidValue {
        context: what,
        value: len as i64,
    })
}

fn u32_len(len: usize, what: &'static str) -> FormatResult<u32> {
    u32::try_from(len).map_err(|_| FormatError::InvalidValue {
        context: what,
        value: len as i64,
    })
}

fn optional_bone(bone: Option<u16>) -> i16 {
    bone.map_or(-1, |index| index as i16)
}

fn check_optional_bone(bone: Option<u16>, count: usize, what: &'static str) -> FormatResult<()> {
    if let Some(index) = bone {
        if index > i16::MAX as u16 || usize::from(index) >= count {
            return Err(FormatError::InvalidValue {
                context: what,
                value: i64::from(index),
            });
        }
    }
    Ok(())
}

fn check_u32_index(index: u32, count: usize, what: &'static str) -> FormatResult<()> {
    if index as usize >= count {
        return Err(FormatError::InvalidValue {
            context: what,
            value: i64::from(index),
        });
    }
    Ok(())
}
