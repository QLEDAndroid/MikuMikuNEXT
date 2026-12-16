//! Morph (blend-shape) definitions and evaluation: Vertex, Bone, UV, Material, Group, and Flip.

use glam::{Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::skeleton::{scale_quat, BonePose};

const MAX_MORPH_DEPTH: usize = 16;

/// Vertex position offset for a single vertex.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VertexMorphOffset {
    pub vertex: usize,
    pub offset: Vec3,
}

/// Bone translation and rotation offset.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneMorphOffset {
    pub bone: usize,
    pub translation: Vec3,
    pub rotation: glam::Quat,
}

/// UV (channel 0) or extra-UV (channels 1..=4) offset for a vertex.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UvMorphOffset {
    pub vertex: usize,
    pub channel: u8,
    pub offset: Vec4,
}

/// How a material morph combines with the base material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaterialMorphOp {
    Multiply,
    Add,
}

/// Material property delta or multiplier.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MaterialMorphValues {
    pub diffuse: Vec4,
    pub specular: Vec3,
    pub specularity: f32,
    pub ambient: Vec3,
    pub edge_color: Vec4,
    pub edge_scale: f32,
    pub texture_tint: Vec4,
    pub environment_tint: Vec4,
    pub toon_tint: Vec4,
}

impl MaterialMorphValues {
    /// Multiplicative identity (all 1.0).
    pub const IDENTITY_MUL: Self = Self {
        diffuse: Vec4::ONE,
        specular: Vec3::ONE,
        specularity: 1.0,
        ambient: Vec3::ONE,
        edge_color: Vec4::ONE,
        edge_scale: 1.0,
        texture_tint: Vec4::ONE,
        environment_tint: Vec4::ONE,
        toon_tint: Vec4::ONE,
    };

    /// Additive identity (all 0.0).
    pub const IDENTITY_ADD: Self = Self {
        diffuse: Vec4::ZERO,
        specular: Vec3::ZERO,
        specularity: 0.0,
        ambient: Vec3::ZERO,
        edge_color: Vec4::ZERO,
        edge_scale: 0.0,
        texture_tint: Vec4::ZERO,
        environment_tint: Vec4::ZERO,
        toon_tint: Vec4::ZERO,
    };

    fn apply_mul(&mut self, rhs: &Self, weight: f32) {
        let lerp_f = |a: f32, b: f32| a * (1.0 + (b - 1.0) * weight);
        let lerp_v3 = |a: Vec3, b: Vec3| a * (Vec3::ONE + (b - Vec3::ONE) * weight);
        let lerp_v4 = |a: Vec4, b: Vec4| a * (Vec4::ONE + (b - Vec4::ONE) * weight);

        self.diffuse = lerp_v4(self.diffuse, rhs.diffuse);
        self.specular = lerp_v3(self.specular, rhs.specular);
        self.specularity = lerp_f(self.specularity, rhs.specularity);
        self.ambient = lerp_v3(self.ambient, rhs.ambient);
        self.edge_color = lerp_v4(self.edge_color, rhs.edge_color);
        self.edge_scale = lerp_f(self.edge_scale, rhs.edge_scale);
        self.texture_tint = lerp_v4(self.texture_tint, rhs.texture_tint);
        self.environment_tint = lerp_v4(self.environment_tint, rhs.environment_tint);
        self.toon_tint = lerp_v4(self.toon_tint, rhs.toon_tint);
    }

    fn apply_add(&mut self, rhs: &Self, weight: f32) {
        self.diffuse += rhs.diffuse * weight;
        self.specular += rhs.specular * weight;
        self.specularity += rhs.specularity * weight;
        self.ambient += rhs.ambient * weight;
        self.edge_color += rhs.edge_color * weight;
        self.edge_scale += rhs.edge_scale * weight;
        self.texture_tint += rhs.texture_tint * weight;
        self.environment_tint += rhs.environment_tint * weight;
        self.toon_tint += rhs.toon_tint * weight;
    }
}

/// Material morph offset targeting one material (`Some(idx)`) or all (`None`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MaterialMorphOffset {
    pub material: Option<usize>,
    pub op: MaterialMorphOp,
    pub values: MaterialMorphValues,
}

/// Sub-morph reference used by Group and Flip morphs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GroupMorphOffset {
    pub morph: usize,
    pub weight: f32,
}

/// Morph payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MorphKind {
    Vertex(Vec<VertexMorphOffset>),
    Bone(Vec<BoneMorphOffset>),
    Uv(Vec<UvMorphOffset>),
    Material(Vec<MaterialMorphOffset>),
    Group(Vec<GroupMorphOffset>),
    Flip(Vec<GroupMorphOffset>),
}

