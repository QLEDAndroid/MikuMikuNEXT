//! PMX 2.0/2.1 reader.
//!
//! The parser follows the on-disk layout documented by the PMX specification:
//! header and globals, vertices, faces, textures, materials, bones, morphs,
//! display frames, rigid bodies, joints, and (for 2.1) soft bodies. Every count
//! is validated against [`Limits`] before allocation, and every fixed read is
//! bounds-checked by [`SafeReader`].

mod types;

#[cfg(test)]
mod tests;

pub use types::*;

use crate::error::{FormatError, FormatResult};
use crate::reader::{Limits, SafeReader, TextEncoding};

/// Parses a PMX 2.0/2.1 model from `bytes`.
pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<PmxModel> {
    PmxModel::parse(bytes, limits)
}

impl PmxModel {
    /// Parses a PMX model, rejecting anything that exceeds `limits`.
    pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<Self> {
        let mut reader = SafeReader::new(bytes, limits)?;
        let header = parse_header(&mut reader, limits)?;
        let vertices = parse_vertices(&mut reader, &header, limits)?;
        let faces = parse_faces(&mut reader, &header, vertices.len(), limits)?;
        let textures = parse_textures(&mut reader, &header, limits)?;
        let materials = parse_materials(&mut reader, &header, limits)?;
        let bones = parse_bones(&mut reader, &header, limits)?;
        let morphs = parse_morphs(&mut reader, &header, limits)?;
        let display_frames = parse_display_frames(&mut reader, &header, limits)?;
        let rigid_bodies = parse_rigid_bodies(&mut reader, &header, limits)?;
        let joints = parse_joints(&mut reader, &header, limits)?;
        let soft_bodies = if header.version.is_2_1() {
            parse_soft_bodies(&mut reader, &header, limits)?
        } else {
            Vec::new()
        };

        Ok(Self {
            header,
            vertices,
            faces,
            textures,
            materials,
            bones,
            morphs,
            display_frames,
            rigid_bodies,
            joints,
            soft_bodies,
        })
    }
}

fn parse_header(reader: &mut SafeReader<'_>, limits: &Limits) -> FormatResult<PmxHeader> {
    let magic: [u8; 4] = reader.read_array("PMX magic")?;
    if magic != MAGIC {
        return Err(FormatError::InvalidHeader);
    }

    let version_raw = reader.read_f32("PMX version")?;
    let version = if (version_raw - 2.0).abs() < 1e-3 {
        PmxVersion::V2_0
    } else if (version_raw - 2.1).abs() < 1e-3 {
        PmxVersion::V2_1
    } else {
        return Err(FormatError::Unsupported("PMX version"));
    };

    let globals_count = reader.read_u8("PMX globals count")?;
    if globals_count < 8 {
        return Err(FormatError::Malformed("PMX globals"));
    }

    let text_encoding = match reader.read_u8("PMX text encoding")? {
        0 => TextEncoding::Utf16Le,
        1 => TextEncoding::Utf8,
        value => {
            return Err(FormatError::InvalidValue {
                context: "PMX text encoding",
                value: i64::from(value),
            });
        }
    };

    let extra_uv_count = reader.read_u8("PMX extra uv count")?;
    if extra_uv_count > 4 {
        return Err(FormatError::InvalidValue {
            context: "PMX extra uv count",
            value: i64::from(extra_uv_count),
        });
    }

    let index_sizes = PmxIndexSizes {
        vertex: read_index_size(reader, "PMX vertex index size")?,
        texture: read_index_size(reader, "PMX texture index size")?,
        material: read_index_size(reader, "PMX material index size")?,
        bone: read_index_size(reader, "PMX bone index size")?,
        morph: read_index_size(reader, "PMX morph index size")?,
        rigid_body: read_index_size(reader, "PMX rigid body index size")?,
    };

    if globals_count > 8 {
        reader.skip(usize::from(globals_count - 8), "PMX extra globals")?;
    }

    let globals = PmxGlobals {
        text_encoding,
        extra_uv_count,
        index_sizes,
    };
    let name_local = read_text(reader, &globals, limits, "PMX model name (local)")?;
    let name_universal = read_text(reader, &globals, limits, "PMX model name (universal)")?;
    let comment_local = read_text(reader, &globals, limits, "PMX comment (local)")?;
    let comment_universal = read_text(reader, &globals, limits, "PMX comment (universal)")?;

    Ok(PmxHeader {
        version,
        globals,
        name_local,
        name_universal,
        comment_local,
        comment_universal,
    })
}

