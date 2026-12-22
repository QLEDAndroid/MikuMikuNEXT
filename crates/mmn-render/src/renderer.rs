use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use image::RgbaImage;
use wgpu::util::DeviceExt;

use crate::camera::OrbitCamera;
use crate::context::{RenderContext, RenderError};
use crate::mme_adapter::ControllerUniforms;
use crate::scene::{BaseVertex, RenderScene, SkinnedVertex};
use crate::shader_pack::{load_pack_wgsl_source, resolve_shader_pack_dir, ShaderPackError};
use crate::{RaycastSettings, ShaderMode};

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    params: [f32; 4],
}

/// Reusable offscreen HDR scene + half-res bloom ping-pong targets.
pub struct HdrTargets {
    pub width: u32,
    pub height: u32,
    pub hdr_view: wgpu::TextureView,
    pub depth_view: wgpu::TextureView,
    pub bloom_a_view: wgpu::TextureView,
    pub bloom_b_view: wgpu::TextureView,
    bright_bg: wgpu::BindGroup,
    blur_h_bg: wgpu::BindGroup,
    blur_v_bg: wgpu::BindGroup,
    composite_bg: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    eye_edge: [f32; 4],
    light_dir_pad: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct RaycastUniform {
    light_view_proj: [[f32; 4]; 4],
    params: [f32; 4],
    sky_color: [f32; 4],
    ground_color: [f32; 4],
}

pub struct GpuMaterial {
    _uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    double_sided: bool,
    draw_edge: bool,
    is_transparent: bool,
    hidden: bool,
    index_offset: u32,
    index_count: u32,
}

pub struct GpuScene {
    pub vertex_count: u32,
    pub index_count: u32,
    _base_vertex_buf: wgpu::Buffer,
    morph_delta_buf: wgpu::Buffer,
    bone_matrix_buf: wgpu::Buffer,
    skinned_vertex_buf: wgpu::Buffer,
    index_buf: wgpu::Buffer,
    skin_bind_group: wgpu::BindGroup,
    materials: Vec<GpuMaterial>,
    bone_capacity: usize,
}

impl GpuScene {
    /// Overrides visibility (`hidden`) for a contiguous range of material indices
    /// (used for VMD `show_ik` model visibility keyframes).
    pub fn set_slice_hidden(&mut self, start: usize, count: usize, hidden: bool) {
        let end = start.saturating_add(count).min(self.materials.len());
        for mat in &mut self.materials[start.min(end)..end] {
            mat.hidden = hidden;
        }
    }

    /// Updates a single material's GPU uniform buffer and visibility/transparency flags
    /// (used for per-frame PMX material & group morphs).
    pub fn update_material_uniform(
        &mut self,
        queue: &wgpu::Queue,
        idx: usize,
        uniform: &crate::scene::MaterialUniform,
        hidden: bool,
        is_transparent: bool,
    ) {
        if let Some(mat) = self.materials.get_mut(idx) {
            queue.write_buffer(&mat._uniform_buf, 0, bytemuck::bytes_of(uniform));
            mat.hidden = hidden;
            mat.is_transparent = is_transparent;
        }
    }
    /// Updates bone skinning matrices on the GPU without reallocating buffers.
    pub fn update_bones(&self, queue: &wgpu::Queue, scene: &RenderScene) {
        let count = scene.bone_matrices.len().min(self.bone_capacity);
        if count > 0 {
            queue.write_buffer(
                &self.bone_matrix_buf,
                0,
                bytemuck::cast_slice(&scene.bone_matrices[..count]),
            );
        }
    }

    /// Updates vertex morph deltas on the GPU without reallocating buffers.
    pub fn update_morphs(&self, queue: &wgpu::Queue, scene: &RenderScene) {
        if !scene.morph_deltas.is_empty() && scene.morph_deltas.len() == self.vertex_count as usize
        {
            queue.write_buffer(
                &self.morph_delta_buf,
                0,
                bytemuck::cast_slice(&scene.morph_deltas),
            );
        }
    }

