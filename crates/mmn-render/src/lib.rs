//! Built-in Raycast deferred PBR + anime/NPR renderer (`wgpu` / WGSL)
//! and `ray-mmd-reforge` compatibility importer (`ray.conf`, controller `.pmx`, `material_*.fx`).

pub mod camera;
pub mod context;
pub mod mme_adapter;
pub mod renderer;
pub mod scene;
pub mod shader_pack;
pub mod texture;

use std::path::Path;
use std::str::FromStr;

use image::RgbaImage;
use mmn_core::SkeletonState;
use mmn_formats::pmd::PmdModel;
use mmn_formats::pmx::PmxModel;
use serde::{Deserialize, Serialize};

pub use camera::{OrbitCamera, VmdCameraTrack};
pub use context::{RenderContext, RenderError};
pub use glam;
pub use image;
pub use mme_adapter::{
    bind_controller_morphs, classify_material_name, extract_fx_params, is_placeholder_fx_tex,
    ControllerUniforms, EmdDocument, EmmDocument, FxExtractedParams, FxFormat, MaterialOverride,
    MaterialSidecar, MmeAdapterError, SceneSettings,
};
pub use pollster;
pub use renderer::{GpuScene, HdrTargets, MmdRenderer};
pub use scene::{
    partition_material_draws, BaseVertex, RenderMaterial, RenderScene, SceneSlice, SkinnedVertex,
};
pub use shader_pack::{
    load_pack_wgsl_source, resolve_shader_pack_dir, validate_shader_pack_dir, validate_wgsl_source,
    MaterialClass, MmnMaterial, ShaderPackError, ShaderPackManifest, ShaderPackRegistry,
    ShaderPackReport,
};
pub use texture::{
    compute_has_alpha, decode_dds, decode_gif, decode_texture_bytes, load_texture_file,
    AnimatedTexture, DecodedTexture, TextureDecodeError,
};
pub use wgpu;

/// Active viewport / snapshot shading pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShaderMode {
    /// Fast anime toon baseline pipeline.
    #[default]
    Toon,
    /// Built-in Lite Raycast PBR + anime/NPR hybrid pipeline (ADR-006, ADR-011).
    Raycast,
}

impl FromStr for ShaderMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "toon" => Ok(Self::Toon),
            "raycast" => Ok(Self::Raycast),
            other => Err(format!(
                "invalid shader mode '{other}' (expected 'toon' or 'raycast')"
            )),
        }
    }
}

impl ShaderMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toon => "toon",
            Self::Raycast => "raycast",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToneMapMode {
    Linear,
    Reinhard,
    Filmic,
    Aces,
    RayMmdLegacy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaycastSettings {
    pub shadow_cascade_res: u32,
    pub ssao_enabled: bool,
    pub ssr_enabled: bool,
    pub volumetric_fog_enabled: bool,
    pub bloom_intensity: f32,
    pub exposure: f32,
    pub tonemap: ToneMapMode,
}

impl Default for RaycastSettings {
    fn default() -> Self {
        Self::lite_default()
    }
}

impl RaycastSettings {
    /// Lightweight default tuned for low-end PCs and integrated GPUs (ADR-011).
    pub fn lite_default() -> Self {
        Self {
            shadow_cascade_res: 1024,
            ssao_enabled: false,
            ssr_enabled: false,
            volumetric_fog_enabled: false,
            bloom_intensity: 0.2,
            exposure: 1.05,
            tonemap: ToneMapMode::Aces,
        }
    }

    /// Higher-quality offline export preset.
    pub fn high_preset() -> Self {
        Self {
            shadow_cascade_res: 2048,
            ssao_enabled: true,
            ssr_enabled: false,
            volumetric_fog_enabled: true,
            bloom_intensity: 0.35,
            exposure: 1.0,
            tonemap: ToneMapMode::Aces,
        }
    }
}

/// Renders a single headless PNG snapshot of a pre-built `RenderScene`.
pub fn render_scene_snapshot(
    scene: &RenderScene,
    width: u32,
    height: u32,
) -> Result<RgbaImage, RenderError> {
    render_scene_snapshot_with_mode(scene, width, height, ShaderMode::Toon)
}

/// Renders a single headless PNG snapshot of a pre-built `RenderScene` with a chosen shader mode.
pub fn render_scene_snapshot_with_mode(
    scene: &RenderScene,
    width: u32,
    height: u32,
    shader_mode: ShaderMode,
) -> Result<RgbaImage, RenderError> {
    let ctx = RenderContext::new_headless()?;
    let renderer =
        MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb).with_shader_mode(shader_mode);
    let gpu_scene = renderer.upload_scene(&ctx, scene);
    let camera = OrbitCamera::frame_bounds(
        scene.bounds_min,
        scene.bounds_max,
        width as f32 / height.max(1) as f32,
    );
    renderer.render_to_image(&ctx, &gpu_scene, &camera, width, height)
}