fn parse_vertices(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxVertex>> {
    let count = reader.read_count(limits.max_vertices, "PMX vertices")?;
    let mut vertices = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let position = reader.read_vec3("PMX vertex position")?;
        let normal = reader.read_vec3("PMX vertex normal")?;
        let uv = reader.read_vec2("PMX vertex uv")?;
        let mut extra_uvs = Vec::with_capacity(usize::from(header.globals.extra_uv_count));
        for _ in 0..header.globals.extra_uv_count {
            extra_uvs.push(reader.read_vec4("PMX vertex extra uv")?);
        }
        let skin = parse_skin(reader, header)?;
        let edge_scale = reader.read_f32("PMX vertex edge scale")?;
        vertices.push(PmxVertex {
            position,
            normal,
            uv,
            extra_uvs,
            skin,
            edge_scale,
        });
    }
    Ok(vertices)
}

fn parse_skin(reader: &mut SafeReader<'_>, header: &PmxHeader) -> FormatResult<PmxSkin> {
    let bone_size = header.globals.index_sizes.bone;
    let deform_type = reader.read_u8("PMX vertex deform type")?;
    match deform_type {
        0 => Ok(PmxSkin::Bdef1 {
            bone: required_ref(reader, bone_size, "PMX vertex bone")?,
        }),
        1 => Ok(PmxSkin::Bdef2 {
            bones: [
                required_ref(reader, bone_size, "PMX vertex bone")?,
                required_ref(reader, bone_size, "PMX vertex bone")?,
            ],
            weight: reader.read_f32("PMX vertex weight")?,
        }),
        2 => Ok(PmxSkin::Bdef4 {
            bones: [
                required_ref(reader, bone_size, "PMX vertex bone")?,
                required_ref(reader, bone_size, "PMX vertex bone")?,
                required_ref(reader, bone_size, "PMX vertex bone")?,
                required_ref(reader, bone_size, "PMX vertex bone")?,
            ],
            weights: read_f32_array::<4>(reader, "PMX vertex weight")?,
        }),
        3 => Ok(PmxSkin::Sdef {
            bones: [
                required_ref(reader, bone_size, "PMX vertex bone")?,
                required_ref(reader, bone_size, "PMX vertex bone")?,
            ],
            weight: reader.read_f32("PMX vertex weight")?,
            c: reader.read_vec3("PMX SDEF c")?,
            r0: reader.read_vec3("PMX SDEF r0")?,
            r1: reader.read_vec3("PMX SDEF r1")?,
        }),
        4 => {
            if !header.version.is_2_1() {
                return Err(FormatError::Unsupported("QDEF vertex in PMX 2.0"));
            }
            Ok(PmxSkin::Qdef {
                bones: [
                    required_ref(reader, bone_size, "PMX vertex bone")?,
                    required_ref(reader, bone_size, "PMX vertex bone")?,
                    required_ref(reader, bone_size, "PMX vertex bone")?,
                    required_ref(reader, bone_size, "PMX vertex bone")?,
                ],
                weights: read_f32_array::<4>(reader, "PMX vertex weight")?,
            })
        }
        value => Err(FormatError::InvalidValue {
            context: "PMX vertex deform type",
            value: i64::from(value),
        }),
    }
}

