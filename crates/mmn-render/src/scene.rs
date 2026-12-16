use std::path::{Path, PathBuf};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use mmn_core::SkeletonState;
use mmn_formats::pmx::{PmxModel, PmxMorphKind, PmxSkin, PmxToon};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct BaseVertex {
    pub pos_edge: [f32; 4],
    pub normal_pad: [f32; 4],
    pub uv_pad: [f32; 4],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SkinnedVertex {
    pub pos_edge: [f32; 4],
    pub normal_pad: [f32; 4],
    pub uv_pad: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MaterialUniform {
    pub diffuse: [f32; 4],
    pub specular_power: [f32; 4],
    pub ambient_env: [f32; 4],
    pub edge_color: [f32; 4],
    pub flags_edge_scale: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct RenderMaterial {
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub specularity: f32,
    pub ambient: [f32; 3],
    pub edge_color: [f32; 4],
    pub edge_scale: f32,
    pub double_sided: bool,
    pub draw_edge: bool,
    pub index_offset: u32,
    pub index_count: u32,
    pub texture_path: Option<PathBuf>,
    pub toon_path: Option<PathBuf>,
    pub internal_toon: Option<u8>,
    pub sphere_path: Option<PathBuf>,
    pub environment_mode: u8,
}

impl RenderMaterial {
    pub fn to_uniform(&self) -> MaterialUniform {
        MaterialUniform {
            diffuse: self.diffuse,
            specular_power: [
                self.specular[0],
                self.specular[1],
                self.specular[2],
                self.specularity,
            ],
            ambient_env: [
                self.ambient[0],
                self.ambient[1],
                self.ambient[2],
                self.environment_mode as f32,
            ],
            edge_color: self.edge_color,
            flags_edge_scale: [
                self.edge_scale,
                if self.draw_edge { 1.0 } else { 0.0 },
                if self.sphere_path.is_some() { 1.0 } else { 0.0 },
                0.0,
            ],
        }
    }
}

/// CPU-side renderable scene bridged from `mmn_formats::pmx::PmxModel` and `mmn_core::SkeletonState`.
#[derive(Debug, Clone)]
pub struct RenderScene {
    pub vertices: Vec<BaseVertex>,
    pub indices: Vec<u32>,
    pub materials: Vec<RenderMaterial>,
    pub bone_matrices: Vec<[[f32; 4]; 4]>,
    pub morph_deltas: Vec<[f32; 4]>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl RenderScene {
    pub fn from_pmx(
        model: &PmxModel,
        skeleton: &SkeletonState,
        base_dir: Option<&Path>,
    ) -> Self {
        let mut bounds_min = Vec3::splat(f32::INFINITY);
        let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);

        let vertices: Vec<BaseVertex> = model
            .vertices
            .iter()
            .map(|v| {
                let p = Vec3::from_array(v.position);
                bounds_min = bounds_min.min(p);
                bounds_max = bounds_max.max(p);
                let (joints, weights) = skin_to_joints_weights(&v.skin);
                BaseVertex {
                    pos_edge: [v.position[0], v.position[1], v.position[2], v.edge_scale],
                    normal_pad: [v.normal[0], v.normal[1], v.normal[2], 0.0],
                    uv_pad: [v.uv[0], v.uv[1], 0.0, 0.0],
                    joints,
                    weights,
                }
            })
            .collect();

        if vertices.is_empty() {
            bounds_min = Vec3::new(-1.0, 0.0, -1.0);
            bounds_max = Vec3::new(1.0, 20.0, 1.0);
        }

        let mut indices = Vec::with_capacity(model.faces.len() * 3);
        for tri in &model.faces {
            indices.extend_from_slice(tri);
        }

        let resolve_tex = |idx: Option<u32>| -> Option<PathBuf> {
            let rel = idx.and_then(|i| model.textures.get(i as usize))?;
            if rel.is_empty() {
                return None;
            }
            let normalized = rel.replace('\\', "/");
            Some(match base_dir {
                Some(dir) => dir.join(normalized),
                None => PathBuf::from(normalized),
            })
        };

        let mut materials = Vec::with_capacity(model.materials.len());
        let mut cursor = 0_u32;
        let total_indices = indices.len() as u32;

        for mat in &model.materials {
            let remaining = total_indices.saturating_sub(cursor);
            let count = mat.surface_count.min(remaining);
            let (toon_path, internal_toon) = match mat.toon {
                PmxToon::Texture(idx) => (resolve_tex(idx), None),
                PmxToon::Internal(idx) => (None, Some(idx)),
            };
            materials.push(RenderMaterial {
                diffuse: mat.diffuse,
                specular: mat.specular,
                specularity: mat.specularity,
                ambient: mat.ambient,
                edge_color: mat.edge_color,
                edge_scale: mat.edge_scale,
                double_sided: (mat.flags & 0x01) != 0,
                draw_edge: (mat.flags & 0x10) != 0 && mat.edge_scale > 0.0,
                index_offset: cursor,
                index_count: count,
                texture_path: resolve_tex(mat.texture),
                toon_path,
                internal_toon,
                sphere_path: resolve_tex(mat.environment),
                environment_mode: mat.environment_mode,
            });
            cursor = cursor.saturating_add(count);
        }

        let morph_deltas = vec![[0.0; 4]; vertices.len()];
        let mut scene = Self {
            vertices,
            indices,
            materials,
            bone_matrices: Vec::new(),
            morph_deltas,
            bounds_min,
            bounds_max,
        };
        scene.update_skeleton(skeleton);
        scene
    }

    pub fn update_skeleton(&mut self, skeleton: &SkeletonState) {
        if skeleton.skin_matrices.is_empty() {
            self.bone_matrices = vec![Mat4::IDENTITY.to_cols_array_2d()];
        } else {
            self.bone_matrices = skeleton
                .skin_matrices
                .iter()
                .map(|m| m.to_cols_array_2d())
                .collect();
        }
    }

    pub fn apply_vertex_morphs(&mut self, model: &PmxModel, weights: &[f32]) {
        self.morph_deltas.fill([0.0; 4]);
        for (morph, &weight) in model.morphs.iter().zip(weights.iter()) {
            if weight.abs() <= 1e-6 {
                continue;
            }
            if let PmxMorphKind::Vertex(offsets) = &morph.kind {
                for off in offsets {
                    if let Some(slot) = self.morph_deltas.get_mut(off.vertex as usize) {
                        slot[0] += off.offset[0] * weight;
                        slot[1] += off.offset[1] * weight;
                        slot[2] += off.offset[2] * weight;
                    }
                }
            }
        }
    }
}

fn skin_to_joints_weights(skin: &PmxSkin) -> ([u32; 4], [f32; 4]) {
    match *skin {
        PmxSkin::Bdef1 { bone } => ([bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
        PmxSkin::Bdef2 { bones, weight } => (
            [bones[0], bones[1], 0, 0],
            [weight, 1.0 - weight, 0.0, 0.0],
        ),
        PmxSkin::Bdef4 { bones, weights } | PmxSkin::Qdef { bones, weights } => (bones, weights),
        // Batch 1 SDEF fallback to linear blend skinning.
        PmxSkin::Sdef { bones, weight, .. } => (
            [bones[0], bones[1], 0, 0],
            [weight, 1.0 - weight, 0.0, 0.0],
        ),
    }
}