/// Named morph definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MorphDef {
    pub name: String,
    pub kind: MorphKind,
}

/// Accumulated morph outputs for one model instance.
#[derive(Debug, Clone, PartialEq)]
pub struct MorphEvalTarget {
    pub vertex_offsets: Vec<Vec3>,
    pub uv_offsets: [Vec<Vec4>; 5],
    pub bone_poses: Vec<BonePose>,
    pub material_mul: Vec<MaterialMorphValues>,
    pub material_add: Vec<MaterialMorphValues>,
}

impl MorphEvalTarget {
    /// Allocates zeroed/identity buffers for the given counts.
    pub fn new(vertex_count: usize, bone_count: usize, material_count: usize) -> Self {
        Self {
            vertex_offsets: vec![Vec3::ZERO; vertex_count],
            uv_offsets: std::array::from_fn(|_| vec![Vec4::ZERO; vertex_count]),
            bone_poses: vec![BonePose::default(); bone_count],
            material_mul: vec![MaterialMorphValues::IDENTITY_MUL; material_count],
            material_add: vec![MaterialMorphValues::IDENTITY_ADD; material_count],
        }
    }

    /// Resets accumulated morph offsets while preserving `bone_poses` base translation/rotation.
    pub fn clear_morph_accumulators(&mut self) {
        self.vertex_offsets.fill(Vec3::ZERO);
        for ch in &mut self.uv_offsets {
            ch.fill(Vec4::ZERO);
        }
        for pose in &mut self.bone_poses {
            pose.morph_translation = Vec3::ZERO;
            pose.morph_rotation = glam::Quat::IDENTITY;
        }
        self.material_mul.fill(MaterialMorphValues::IDENTITY_MUL);
        self.material_add.fill(MaterialMorphValues::IDENTITY_ADD);
    }
}

/// Evaluates all morphs with `weights` into `target`.
pub fn evaluate_morphs(morphs: &[MorphDef], weights: &[f32], target: &mut MorphEvalTarget) {
    target.clear_morph_accumulators();
    let count = morphs.len().min(weights.len());
    for (i, &w) in weights.iter().enumerate().take(count) {
        if w != 0.0 {
            apply_morph_recursive(morphs, i, w, 0, target);
        }
    }
}

fn apply_morph_recursive(
    morphs: &[MorphDef],
    morph_idx: usize,
    weight: f32,
    depth: usize,
    target: &mut MorphEvalTarget,
) {
    if depth >= MAX_MORPH_DEPTH || morph_idx >= morphs.len() || weight == 0.0 {
        return;
    }

    match &morphs[morph_idx].kind {
        MorphKind::Vertex(offsets) => {
            for o in offsets {
                if let Some(slot) = target.vertex_offsets.get_mut(o.vertex) {
                    *slot += o.offset * weight;
                }
            }
        }
        MorphKind::Bone(offsets) => {
            for o in offsets {
                if let Some(pose) = target.bone_poses.get_mut(o.bone) {
                    pose.morph_translation += o.translation * weight;
                    let scaled = scale_quat(o.rotation, weight);
                    pose.morph_rotation = (pose.morph_rotation * scaled).normalize();
                }
            }
        }
        MorphKind::Uv(offsets) => {
            for o in offsets {
                let ch = usize::from(o.channel);
                if let Some(buf) = target.uv_offsets.get_mut(ch) {
                    if let Some(slot) = buf.get_mut(o.vertex) {
                        *slot += o.offset * weight;
                    }
                }
            }
        }
        MorphKind::Material(offsets) => {
            for o in offsets {
                match o.material {
                    Some(mat_idx) => {
                        apply_material_offset(target, mat_idx, o.op, &o.values, weight)
                    }
                    None => {
                        for mat_idx in 0..target.material_mul.len() {
                            apply_material_offset(target, mat_idx, o.op, &o.values, weight);
                        }
                    }
                }
            }
        }
        MorphKind::Group(children) => {
            for child in children {
                apply_morph_recursive(
                    morphs,
                    child.morph,
                    weight * child.weight,
                    depth + 1,
                    target,
                );
            }
        }
        MorphKind::Flip(children) => {
            if !children.is_empty() && weight > 0.0 {
                let idx =
                    ((weight * children.len() as f32).floor() as usize).min(children.len() - 1);
                let child = children[idx];
                apply_morph_recursive(morphs, child.morph, child.weight, depth + 1, target);
            }
        }
    }
}