fn parse_faces(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    vertex_count: usize,
    limits: &Limits,
) -> FormatResult<Vec<[u32; 3]>> {
    let index_count = reader.read_count(limits.max_indices, "PMX face indices")?;
    if !index_count.is_multiple_of(3) {
        return Err(FormatError::Malformed("PMX face indices"));
    }
    let mut faces = Vec::with_capacity(reader.bounded_capacity(index_count / 3));
    for _ in 0..index_count / 3 {
        let mut triangle = [0u32; 3];
        for index in &mut triangle {
            let vertex = reader.read_pmx_vertex_index(
                header.globals.index_sizes.vertex,
                "PMX face vertex index",
            )?;
            if vertex as usize >= vertex_count {
                return Err(FormatError::InvalidValue {
                    context: "PMX face vertex index",
                    value: i64::from(vertex),
                });
            }
            *index = vertex;
        }
        faces.push(triangle);
    }
    Ok(faces)
}

fn parse_textures(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<String>> {
    let count = reader.read_count(limits.max_textures, "PMX textures")?;
    let mut textures = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        textures.push(read_text(
            reader,
            &header.globals,
            limits,
            "PMX texture path",
        )?);
    }
    Ok(textures)
}

fn parse_materials(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxMaterial>> {
    let count = reader.read_count(limits.max_materials, "PMX materials")?;
    let sizes = header.globals.index_sizes;
    let mut materials = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(reader, &header.globals, limits, "PMX material name (local)")?;
        let name_universal = read_text(
            reader,
            &header.globals,
            limits,
            "PMX material name (universal)",
        )?;
        let diffuse = reader.read_vec4("PMX material diffuse")?;
        let specular = reader.read_vec3("PMX material specular")?;
        let specularity = reader.read_f32("PMX material specularity")?;
        let ambient = reader.read_vec3("PMX material ambient")?;
        let flags = reader.read_u8("PMX material flags")?;
        let edge_color = reader.read_vec4("PMX material edge color")?;
        let edge_scale = reader.read_f32("PMX material edge scale")?;
        let texture = reader.read_pmx_signed_index(sizes.texture, "PMX material texture")?;
        let environment =
            reader.read_pmx_signed_index(sizes.texture, "PMX material environment")?;
        let environment_mode = reader.read_u8("PMX material environment mode")?;
        let toon = match reader.read_u8("PMX material toon reference")? {
            0 => PmxToon::Texture(
                reader.read_pmx_signed_index(sizes.texture, "PMX material toon texture")?,
            ),
            1 => PmxToon::Internal(reader.read_u8("PMX material toon index")?),
            value => {
                return Err(FormatError::InvalidValue {
                    context: "PMX material toon reference",
                    value: i64::from(value),
                });
            }
        };
        let memo = read_text(reader, &header.globals, limits, "PMX material memo")?;
        let surface_count = reader.read_count(limits.max_indices, "PMX material surfaces")?;

        materials.push(PmxMaterial {
            name_local,
            name_universal,
            diffuse,
            specular,
            specularity,
            ambient,
            flags,
            edge_color,
            edge_scale,
            texture,
            environment,
            environment_mode,
            toon,
            memo,
            surface_count: surface_count as u32,
        });
    }
    Ok(materials)
}

