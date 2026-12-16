use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use clap::Parser;
use glam::{Quat, Vec3};
use mmn_core::{
    solve_all_ik, BoneDef, BoneInherit, BonePose, IkChain, IkLink, Skeleton, SkeletonState,
};
use mmn_formats::{detect_magic, pmd, pmx, vmd, Limits, MmdAssetKind};
use mmn_physics::{JoltPhysicsWorld, PhysicsConfig, PhysicsWorld, PmxPhysicsRig};
use mmn_render::{wgpu, GpuScene, MmdRenderer, OrbitCamera, RenderContext, RenderScene};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Icon, Window, WindowId};

#[derive(Parser)]
#[command(name = "mikumikunext", version, about = "MikuMikuNEXT Desktop Studio")]
struct Args {
    /// Optional PMX/PMD model path to load at startup
    #[arg(long)]
    model: Option<PathBuf>,
    /// Optional VMD motion path for live playback
    #[arg(long)]
    motion: Option<PathBuf>,
    /// Enable live 60 Hz Jolt physics (default: true for PMX models)
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    physics: bool,
}

struct GpuViewport {
    window: Arc<Window>,
    ctx: RenderContext,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    renderer: MmdRenderer,
    gpu_scene: GpuScene,
}

struct MotionData {
    bone_tracks: HashMap<String, Vec<(u32, Vec3, Quat)>>,
    morph_tracks: HashMap<String, Vec<(u32, f32)>>,
    max_frame: u32,
}

struct LoadedModel {
    scene: RenderScene,
    pmx_model: Option<pmx::PmxModel>,
    skeleton: Option<Skeleton>,
    skeleton_state: SkeletonState,
    ik_chains: Vec<IkChain>,
    physics_world: Option<JoltPhysicsWorld>,
    physics_rig: Option<PmxPhysicsRig>,
    has_model: bool,
}

struct App {
    scene: RenderScene,
    pmx_model: Option<pmx::PmxModel>,
    skeleton: Option<Skeleton>,
    skeleton_state: SkeletonState,
    ik_chains: Vec<IkChain>,
    physics_world: Option<JoltPhysicsWorld>,
    physics_rig: Option<PmxPhysicsRig>,
    motion: Option<MotionData>,
    physics_enabled: bool,
    playing: bool,
    current_frame: f32,
    last_tick: Option<Instant>,
    camera: OrbitCamera,
    default_camera: OrbitCamera,
    viewport: Option<GpuViewport>,
    rmb_down: bool,
    mmb_down: bool,
    modifiers: ModifiersState,
    last_cursor: Option<(f64, f64)>,
}

impl App {
    fn new(loaded: LoadedModel, motion: Option<MotionData>, physics_enabled: bool) -> Self {
        let aspect = 1280.0 / 720.0;
        let camera = if loaded.has_model {
            OrbitCamera {
                aspect,
                ..OrbitCamera::default()
            }
        } else {
            OrbitCamera::frame_bounds(loaded.scene.bounds_min, loaded.scene.bounds_max, aspect)
        };
        let playing = motion.is_some();
        Self {
            scene: loaded.scene,
            pmx_model: loaded.pmx_model,
            skeleton: loaded.skeleton,
            skeleton_state: loaded.skeleton_state,
            ik_chains: loaded.ik_chains,
            physics_world: loaded.physics_world,
            physics_rig: loaded.physics_rig,
            motion,
            physics_enabled,
            playing,
            current_frame: 0.0,
            last_tick: None,
            camera,
            default_camera: camera,
            viewport: None,
            rmb_down: false,
            mmb_down: false,
            modifiers: ModifiersState::empty(),
            last_cursor: None,
        }
    }

