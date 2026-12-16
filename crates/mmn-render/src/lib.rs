//! Built-in Raycast deferred PBR + anime/NPR renderer (`wgpu` / WGSL)
//! and `ray-mmd-reforge` compatibility importer (`ray.conf`, controller `.pmx`, `material_*.fx`).

pub mod camera;
pub mod context;
pub mod renderer;
pub mod scene;

use std::path::Path;

use image::RgbaImage;
use mmn_core::SkeletonState;
use mmn_formats::pmx::PmxModel;
use serde::{Deserialize, Serialize};

pub use camera::OrbitCamera;
pub use context::{RenderContext, RenderError};
pub use renderer::{GpuScene, MmdRenderer};
pub use scene::{BaseVertex, RenderMaterial, RenderScene, SkinnedVertex};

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

/// Renders a single headless PNG snapshot of a PMX model framed by an orbit camera.
pub fn render_pmx_snapshot(
    model: &PmxModel,
    skeleton: &SkeletonState,
    base_dir: Option<&Path>,
    width: u32,
    height: u32,
) -> Result<RgbaImage, RenderError> {
    let ctx = RenderContext::new_headless()?;
    let renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);
    let scene = RenderScene::from_pmx(model, skeleton, base_dir);
    let gpu_scene = renderer.upload_scene(&ctx, &scene);
    let camera = OrbitCamera::frame_bounds(
        scene.bounds_min,
        scene.bounds_max,
        width as f32 / height.max(1) as f32,
    );
    renderer.render_to_image(&ctx, &gpu_scene, &camera, width, height)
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
            }],
            bone_matrices: vec![
                Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0)).to_cols_array_2d(),
            ],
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
}