fn parse_bones(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxBone>> {
    let count = reader.read_count(limits.max_bones, "PMX bones")?;
    let sizes = header.globals.index_sizes;
    let mut bones = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(reader, &header.globals, limits, "PMX bone name (local)")?;
        let name_universal =
            read_text(reader, &header.globals, limits, "PMX bone name (universal)")?;
        let position = reader.read_vec3("PMX bone position")?;
        let parent = reader.read_pmx_signed_index(sizes.bone, "PMX bone parent")?;
        let layer = reader.read_i32("PMX bone layer")?;
        let flags = reader.read_u16("PMX bone flags")?;

        let tail = if flags & bone_flags::INDEXED_TAIL != 0 {
            PmxBoneTail::Bone(reader.read_pmx_signed_index(sizes.bone, "PMX bone tail")?)
        } else {
            PmxBoneTail::Offset(reader.read_vec3("PMX bone tail offset")?)
        };

        let inherit =
            if flags & (bone_flags::INHERIT_ROTATION | bone_flags::INHERIT_TRANSLATION) != 0 {
                Some(PmxInherit {
                    parent: reader
                        .read_pmx_signed_index(sizes.bone, "PMX bone inherit parent")?,
                    weight: reader.read_f32("PMX bone inherit weight")?,
                })
            } else {
                None
            };

        let fixed_axis = if flags & bone_flags::FIXED_AXIS != 0 {
            Some(reader.read_vec3("PMX bone fixed axis")?)
        } else {
            None
        };

        let local_axis = if flags & bone_flags::LOCAL_AXIS != 0 {
            Some(PmxLocalAxis {
                x: reader.read_vec3("PMX bone local axis x")?,
                z: reader.read_vec3("PMX bone local axis z")?,
            })
        } else {
            None
        };

        let external_parent_key = if flags & bone_flags::EXTERNAL_PARENT != 0 {
            Some(reader.read_i32("PMX bone external parent")?)
        } else {
            None
        };

        let ik = if flags & bone_flags::IK != 0 {
            Some(parse_ik(reader, header, limits)?)
        } else {
            None
        };

        bones.push(PmxBone {
            name_local,
            name_universal,
            position,
            parent,
            layer,
            flags,
            tail,
            inherit,
            fixed_axis,
            local_axis,
            external_parent_key,
            ik,
        });
    }
    Ok(bones)
}

fn parse_ik(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<PmxIk> {
    let target = reader.read_pmx_signed_index(header.globals.index_sizes.bone, "PMX IK target")?;
    let loop_count = reader.read_i32("PMX IK loop count")?;
    let limit_radians = reader.read_f32("PMX IK limit")?;
    let link_count = reader.read_count(limits.max_ik_links, "PMX IK links")?;
    let mut links = Vec::with_capacity(reader.bounded_capacity(link_count));
    for _ in 0..link_count {
        let bone = required_ref(reader, header.globals.index_sizes.bone, "PMX IK link bone")?;
        let limits = match reader.read_u8("PMX IK link limit flag")? {
            0 => None,
            1 => Some([
                reader.read_vec3("PMX IK link limit min")?,
                reader.read_vec3("PMX IK link limit max")?,
            ]),
            value => {
                return Err(FormatError::InvalidValue {
                    context: "PMX IK link limit flag",
                    value: i64::from(value),
                });
            }
        };
        links.push(PmxIkLink { bone, limits });
    }
    Ok(PmxIk {
        target,
        loop_count,
        limit_radians,
        links,
    })
}

fn parse_morphs(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxMorph>> {
    let count = reader.read_count(limits.max_morphs, "PMX morphs")?;
    let sizes = header.globals.index_sizes;
    let mut morphs = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(reader, &header.globals, limits, "PMX morph name (local)")?;
        let name_universal = read_text(
            reader,
            &header.globals,
            limits,
            "PMX morph name (universal)",
        )?;
        let panel = reader.read_u8("PMX morph panel")?;
        let morph_type = reader.read_u8("PMX morph type")?;
        let offset_count = reader.read_count(limits.max_morph_offsets, "PMX morph offsets")?;
        let kind = match morph_type {
            0 => {
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(PmxGroupMorphOffset {
                        morph: required_ref(reader, sizes.morph, "PMX group morph index")?,
                        weight: reader.read_f32("PMX group morph weight")?,
                    });
                }
                PmxMorphKind::Group(offsets)
            }
            1 => {
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(PmxVertexMorphOffset {
                        vertex: reader
                            .read_pmx_vertex_index(sizes.vertex, "PMX vertex morph index")?,
                        offset: reader.read_vec3("PMX vertex morph offset")?,
                    });
                }
                PmxMorphKind::Vertex(offsets)
            }
            2 => {
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(PmxBoneMorphOffset {
                        bone: required_ref(reader, sizes.bone, "PMX bone morph index")?,
                        translation: reader.read_vec3("PMX bone morph translation")?,
                        rotation: reader.read_vec4("PMX bone morph rotation")?,
                    });
                }
                PmxMorphKind::Bone(offsets)
            }
            3..=7 => {
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(PmxUvMorphOffset {
                        vertex: reader.read_pmx_vertex_index(sizes.vertex, "PMX uv morph index")?,
                        offset: reader.read_vec4("PMX uv morph offset")?,
                    });
                }
                match morph_type {
                    3 => PmxMorphKind::Uv(offsets),
                    4 => PmxMorphKind::UvExt1(offsets),
                    5 => PmxMorphKind::UvExt2(offsets),
                    6 => PmxMorphKind::UvExt3(offsets),
                    _ => PmxMorphKind::UvExt4(offsets),
                }
            }
            8 => {
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(parse_material_morph_offset(reader, sizes.material)?);
                }
                PmxMorphKind::Material(offsets)
            }
            9 => {
                if !header.version.is_2_1() {
                    return Err(FormatError::Unsupported("flip morph in PMX 2.0"));
                }
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(PmxGroupMorphOffset {
                        morph: required_ref(reader, sizes.morph, "PMX flip morph index")?,
                        weight: reader.read_f32("PMX flip morph weight")?,
                    });
                }
                PmxMorphKind::Flip(offsets)
            }
            10 => {
                if !header.version.is_2_1() {
                    return Err(FormatError::Unsupported("impulse morph in PMX 2.0"));
                }
                let mut offsets = Vec::with_capacity(reader.bounded_capacity(offset_count));
                for _ in 0..offset_count {
                    offsets.push(PmxImpulseMorphOffset {
                        rigid_body: required_ref(
                            reader,
                            sizes.rigid_body,
                            "PMX impulse morph rigid body",
                        )?,
                        local: reader.read_u8("PMX impulse morph local")? != 0,
                        velocity: reader.read_vec3("PMX impulse morph velocity")?,
                        torque: reader.read_vec3("PMX impulse morph torque")?,
                    });
                }
                PmxMorphKind::Impulse(offsets)
            }
            value => {
                return Err(FormatError::InvalidValue {
                    context: "PMX morph type",
                    value: i64::from(value),
                });
            }
        };
        morphs.push(PmxMorph {
            name_local,
            name_universal,
            panel,
            kind,
        });
    }
    Ok(morphs)
}

