//! PMD reader.
//!
//! PMD is the pre-PMX MMD format: fixed-width indices, Shift-JIS text, and a
//! single `f32` version. The parser follows the on-disk layout and validates
//! every count against [`Limits`] before allocating, so malformed or hostile
//! files fail with a [`FormatError`] instead of panicking.

mod types;
mod writer;

#[cfg(test)]
mod tests;

pub use types::*;
pub use writer::write;

use crate::error::{FormatError, FormatResult};
use crate::reader::{Limits, SafeReader};

/// Parses a PMD model from `bytes`.
pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<PmdModel> {
    PmdModel::parse(bytes, limits)
}

impl PmdModel {
    /// Parses a PMD model, rejecting anything that exceeds `limits`.
    pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<Self> {
        let mut reader = SafeReader::new(bytes, limits)?;
        let header = parse_header(&mut reader)?;
        let vertices = parse_vertices(&mut reader, limits)?;
        let faces = parse_faces(&mut reader, vertices.len(), limits)?;
        let materials = parse_materials(&mut reader, faces.len(), limits)?;
        let bones = parse_bones(&mut reader, limits)?;
        let iks = parse_iks(&mut reader, bones.len(), limits)?;
        let morphs = parse_morphs(&mut reader, vertices.len(), limits)?;
        let morph_frames = parse_morph_frames(&mut reader, morphs.len(), limits)?;
        let bone_frame_names = parse_bone_frame_names(&mut reader, limits)?;
        let bone_frames =
            parse_bone_frames(&mut reader, bones.len(), bone_frame_names.len(), limits)?;
        let english = parse_english(
            &mut reader,
            bones.len(),
            morphs.len(),
            bone_frame_names.len(),
        )?;
        let toon_textures = parse_toon_textures(&mut reader)?;
        let rigid_bodies = parse_rigid_bodies(&mut reader, bones.len(), limits)?;
        let constraints = parse_constraints(&mut reader, rigid_bodies.len(), limits)?;

        Ok(Self {
            header,
            vertices,
            faces,
            materials,
            bones,
            iks,
            morphs,
            morph_frames,
            bone_frame_names,
            bone_frames,
            english,
            toon_textures,
            rigid_bodies,
            constraints,
        })
    }
}

fn parse_header(reader: &mut SafeReader<'_>) -> FormatResult<PmdHeader> {
    let magic: [u8; 3] = reader.read_array("PMD magic")?;
    if magic != MAGIC {
        return Err(FormatError::InvalidHeader);
    }
    let version = reader.read_f32("PMD version")?;
    if (version - VERSION).abs() > 1e-3 {
        return Err(FormatError::Unsupported("PMD version"));
    }
    let name = reader.read_fixed_sjis(NAME_BYTES, "PMD model name")?;
    let comment = reader.read_fixed_sjis(COMMENT_BYTES, "PMD model comment")?;
    Ok(PmdHeader {
        version,
        name,
        comment,
    })
}

fn parse_vertices(reader: &mut SafeReader<'_>, limits: &Limits) -> FormatResult<Vec<PmdVertex>> {
    let count = read_count_u32(reader, limits.max_vertices, "PMD vertices")?;
    reader.ensure_elements(count, 38, "PMD vertices")?;
    let mut vertices = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let position = reader.read_vec3("PMD vertex position")?;
        let normal = reader.read_vec3("PMD vertex normal")?;
        let uv = reader.read_vec2("PMD vertex uv")?;
        let bone_a = reader.read_u16("PMD vertex bone")?;
        let bone_b = reader.read_u16("PMD vertex bone")?;
        let weight_raw = reader.read_u8("PMD vertex weight")?;
        if weight_raw > 100 {
            return Err(FormatError::InvalidValue {
                context: "PMD vertex weight",
                value: i64::from(weight_raw),
            });
        }
        let edge = reader.read_u8("PMD vertex edge")?;
        vertices.push(PmdVertex {
            position,
            normal,
            uv,
            bone_indices: [bone_a, bone_b],
            weight: f32::from(weight_raw) / 100.0,
            edge,
        });
    }
    Ok(vertices)
}