/// Renders a single headless PNG snapshot of a PMX model framed by an orbit camera.
pub fn render_pmx_snapshot(
    model: &PmxModel,
    skeleton: &SkeletonState,
    base_dir: Option<&Path>,
    width: u32,
    height: u32,
) -> Result<RgbaImage, RenderError> {
    render_pmx_snapshot_with_mode(model, skeleton, base_dir, width, height, ShaderMode::Toon)
}

/// Renders a single headless PNG snapshot of a PMX model with a chosen shader mode.
pub fn render_pmx_snapshot_with_mode(
    model: &PmxModel,
    skeleton: &SkeletonState,
    base_dir: Option<&Path>,
    width: u32,
    height: u32,
    shader_mode: ShaderMode,
) -> Result<RgbaImage, RenderError> {
    let scene = RenderScene::from_pmx(model, skeleton, base_dir);
    render_scene_snapshot_with_mode(&scene, width, height, shader_mode)
}

/// Renders a single headless PNG snapshot of a PMD model framed by an orbit camera.
pub fn render_pmd_snapshot(
    model: &PmdModel,
    skeleton: &SkeletonState,
    base_dir: Option<&Path>,
    width: u32,
    height: u32,
) -> Result<RgbaImage, RenderError> {
    render_pmd_snapshot_with_mode(model, skeleton, base_dir, width, height, ShaderMode::Toon)
}