fn parse_material_morph_offset(
    reader: &mut SafeReader<'_>,
    material_index_size: u8,
) -> FormatResult<PmxMaterialMorphOffset> {
    Ok(PmxMaterialMorphOffset {
        material: reader.read_pmx_signed_index(material_index_size, "PMX material morph index")?,
        operation: reader.read_u8("PMX material morph operation")?,
        diffuse: reader.read_vec4("PMX material morph diffuse")?,
        specular: reader.read_vec3("PMX material morph specular")?,
        specularity: reader.read_f32("PMX material morph specularity")?,
        ambient: reader.read_vec3("PMX material morph ambient")?,
        edge_color: reader.read_vec4("PMX material morph edge color")?,
        edge_scale: reader.read_f32("PMX material morph edge scale")?,
        texture_tint: reader.read_vec4("PMX material morph texture tint")?,
        environment_tint: reader.read_vec4("PMX material morph environment tint")?,
        toon_tint: reader.read_vec4("PMX material morph toon tint")?,
    })
}

fn parse_display_frames(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxDisplayFrame>> {
    let count = reader.read_count(limits.max_display_frames, "PMX display frames")?;
    let sizes = header.globals.index_sizes;
    let mut frames = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(
            reader,
            &header.globals,
            limits,
            "PMX display frame name (local)",
        )?;
        let name_universal = read_text(
            reader,
            &header.globals,
            limits,
            "PMX display frame name (universal)",
        )?;
        let special = reader.read_u8("PMX display frame special")? != 0;
        let item_count = reader.read_count(limits.max_display_items, "PMX display frame items")?;
        let mut items = Vec::with_capacity(reader.bounded_capacity(item_count));
        for _ in 0..item_count {
            let item_type = reader.read_u8("PMX display frame item type")?;
            let item = match item_type {
                0 => PmxDisplayItem::Bone(required_ref(
                    reader,
                    sizes.bone,
                    "PMX display frame bone",
                )?),
                1 => PmxDisplayItem::Morph(required_ref(
                    reader,
                    sizes.morph,
                    "PMX display frame morph",
                )?),
                value => {
                    return Err(FormatError::InvalidValue {
                        context: "PMX display frame item type",
                        value: i64::from(value),
                    });
                }
            };
            items.push(item);
        }
        frames.push(PmxDisplayFrame {
            name_local,
            name_universal,
            special,
            items,
        });
    }
    Ok(frames)
}