    /// Updates morph deltas and bone skinning matrices on the GPU without reallocating buffers.
    pub fn update_pose(&self, queue: &wgpu::Queue, scene: &RenderScene) {
        self.update_morphs(queue, scene);
        self.update_bones(queue, scene);
    }
}

pub struct MmdRenderer {
    skin_pipeline: wgpu::ComputePipeline,
    skin_bgl: wgpu::BindGroupLayout,
    toon_opaque_cull_back: wgpu::RenderPipeline,
    toon_opaque_cull_none: wgpu::RenderPipeline,
    toon_transparent_cull_back: wgpu::RenderPipeline,
    toon_transparent_cull_none: wgpu::RenderPipeline,
    edge_pipeline: wgpu::RenderPipeline,
    raycast_shadow_pipeline: wgpu::RenderPipeline,
    raycast_opaque_cull_back: wgpu::RenderPipeline,
    raycast_opaque_cull_none: wgpu::RenderPipeline,
    raycast_transparent_cull_back: wgpu::RenderPipeline,
    raycast_transparent_cull_none: wgpu::RenderPipeline,
    raycast_edge_pipeline: wgpu::RenderPipeline,
    raycast_layout: wgpu::PipelineLayout,
    shadow_pass_layout: wgpu::PipelineLayout,
    material_bgl: wgpu::BindGroupLayout,
    camera_buf: wgpu::Buffer,
    camera_bg: wgpu::BindGroup,
    raycast_buf: wgpu::Buffer,
    shadow_pass_bg: wgpu::BindGroup,
    raycast_bg: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    shadow_res: u32,
    default_white_view: wgpu::TextureView,
    default_toon_view: wgpu::TextureView,
    default_black_view: wgpu::TextureView,
    default_normal_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    post_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
    post_sampler: wgpu::Sampler,
    bright_pipeline: wgpu::RenderPipeline,
    blur_h_pipeline: wgpu::RenderPipeline,
    blur_v_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    pub shader_mode: ShaderMode,
    pub controller_uniforms: ControllerUniforms,
    pub light_dir: Vec3,
    pub bloom_threshold: f32,
    pub bloom_intensity: f32,
    pub fxaa_enabled: bool,
    pub vignette: f32,
    pub color_format: wgpu::TextureFormat,
    pub sample_count: u32,
}

impl MmdRenderer {
    pub fn new(ctx: &RenderContext, color_format: wgpu::TextureFormat) -> Self {
        let device = &ctx.device;
        let queue = &ctx.queue;
        let sample_count = ctx.max_msaa_samples(color_format);

        let skin_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-skin-bgl"),
            entries: &[
                storage_entry(0, true),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, false),
            ],
        });

        let skin_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mmn-skin-morph-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/skin_morph.wgsl").into()),
        });
        let skin_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mmn-skin-layout"),
            bind_group_layouts: &[&skin_bgl],
            push_constant_ranges: &[],
        });
        let skin_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("mmn-skin-pipeline"),
            layout: Some(&skin_layout),
            module: &skin_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-camera-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-material-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_entry(5),
                tex_entry(6),
                tex_entry(7),
                tex_entry(8),
                tex_entry(9),
            ],
        });

        let toon_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mmn-toon-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/toon.wgsl").into()),
        });
        let render_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mmn-render-layout"),
            bind_group_layouts: &[&camera_bgl, &material_bgl],
            push_constant_ranges: &[],
        });

        let vertex_attrs = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4
        ];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinnedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attrs,
        };

        let toon_opaque_cull_back = create_render_pipeline(
            device,
            "mmn-toon-opaque-cull-back",
            &render_layout,
            &toon_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            color_format,
            Some(wgpu::Face::Back),
            sample_count,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        let toon_opaque_cull_none = create_render_pipeline(
            device,
            "mmn-toon-opaque-cull-none",
            &render_layout,
            &toon_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            color_format,
            None,
            sample_count,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        let toon_transparent_cull_back = create_render_pipeline(
            device,
            "mmn-toon-transparent-cull-back",
            &render_layout,
            &toon_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            color_format,
            Some(wgpu::Face::Back),
            sample_count,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let toon_transparent_cull_none = create_render_pipeline(
            device,
            "mmn-toon-transparent-cull-none",
            &render_layout,
            &toon_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            color_format,
            None,
            sample_count,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let edge_pipeline = create_render_pipeline(
            device,
            "mmn-edge-pipeline",
            &render_layout,
            &toon_shader,
            "vs_edge",
            "fs_edge",
            vertex_layout.clone(),
            color_format,
            Some(wgpu::Face::Front),
            sample_count,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );

        let raycast_settings = RaycastSettings::lite_default();
        let shadow_res = raycast_settings.shadow_cascade_res.clamp(256, 4096);
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-shadow-map"),
            size: wgpu::Extent3d {
                width: shadow_res,
                height: shadow_res,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mmn-shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let raycast_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-raycast-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let shadow_pass_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-shadow-pass-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shadow_pass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mmn-shadow-pass-layout"),
            bind_group_layouts: &[&shadow_pass_bgl, &material_bgl],
            push_constant_ranges: &[],
        });

        let raycast_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mmn-raycast-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/raycast.wgsl").into()),
        });
        let raycast_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mmn-raycast-layout"),
            bind_group_layouts: &[&raycast_bgl, &material_bgl],
            push_constant_ranges: &[],
        });

        let raycast_shadow_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mmn-raycast-shadow"),
                layout: Some(&shadow_pass_layout),
                vertex: wgpu::VertexState {
                    module: &raycast_shader,
                    entry_point: Some("vs_shadow"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: Some(wgpu::Face::Front),
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 1.2,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let raycast_opaque_cull_back = create_render_pipeline(
            device,
            "mmn-raycast-opaque-cull-back",
            &raycast_layout,
            &raycast_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            HDR_FORMAT,
            Some(wgpu::Face::Back),
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        let raycast_opaque_cull_none = create_render_pipeline(
            device,
            "mmn-raycast-opaque-cull-none",
            &raycast_layout,
            &raycast_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            HDR_FORMAT,
            None,
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        let raycast_transparent_cull_back = create_render_pipeline(
            device,
            "mmn-raycast-transparent-cull-back",
            &raycast_layout,
            &raycast_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            HDR_FORMAT,
            Some(wgpu::Face::Back),
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let raycast_transparent_cull_none = create_render_pipeline(
            device,
            "mmn-raycast-transparent-cull-none",
            &raycast_layout,
            &raycast_shader,
            "vs_main",
            "fs_main",
            vertex_layout.clone(),
            HDR_FORMAT,
            None,
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let raycast_edge_pipeline = create_render_pipeline(
            device,
            "mmn-raycast-edge",
            &raycast_layout,
            &raycast_shader,
            "vs_edge",
            "fs_edge",
            vertex_layout,
            HDR_FORMAT,
            Some(wgpu::Face::Front),
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );

        let camera_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-camera-buf"),
            contents: bytemuck::bytes_of(&CameraUniform {
                view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
                view: glam::Mat4::IDENTITY.to_cols_array_2d(),
                eye_edge: [0.0, 0.0, -30.0, 0.02],
                light_dir_pad: [-0.4, -0.7, 0.6, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-camera-bg"),
            layout: &camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buf.as_entire_binding(),
            }],
        });

        let controller_uniforms = ControllerUniforms::default();
        let raycast_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-raycast-buf"),
            contents: bytemuck::bytes_of(&RaycastUniform {
                light_view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
                params: [
                    controller_uniforms.light_intensity,
                    controller_uniforms.shadow_strength,
                    controller_uniforms.rim_strength,
                    controller_uniforms.exposure,
                ],
                sky_color: [0.58, 0.72, 0.96, 0.0012],
                ground_color: [0.34, 0.24, 0.30, 1.0 / shadow_res as f32],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shadow_pass_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-shadow-pass-bg"),
            layout: &shadow_pass_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: raycast_buf.as_entire_binding(),
                },
            ],
        });
        let raycast_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-raycast-bg"),
            layout: &raycast_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: raycast_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });

        let default_white_view = create_solid_texture(device, queue, [255, 255, 255, 255]);
        let default_black_view = create_solid_texture(device, queue, [0, 0, 0, 255]);
        let default_normal_view = create_solid_texture(device, queue, [128, 128, 255, 255]);
        let default_toon_view = create_default_toon_texture(device, queue);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mmn-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mmn-post-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-post-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mmn-composite-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_entry(3),
            ],
        });

        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mmn-bloom-post-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/bloom_post.wgsl").into()),
        });
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mmn-post-layout"),
            bind_group_layouts: &[&post_bgl],
            push_constant_ranges: &[],
        });
        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mmn-composite-layout"),
            bind_group_layouts: &[&composite_bgl],
            push_constant_ranges: &[],
        });
        let bright_pipeline = create_fullscreen_pipeline(
            device,
            "mmn-bloom-bright",
            &post_layout,
            &post_shader,
            "fs_bright_extract",
            HDR_FORMAT,
        );
        let blur_h_pipeline = create_fullscreen_pipeline(
            device,
            "mmn-bloom-blur-h",
            &post_layout,
            &post_shader,
            "fs_blur_h",
            HDR_FORMAT,
        );
        let blur_v_pipeline = create_fullscreen_pipeline(
            device,
            "mmn-bloom-blur-v",
            &post_layout,
            &post_shader,
            "fs_blur_v",
            HDR_FORMAT,
        );
        let composite_pipeline = create_fullscreen_pipeline(
            device,
            "mmn-bloom-composite",
            &composite_layout,
            &post_shader,
            "fs_composite",
            color_format,
        );

        Self {
            skin_pipeline,
            skin_bgl,
            toon_opaque_cull_back,
            toon_opaque_cull_none,
            toon_transparent_cull_back,
            toon_transparent_cull_none,
            edge_pipeline,
            raycast_shadow_pipeline,
            raycast_opaque_cull_back,
            raycast_opaque_cull_none,
            raycast_transparent_cull_back,
            raycast_transparent_cull_none,
            raycast_edge_pipeline,
            raycast_layout,
            shadow_pass_layout,
            material_bgl,
            camera_buf,
            camera_bg,
            raycast_buf,
            shadow_pass_bg,
            raycast_bg,
            shadow_view,
            shadow_res,
            default_white_view,
            default_toon_view,
            default_black_view,
            default_normal_view,
            sampler,
            post_bgl,
            composite_bgl,
            post_sampler,
            bright_pipeline,
            blur_h_pipeline,
            blur_v_pipeline,
            composite_pipeline,
            shader_mode: ShaderMode::Toon,
            controller_uniforms,
            light_dir: Vec3::new(-0.5, -1.0, 0.5).normalize(),
            bloom_threshold: 1.38,
            bloom_intensity: 0.12,
            fxaa_enabled: true,
            vignette: 0.0,
            color_format,
            sample_count,
        }
    }

    /// Selects the active rendering pipeline (`Toon` fast baseline or built-in `Raycast`).
    pub fn with_shader_mode(mut self, mode: ShaderMode) -> Self {
        self.shader_mode = mode;
        self
    }

    pub fn set_shader_mode(&mut self, mode: ShaderMode) {
        self.shader_mode = mode;
    }

    pub fn set_controller_uniforms(&mut self, uniforms: ControllerUniforms) {
        self.controller_uniforms = uniforms;
    }

    /// Compiles and activates a standalone WGSL shader pack directory at runtime.
    pub fn load_shader_pack_from_dir(
        &mut self,
        ctx: &RenderContext,
        pack_dir: &Path,
    ) -> Result<(), ShaderPackError> {
        let (manifest, wgsl_src) = load_pack_wgsl_source(pack_dir)?;
        let device = &ctx.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(&format!("mmn-pack-{}", manifest.id)),
            source: wgpu::ShaderSource::Wgsl(wgsl_src.into()),
        });
        let vertex_attrs = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4
        ];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinnedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attrs,
        };
        let vs_main = manifest.entry_points.vs_main.as_str();
        let fs_main = manifest.entry_points.fs_main.as_str();
        let vs_edge = manifest
            .entry_points
            .vs_edge
            .as_deref()
            .unwrap_or("vs_edge");
        let fs_edge = manifest
            .entry_points
            .fs_edge
            .as_deref()
            .unwrap_or("fs_edge");

        self.raycast_shadow_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("mmn-pack-shadow-{}", manifest.id)),
                layout: Some(&self.shadow_pass_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_shadow"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: Some(wgpu::Face::Front),
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 1.2,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
        self.raycast_opaque_cull_back = create_render_pipeline(
            device,
            &format!("mmn-pack-opaque-back-{}", manifest.id),
            &self.raycast_layout,
            &shader,
            vs_main,
            fs_main,
            vertex_layout.clone(),
            HDR_FORMAT,
            Some(wgpu::Face::Back),
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        self.raycast_opaque_cull_none = create_render_pipeline(
            device,
            &format!("mmn-pack-opaque-none-{}", manifest.id),
            &self.raycast_layout,
            &shader,
            vs_main,
            fs_main,
            vertex_layout.clone(),
            HDR_FORMAT,
            None,
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        self.raycast_transparent_cull_back = create_render_pipeline(
            device,
            &format!("mmn-pack-trans-back-{}", manifest.id),
            &self.raycast_layout,
            &shader,
            vs_main,
            fs_main,
            vertex_layout.clone(),
            HDR_FORMAT,
            Some(wgpu::Face::Back),
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        self.raycast_transparent_cull_none = create_render_pipeline(
            device,
            &format!("mmn-pack-trans-none-{}", manifest.id),
            &self.raycast_layout,
            &shader,
            vs_main,
            fs_main,
            vertex_layout.clone(),
            HDR_FORMAT,
            None,
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        self.raycast_edge_pipeline = create_render_pipeline(
            device,
            &format!("mmn-pack-edge-{}", manifest.id),
            &self.raycast_layout,
            &shader,
            vs_edge,
            fs_edge,
            vertex_layout,
            HDR_FORMAT,
            Some(wgpu::Face::Front),
            1,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
        );
        self.shader_mode = ShaderMode::Raycast;
        Ok(())
    }

    /// Applies unified `.mmnscene` lighting, bloom, FXAA, and exposure settings.
    pub fn apply_scene_settings(&mut self, settings: &crate::SceneSettings) {
        if let Some(dir) = settings.light_dir {
            let v = Vec3::from_array(dir);
            if v.length_squared() > 1e-6 && v.is_finite() {
                self.light_dir = v.normalize();
            }
        }
        if let Some(s) = settings.shadow_strength {
            self.controller_uniforms.shadow_strength = s.clamp(0.0, 1.0);
        }
        if let Some(e) = settings.exposure {
            self.controller_uniforms.exposure = e.clamp(0.1, 4.0);
        }
        if let Some(t) = settings.bloom_threshold {
            self.bloom_threshold = t.clamp(0.1, 4.0);
        }
        if let Some(i) = settings.bloom_intensity {
            self.bloom_intensity = i.clamp(0.0, 2.0);
        }
        if let Some(f) = settings.fxaa {
            self.fxaa_enabled = f;
        }
        if let Some(v) = settings.vignette {
            self.vignette = v.clamp(0.0, 1.0);
        }
    }

    /// Applies a `--shader` spec: `toon`, `raycast`, pack ID in `shaders/`, or custom dir path.
    pub fn apply_shader_spec(&mut self, ctx: &RenderContext, spec: &str) -> Result<(), String> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "toon" => {
                self.shader_mode = ShaderMode::Toon;
                Ok(())
            }
            "raycast" => {
                self.shader_mode = ShaderMode::Raycast;
                Ok(())
            }
            _ => {
                let pack_dir = resolve_shader_pack_dir(spec).ok_or_else(|| {
                    format!(
                        "unknown shader '{spec}' (expected 'toon', 'raycast', a pack ID in shaders/, or a pack directory)"
                    )
                })?;
                self.load_shader_pack_from_dir(ctx, &pack_dir)
                    .map_err(|e| format!("failed to load shader pack '{spec}': {e}"))
            }
        }
    }

    pub fn upload_scene(&self, ctx: &RenderContext, scene: &RenderScene) -> GpuScene {
        let device = &ctx.device;
        let queue = &ctx.queue;

        let vertex_count = scene.vertices.len() as u32;
        let dummy_vert = [BaseVertex::zeroed()];
        let base_verts: &[BaseVertex] = if scene.vertices.is_empty() {
            &dummy_vert
        } else {
            &scene.vertices
        };
        let dummy_delta = [[0.0_f32; 4]];
        let deltas: &[[f32; 4]] = if scene.morph_deltas.is_empty() {
            &dummy_delta
        } else {
            &scene.morph_deltas
        };
        let dummy_bone = [glam::Mat4::IDENTITY.to_cols_array_2d()];
        let bones: &[[[f32; 4]; 4]] = if scene.bone_matrices.is_empty() {
            &dummy_bone
        } else {
            &scene.bone_matrices
        };
        let dummy_idx = [0_u32, 0, 0];
        let indices: &[u32] = if scene.indices.is_empty() {
            &dummy_idx
        } else {
            &scene.indices
        };

        let base_vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-base-verts"),
            contents: bytemuck::cast_slice(base_verts),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let morph_delta_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-morph-deltas"),
            contents: bytemuck::cast_slice(deltas),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let bone_matrix_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-bone-matrices"),
            contents: bytemuck::cast_slice(bones),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let skinned_size = (base_verts.len() * std::mem::size_of::<SkinnedVertex>()).max(48) as u64;
        let skinned_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mmn-skinned-verts"),
            size: skinned_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        let index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-indices"),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let skin_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-skin-bg"),
            layout: &self.skin_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: base_vertex_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: morph_delta_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bone_matrix_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: skinned_vertex_buf.as_entire_binding(),
                },
            ],
        });

        let mut tex_cache: HashMap<PathBuf, (wgpu::TextureView, bool)> = HashMap::new();
        let mut materials = Vec::with_capacity(scene.materials.len());
        let total_indices = scene.indices.len() as u32;

        for mat in &scene.materials {
            let clamped_offset = mat.index_offset.min(total_indices);
            let clamped_count = mat
                .index_count
                .min(total_indices.saturating_sub(clamped_offset));
            let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mmn-material-uniform"),
                contents: bytemuck::bytes_of(&mat.to_uniform()),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let (diffuse_view, diffuse_has_alpha) = mat
                .texture_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_white_view.clone(), false));
            let (toon_view, _) = mat
                .toon_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_toon_view.clone(), false));
            let (sphere_view, _) = mat
                .sphere_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_black_view.clone(), false));
            let (normal_view, _) = mat
                .normal_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_normal_view.clone(), false));
            let (roughness_view, _) = mat
                .roughness_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_white_view.clone(), false));
            let (metallic_view, _) = mat
                .metallic_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_white_view.clone(), false));
            let (ao_view, _) = mat
                .ao_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_white_view.clone(), false));
            let (emissive_view, _) = mat
                .emissive_path
                .as_deref()
                .and_then(|p| load_texture_cached(device, queue, p, &mut tex_cache))
                .unwrap_or_else(|| (self.default_black_view.clone(), false));

            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mmn-material-bg"),
                layout: &self.material_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&diffuse_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&toon_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&sphere_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&normal_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&roughness_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(&metallic_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::TextureView(&ao_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(&emissive_view),
                    },
                ],
            });

            let _ = diffuse_has_alpha;
            materials.push(GpuMaterial {
                _uniform_buf: uniform_buf,
                bind_group,
                double_sided: mat.double_sided,
                draw_edge: mat.draw_edge,
                // Match legacy MMD DX9 semantics: only truly translucent materials
                // (`diffuse.a < 0.98`) disable depth writes. Many PMX models (e.g. PDAFT
                // Luka) export skin/eye/hair/hairback at `alpha = 0.99`; treating 0.99
                // as translucent disables depth writes and lets hairback draw over the face.
                is_transparent: mat.diffuse[3] < 0.98,
                hidden: mat.diffuse[3] <= 0.001,
                index_offset: clamped_offset,
                index_count: clamped_count,
            });
        }

        GpuScene {
            vertex_count,
            index_count: scene.indices.len() as u32,
            _base_vertex_buf: base_vertex_buf,
            morph_delta_buf,
            bone_matrix_buf,
            skinned_vertex_buf,
            index_buf,
            skin_bind_group,
            materials,
            bone_capacity: bones.len(),
        }
    }

    pub fn create_hdr_targets(&self, device: &wgpu::Device, width: u32, height: u32) -> HdrTargets {
        let w = width.max(1);
        let h = height.max(1);
        let bw = (w / 2).max(1);
        let bh = (h / 2).max(1);
        let hdr_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-hdr-color"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-hdr-depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let bloom_a_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-bloom-a"),
            size: wgpu::Extent3d {
                width: bw,
                height: bh,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let bloom_b_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-bloom-b"),
            size: wgpu::Extent3d {
                width: bw,
                height: bh,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let hdr_view = hdr_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bloom_a_view = bloom_a_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bloom_b_view = bloom_b_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bright_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-post-bright-buf"),
            contents: bytemuck::bytes_of(&PostUniform {
                params: [
                    1.0 / w as f32,
                    1.0 / h as f32,
                    self.bloom_intensity,
                    self.bloom_threshold,
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let blur_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mmn-post-blur-buf"),
            contents: bytemuck::bytes_of(&PostUniform {
                params: [
                    1.0 / bw as f32,
                    1.0 / bh as f32,
                    self.bloom_intensity,
                    self.bloom_threshold,
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bright_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-post-bright-bg"),
            layout: &self.post_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bright_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                },
            ],
        });
        let blur_h_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-post-blur-h-bg"),
            layout: &self.post_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: blur_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bloom_a_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                },
            ],
        });
        let blur_v_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-post-blur-v-bg"),
            layout: &self.post_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: blur_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bloom_b_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                },
            ],
        });
        let composite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mmn-post-composite-bg"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bright_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&bloom_a_view),
                },
            ],
        });

        HdrTargets {
            width: w,
            height: h,
            hdr_view,
            depth_view,
            bloom_a_view,
            bloom_b_view,
            bright_bg,
            blur_h_bg,
            blur_v_bg,
            composite_bg,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn encode_scene_passes(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        msaa_view: Option<&wgpu::TextureView>,
        depth_view: &wgpu::TextureView,
        scene: &GpuScene,
        camera: &OrbitCamera,
        hdr_targets: Option<&HdrTargets>,
    ) {
        let eye = camera.eye_position();
        let light_dir = self.light_dir;
        let cam_uniform = CameraUniform {
            view_proj: camera.view_proj().to_cols_array_2d(),
            view: camera.view_matrix().to_cols_array_2d(),
            eye_edge: [eye.x, eye.y, eye.z, 0.00048],
            light_dir_pad: [light_dir.x, light_dir.y, light_dir.z, 0.0],
        };
        queue.write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&cam_uniform));

        if scene.vertex_count > 0 {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("mmn-skin-morph-pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.skin_pipeline);
            cpass.set_bind_group(0, &scene.skin_bind_group, &[]);
            cpass.dispatch_workgroups(scene.vertex_count.div_ceil(64), 1, 1);
        }

        let is_raycast = self.shader_mode == ShaderMode::Raycast && hdr_targets.is_some();
        if is_raycast {
            let shadow_center = Vec3::new(
                camera.target.x,
                camera.target.y.clamp(8.0, 14.0),
                camera.target.z,
            );
            let half_xz = 14.0;
            let half_y = 14.0;
            let light_pos = shadow_center - light_dir * 30.0;
            let light_view = glam::Mat4::look_at_lh(light_pos, shadow_center, Vec3::Y);
            let light_proj =
                glam::Mat4::orthographic_lh(-half_xz, half_xz, -half_y, half_y, 2.0, 64.0);
            let light_vp = light_proj * light_view;
            let cu = self.controller_uniforms;
            let ray_uniform = RaycastUniform {
                light_view_proj: light_vp.to_cols_array_2d(),
                params: [
                    cu.light_intensity,
                    cu.shadow_strength,
                    cu.rim_strength,
                    cu.exposure,
                ],
                sky_color: [0.58, 0.72, 0.96, 0.0012],
                ground_color: [0.34, 0.24, 0.30, 1.0 / self.shadow_res as f32],
            };
            queue.write_buffer(&self.raycast_buf, 0, bytemuck::bytes_of(&ray_uniform));

            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mmn-raycast-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if scene.vertex_count > 0 && scene.index_count > 0 {
                spass.set_pipeline(&self.raycast_shadow_pipeline);
                spass.set_bind_group(0, &self.shadow_pass_bg, &[]);
                spass.set_vertex_buffer(0, scene.skinned_vertex_buf.slice(..));
                spass.set_index_buffer(scene.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                for mat in &scene.materials {
                    if mat.hidden || mat.is_transparent || mat.index_count == 0 {
                        continue;
                    }
                    spass.set_bind_group(1, &mat.bind_group, &[]);
                    spass.draw_indexed(
                        mat.index_offset..(mat.index_offset + mat.index_count),
                        0,
                        0..1,
                    );
                }
            }
        }

        let (attachment_view, resolve_target, pass_depth_view) = match (is_raycast, hdr_targets) {
            (true, Some(hdr)) => (&hdr.hdr_view, None, &hdr.depth_view),
            _ => match msaa_view {
                Some(msaa) if self.sample_count > 1 => (msaa, Some(color_view), depth_view),
                _ => (color_view, None, depth_view),
            },
        };

        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(if is_raycast {
                "mmn-raycast-render-pass"
            } else {
                "mmn-toon-render-pass"
            }),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: attachment_view,
                resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        // #14161A studio background in linear space
                        r: 0.0070,
                        g: 0.0086,
                        b: 0.0116,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: pass_depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        if scene.vertex_count > 0 && scene.index_count > 0 {
            let group0 = if is_raycast {
                &self.raycast_bg
            } else {
                &self.camera_bg
            };
            rpass.set_bind_group(0, group0, &[]);
            rpass.set_vertex_buffer(0, scene.skinned_vertex_buf.slice(..));
            rpass.set_index_buffer(scene.index_buf.slice(..), wgpu::IndexFormat::Uint32);

            // 1. Opaque pass (depth write ON, blend OFF), preserving MMD draw order.
            for mat in &scene.materials {
                if mat.hidden || mat.is_transparent || mat.index_count == 0 {
                    continue;
                }
                let pipeline = match (is_raycast, mat.double_sided) {
                    (true, true) => &self.raycast_opaque_cull_none,
                    (true, false) => &self.raycast_opaque_cull_back,
                    (false, true) => &self.toon_opaque_cull_none,
                    (false, false) => &self.toon_opaque_cull_back,
                };
                rpass.set_pipeline(pipeline);
                rpass.set_bind_group(1, &mat.bind_group, &[]);
                rpass.draw_indexed(
                    mat.index_offset..(mat.index_offset + mat.index_count),
                    0,
                    0..1,
                );
            }

            // 2. Outline edge pass (before transparent overlays such as eye corneas).
            rpass.set_pipeline(if is_raycast {
                &self.raycast_edge_pipeline
            } else {
                &self.edge_pipeline
            });
            for mat in &scene.materials {
                if mat.hidden || !mat.draw_edge || mat.index_count == 0 {
                    continue;
                }
                rpass.set_bind_group(1, &mat.bind_group, &[]);
                rpass.draw_indexed(
                    mat.index_offset..(mat.index_offset + mat.index_count),
                    0,
                    0..1,
                );
            }

            // 3. Transparent pass (depth write OFF, SRC_ALPHA/ONE_MINUS_SRC_ALPHA), preserving MMD draw order.
            for mat in &scene.materials {
                if mat.hidden || !mat.is_transparent || mat.index_count == 0 {
                    continue;
                }
                let pipeline = match (is_raycast, mat.double_sided) {
                    (true, true) => &self.raycast_transparent_cull_none,
                    (true, false) => &self.raycast_transparent_cull_back,
                    (false, true) => &self.toon_transparent_cull_none,
                    (false, false) => &self.toon_transparent_cull_back,
                };
                rpass.set_pipeline(pipeline);
                rpass.set_bind_group(1, &mat.bind_group, &[]);
                rpass.draw_indexed(
                    mat.index_offset..(mat.index_offset + mat.index_count),
                    0,
                    0..1,
                );
            }
        }
        drop(rpass);

        if is_raycast {
            if let Some(hdr) = hdr_targets {
                encode_fullscreen_pass(
                    encoder,
                    "mmn-bloom-bright-pass",
                    &hdr.bloom_a_view,
                    &self.bright_pipeline,
                    &hdr.bright_bg,
                );
                encode_fullscreen_pass(
                    encoder,
                    "mmn-bloom-blur-h-pass",
                    &hdr.bloom_b_view,
                    &self.blur_h_pipeline,
                    &hdr.blur_h_bg,
                );
                encode_fullscreen_pass(
                    encoder,
                    "mmn-bloom-blur-v-pass",
                    &hdr.bloom_a_view,
                    &self.blur_v_pipeline,
                    &hdr.blur_v_bg,
                );
                encode_fullscreen_pass(
                    encoder,
                    "mmn-bloom-composite-pass",
                    color_view,
                    &self.composite_pipeline,
                    &hdr.composite_bg,
                );
            }
        }
    }

    pub fn render_to_image(
        &self,
        ctx: &RenderContext,
        scene: &GpuScene,
        camera: &OrbitCamera,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, RenderError> {
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidDimensions(width, height));
        }

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let color_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-headless-color"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let msaa_tex = if self.sample_count > 1 {
            Some(ctx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("mmn-headless-msaa-color"),
                size: extent,
                mip_level_count: 1,
                sample_count: self.sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: self.color_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }))
        } else {
            None
        };
        let depth_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mmn-headless-depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: self.sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let msaa_view = msaa_tex
            .as_ref()
            .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let unpadded_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let readback_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mmn-readback-buf"),
            size: (padded_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mmn-headless-encoder"),
            });
        let hdr_targets = (self.shader_mode == ShaderMode::Raycast)
            .then(|| self.create_hdr_targets(&ctx.device, width, height));
        self.encode_scene_passes(
            &ctx.queue,
            &mut encoder,
            &color_view,
            msaa_view.as_ref(),
            &depth_view,
            scene,
            camera,
            hdr_targets.as_ref(),
        );
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        ctx.queue.submit(Some(encoder.finish()));

        let slice = readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        ctx.device.poll(wgpu::Maintain::Wait);
        rx.recv().map_err(|_| wgpu::BufferAsyncError)??;

        let mapped = slice.get_mapped_range();
        let mut pixels = Vec::with_capacity((unpadded_row * height) as usize);
        for row in 0..height as usize {
            let start = row * padded_row as usize;
            pixels.extend_from_slice(&mapped[start..start + unpadded_row as usize]);
        }
        drop(mapped);
        readback_buf.unmap();

        let img = RgbaImage::from_raw(width, height, pixels)
            .ok_or(RenderError::InvalidDimensions(width, height))?;
        Ok(img)
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn create_fullscreen_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fs_entry: &str,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn encode_fullscreen_pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    target_view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target_view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn create_render_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vs_entry: &str,
    fs_entry: &str,
    vertex_layout: wgpu::VertexBufferLayout<'_>,
    color_format: wgpu::TextureFormat,
    cull_mode: Option<wgpu::Face>,
    sample_count: u32,
    blend: Option<wgpu::BlendState>,
    depth_write_enabled: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs_entry),
            buffers: &[vertex_layout],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Cw,
            cull_mode,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview: None,
        cache: None,
    })
}