    fn evaluate_and_step(&mut self, dt: f32) {
        let Some(skeleton) = &self.skeleton else {
            return;
        };

        if self.playing {
            if let Some(m) = &self.motion {
                if m.max_frame > 0 {
                    self.current_frame =
                        (self.current_frame + dt * 30.0) % (m.max_frame as f32 + 1.0);
                }
            }
        }

        let poses = match (&self.pmx_model, &self.motion) {
            (Some(pmx), Some(m)) => {
                sample_bone_poses(&pmx.bones, &m.bone_tracks, self.current_frame)
            }
            _ => vec![BonePose::default(); skeleton.len()],
        };

        if self.physics_enabled {
            if let (Some(world), Some(rig)) = (&mut self.physics_world, &self.physics_rig) {
                let _ = skeleton.evaluate_fk_into(&poses, &mut self.skeleton_state, false);
                solve_all_ik(skeleton, &self.ik_chains, &mut self.skeleton_state);
                rig.sync_before_physics(world, &self.skeleton_state);
                world.step(dt);
                rig.sync_after_physics(world, skeleton, &mut self.skeleton_state);
            } else {
                let _ = skeleton.evaluate_fk_into(&poses, &mut self.skeleton_state, true);
                solve_all_ik(skeleton, &self.ik_chains, &mut self.skeleton_state);
            }
        } else {
            let _ = skeleton.evaluate_fk_into(&poses, &mut self.skeleton_state, true);
            solve_all_ik(skeleton, &self.ik_chains, &mut self.skeleton_state);
        }

        self.scene.update_skeleton(&self.skeleton_state);

        if let (Some(pmx), Some(m)) = (&self.pmx_model, &self.motion) {
            let weights = sample_morph_weights(&pmx.morphs, &m.morph_tracks, self.current_frame);
            self.scene.apply_vertex_morphs(pmx, &weights);
        }

        if let Some(vp) = &self.viewport {
            vp.gpu_scene.update_pose(&vp.ctx.queue, &self.scene);
        }
    }