fn parse_faces(
    reader: &mut SafeReader<'_>,
    vertex_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<[u16; 3]>> {
    let index_count = read_count_u32(reader, limits.max_indices, "PMD face indices")?;
    if !index_count.is_multiple_of(3) {
        return Err(FormatError::Malformed("PMD face indices"));
    }
    reader.ensure_elements(index_count / 3, 6, "PMD face indices")?;
    let mut faces = Vec::with_capacity(reader.bounded_capacity(index_count / 3));
    for _ in 0..index_count / 3 {
        let mut triangle = [0u16; 3];
        for index in &mut triangle {
            let vertex = reader.read_u16("PMD face vertex index")?;
            if usize::from(vertex) >= vertex_count {
                return Err(FormatError::InvalidValue {
                    context: "PMD face vertex index",
                    value: i64::from(vertex),
                });
            }
            *index = vertex;
        }
        faces.push(triangle);
    }
    Ok(faces)
}

fn parse_materials(
    reader: &mut SafeReader<'_>,
    triangle_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<PmdMaterial>> {
    let count = read_count_u32(reader, limits.max_materials, "PMD materials")?;
    reader.ensure_elements(count, 70, "PMD materials")?;
    let total_indices = (triangle_count as u64) * 3;
    let mut assigned = 0u64;
    let mut materials = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let diffuse = reader.read_vec4("PMD material diffuse")?;
        let shininess = reader.read_f32("PMD material shininess")?;
        let specular = reader.read_vec3("PMD material specular")?;
        let ambient = reader.read_vec3("PMD material ambient")?;
        let toon_index = reader.read_i8("PMD material toon index")?;
        let edge = reader.read_u8("PMD material edge")?;
        let face_index_count = reader.read_u32("PMD material face count")?;
        if !face_index_count.is_multiple_of(3) {
            return Err(FormatError::Malformed("PMD material face count"));
        }
        assigned += u64::from(face_index_count);
        if assigned > total_indices {
            return Err(FormatError::InvalidValue {
                context: "PMD material face indices",
                value: assigned as i64,
            });
        }
        let texture = reader.read_fixed_sjis(TEXTURE_BYTES, "PMD material texture")?;
        materials.push(PmdMaterial {
            diffuse,
            specular,
            shininess,
            ambient,
            toon_index,
            edge,
            face_index_count,
            texture,
        });
    }
    Ok(materials)
}

fn parse_bones(reader: &mut SafeReader<'_>, limits: &Limits) -> FormatResult<Vec<PmdBone>> {
    let count = read_count_u16(reader, limits.max_bones, "PMD bones")?;
    reader.ensure_elements(count, 39, "PMD bones")?;
    let mut bones = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name = reader.read_fixed_sjis(NAME_BYTES, "PMD bone name")?;
        let parent = read_bone_ref(
            reader.read_i16("PMD bone parent")?,
            count,
            "PMD bone parent",
        )?;
        let tail = read_bone_ref(reader.read_i16("PMD bone tail")?, count, "PMD bone tail")?;
        let kind = reader.read_u8("PMD bone type")?;
        let ik = read_bone_ref(
            reader.read_i16("PMD bone ik")?,
            u16::MAX as usize,
            "PMD bone ik",
        )?;
        let position = reader.read_vec3("PMD bone position")?;
        bones.push(PmdBone {
            name,
            parent,
            tail,
            kind,
            ik,
            position,
        });
    }
    Ok(bones)
}

fn parse_iks(
    reader: &mut SafeReader<'_>,
    bone_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<PmdIk>> {
    let count = read_count_u16(reader, limits.max_bones, "PMD ik chains")?;
    reader.ensure_elements(count, 11, "PMD ik chains")?;
    let mut iks = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let bone = reader.read_u16("PMD ik bone")?;
        let target = reader.read_u16("PMD ik target")?;
        check_index(bone, bone_count, "PMD ik bone")?;
        check_index(target, bone_count, "PMD ik target")?;
        let link_count = read_count_u8(reader, limits.max_ik_links, "PMD ik links")?;
        let iterations = reader.read_u16("PMD ik iterations")?;
        let angle_limit = reader.read_f32("PMD ik angle limit")?;
        let mut links = Vec::with_capacity(reader.bounded_capacity(link_count));
        for _ in 0..link_count {
            let link = reader.read_u16("PMD ik link")?;
            check_index(link, bone_count, "PMD ik link")?;
            links.push(link);
        }
        iks.push(PmdIk {
            bone,
            target,
            iterations,
            angle_limit,
            links,
        });
    }
    Ok(iks)
}

fn parse_morphs(
    reader: &mut SafeReader<'_>,
    vertex_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<PmdMorph>> {
    let count = read_count_u16(reader, limits.max_morphs, "PMD morphs")?;
    reader.ensure_elements(count, 25, "PMD morphs")?;
    let mut morphs = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name = reader.read_fixed_sjis(NAME_BYTES, "PMD morph name")?;
        let element_count = read_count_u32(reader, limits.max_morph_offsets, "PMD morph offsets")?;
        let kind = reader.read_u8("PMD morph type")?;
        let mut offsets = Vec::with_capacity(reader.bounded_capacity(element_count));
        for _ in 0..element_count {
            let vertex = reader.read_u32("PMD morph vertex")?;
            if vertex as usize >= vertex_count {
                return Err(FormatError::InvalidValue {
                    context: "PMD morph vertex",
                    value: i64::from(vertex),
                });
            }
            let offset = reader.read_vec3("PMD morph offset")?;
            offsets.push(PmdMorphOffset { vertex, offset });
        }
        morphs.push(PmdMorph {
            name,
            kind,
            offsets,
        });
    }
    Ok(morphs)
}