fn parse_rigid_bodies(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxRigidBody>> {
    let count = reader.read_count(limits.max_rigid_bodies, "PMX rigid bodies")?;
    let bone_size = header.globals.index_sizes.bone;
    let mut bodies = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(
            reader,
            &header.globals,
            limits,
            "PMX rigid body name (local)",
        )?;
        let name_universal = read_text(
            reader,
            &header.globals,
            limits,
            "PMX rigid body name (universal)",
        )?;
        let bone = reader.read_pmx_signed_index(bone_size, "PMX rigid body bone")?;
        let group = reader.read_u8("PMX rigid body group")?;
        let non_collision_mask = reader.read_u16("PMX rigid body mask")?;
        let shape = reader.read_u8("PMX rigid body shape")?;
        let size = reader.read_vec3("PMX rigid body size")?;
        let position = reader.read_vec3("PMX rigid body position")?;
        let rotation = reader.read_vec3("PMX rigid body rotation")?;
        let mass = reader.read_f32("PMX rigid body mass")?;
        let linear_damping = reader.read_f32("PMX rigid body linear damping")?;
        let angular_damping = reader.read_f32("PMX rigid body angular damping")?;
        let restitution = reader.read_f32("PMX rigid body restitution")?;
        let friction = reader.read_f32("PMX rigid body friction")?;
        let mode = reader.read_u8("PMX rigid body mode")?;
        bodies.push(PmxRigidBody {
            name_local,
            name_universal,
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

fn parse_joints(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxJoint>> {
    let count = reader.read_count(limits.max_joints, "PMX joints")?;
    let rb_size = header.globals.index_sizes.rigid_body;
    let mut joints = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(reader, &header.globals, limits, "PMX joint name (local)")?;
        let name_universal = read_text(
            reader,
            &header.globals,
            limits,
            "PMX joint name (universal)",
        )?;
        let joint_type = reader.read_u8("PMX joint type")?;
        let rigid_body_a = required_ref(reader, rb_size, "PMX joint rigid body a")?;
        let rigid_body_b = required_ref(reader, rb_size, "PMX joint rigid body b")?;
        let position = reader.read_vec3("PMX joint position")?;
        let rotation = reader.read_vec3("PMX joint rotation")?;
        let position_min = reader.read_vec3("PMX joint position min")?;
        let position_max = reader.read_vec3("PMX joint position max")?;
        let rotation_min = reader.read_vec3("PMX joint rotation min")?;
        let rotation_max = reader.read_vec3("PMX joint rotation max")?;
        let position_spring = reader.read_vec3("PMX joint position spring")?;
        let rotation_spring = reader.read_vec3("PMX joint rotation spring")?;
        joints.push(PmxJoint {
            name_local,
            name_universal,
            joint_type,
            rigid_body_a,
            rigid_body_b,
            position,
            rotation,
            position_min,
            position_max,
            rotation_min,
            rotation_max,
            position_spring,
            rotation_spring,
        });
    }
    Ok(joints)
}

fn parse_soft_bodies(
    reader: &mut SafeReader<'_>,
    header: &PmxHeader,
    limits: &Limits,
) -> FormatResult<Vec<PmxSoftBody>> {
    let count = reader.read_count(limits.max_soft_bodies, "PMX soft bodies")?;
    let sizes = header.globals.index_sizes;
    let mut bodies = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        let name_local = read_text(
            reader,
            &header.globals,
            limits,
            "PMX soft body name (local)",
        )?;
        let name_universal = read_text(
            reader,
            &header.globals,
            limits,
            "PMX soft body name (universal)",
        )?;
        let shape = reader.read_u8("PMX soft body shape")?;
        let material = reader.read_pmx_signed_index(sizes.material, "PMX soft body material")?;
        let group = reader.read_u8("PMX soft body group")?;
        let non_collision_mask = reader.read_u16("PMX soft body mask")?;
        let flags = reader.read_u8("PMX soft body flags")?;
        let b_link_distance = reader.read_i32("PMX soft body b-link distance")?;
        let cluster_count = reader.read_i32("PMX soft body cluster count")?;
        let total_mass = reader.read_f32("PMX soft body total mass")?;
        let margin = reader.read_f32("PMX soft body margin")?;
        let aero_model = reader.read_i32("PMX soft body aero model")?;
        let config = read_f32_array::<12>(reader, "PMX soft body config")?;
        let cluster = read_f32_array::<6>(reader, "PMX soft body cluster")?;
        let iteration = read_i32_array::<4>(reader, "PMX soft body iteration")?;
        let material_stiffness = read_f32_array::<3>(reader, "PMX soft body stiffness")?;

        let anchor_count = reader.read_count(limits.max_anchors, "PMX soft body anchors")?;
        let mut anchors = Vec::with_capacity(reader.bounded_capacity(anchor_count));
        for _ in 0..anchor_count {
            anchors.push(PmxSoftBodyAnchor {
                rigid_body: required_ref(reader, sizes.rigid_body, "PMX soft body anchor body")?,
                vertex: reader
                    .read_pmx_vertex_index(sizes.vertex, "PMX soft body anchor vertex")?,
                near_mode: reader.read_u8("PMX soft body anchor near mode")?,
            });
        }

        let pin_count = reader.read_count(limits.max_pins, "PMX soft body pins")?;
        let mut pins = Vec::with_capacity(reader.bounded_capacity(pin_count));
        for _ in 0..pin_count {
            pins.push(reader.read_pmx_vertex_index(sizes.vertex, "PMX soft body pin vertex")?);
        }

        bodies.push(PmxSoftBody {
            name_local,
            name_universal,
            shape,
            material,
            group,
            non_collision_mask,
            flags,
            b_link_distance,
            cluster_count,
            total_mass,
            margin,
            aero_model,
            config,
            cluster,
            iteration,
            material_stiffness,
            anchors,
            pins,
        });
    }
    Ok(bodies)
}

fn read_index_size(reader: &mut SafeReader<'_>, what: &'static str) -> FormatResult<u8> {
    let size = reader.read_u8(what)?;
    if matches!(size, 1 | 2 | 4) {
        Ok(size)
    } else {
        Err(FormatError::InvalidIndexSize(size))
    }
}

fn read_text(
    reader: &mut SafeReader<'_>,
    globals: &PmxGlobals,
    limits: &Limits,
    what: &'static str,
) -> FormatResult<String> {
    reader.read_pmx_text(globals.text_encoding, limits.max_string_bytes, what)
}

fn required_ref(reader: &mut SafeReader<'_>, size: u8, what: &'static str) -> FormatResult<u32> {
    reader
        .read_pmx_signed_index(size, what)?
        .ok_or(FormatError::InvalidValue {
            context: what,
            value: -1,
        })
}

fn read_f32_array<const N: usize>(
    reader: &mut SafeReader<'_>,
    what: &'static str,
) -> FormatResult<[f32; N]> {
    let mut values = [0.0f32; N];
    for value in &mut values {
        *value = reader.read_f32(what)?;
    }
    Ok(values)
}

fn read_i32_array<const N: usize>(
    reader: &mut SafeReader<'_>,
    what: &'static str,
) -> FormatResult<[i32; N]> {
    let mut values = [0i32; N];
    for value in &mut values {
        *value = reader.read_i32(what)?;
    }
    Ok(values)
}
