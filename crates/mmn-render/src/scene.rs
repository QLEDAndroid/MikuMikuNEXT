use std::path::{Path, PathBuf};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use mmn_core::SkeletonState;
use mmn_formats::pmd::PmdModel;
use mmn_formats::pmx::{PmxModel, PmxMorphKind, PmxSkin, PmxToon};

use crate::mme_adapter::{classify_material_name, extract_fx_params, EmdDocument, MaterialSidecar};
use crate::shader_pack::MaterialClass;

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
    /// x = normal_strength, y = emissive_intensity, z = roughness_override (<0 auto), w = metalness_override (<0 auto)
    pub pbr_params: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct RenderMaterial {
    pub name: String,
    pub material_class: MaterialClass,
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
    pub normal_path: Option<PathBuf>,
    pub roughness_path: Option<PathBuf>,
    pub metallic_path: Option<PathBuf>,
    pub ao_path: Option<PathBuf>,
    pub emissive_path: Option<PathBuf>,
    pub normal_strength: f32,
    pub emissive_intensity: f32,
    pub roughness_override: f32,
    pub metallic_override: f32,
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
                self.material_class.id_number() as f32,
            ],
            pbr_params: [
                if self.normal_path.is_some() {
                    self.normal_strength
                } else {
                    0.0
                },
                if self.emissive_path.is_some() {
                    self.emissive_intensity
                } else {
                    0.0
                },
                self.roughness_override,
                self.metallic_override,
            ],
        }
    }
}