fn parse_morph_frames(
    reader: &mut SafeReader<'_>,
    morph_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<u16>> {
    let count = read_count_u8(reader, limits.max_display_frames, "PMD morph frames")?;
    reader.ensure_elements(count, 2, "PMD morph frames")?;
    let mut frames = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let morph = reader.read_u16("PMD morph frame")?;
        check_index(morph, morph_count, "PMD morph frame")?;
        frames.push(morph);
    }
    Ok(frames)
}

fn parse_bone_frame_names(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
) -> FormatResult<Vec<String>> {
    let count = read_count_u8(reader, limits.max_display_frames, "PMD bone frame names")?;
    reader.ensure_elements(count, FRAME_NAME_BYTES, "PMD bone frame names")?;
    let mut names = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        names.push(reader.read_fixed_sjis(FRAME_NAME_BYTES, "PMD bone frame name")?);
    }
    Ok(names)
}

fn parse_bone_frames(
    reader: &mut SafeReader<'_>,
    bone_count: usize,
    frame_name_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<PmdBoneFrame>> {
    let count = read_count_u32(reader, limits.max_display_items, "PMD bone frames")?;
    reader.ensure_elements(count, 3, "PMD bone frames")?;
    let mut frames = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let bone = read_bone_ref(
            reader.read_i16("PMD bone frame bone")?,
            bone_count,
            "PMD bone frame bone",
        )?;
        let frame = reader.read_u8("PMD bone frame index")?;
        // PMD bone_disp_frame_index is 1-based (1..=frame_name_count, or 0 for root/unassigned).
        if usize::from(frame) > frame_name_count {
            return Err(FormatError::InvalidValue {
                context: "PMD bone frame index",
                value: i64::from(frame),
            });
        }
        frames.push(PmdBoneFrame { bone, frame });
    }
    Ok(frames)
}

fn parse_english(
    reader: &mut SafeReader<'_>,
    bone_count: usize,
    morph_count: usize,
    frame_name_count: usize,
) -> FormatResult<Option<PmdEnglish>> {
    let present = reader.read_u8("PMD english flag")?;
    if present == 0 {
        return Ok(None);
    }
    let name = reader.read_fixed_sjis(NAME_BYTES, "PMD english name")?;
    let comment = reader.read_fixed_sjis(COMMENT_BYTES, "PMD english comment")?;
    let mut bone_names = Vec::with_capacity(reader.bounded_capacity(bone_count));
    for _ in 0..bone_count {
        bone_names.push(reader.read_fixed_sjis(NAME_BYTES, "PMD english bone name")?);
    }
    let morph_name_count = morph_count.saturating_sub(1);
    let mut morph_names = Vec::with_capacity(reader.bounded_capacity(morph_name_count));
    for _ in 0..morph_name_count {
        morph_names.push(reader.read_fixed_sjis(NAME_BYTES, "PMD english morph name")?);
    }
    let mut frame_names = Vec::with_capacity(reader.bounded_capacity(frame_name_count));
    for _ in 0..frame_name_count {
        frame_names.push(reader.read_fixed_sjis(FRAME_NAME_BYTES, "PMD english frame name")?);
    }
    Ok(Some(PmdEnglish {
        name,
        comment,
        bone_names,
        morph_names,
        frame_names,
    }))
}

fn parse_toon_textures(reader: &mut SafeReader<'_>) -> FormatResult<Vec<String>> {
    let mut textures = Vec::with_capacity(TOON_SLOT_COUNT);
    for _ in 0..TOON_SLOT_COUNT {
        textures.push(reader.read_fixed_sjis(TOON_TEXTURE_BYTES, "PMD toon texture")?);
    }
    Ok(textures)
}