fn apply_material_offset(
    target: &mut MorphEvalTarget,
    mat_idx: usize,
    op: MaterialMorphOp,
    values: &MaterialMorphValues,
    weight: f32,
) {
    match op {
        MaterialMorphOp::Multiply => {
            if let Some(m) = target.material_mul.get_mut(mat_idx) {
                m.apply_mul(values, weight);
            }
        }
        MaterialMorphOp::Add => {
            if let Some(a) = target.material_add.get_mut(mat_idx) {
                a.apply_add(values, weight);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn vertex_bone_uv_material_and_group_morphs() {
        let morphs = vec![
            MorphDef {
                name: "vtx".into(),
                kind: MorphKind::Vertex(vec![VertexMorphOffset {
                    vertex: 1,
                    offset: Vec3::new(0.0, 2.0, 0.0),
                }]),
            },
            MorphDef {
                name: "bone".into(),
                kind: MorphKind::Bone(vec![BoneMorphOffset {
                    bone: 0,
                    translation: Vec3::new(2.0, 0.0, 0.0),
                    rotation: Quat::from_rotation_y(FRAC_PI_2),
                }]),
            },
            MorphDef {
                name: "uv".into(),
                kind: MorphKind::Uv(vec![UvMorphOffset {
                    vertex: 0,
                    channel: 0,
                    offset: Vec4::new(0.5, 0.25, 0.0, 0.0),
                }]),
            },
            MorphDef {
                name: "mat_mul".into(),
                kind: MorphKind::Material(vec![MaterialMorphOffset {
                    material: None,
                    op: MaterialMorphOp::Multiply,
                    values: MaterialMorphValues {
                        diffuse: Vec4::new(0.0, 1.0, 1.0, 1.0),
                        ..MaterialMorphValues::IDENTITY_MUL
                    },
                }]),
            },
            MorphDef {
                name: "group".into(),
                kind: MorphKind::Group(vec![
                    GroupMorphOffset {
                        morph: 0,
                        weight: 0.5,
                    },
                    GroupMorphOffset {
                        morph: 1,
                        weight: 0.5,
                    },
                ]),
            },
        ];

        let mut target = MorphEvalTarget::new(2, 1, 2);
        let weights = [0.0, 0.0, 1.0, 0.5, 1.0];
        evaluate_morphs(&morphs, &weights, &mut target);

        // Group drove vertex 1 by 0.5 * 2.0 = 1.0
        assert!((target.vertex_offsets[1] - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-5);
        // Group drove bone 0 by 0.5
        assert!(
            (target.bone_poses[0].morph_translation - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-5
        );
        assert!(
            target.bone_poses[0]
                .morph_rotation
                .angle_between(Quat::from_rotation_y(FRAC_PI_2 * 0.5))
                < 1e-4
        );
        // UV channel 0
        assert!((target.uv_offsets[0][0] - Vec4::new(0.5, 0.25, 0.0, 0.0)).length() < 1e-5);
        // Material multiply applied to all materials (diffuse.x lerped from 1.0 to 0.0 at 0.5 => 0.5)
        assert!((target.material_mul[0].diffuse.x - 0.5).abs() < 1e-5);
        assert!((target.material_mul[1].diffuse.x - 0.5).abs() < 1e-5);
    }

    #[test]
    fn flip_morph_selects_step_and_cyclic_group_is_bounded() {
        let morphs = vec![
            MorphDef {
                name: "a".into(),
                kind: MorphKind::Vertex(vec![VertexMorphOffset {
                    vertex: 0,
                    offset: Vec3::X,
                }]),
            },
            MorphDef {
                name: "b".into(),
                kind: MorphKind::Vertex(vec![VertexMorphOffset {
                    vertex: 0,
                    offset: Vec3::Y,
                }]),
            },
            MorphDef {
                name: "flip".into(),
                kind: MorphKind::Flip(vec![
                    GroupMorphOffset {
                        morph: 0,
                        weight: 1.0,
                    },
                    GroupMorphOffset {
                        morph: 1,
                        weight: 1.0,
                    },
                ]),
            },
            MorphDef {
                name: "cycle".into(),
                kind: MorphKind::Group(vec![GroupMorphOffset {
                    morph: 3,
                    weight: 1.0,
                }]),
            },
        ];

        let mut target = MorphEvalTarget::new(1, 0, 0);
        evaluate_morphs(&morphs, &[0.0, 0.0, 0.75, 1.0], &mut target);
        assert!((target.vertex_offsets[0] - Vec3::Y).length() < 1e-5);
    }
}
