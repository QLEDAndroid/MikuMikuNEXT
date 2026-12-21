use std::path::{Path, PathBuf};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use mmn_core::SkeletonState;
use mmn_formats::pmd::PmdModel;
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
    /// Returns true if this material requires the transparent pass (`diffuse.a < 0.999`
    /// or its diffuse texture contains non-opaque alpha pixels).
    pub fn is_transparent(&self, texture_has_alpha: bool) -> bool {
        self.diffuse[3] < 0.999 || texture_has_alpha
    }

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
    pub fn from_pmx(model: &PmxModel, skeleton: &SkeletonState, base_dir: Option<&Path>) -> Self {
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
                let uv2 = v.extra_uvs.first().copied().unwrap_or([0.0; 4]);
                BaseVertex {
                    pos_edge: [v.position[0], v.position[1], v.position[2], v.edge_scale],
                    normal_pad: [v.normal[0], v.normal[1], v.normal[2], 0.0],
                    uv_pad: [v.uv[0], v.uv[1], uv2[0], uv2[1]],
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
                diffuse: srgb4_to_linear(mat.diffuse),
                specular: srgb3_to_linear(mat.specular),
                specularity: mat.specularity,
                ambient: soft_ambient_to_linear(mat.ambient),
                edge_color: srgb4_to_linear(mat.edge_color),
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

    /// Bridges a parsed legacy `.pmd` model and evaluated skeleton into a `RenderScene`.
    pub fn from_pmd(model: &PmdModel, skeleton: &SkeletonState, base_dir: Option<&Path>) -> Self {
        let mut bounds_min = Vec3::splat(f32::INFINITY);
        let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);

        let vertices: Vec<BaseVertex> = model
            .vertices
            .iter()
            .map(|v| {
                let p = Vec3::from_array(v.position);
                bounds_min = bounds_min.min(p);
                bounds_max = bounds_max.max(p);
                let (joints, weights) = match v.secondary_bone() {
                    Some(b1) => (
                        [v.bone_indices[0] as u32, b1 as u32, 0, 0],
                        [v.weight, 1.0 - v.weight, 0.0, 0.0],
                    ),
                    None => ([v.bone_indices[0] as u32, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
                };
                BaseVertex {
                    pos_edge: [
                        v.position[0],
                        v.position[1],
                        v.position[2],
                        if v.edge == 0 { 1.0 } else { 0.0 },
                    ],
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
            indices.extend_from_slice(&[tri[0] as u32, tri[1] as u32, tri[2] as u32]);
        }

        let resolve_rel = |rel: &str| -> Option<PathBuf> {
            let trimmed = rel.trim();
            if trimmed.is_empty() {
                return None;
            }
            let normalized = trimmed.replace('\\', "/");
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
            let count = mat.face_index_count.min(remaining);

            let (texture_path, sphere_path, environment_mode) =
                split_pmd_texture(&mat.texture, &resolve_rel);

            let (toon_path, internal_toon) = if mat.toon_index >= 0 {
                let idx = mat.toon_index as usize;
                let path = model.toon_textures.get(idx).and_then(|s| resolve_rel(s));
                (path, Some(mat.toon_index as u8))
            } else {
                (None, None)
            };

            materials.push(RenderMaterial {
                diffuse: srgb4_to_linear(mat.diffuse),
                specular: srgb3_to_linear(mat.specular),
                specularity: mat.shininess,
                ambient: soft_ambient_to_linear(mat.ambient),
                edge_color: [0.0, 0.0, 0.0, 1.0],
                edge_scale: if mat.edge != 0 { 1.0 } else { 0.0 },
                double_sided: mat.diffuse[3] < 0.999,
                draw_edge: mat.edge != 0,
                index_offset: cursor,
                index_count: count,
                texture_path,
                toon_path,
                internal_toon,
                sphere_path,
                environment_mode,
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

    /// Fallback ground-grid / placeholder quad scene when no `--model` is supplied.
    pub fn placeholder_scene() -> Self {
        let vertices = vec![
            BaseVertex {
                pos_edge: [-8.0, 0.0, -8.0, 1.0],
                normal_pad: [0.0, 1.0, 0.0, 0.0],
                uv_pad: [0.0, 0.0, 0.0, 0.0],
                joints: [0; 4],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [-8.0, 0.0, 8.0, 1.0],
                normal_pad: [0.0, 1.0, 0.0, 0.0],
                uv_pad: [0.0, 1.0, 0.0, 0.0],
                joints: [0; 4],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [8.0, 0.0, 8.0, 1.0],
                normal_pad: [0.0, 1.0, 0.0, 0.0],
                uv_pad: [1.0, 1.0, 0.0, 0.0],
                joints: [0; 4],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [8.0, 0.0, -8.0, 1.0],
                normal_pad: [0.0, 1.0, 0.0, 0.0],
                uv_pad: [1.0, 0.0, 0.0, 0.0],
                joints: [0; 4],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
        ];
        Self {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            materials: vec![RenderMaterial {
                diffuse: [0.22, 0.25, 0.30, 1.0],
                specular: [0.1, 0.1, 0.1],
                specularity: 8.0,
                ambient: [0.5, 0.5, 0.55],
                edge_color: [0.1, 0.7, 0.75, 1.0],
                edge_scale: 0.5,
                double_sided: true,
                draw_edge: true,
                index_offset: 0,
                index_count: 6,
                texture_path: None,
                toon_path: None,
                internal_toon: None,
                sphere_path: None,
                environment_mode: 0,
            }],
            bone_matrices: vec![Mat4::IDENTITY.to_cols_array_2d()],
            morph_deltas: vec![[0.0; 4]; 4],
            bounds_min: Vec3::new(-8.0, 0.0, -8.0),
            bounds_max: Vec3::new(8.0, 10.0, 8.0),
        }
    }

    pub fn update_skeleton(&mut self, skeleton: &SkeletonState) {
        self.bone_matrices.clear();
        if skeleton.skin_matrices.is_empty() {
            self.bone_matrices.push(Mat4::IDENTITY.to_cols_array_2d());
        } else {
            self.bone_matrices
                .extend(skeleton.skin_matrices.iter().map(|m| m.to_cols_array_2d()));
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

/// Partitions material indices into `(opaque, transparent)` while preserving MMD draw order.
pub fn partition_material_draws(
    materials: &[RenderMaterial],
    texture_has_alpha: &[bool],
) -> (Vec<usize>, Vec<usize>) {
    let mut opaque = Vec::new();
    let mut transparent = Vec::new();
    for (idx, mat) in materials.iter().enumerate() {
        let tex_alpha = texture_has_alpha.get(idx).copied().unwrap_or(false);
        if mat.is_transparent(tex_alpha) {
            transparent.push(idx);
        } else {
            opaque.push(idx);
        }
    }
    (opaque, transparent)
}

fn split_pmd_texture(
    raw: &str,
    resolve: &impl Fn(&str) -> Option<PathBuf>,
) -> (Option<PathBuf>, Option<PathBuf>, u8) {
    let sphere_mode_for = |name: &str| -> u8 {
        let lower = name.trim().to_ascii_lowercase();
        if lower.ends_with(".spa") {
            2
        } else if lower.ends_with(".sph") {
            1
        } else {
            0
        }
    };

    if let Some((a, b)) = raw.split_once('*') {
        let mode = sphere_mode_for(b);
        let tex = resolve(a);
        let sphere = if mode > 0 { resolve(b) } else { None };
        (tex, sphere, mode)
    } else {
        let mode = sphere_mode_for(raw);
        if mode > 0 {
            (None, resolve(raw), mode)
        } else {
            (resolve(raw), None, 0)
        }
    }
}

fn skin_to_joints_weights(skin: &PmxSkin) -> ([u32; 4], [f32; 4]) {
    match *skin {
        PmxSkin::Bdef1 { bone } => ([bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
        PmxSkin::Bdef2 { bones, weight } => {
            ([bones[0], bones[1], 0, 0], [weight, 1.0 - weight, 0.0, 0.0])
        }
        PmxSkin::Bdef4 { bones, weights } | PmxSkin::Qdef { bones, weights } => (bones, weights),
        // Batch 1 SDEF fallback to linear blend skinning.
        PmxSkin::Sdef { bones, weight, .. } => {
            ([bones[0], bones[1], 0, 0], [weight, 1.0 - weight, 0.0, 0.0])
        }
    }
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.0 {
        0.0
    } else if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn srgb3_to_linear(rgb: [f32; 3]) -> [f32; 3] {
    [
        srgb_to_linear(rgb[0]),
        srgb_to_linear(rgb[1]),
        srgb_to_linear(rgb[2]),
    ]
}

#[inline]
fn srgb4_to_linear(rgba: [f32; 4]) -> [f32; 4] {
    [
        srgb_to_linear(rgba[0]),
        srgb_to_linear(rgba[1]),
        srgb_to_linear(rgba[2]),
        rgba[3],
    ]
}

/// Keeps PMX/PMD ambient soft in linear space so face/skin shadows match Legacy MMD DX9.
#[inline]
fn soft_ambient_to_linear(rgb: [f32; 3]) -> [f32; 3] {
    [
        srgb_to_linear(rgb[0]).max(rgb[0] * 0.65),
        srgb_to_linear(rgb[1]).max(rgb[1] * 0.65),
        srgb_to_linear(rgb[2]).max(rgb[2] * 0.65),
    ]
}