fn create_solid_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: [u8; 4],
) -> wgpu::TextureView {
    upload_rgba_texture(device, queue, 1, 1, &rgba)
}

fn create_default_toon_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let mut data = Vec::with_capacity(16 * 4);
    for y in 0..16 {
        let v = if y < 8 { 255 } else { 210 };
        data.extend_from_slice(&[v, v, v, 255]);
    }
    upload_rgba_texture(device, queue, 1, 16, &data)
}

fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    data: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mmn-texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn resolve_path_case_insensitive(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return Some(path.to_path_buf());
    }
    let parent = path.parent()?;
    let target_name = path.file_name()?.to_str()?;
    let entries = std::fs::read_dir(parent).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.file_name();
        if let Some(name) = candidate.to_str() {
            if name.eq_ignore_ascii_case(target_name) {
                return Some(entry.path());
            }
        }
    }
    None
}

fn load_texture_cached(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    path: &Path,
    cache: &mut HashMap<PathBuf, (wgpu::TextureView, bool)>,
) -> Option<(wgpu::TextureView, bool)> {
    if let Some(entry) = cache.get(path) {
        return Some(entry.clone());
    }
    let resolved = resolve_path_case_insensitive(path)?;
    if let Some(entry) = cache.get(&resolved).cloned() {
        cache.insert(path.to_path_buf(), entry.clone());
        return Some(entry);
    }
    let anim = crate::texture::load_texture_file(&resolved).ok()?;
    let frame = anim.frame_at(0);
    let max_dim = device.limits().max_texture_dimension_2d;
    if frame.width == 0 || frame.height == 0 || frame.width > max_dim || frame.height > max_dim {
        return None;
    }
    let view = upload_rgba_texture(device, queue, frame.width, frame.height, &frame.rgba);
    let entry = (view, anim.has_alpha());
    cache.insert(path.to_path_buf(), entry.clone());
    if resolved != path {
        cache.insert(resolved, entry.clone());
    }
    Some(entry)
}