/// Renders a single headless PNG snapshot of a PMD model with a chosen shader mode.
pub fn render_pmd_snapshot_with_mode(
    model: &PmdModel,
    skeleton: &SkeletonState,
    base_dir: Option<&Path>,
    width: u32,
    height: u32,
    shader_mode: ShaderMode,
) -> Result<RgbaImage, RenderError> {
    let scene = RenderScene::from_pmd(model, skeleton, base_dir);
    render_scene_snapshot_with_mode(&scene, width, height, shader_mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec3};
    use image::ImageFormat;
    use std::io::Cursor;

    #[test]
    fn headless_rigged_quad_renders_png_without_validation_errors() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);

        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);

        let vertices = vec![
            BaseVertex {
                pos_edge: [-1.0, -1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [0.0, 1.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [-1.0, 1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [0.0, 0.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [1.0, 1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [1.0, 0.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [1.0, -1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [1.0, 1.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
        ];

        let scene = RenderScene {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            materials: vec![RenderMaterial {
                name: "quad".to_string(),
                material_class: MaterialClass::Cloth,
                diffuse: [0.2, 0.85, 0.75, 1.0],
                specular: [0.2, 0.2, 0.2],
                specularity: 16.0,
                ambient: [0.4, 0.4, 0.4],
                edge_color: [0.0, 0.0, 0.0, 1.0],
                edge_scale: 1.0,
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
            bone_matrices: vec![Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0)).to_cols_array_2d()],
            morph_deltas: vec![[0.0; 4]; 4],
            bounds_min: Vec3::new(-1.0, -1.0, 0.0),
            bounds_max: Vec3::new(1.0, 1.0, 0.0),
        };

        let gpu_scene = renderer.upload_scene(&ctx, &scene);
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);
        let img = renderer
            .render_to_image(&ctx, &gpu_scene, &camera, 128, 128)
            .expect("render_to_image");

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error: {validation_err:?}"
        );

        let center = img.get_pixel(64, 64).0;
        let corner = img.get_pixel(0, 0).0;
        assert_ne!(
            center, corner,
            "expected rendered quad at center ({center:?}) to differ from background ({corner:?})"
        );

        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .expect("encode PNG");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn hundred_cycle_load_unload_has_no_validation_errors() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);

        for i in 0..100 {
            let mut scene = RenderScene::placeholder_scene();
            scene.morph_deltas[0] = [0.0, (i % 5) as f32 * 0.05, 0.0, 0.0];
            let gpu_scene = renderer.upload_scene(&ctx, &scene);
            let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);
            let img = renderer
                .render_to_image(&ctx, &gpu_scene, &camera, 64, 64)
                .expect("render cycle");
            assert_eq!(img.dimensions(), (64, 64));
            drop(gpu_scene);
        }

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error across 100 cycles: {validation_err:?}"
        );
    }

    #[test]
    fn edge_cases_empty_non64_zeroweight_missing_tex() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);

        // 1. Empty mesh (0 vertices, 0 indices, 0 materials)
        let empty = RenderScene {
            vertices: Vec::new(),
            indices: Vec::new(),
            materials: Vec::new(),
            bone_matrices: Vec::new(),
            morph_deltas: Vec::new(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::ONE,
        };
        let gpu_empty = renderer.upload_scene(&ctx, &empty);
        let cam = OrbitCamera::default();
        let img_empty = renderer
            .render_to_image(&ctx, &gpu_empty, &cam, 32, 32)
            .expect("empty render");
        assert_eq!(img_empty.dimensions(), (32, 32));

        // 2. Non-multiple-of-64 vertices (5), zero-weight vertex, missing texture fallback
        let mut non64 = RenderScene::placeholder_scene();
        non64.vertices.push(BaseVertex {
            pos_edge: [0.0, 1.0, 0.0, 1.0],
            normal_pad: [0.0, 0.0, -1.0, 0.0],
            uv_pad: [0.5, 0.5, 0.0, 0.0],
            joints: [999, 0, 0, 0],
            weights: [0.0; 4],
        });
        non64.morph_deltas.push([0.0; 4]);
        non64.materials[0].texture_path = Some("nonexistent_missing_tex_12345.png".into());
        let gpu_non64 = renderer.upload_scene(&ctx, &non64);
        let img_non64 = renderer
            .render_to_image(&ctx, &gpu_non64, &cam, 32, 32)
            .expect("non-64 render");
        assert_eq!(img_non64.dimensions(), (32, 32));

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error in edge cases: {validation_err:?}"
        );
    }

    #[test]
    fn headless_pmd_model_renders_png_without_validation_errors() {
        use mmn_formats::pmd::{PmdHeader, PmdMaterial, PmdVertex};

        let pmd = PmdModel {
            header: PmdHeader {
                version: 2.0,
                name: "TestPMD".into(),
                comment: String::new(),
            },
            vertices: vec![
                PmdVertex {
                    position: [-1.0, -1.0, 0.0],
                    normal: [0.0, 0.0, -1.0],
                    uv: [0.0, 1.0],
                    bone_indices: [0, u16::MAX],
                    weight: 1.0,
                    edge: 0,
                },
                PmdVertex {
                    position: [0.0, 1.0, 0.0],
                    normal: [0.0, 0.0, -1.0],
                    uv: [0.5, 0.0],
                    bone_indices: [0, u16::MAX],
                    weight: 1.0,
                    edge: 0,
                },
                PmdVertex {
                    position: [1.0, -1.0, 0.0],
                    normal: [0.0, 0.0, -1.0],
                    uv: [1.0, 1.0],
                    bone_indices: [0, u16::MAX],
                    weight: 1.0,
                    edge: 0,
                },
            ],
            faces: vec![[0, 1, 2]],
            materials: vec![PmdMaterial {
                diffuse: [0.3, 0.8, 0.9, 1.0],
                specular: [0.2, 0.2, 0.2],
                shininess: 8.0,
                ambient: [0.4, 0.4, 0.4],
                toon_index: -1,
                edge: 1,
                face_index_count: 3,
                texture: String::new(),
            }],
            bones: Vec::new(),
            iks: Vec::new(),
            morphs: Vec::new(),
            morph_frames: Vec::new(),
            bone_frame_names: Vec::new(),
            bone_frames: Vec::new(),
            english: None,
            toon_textures: Vec::new(),
            rigid_bodies: Vec::new(),
            constraints: Vec::new(),
        };
        let skeleton = SkeletonState::new(0);
        let img = render_pmd_snapshot(&pmd, &skeleton, None, 64, 64).expect("pmd snapshot");
        assert_eq!(img.dimensions(), (64, 64));
        assert_ne!(img.get_pixel(32, 32).0, img.get_pixel(0, 0).0);
    }

    #[test]
    fn large_rig_500_bones_renders_without_validation_errors() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);

        let mut scene = RenderScene::placeholder_scene();
        scene.bone_matrices = vec![Mat4::IDENTITY.to_cols_array_2d(); 500];
        scene.vertices[0].joints = [438, 499, 0, 0];
        scene.vertices[0].weights = [0.5, 0.5, 0.0, 0.0];

        let gpu_scene = renderer.upload_scene(&ctx, &scene);
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);
        let img = renderer
            .render_to_image(&ctx, &gpu_scene, &camera, 32, 32)
            .expect("500-bone render");
        assert_eq!(img.dimensions(), (32, 32));

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error for 500-bone rig: {validation_err:?}"
        );
    }

    #[test]
    fn headless_bone_update_reskins_vertices_without_validation_errors() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);

        let mut scene = RenderScene::placeholder_scene();
        scene.bone_matrices = vec![Mat4::IDENTITY.to_cols_array_2d()];
        let gpu_scene = renderer.upload_scene(&ctx, &scene);
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);

        let img0 = renderer
            .render_to_image(&ctx, &gpu_scene, &camera, 64, 64)
            .expect("frame 0 render");

        scene.bone_matrices[0] =
            Mat4::from_translation(Vec3::new(12.0, 0.0, 0.0)).to_cols_array_2d();
        gpu_scene.update_pose(&ctx.queue, &scene);

        let img1 = renderer
            .render_to_image(&ctx, &gpu_scene, &camera, 64, 64)
            .expect("frame 1 render");

        assert_ne!(
            img0.as_raw(),
            img1.as_raw(),
            "bone matrix update should re-skin vertices and change rendered pixels"
        );

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error during pose update: {validation_err:?}"
        );
    }

    #[test]
    fn opaque_and_transparent_partition_preserves_mmd_draw_order() {
        let base = RenderMaterial {
            name: "mat".to_string(),
            material_class: MaterialClass::Default,
            diffuse: [1.0, 1.0, 1.0, 1.0],
            specular: [0.0; 3],
            specularity: 1.0,
            ambient: [0.2; 3],
            edge_color: [0.0, 0.0, 0.0, 1.0],
            edge_scale: 1.0,
            double_sided: false,
            draw_edge: true,
            index_offset: 0,
            index_count: 3,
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
        };
        let mut semi = base.clone();
        semi.diffuse[3] = 0.5;
        let materials = [base.clone(), semi, base.clone(), base];
        let tex_has_alpha = [false, false, true, false];

        let (opaque, transparent) = partition_material_draws(&materials, &tex_has_alpha);
        assert_eq!(opaque, vec![0, 3]);
        assert_eq!(transparent, vec![1, 2]);
    }

    #[test]
    fn headless_raycast_renders_png_without_validation_errors() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);

        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb)
            .with_shader_mode(ShaderMode::Raycast);

        let vertices = vec![
            BaseVertex {
                pos_edge: [-1.0, -1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [0.0, 1.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [-1.0, 1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [0.0, 0.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [1.0, 1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [1.0, 0.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            BaseVertex {
                pos_edge: [1.0, -1.0, 0.0, 1.0],
                normal_pad: [0.0, 0.0, -1.0, 0.0],
                uv_pad: [1.0, 1.0, 0.0, 0.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
        ];

        let scene = RenderScene {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            materials: vec![
                RenderMaterial {
                    name: "ray_quad".to_string(),
                    material_class: MaterialClass::Cloth,
                    diffuse: [0.25, 0.78, 0.82, 1.0],
                    specular: [0.4, 0.4, 0.4],
                    specularity: 24.0,
                    ambient: [0.35, 0.35, 0.4],
                    edge_color: [0.0, 0.0, 0.0, 1.0],
                    edge_scale: 1.0,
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
                },
                // Zero-alpha hidden expression material must be skipped cleanly.
                RenderMaterial {
                    name: "hidden_exp".to_string(),
                    material_class: MaterialClass::Default,
                    diffuse: [1.0, 0.0, 0.0, 0.0],
                    specular: [0.0; 3],
                    specularity: 1.0,
                    ambient: [0.0; 3],
                    edge_color: [0.0; 4],
                    edge_scale: 0.0,
                    double_sided: true,
                    draw_edge: false,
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
                },
            ],
            bone_matrices: vec![Mat4::IDENTITY.to_cols_array_2d()],
            morph_deltas: vec![[0.0; 4]; 4],
            bounds_min: Vec3::new(-1.0, -1.0, 0.0),
            bounds_max: Vec3::new(1.0, 1.0, 0.0),
        };

        let gpu_scene = renderer.upload_scene(&ctx, &scene);
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);
        let img = renderer
            .render_to_image(&ctx, &gpu_scene, &camera, 128, 128)
            .expect("raycast render_to_image");

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error in Raycast mode: {validation_err:?}"
        );

        let center = img.get_pixel(64, 64).0;
        let corner = img.get_pixel(0, 0).0;
        assert_ne!(
            center, corner,
            "expected Raycast quad at center ({center:?}) to differ from background ({corner:?})"
        );
    }

    #[test]
    fn all_five_shader_packs_validate_and_render_headless() {
        let pack_ids = [
            "pdaft-ft",
            "pdmm-toon",
            "pdx-f2nd",
            "pjsk-sekai",
            "template-pack",
        ];
        let shaders_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("shaders");

        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);
        let scene = RenderScene::placeholder_scene();
        let gpu_scene = renderer.upload_scene(&ctx, &scene);
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);

        for id in pack_ids {
            let dir = shaders_root.join(id);
            let report =
                validate_shader_pack_dir(&dir).unwrap_or_else(|e| panic!("{id} validate: {e}"));
            assert_eq!(report.id, id);
            renderer
                .load_shader_pack_from_dir(&ctx, &dir)
                .unwrap_or_else(|e| panic!("{id} load: {e}"));
            let img = renderer
                .render_to_image(&ctx, &gpu_scene, &camera, 64, 64)
                .unwrap_or_else(|e| panic!("{id} render: {e}"));
            assert_eq!(img.dimensions(), (64, 64));
        }

        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error across shader packs: {validation_err:?}"
        );
    }

    #[test]
    fn group_morph_expands_vertex_offsets_and_clamps_weights() {
        use mmn_formats::pmx::{
            PmxGlobals, PmxGroupMorphOffset, PmxHeader, PmxIndexSizes, PmxMorph, PmxMorphKind,
            PmxVersion, PmxVertexMorphOffset,
        };
        use mmn_formats::TextEncoding;

        let mut scene = RenderScene::placeholder_scene();
        let pmx = PmxModel {
            header: PmxHeader {
                version: PmxVersion::V2_0,
                globals: PmxGlobals {
                    text_encoding: TextEncoding::Utf16Le,
                    extra_uv_count: 0,
                    index_sizes: PmxIndexSizes {
                        vertex: 2,
                        texture: 1,
                        material: 1,
                        bone: 1,
                        morph: 1,
                        rigid_body: 1,
                    },
                },
                name_local: "test".into(),
                name_universal: "test".into(),
                comment_local: String::new(),
                comment_universal: String::new(),
            },
            vertices: Vec::new(),
            faces: Vec::new(),
            textures: Vec::new(),
            materials: Vec::new(),
            bones: Vec::new(),
            morphs: vec![
                PmxMorph {
                    name_local: "child".into(),
                    name_universal: "child".into(),
                    panel: 1,
                    kind: PmxMorphKind::Vertex(vec![PmxVertexMorphOffset {
                        vertex: 0,
                        offset: [1.0, 2.0, 3.0],
                    }]),
                },
                PmxMorph {
                    name_local: "parent".into(),
                    name_universal: "parent".into(),
                    panel: 1,
                    kind: PmxMorphKind::Group(vec![PmxGroupMorphOffset {
                        morph: 0,
                        weight: 0.5,
                    }]),
                },
            ],
            display_frames: Vec::new(),
            rigid_bodies: Vec::new(),
            joints: Vec::new(),
            soft_bodies: Vec::new(),
        };

        // Out-of-range weight (2.0) clamps to 1.0; NaN clamps to 0.0.
        scene.apply_vertex_morphs(&pmx, &[f32::NAN, 2.0]);
        assert!((scene.morph_deltas[0][0] - 0.5).abs() < 1e-5);
        assert!((scene.morph_deltas[0][1] - 1.0).abs() < 1e-5);
        assert!((scene.morph_deltas[0][2] - 1.5).abs() < 1e-5);
    }

    #[test]
    fn opaque_alpha_atlas_renders_with_depth_write_and_zero_validation_errors() {
        let ctx = RenderContext::new_headless().expect("headless wgpu context");
        ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);
        let mut scene = RenderScene::placeholder_scene();
        scene.materials[0].diffuse[3] = 1.0;
        let gpu_scene = renderer.upload_scene(&ctx, &scene);
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1.0);
        let img = renderer
            .render_to_image(&ctx, &gpu_scene, &camera, 64, 64)
            .expect("render alpha-atlas opaque");
        assert_eq!(img.dimensions(), (64, 64));
        let validation_err = pollster::block_on(ctx.device.pop_error_scope());
        assert!(
            validation_err.is_none(),
            "unexpected wgpu validation error: {validation_err:?}"
        );
    }
}