fn parse_rigid_bodies(
    reader: &mut SafeReader<'_>,
    bone_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<PmdRigidBody>> {
    let count = read_count_u32(reader, limits.max_rigid_bodies, "PMD rigid bodies")?;
    reader.ensure_elements(count, 83, "PMD rigid bodies")?;
    let mut bodies = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name = reader.read_fixed_sjis(NAME_BYTES, "PMD rigid body name")?;
        let raw_bone = reader.read_u16("PMD rigid body bone")?;
        let bone = if raw_bone == u16::MAX {
            None
        } else if usize::from(raw_bone) >= bone_count {
            return Err(FormatError::InvalidValue {
                context: "PMD rigid body bone",
                value: i64::from(raw_bone),
            });
        } else {
            Some(raw_bone)
        };
        let group = reader.read_u8("PMD rigid body group")?;
        let non_collision_mask = reader.read_u16("PMD rigid body mask")?;
        let shape = reader.read_u8("PMD rigid body shape")?;
        let size = reader.read_vec3("PMD rigid body size")?;
        let position = reader.read_vec3("PMD rigid body position")?;
        let rotation = reader.read_vec3("PMD rigid body rotation")?;
        let mass = reader.read_f32("PMD rigid body mass")?;
        let linear_damping = reader.read_f32("PMD rigid body linear damping")?;
        let angular_damping = reader.read_f32("PMD rigid body angular damping")?;
        let restitution = reader.read_f32("PMD rigid body restitution")?;
        let friction = reader.read_f32("PMD rigid body friction")?;
        let mode = reader.read_u8("PMD rigid body mode")?;
        bodies.push(PmdRigidBody {
            name,
            bone,
            group,
            non_collision_mask,
            shape,
            size,
            position,
            rotation,
            mass,
            linear_damping,
            angular_damping,
            restitution,
            friction,
            mode,
        });
    }
    Ok(bodies)
}

fn parse_constraints(
    reader: &mut SafeReader<'_>,
    rigid_body_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<PmdConstraint>> {
    let count = read_count_u32(reader, limits.max_joints, "PMD constraints")?;
    reader.ensure_elements(count, 124, "PMD constraints")?;
    let mut constraints = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name = reader.read_fixed_sjis(NAME_BYTES, "PMD constraint name")?;
        let rigid_body_a = reader.read_u32("PMD constraint body a")?;
        let rigid_body_b = reader.read_u32("PMD constraint body b")?;
        check_index_u32(rigid_body_a, rigid_body_count, "PMD constraint body a")?;
        check_index_u32(rigid_body_b, rigid_body_count, "PMD constraint body b")?;
        let position = reader.read_vec3("PMD constraint position")?;
        let rotation = reader.read_vec3("PMD constraint rotation")?;
        let translation_min = reader.read_vec3("PMD constraint translation min")?;
        let translation_max = reader.read_vec3("PMD constraint translation max")?;
        let rotation_min = reader.read_vec3("PMD constraint rotation min")?;
        let rotation_max = reader.read_vec3("PMD constraint rotation max")?;
        let spring_position = reader.read_vec3("PMD constraint spring position")?;
        let spring_rotation = reader.read_vec3("PMD constraint spring rotation")?;
        constraints.push(PmdConstraint {
            name,
            rigid_body_a,
            rigid_body_b,
            position,
            rotation,
            translation_min,
            translation_max,
            rotation_min,
            rotation_max,
            spring_position,
            spring_rotation,
        });
    }
    Ok(constraints)
}

fn read_count_u32(
    reader: &mut SafeReader<'_>,
    max: usize,
    what: &'static str,
) -> FormatResult<usize> {
    let raw = reader.read_u32(what)?;
    let count = usize::try_from(raw).map_err(|_| FormatError::InvalidValue {
        context: what,
        value: i64::from(raw),
    })?;
    check_limit(count, max, what)
}

fn read_count_u16(
    reader: &mut SafeReader<'_>,
    max: usize,
    what: &'static str,
) -> FormatResult<usize> {
    let count = usize::from(reader.read_u16(what)?);
    check_limit(count, max, what)
}

fn read_count_u8(
    reader: &mut SafeReader<'_>,
    max: usize,
    what: &'static str,
) -> FormatResult<usize> {
    let count = usize::from(reader.read_u8(what)?);
    check_limit(count, max, what)
}

fn check_limit(count: usize, max: usize, what: &'static str) -> FormatResult<usize> {
    if count > max {
        return Err(FormatError::CountLimitExceeded {
            what,
            count: count as u64,
            max,
        });
    }
    Ok(count)
}

fn check_index_u32(index: u32, count: usize, what: &'static str) -> FormatResult<()> {
    if index as usize >= count {
        return Err(FormatError::InvalidValue {
            context: what,
            value: i64::from(index),
        });
    }
    Ok(())
}

fn check_index(index: u16, count: usize, what: &'static str) -> FormatResult<()> {
    if usize::from(index) >= count {
        return Err(FormatError::InvalidValue {
            context: what,
            value: i64::from(index),
        });
    }
    Ok(())
}

/// Converts a signed `i16` index where `-1` means "none".
fn read_bone_ref(raw: i16, max: usize, what: &'static str) -> FormatResult<Option<u16>> {
    if raw < 0 {
        return Ok(None);
    }
    let index = raw as u16;
    if usize::from(index) >= max {
        return Err(FormatError::InvalidValue {
            context: what,
            value: i64::from(raw),
        });
    }
    Ok(Some(index))
}