    fn reset_to_frame_zero(&mut self) {
        self.current_frame = 0.0;
        if let Some(skeleton) = &self.skeleton {
            let poses = match (&self.pmx_model, &self.motion) {
                (Some(pmx), Some(m)) => sample_bone_poses(&pmx.bones, &m.bone_tracks, 0.0),
                _ => vec![BonePose::default(); skeleton.len()],
            };
            let _ = skeleton.evaluate_fk_into(&poses, &mut self.skeleton_state, true);
            solve_all_ik(skeleton, &self.ik_chains, &mut self.skeleton_state);
            if let (Some(world), Some(rig)) = (&mut self.physics_world, &self.physics_rig) {
                rig.reset_to_pose(world, &self.skeleton_state);
            }
            self.scene.update_skeleton(&self.skeleton_state);
            if let (Some(pmx), Some(m)) = (&self.pmx_model, &self.motion) {
                let weights = sample_morph_weights(&pmx.morphs, &m.morph_tracks, 0.0);
                self.scene.apply_vertex_morphs(pmx, &weights);
            }
            if let Some(vp) = &self.viewport {
                vp.gpu_scene.update_pose(&vp.ctx.queue, &self.scene);
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.viewport.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title("MikuMikuNEXT")
            .with_inner_size(LogicalSize::new(1280, 720));
        if let Some(icon) = load_embedded_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                eprintln!("Failed to create window: {err}");
                event_loop.exit();
                return;
            }
        };

        let size = window.inner_size();
        let (ctx, surface, config) =
            match RenderContext::new_for_surface(window.clone(), size.width, size.height) {
                Ok(v) => v,
                Err(err) => {
                    eprintln!("Failed to initialize wgpu surface: {err}");
                    event_loop.exit();
                    return;
                }
            };

        let renderer = MmdRenderer::new(&ctx, config.format);
        let gpu_scene = renderer.upload_scene(&ctx, &self.scene);
        let depth_view = create_depth_view(&ctx.device, config.width, config.height);
        self.camera.aspect = config.width as f32 / config.height.max(1) as f32;
        self.last_tick = Some(Instant::now());
        window.request_redraw();

        self.viewport = Some(GpuViewport {
            window,
            ctx,
            surface,
            config,
            depth_view,
            renderer,
            gpu_scene,
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if self.viewport.is_none() {
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    return;
                }
                let vp = self.viewport.as_mut().expect("viewport checked");
                vp.config.width = size.width;
                vp.config.height = size.height;
                vp.surface.configure(&vp.ctx.device, &vp.config);
                vp.depth_view = create_depth_view(&vp.ctx.device, size.width, size.height);
                self.camera.aspect = size.width as f32 / size.height as f32;
                vp.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                match button {
                    MouseButton::Right => self.rmb_down = pressed,
                    MouseButton::Middle => self.mmb_down = pressed,
                    _ => {}
                }
                if !self.rmb_down && !self.mmb_down {
                    self.last_cursor = None;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cur = (position.x, position.y);
                if let Some((lx, ly)) = self.last_cursor {
                    let dx = (cur.0 - lx) as f32;
                    let dy = (cur.1 - ly) as f32;
                    let pan_mode = self.mmb_down || (self.rmb_down && self.modifiers.shift_key());
                    if pan_mode {
                        let scale = self.camera.distance * 0.0015;
                        self.camera.pan(-dx * scale, dy * scale);
                        if let Some(vp) = &self.viewport {
                            vp.window.request_redraw();
                        }
                    } else if self.rmb_down {
                        self.camera.orbit(-dx * 0.006, dy * 0.006);
                        if let Some(vp) = &self.viewport {
                            vp.window.request_redraw();
                        }
                    }
                }
                if self.rmb_down || self.mmb_down {
                    self.last_cursor = Some(cur);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                if scroll_y.abs() > 1e-4 {
                    let factor = if scroll_y > 0.0 { 0.9 } else { 1.1 };
                    self.camera.zoom(factor);
                    if let Some(vp) = &self.viewport {
                        vp.window.request_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    match event.physical_key {
                        PhysicalKey::Code(KeyCode::KeyR) => {
                            let aspect = self.camera.aspect;
                            self.camera = self.default_camera;
                            self.camera.aspect = aspect;
                        }
                        PhysicalKey::Code(KeyCode::Space) => {
                            self.playing = !self.playing;
                            self.last_tick = Some(Instant::now());
                        }
                        PhysicalKey::Code(KeyCode::KeyP) => {
                            self.physics_enabled = !self.physics_enabled;
                            if self.physics_enabled {
                                if let (Some(world), Some(rig)) =
                                    (&mut self.physics_world, &self.physics_rig)
                                {
                                    rig.reset_to_pose(world, &self.skeleton_state);
                                }
                            }
                        }
                        PhysicalKey::Code(KeyCode::Home) => {
                            self.reset_to_frame_zero();
                        }
                        _ => {}
                    }
                    if let Some(vp) = &self.viewport {
                        vp.window.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = self
                    .last_tick
                    .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.0, 0.1))
                    .unwrap_or(1.0 / 60.0);
                self.last_tick = Some(now);

                if self.playing || (self.physics_enabled && self.physics_rig.is_some()) {
                    self.evaluate_and_step(dt);
                }

                let vp = self.viewport.as_mut().expect("viewport checked");
                if vp.config.width == 0 || vp.config.height == 0 {
                    return;
                }
                match vp.surface.get_current_texture() {
                    Ok(frame) => {
                        let color_view = frame
                            .texture
                            .create_view(&wgpu::TextureViewDescriptor::default());
                        let mut encoder =
                            vp.ctx
                                .device
                                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                    label: Some("mmn-viewport-encoder"),
                                });
                        vp.renderer.encode_scene_passes(
                            &vp.ctx.queue,
                            &mut encoder,
                            &color_view,
                            &vp.depth_view,
                            &vp.gpu_scene,
                            &self.camera,
                        );
                        vp.ctx.queue.submit(Some(encoder.finish()));
                        frame.present();
                    }
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        vp.surface.configure(&vp.ctx.device, &vp.config);
                    }
                    Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                    Err(wgpu::SurfaceError::Timeout | wgpu::SurfaceError::Other) => {}
                }

                if self.playing || (self.physics_enabled && self.physics_rig.is_some()) {
                    vp.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mmn-viewport-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

const EMBEDDED_ICON_PNG: &[u8] = include_bytes!("../../../assets/branding/icons/icon-256.png");

fn load_embedded_icon() -> Option<Icon> {
    let img = mmn_render::image::load_from_memory(EMBEDDED_ICON_PNG)
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn load_pmx_bundle(
    m: pmx::PmxModel,
    base_dir: Option<&Path>,
    enable_physics: bool,
) -> Result<LoadedModel> {
    let bone_defs: Vec<BoneDef> = m
        .bones
        .iter()
        .map(|b| {
            let inherit = b.inherit.and_then(|inh| {
                inh.parent.map(|p| BoneInherit {
                    parent: p as usize,
                    weight: inh.weight,
                    rotate: (b.flags & pmx::bone_flags::INHERIT_ROTATION) != 0,
                    translate: (b.flags & pmx::bone_flags::INHERIT_TRANSLATION) != 0,
                    local: (b.flags & pmx::bone_flags::LOCAL_INHERIT) != 0,
                })
            });
            BoneDef {
                name: b.name_local.clone(),
                parent: b.parent.map(|p| p as usize),
                bind_position: Vec3::from_array(b.position),
                deform_layer: b.layer,
                deform_after_physics: b.deform_after_physics(),
                inherit,
            }
        })
        .collect();
    let skeleton = Skeleton::new(bone_defs).context("failed to build PMX skeleton")?;
    let poses = vec![BonePose::default(); skeleton.len()];
    let skeleton_state = skeleton.evaluate_fk(&poses, true)?;

    let ik_chains: Vec<IkChain> = m
        .bones
        .iter()
        .enumerate()
        .filter_map(|(idx, b)| {
            let ik = b.ik.as_ref()?;
            let target = ik.target? as usize;
            let links = ik
                .links
                .iter()
                .map(|l| IkLink {
                    bone: l.bone as usize,
                    limits: l
                        .limits
                        .map(|[lo, hi]| (Vec3::from_array(lo), Vec3::from_array(hi))),
                })
                .collect();
            Some(IkChain {
                ik_bone: idx,
                effector_bone: target,
                loop_count: ik.loop_count.max(1) as u32,
                limit_radians: ik.limit_radians,
                links,
            })
        })
        .collect();

    let (physics_world, physics_rig) = if enable_physics && !m.rigid_bodies.is_empty() {
        let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz())?;
        let rig = PmxPhysicsRig::from_pmx(&mut world, &m.rigid_bodies, &m.joints, &skeleton)?;
        rig.reset_to_pose(&mut world, &skeleton_state);
        (Some(world), Some(rig))
    } else {
        (None, None)
    };

    let scene = RenderScene::from_pmx(&m, &skeleton_state, base_dir);
    Ok(LoadedModel {
        scene,
        pmx_model: Some(m),
        skeleton: Some(skeleton),
        skeleton_state,
        ik_chains,
        physics_world,
        physics_rig,
        has_model: true,
    })
}

fn load_model(model_path: Option<&Path>, enable_physics: bool) -> Result<LoadedModel> {
    let Some(path) = model_path else {
        return Ok(LoadedModel {
            scene: RenderScene::placeholder_scene(),
            pmx_model: None,
            skeleton: None,
            skeleton_state: SkeletonState::new(0),
            ik_chains: Vec::new(),
            physics_world: None,
            physics_rig: None,
            has_model: false,
        });
    };
    let bytes =
        std::fs::read(path).with_context(|| format!("failed to read model: {}", path.display()))?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("pmx") => {
            let m = pmx::parse(&bytes, &Limits::default())
                .with_context(|| format!("failed to parse PMX: {}", path.display()))?;
            load_pmx_bundle(m, path.parent(), enable_physics)
        }
        Some("pmd") => {
            let m = pmd::parse(&bytes, &Limits::default())
                .with_context(|| format!("failed to parse PMD: {}", path.display()))?;
            let skel = SkeletonState::new(m.bones.len());
            Ok(LoadedModel {
                scene: RenderScene::from_pmd(&m, &skel, path.parent()),
                pmx_model: None,
                skeleton: None,
                skeleton_state: skel,
                ik_chains: Vec::new(),
                physics_world: None,
                physics_rig: None,
                has_model: true,
            })
        }
        _ => match detect_magic(&bytes) {
            MmdAssetKind::Pmx => {
                let m = pmx::parse(&bytes, &Limits::default())?;
                load_pmx_bundle(m, path.parent(), enable_physics)
            }
            MmdAssetKind::Pmd => {
                let m = pmd::parse(&bytes, &Limits::default())?;
                let skel = SkeletonState::new(m.bones.len());
                Ok(LoadedModel {
                    scene: RenderScene::from_pmd(&m, &skel, path.parent()),
                    pmx_model: None,
                    skeleton: None,
                    skeleton_state: skel,
                    ik_chains: Vec::new(),
                    physics_world: None,
                    physics_rig: None,
                    has_model: true,
                })
            }
            _ => bail!(
                "unsupported model format (expected .pmx or .pmd): {}",
                path.display()
            ),
        },
    }
}

fn load_motion(motion_path: Option<&Path>) -> Result<Option<MotionData>> {
    let Some(path) = motion_path else {
        return Ok(None);
    };
    let bytes =
        std::fs::read(path).with_context(|| format!("failed to read VMD: {}", path.display()))?;
    let vmd_model = vmd::parse(&bytes, &Limits::default())
        .with_context(|| format!("failed to parse VMD: {}", path.display()))?;

    let mut bone_tracks: HashMap<String, Vec<(u32, Vec3, Quat)>> = HashMap::new();
    let mut max_frame = 0u32;
    for kf in &vmd_model.bone_frames {
        max_frame = max_frame.max(kf.frame);
        let pos = Vec3::from_array(kf.position);
        let rot = Quat::from_array(kf.rotation);
        let rot = if rot.is_finite() && rot.length_squared() > 1e-12 {
            rot.normalize()
        } else {
            Quat::IDENTITY
        };
        bone_tracks
            .entry(kf.name.clone())
            .or_default()
            .push((kf.frame, pos, rot));
    }
    for keys in bone_tracks.values_mut() {
        keys.sort_by_key(|(f, _, _)| *f);
    }

    let mut morph_tracks: HashMap<String, Vec<(u32, f32)>> = HashMap::new();
    for kf in &vmd_model.morph_frames {
        max_frame = max_frame.max(kf.frame);
        morph_tracks
            .entry(kf.name.clone())
            .or_default()
            .push((kf.frame, kf.weight));
    }
    for keys in morph_tracks.values_mut() {
        keys.sort_by_key(|(f, _)| *f);
    }

    Ok(Some(MotionData {
        bone_tracks,
        morph_tracks,
        max_frame,
    }))
}

fn sample_bone_poses(
    bones: &[pmx::PmxBone],
    tracks: &HashMap<String, Vec<(u32, Vec3, Quat)>>,
    frame: f32,
) -> Vec<BonePose> {
    bones
        .iter()
        .map(|b| {
            let Some(keys) = tracks.get(&b.name_local) else {
                return BonePose::default();
            };
            if keys.is_empty() {
                return BonePose::default();
            }
            let idx = keys.partition_point(|(f, _, _)| (*f as f32) <= frame);
            let (translation, rotation) = if idx == 0 {
                (keys[0].1, keys[0].2)
            } else if idx >= keys.len() {
                let last = keys[keys.len() - 1];
                (last.1, last.2)
            } else {
                let (f0, p0, r0) = keys[idx - 1];
                let (f1, p1, r1) = keys[idx];
                let span = (f1 as f32) - (f0 as f32);
                if span <= 1e-5 {
                    (p1, r1)
                } else {
                    let t = ((frame - f0 as f32) / span).clamp(0.0, 1.0);
                    (p0.lerp(p1, t), r0.slerp(r1, t))
                }
            };
            BonePose {
                translation,
                rotation,
                ..Default::default()
            }
        })
        .collect()
}

fn sample_morph_weights(
    morphs: &[pmx::PmxMorph],
    tracks: &HashMap<String, Vec<(u32, f32)>>,
    frame: f32,
) -> Vec<f32> {
    morphs
        .iter()
        .map(|m| {
            let Some(keys) = tracks.get(&m.name_local) else {
                return 0.0;
            };
            if keys.is_empty() {
                return 0.0;
            }
            let idx = keys.partition_point(|(f, _)| (*f as f32) <= frame);
            if idx == 0 {
                keys[0].1
            } else if idx >= keys.len() {
                keys[keys.len() - 1].1
            } else {
                let (f0, w0) = keys[idx - 1];
                let (f1, w1) = keys[idx];
                let span = (f1 as f32) - (f0 as f32);
                if span <= 1e-5 {
                    w1
                } else {
                    let t = ((frame - f0 as f32) / span).clamp(0.0, 1.0);
                    w0 + (w1 - w0) * t
                }
            }
        })
        .collect()
}

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    let args = Args::parse();
    let loaded = load_model(args.model.as_deref(), args.physics)?;
    let motion = load_motion(args.motion.as_deref())?;
    let event_loop = EventLoop::new()?;
    let mut app = App::new(loaded, motion, args.physics);
    event_loop.run_app(&mut app)?;
    Ok(())
}