/// Offsets locating a sub-scene appended into a composite [`RenderScene`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SceneSlice {
    pub vertex_offset: usize,
    pub vertex_count: usize,
    pub bone_offset: usize,
    pub bone_count: usize,
    pub material_offset: usize,
    pub material_count: usize,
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
            let mat_name = if !mat.name_local.is_empty() {
                mat.name_local.clone()
            } else {
                mat.name_universal.clone()
            };
            let tex_hint = resolve_tex(mat.texture)
                .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
                .unwrap_or_default();
            let auto_class = match classify_material_name(&mat_name) {
                MaterialClass::Default if !tex_hint.is_empty() => classify_material_name(&tex_hint),
                other => other,
            };
            materials.push(RenderMaterial {
                name: mat_name,
                material_class: auto_class,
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
                normal_path: None,
                roughness_path: None,
                metallic_path: None,
                ao_path: None,
                emissive_path: None,
                normal_strength: 1.0,
                emissive_intensity: 0.0,
                roughness_override: -1.0,
                metallic_override: -1.0,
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

            let auto_class = classify_material_name(&mat.texture);
            materials.push(RenderMaterial {
                name: format!("mat_{}", materials.len()),
                material_class: auto_class,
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
                normal_path: None,
                roughness_path: None,
                metallic_path: None,
                ao_path: None,
                emissive_path: None,
                normal_strength: 1.0,
                emissive_intensity: 0.0,
                roughness_override: -1.0,
                metallic_override: -1.0,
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
                name: "placeholder_floor".to_string(),
                material_class: MaterialClass::Default,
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
                normal_path: None,
                roughness_path: None,
                metallic_path: None,
                ao_path: None,
                emissive_path: None,
                normal_strength: 1.0,
                emissive_intensity: 0.0,
                roughness_override: -1.0,
                metallic_override: -1.0,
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
        for (morph, &raw_weight) in model.morphs.iter().zip(weights.iter()) {
            let weight = if raw_weight.is_finite() {
                raw_weight.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if weight <= 1e-6 {
                continue;
            }
            accumulate_morph_recursive(model, morph, weight, 0, &mut self.morph_deltas);
        }
    }

    /// Applies non-destructive `.mmnmat` TOML sidecar overrides onto matching materials.
    pub fn apply_mmnmat(&mut self, sidecar: &MaterialSidecar) -> usize {
        let mut applied = 0usize;
        for mat in &mut self.materials {
            let Some(ov) = sidecar.materials.get(&mat.name) else {
                continue;
            };
            if let Some(preset) = ov.preset.as_deref() {
                match preset.trim().to_ascii_lowercase().as_str() {
                    "skin" => mat.material_class = MaterialClass::Skin,
                    "hair" => mat.material_class = MaterialClass::Hair,
                    "eye" | "eyes" => {
                        mat.material_class = MaterialClass::Eye;
                        mat.draw_edge = false;
                    }
                    "cloth" => mat.material_class = MaterialClass::Cloth,
                    "satin" | "tights" | "stocking" => {
                        mat.material_class = MaterialClass::Tights;
                        mat.specularity = mat.specularity.max(24.0);
                    }
                    "clearcoat" | "gloss" => {
                        mat.material_class = MaterialClass::Tights;
                        mat.specularity = mat.specularity.max(64.0);
                    }
                    "metal" => {
                        mat.material_class = MaterialClass::Metal;
                        mat.specularity = mat.specularity.max(48.0);
                    }
                    "eyelash" => {
                        mat.material_class = MaterialClass::Default;
                        mat.draw_edge = false;
                        mat.double_sided = true;
                    }
                    "emissive" => {
                        mat.material_class = MaterialClass::Eye;
                        mat.ambient = [1.0, 1.0, 1.0];
                        mat.draw_edge = false;
                    }
                    "hidden" => {
                        mat.diffuse[3] = 0.0;
                        mat.draw_edge = false;
                    }
                    _ => {}
                }
            }
            if let Some(c) = ov.class {
                mat.material_class = c;
            }
            if ov.visible == Some(false) {
                mat.diffuse[3] = 0.0;
                mat.draw_edge = false;
            }
            if let Some(p) = &ov.albedo_tex {
                mat.texture_path = Some(PathBuf::from(p));
            }
            if let Some(p) = ov.normal_map.as_ref().or(ov.normal_tex.as_ref()) {
                mat.normal_path = Some(PathBuf::from(p));
            }
            if let Some(p) = &ov.roughness_map {
                mat.roughness_path = Some(PathBuf::from(p));
            }
            if let Some(p) = &ov.metallic_map {
                mat.metallic_path = Some(PathBuf::from(p));
            }
            if let Some(p) = &ov.ao_map {
                mat.ao_path = Some(PathBuf::from(p));
            }
            if let Some(p) = &ov.emissive_map {
                mat.emissive_path = Some(PathBuf::from(p));
            }
            if let Some(v) = ov.normal_strength.or(ov.normal_scale) {
                mat.normal_strength = v.clamp(0.0, 4.0);
            }
            if let Some(v) = ov.emissive_intensity {
                mat.emissive_intensity = v.max(0.0);
            }
            if let Some(v) = ov.roughness {
                mat.roughness_override = v.clamp(0.04, 1.0);
            }
            if let Some(v) = ov.metalness {
                mat.metallic_override = v.clamp(0.0, 1.0);
            }
            if let Some(v) = ov.double_sided {
                mat.double_sided = v;
            }
            if let Some(v) = ov.draw_edge {
                mat.draw_edge = v;
            }
            if let Some(v) = ov.edge_scale {
                mat.edge_scale = v.max(0.0);
            }
            applied += 1;
        }
        applied
    }

    /// Applies declarative `.fx` parameter overrides referenced by an `.emd` file.
    pub fn apply_emd(&mut self, emd: &EmdDocument, base_dir: Option<&Path>) -> usize {
        let mut applied = 0usize;
        for (idx, mat) in self.materials.iter_mut().enumerate() {
            let Some(rel_fx) = emd.effect_for_subset(idx) else {
                continue;
            };
            let fx_path = match base_dir {
                Some(dir) => dir.join(rel_fx),
                None => PathBuf::from(rel_fx),
            };
            let Ok(src) = std::fs::read_to_string(&fx_path) else {
                continue;
            };
            let params = extract_fx_params(&src);
            let fx_dir = fx_path.parent();
            if let Some(p) = &params.albedo_map {
                mat.texture_path = Some(match fx_dir {
                    Some(d) => d.join(p),
                    None => p.clone(),
                });
            }
            if let Some(p) = &params.toon_threshold_map {
                mat.toon_path = Some(match fx_dir {
                    Some(d) => d.join(p),
                    None => p.clone(),
                });
            }
            applied += 1;
        }
        applied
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

fn accumulate_morph_recursive(
    model: &PmxModel,
    morph: &mmn_formats::pmx::PmxMorph,
    weight: f32,
    depth: u8,
    deltas: &mut [[f32; 4]],
) {
    if depth > 4 || !weight.is_finite() || weight.abs() <= 1e-6 {
        return;
    }
    match &morph.kind {
        PmxMorphKind::Vertex(offsets) => {
            for off in offsets {
                if !off.offset[0].is_finite()
                    || !off.offset[1].is_finite()
                    || !off.offset[2].is_finite()
                {
                    continue;
                }
                if let Some(slot) = deltas.get_mut(off.vertex as usize) {
                    slot[0] += off.offset[0] * weight;
                    slot[1] += off.offset[1] * weight;
                    slot[2] += off.offset[2] * weight;
                }
            }
        }
        PmxMorphKind::Group(children) => {
            for child in children {
                let cw = if child.weight.is_finite() {
                    child.weight
                } else {
                    0.0
                };
                if let Some(target) = model.morphs.get(child.morph as usize) {
                    accumulate_morph_recursive(model, target, weight * cw, depth + 1, deltas);
                }
            }
        }
        _ => {}
    }
}

/// Appends `other` into `self` with shifted vertex/index/bone offsets for multi-model + stage rendering.
impl RenderScene {
    pub fn empty() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            materials: Vec::new(),
            bone_matrices: Vec::new(),
            morph_deltas: Vec::new(),
            bounds_min: Vec3::splat(f32::INFINITY),
            bounds_max: Vec3::splat(f32::NEG_INFINITY),
        }
    }

    pub fn append_scene(&mut self, other: &RenderScene) -> SceneSlice {
        let vertex_offset = self.vertices.len();
        let index_offset = self.indices.len() as u32;
        let bone_offset = self.bone_matrices.len();
        let material_offset = self.materials.len();

        for mut v in other.vertices.iter().copied() {
            for j in &mut v.joints {
                *j = j.saturating_add(bone_offset as u32);
            }
            self.vertices.push(v);
        }
        for &idx in &other.indices {
            self.indices.push(idx.saturating_add(vertex_offset as u32));
        }
        for mut m in other.materials.iter().cloned() {
            m.index_offset = m.index_offset.saturating_add(index_offset);
            self.materials.push(m);
        }
        self.bone_matrices.extend_from_slice(&other.bone_matrices);
        self.morph_deltas.extend_from_slice(&other.morph_deltas);
        if other.bounds_min.is_finite() {
            self.bounds_min = self.bounds_min.min(other.bounds_min);
        }
        if other.bounds_max.is_finite() {
            self.bounds_max = self.bounds_max.max(other.bounds_max);
        }
        SceneSlice {
            vertex_offset,
            vertex_count: other.vertices.len(),
            bone_offset,
            bone_count: other.bone_matrices.len(),
            material_offset,
            material_count: other.materials.len(),
        }
    }

    /// Updates only the bone matrices belonging to `slice` (for multi-actor scenes),
    /// applying an optional world-space translation `offset` to every bone matrix.
    pub fn update_slice_bones_offset(
        &mut self,
        slice: SceneSlice,
        skeleton: &SkeletonState,
        offset: Vec3,
    ) {
        let dst_end = (slice.bone_offset + slice.bone_count).min(self.bone_matrices.len());
        if slice.bone_offset >= dst_end {
            return;
        }
        let shift = Mat4::from_translation(offset);
        let dst = &mut self.bone_matrices[slice.bone_offset..dst_end];
        if skeleton.skin_matrices.is_empty() {
            dst[0] = shift.to_cols_array_2d();
        } else {
            for (out, m) in dst.iter_mut().zip(skeleton.skin_matrices.iter()) {
                *out = (shift * *m).to_cols_array_2d();
            }
        }
    }

    /// Applies vertex morph deltas strictly inside `slice`'s vertex range.
    pub fn apply_vertex_morphs_slice(
        &mut self,
        slice: SceneSlice,
        model: &PmxModel,
        weights: &[f32],
    ) {
        let v_end = (slice.vertex_offset + slice.vertex_count).min(self.morph_deltas.len());
        if slice.vertex_offset >= v_end {
            return;
        }
        let dst = &mut self.morph_deltas[slice.vertex_offset..v_end];
        dst.fill([0.0; 4]);
        for (morph, &raw_weight) in model.morphs.iter().zip(weights.iter()) {
            let weight = if raw_weight.is_finite() {
                raw_weight.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if weight <= 1e-6 {
                continue;
            }
            accumulate_morph_recursive(model, morph, weight, 0, dst);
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
