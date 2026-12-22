mod audio;
mod lookdev;

use audio::AudioPlayer;
use lookdev::LookDevPanel;
use mmn_render::{SceneSlice, VmdCameraTrack};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use clap::Parser;
use glam::{Quat, Vec3};
use mmn_core::{BoneDef, BoneInherit, BonePose, IkChain, IkLink, Skeleton, SkeletonState};
use mmn_formats::{detect_magic, pmd, pmx, vmd, Limits, MmdAssetKind};
use mmn_physics::{PhysicsBackend, PmxPhysicsSession};
use mmn_render::{
    wgpu, EmdDocument, GpuScene, MaterialSidecar, MmdRenderer, OrbitCamera, RenderContext,
    RenderScene,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Icon, Window, WindowId};

#[derive(Parser)]
#[command(name = "mikumikunext", version, about = "MikuMikuNEXT Desktop Studio")]
struct Args {
    /// Repeatable PMX/PMD model paths to load at startup
    #[arg(long)]
    model: Vec<PathBuf>,
    /// Repeatable VMD motion paths (matched positionally to `--model`)
    #[arg(long)]
    motion: Vec<PathBuf>,
    /// Optional repeatable `x,y,z` world offsets (matched positionally to `--model`)
    #[arg(long)]
    offset: Vec<String>,
    /// Optional VMD camera path for live playback (toggle with `C` key)
    #[arg(long)]
    camera: Option<PathBuf>,
    /// Optional synced audio file (`.wav`, `.mp3`, `.ogg`)
    #[arg(long)]
    audio: Option<PathBuf>,
    /// Optional repeatable stage PMX/PMD model paths appended as static environment
    #[arg(long)]
    stage: Vec<PathBuf>,
    /// Physics backend: `bullet` (default, stock-MMD parity), `jolt`, or `false`
    #[arg(long, default_value = "bullet")]
    physics: String,
    /// Shading pipeline: `toon`, `raycast`, pack ID in `shaders/`, or pack directory path
    #[arg(long, default_value = "toon")]
    shader: String,
    /// Optional `.emd` per-model effect assignment file
    #[arg(long)]
    emd: Option<PathBuf>,
    /// Optional `.emm` scene effect assignment file
    #[arg(long)]
    emm: Option<PathBuf>,
    /// Optional `.mmnmat` TOML sidecar override file
    #[arg(long)]
    mmnmat: Option<PathBuf>,
    /// Optional `.mmnscene` TOML lighting/bloom/FXAA scene file
    #[arg(long)]
    scene: Option<PathBuf>,
}

struct GpuViewport {
    window: Arc<Window>,
    ctx: RenderContext,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    hdr_targets: mmn_render::HdrTargets,
    renderer: MmdRenderer,
    gpu_scene: GpuScene,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
}

type BoneKey = (u32, Vec3, Quat);
type IndexedBoneTrack = (usize, Vec<BoneKey>);

struct IndexedMotion {
    bone_tracks: Vec<IndexedBoneTrack>,
    morph_tracks: Vec<(usize, Vec<(u32, f32)>)>,
    max_frame: u32,
}

struct LoadedModel {
    scene: RenderScene,
    pmx_model: Option<pmx::PmxModel>,
    skeleton: Option<Skeleton>,
    skeleton_state: SkeletonState,
    ik_chains: Vec<IkChain>,
    physics_session: Option<PmxPhysicsSession>,
    #[allow(dead_code)]
    has_model: bool,
}

struct Actor {
    pmx_model: Option<pmx::PmxModel>,
    skeleton: Skeleton,
    skeleton_state: SkeletonState,
    ik_chains: Vec<IkChain>,
    physics_session: Option<PmxPhysicsSession>,
    motion: Option<IndexedMotion>,
    poses_buf: Vec<BonePose>,
    morph_weights_buf: Vec<f32>,
    slice: SceneSlice,
    offset: Vec3,
}

struct App {
    scene: RenderScene,
    actors: Vec<Actor>,
    max_frame: u32,
    physics_enabled: bool,
    shader_spec: String,
    playing: bool,
    current_frame: f32,
    playback_accum_secs: f64,
    playback_started: Option<Instant>,
    last_tick: Option<Instant>,
    fps_timer: f32,
    fps_frames: u32,
    current_fps: u32,
    last_phys_ms: f32,
    camera: OrbitCamera,
    default_camera: OrbitCamera,
    camera_track: VmdCameraTrack,
    use_vmd_camera: bool,
    audio_player: Option<AudioPlayer>,
    viewport: Option<GpuViewport>,
    rmb_down: bool,
    mmb_down: bool,
    modifiers: ModifiersState,
    last_cursor: Option<(f64, f64)>,
    lookdev: LookDevPanel,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    fn new(
        scene: RenderScene,
        actors: Vec<Actor>,
        has_model: bool,
        camera_track: VmdCameraTrack,
        audio_player: Option<AudioPlayer>,
        physics_enabled: bool,
        shader_spec: String,
        scene_path: PathBuf,
        mmnmat_path: PathBuf,
    ) -> Self {
        let aspect = 1280.0 / 720.0;
        let camera = if has_model {
            OrbitCamera {
                aspect,
                ..OrbitCamera::default()
            }
        } else {
            OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, aspect)
        };
        let max_frame = actors
            .iter()
            .filter_map(|a| a.motion.as_ref().map(|m| m.max_frame))
            .max()
            .unwrap_or(0);
        let playing = actors.iter().any(|a| a.motion.is_some());
        Self {
            scene,
            actors,
            max_frame,
            physics_enabled,
            shader_spec,
            playing,
            current_frame: 0.0,
            playback_accum_secs: 0.0,
            playback_started: playing.then(Instant::now),
            last_tick: None,
            fps_timer: 0.0,
            fps_frames: 0,
            current_fps: 0,
            last_phys_ms: 0.0,
            camera,
            default_camera: camera,
            use_vmd_camera: !camera_track.is_empty(),
            camera_track,
            audio_player,
            viewport: None,
            rmb_down: false,
            mmb_down: false,
            modifiers: ModifiersState::empty(),
            last_cursor: None,
            lookdev: LookDevPanel::new(scene_path, mmnmat_path),
        }
    }

    fn update_window_title(&self) {
        let Some(vp) = &self.viewport else {
            return;
        };
        let phys_label = if self.physics_enabled { "ON" } else { "OFF" };
        let frame_num = self.current_frame.round() as u32;
        vp.window.set_title(&format!(
            "MikuMikuNEXT — {} FPS (phys {:.1}ms) | Frame {} | Physics {}",
            self.current_fps, self.last_phys_ms, frame_num, phys_label
        ));
    }

    fn evaluate_and_step(&mut self, dt: f32) {
        if self.actors.is_empty() {
            return;
        }

        let prev_frame = self.current_frame;
        let mut looped = false;
        if self.playing && self.max_frame > 0 {
            let elapsed_secs = if let Some(audio) = &self.audio_player {
                audio.position_secs()
            } else {
                self.playback_accum_secs
                    + self
                        .playback_started
                        .map_or(0.0, |t| t.elapsed().as_secs_f64())
            };
            let span = self.max_frame as f32 + 1.0;
            self.current_frame = (elapsed_secs * 30.0) as f32 % span;
            if self.current_frame + 1.0 < prev_frame {
                looped = true;
                self.playback_accum_secs = 0.0;
                self.playback_started = Some(Instant::now());
                if let Some(audio) = &mut self.audio_player {
                    audio.restart(true);
                }
            }
        }

        let frame = self.current_frame;
        let physics_enabled = self.physics_enabled;
        let step_dt = dt.clamp(1.0 / 240.0, 1.0 / 30.0);
        let collision_steps = if step_dt > 1.0 / 50.0 { 2 } else { 1 };
        let t_phys = Instant::now();
        let any_phys = physics_enabled && self.actors.iter().any(|a| a.physics_session.is_some());

        let step_actor = |actor: &mut Actor| {
            if let Some(m) = &actor.motion {
                sample_indexed_bones(&m.bone_tracks, frame, &mut actor.poses_buf);
                sample_indexed_morphs(&m.morph_tracks, frame, &mut actor.morph_weights_buf);
            } else {
                actor.poses_buf.fill(BonePose::default());
            }
            if physics_enabled {
                if let Some(sess) = &mut actor.physics_session {
                    let _ = actor.skeleton.evaluate_fk_and_ik_into(
                        &actor.poses_buf,
                        &actor.ik_chains,
                        &mut actor.skeleton_state,
                        false,
                    );
                    if looped {
                        sess.reset_to_pose(&actor.skeleton_state);
                    } else {
                        sess.step_and_sync(
                            &actor.skeleton,
                            &mut actor.skeleton_state,
                            step_dt,
                            collision_steps,
                        );
                    }
                    actor.skeleton.evaluate_after_physics_into(
                        &actor.poses_buf,
                        &actor.ik_chains,
                        &mut actor.skeleton_state,
                    );
                    return;
                }
            }
            let _ = actor.skeleton.evaluate_fk_and_ik_into(
                &actor.poses_buf,
                &actor.ik_chains,
                &mut actor.skeleton_state,
                true,
            );
        };

        if self.actors.len() > 1 && any_phys {
            std::thread::scope(|s| {
                for actor in &mut self.actors {
                    s.spawn(move || step_actor(actor));
                }
            });
        } else {
            for actor in &mut self.actors {
                step_actor(actor);
            }
        }
        self.last_phys_ms = if any_phys {
            t_phys.elapsed().as_secs_f32() * 1000.0
        } else {
            0.0
        };

        let mut any_morphs = false;
        for actor in &self.actors {
            self.scene
                .update_slice_bones_offset(actor.slice, &actor.skeleton_state, actor.offset);
            let has_m = actor
                .motion
                .as_ref()
                .is_some_and(|m| !m.morph_tracks.is_empty());
            if let (Some(pmx), true) = (&actor.pmx_model, has_m) {
                self.scene
                    .apply_vertex_morphs_slice(actor.slice, pmx, &actor.morph_weights_buf);
                any_morphs = true;
            }
        }

        if self.use_vmd_camera && !self.camera_track.is_empty() {
            self.camera = self.camera_track.sample(
                self.current_frame,
                self.camera.aspect,
                self.default_camera,
            );
        }

        if let Some(vp) = &self.viewport {
            if any_morphs {
                vp.gpu_scene.update_pose(&vp.ctx.queue, &self.scene);
            } else {
                vp.gpu_scene.update_bones(&vp.ctx.queue, &self.scene);
            }
        }
    }

    fn reset_to_frame_zero(&mut self) {
        self.current_frame = 0.0;
        self.playback_accum_secs = 0.0;
        self.playback_started = self.playing.then(Instant::now);
        if let Some(audio) = &mut self.audio_player {
            audio.restart(self.playing);
        }
        for actor in &mut self.actors {
            if let Some(m) = &actor.motion {
                sample_indexed_bones(&m.bone_tracks, 0.0, &mut actor.poses_buf);
                sample_indexed_morphs(&m.morph_tracks, 0.0, &mut actor.morph_weights_buf);
            } else {
                actor.poses_buf.fill(BonePose::default());
                actor.morph_weights_buf.fill(0.0);
            }
            let _ = actor.skeleton.evaluate_fk_and_ik_into(
                &actor.poses_buf,
                &actor.ik_chains,
                &mut actor.skeleton_state,
                true,
            );
            if let Some(sess) = &mut actor.physics_session {
                sess.reset_to_pose(&actor.skeleton_state);
            }
            self.scene
                .update_slice_bones_offset(actor.slice, &actor.skeleton_state, actor.offset);
            if let (Some(pmx), Some(_)) = (&actor.pmx_model, &actor.motion) {
                self.scene
                    .apply_vertex_morphs_slice(actor.slice, pmx, &actor.morph_weights_buf);
            }
        }
        if self.use_vmd_camera && !self.camera_track.is_empty() {
            self.camera = self.camera_track.sample(
                self.current_frame,
                self.camera.aspect,
                self.default_camera,
            );
        }
        if let Some(vp) = &self.viewport {
            vp.gpu_scene.update_pose(&vp.ctx.queue, &self.scene);
        }
        self.update_window_title();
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

        eprintln!("GPU adapter: {}", ctx.adapter_summary());
        let mut renderer = MmdRenderer::new(&ctx, config.format);
        if let Err(err) = renderer.apply_shader_spec(&ctx, &self.shader_spec) {
            eprintln!("Warning: {err}; falling back to built-in toon shader.");
        }
        let gpu_scene = renderer.upload_scene(&ctx, &self.scene);
        let msaa_view = create_msaa_view(
            &ctx.device,
            config.format,
            config.width,
            config.height,
            renderer.sample_count,
        );
        let depth_view = create_depth_view(
            &ctx.device,
            config.width,
            config.height,
            renderer.sample_count,
        );
        let hdr_targets = renderer.create_hdr_targets(&ctx.device, config.width, config.height);
        let egui_ctx = egui::Context::default();
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(&ctx.device, config.format, None, 1, false);
        self.camera.aspect = config.width as f32 / config.height.max(1) as f32;
        self.last_tick = Some(Instant::now());
        window.request_redraw();

        self.viewport = Some(GpuViewport {
            window,
            ctx,
            surface,
            config,
            msaa_view,
            depth_view,
            hdr_targets,
            renderer,
            gpu_scene,
            egui_ctx,
            egui_state,
            egui_renderer,
        });
        self.update_window_title();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if self.viewport.is_none() {
            return;
        }

        if self.lookdev.open {
            let consumed = {
                let vp = self.viewport.as_mut().expect("viewport checked");
                vp.egui_state.on_window_event(&vp.window, &event).consumed
            };
            if consumed {
                if let Some(vp) = &self.viewport {
                    vp.window.request_redraw();
                }
                return;
            }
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
                vp.msaa_view = create_msaa_view(
                    &vp.ctx.device,
                    vp.config.format,
                    size.width,
                    size.height,
                    vp.renderer.sample_count,
                );
                vp.depth_view = create_depth_view(
                    &vp.ctx.device,
                    size.width,
                    size.height,
                    vp.renderer.sample_count,
                );
                vp.hdr_targets =
                    vp.renderer
                        .create_hdr_targets(&vp.ctx.device, size.width, size.height);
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
                            if self.playing {
                                self.playback_started = Some(Instant::now());
                            } else if let Some(t) = self.playback_started.take() {
                                self.playback_accum_secs += t.elapsed().as_secs_f64();
                            }
                            if let Some(audio) = &mut self.audio_player {
                                audio.set_playing(self.playing);
                            }
                            self.last_tick = Some(Instant::now());
                            self.update_window_title();
                        }
                        PhysicalKey::Code(KeyCode::KeyC) => {
                            if !self.camera_track.is_empty() {
                                self.use_vmd_camera = !self.use_vmd_camera;
                                if !self.use_vmd_camera {
                                    let aspect = self.camera.aspect;
                                    self.camera = self.default_camera;
                                    self.camera.aspect = aspect;
                                }
                                self.update_window_title();
                            }
                        }
                        PhysicalKey::Code(KeyCode::KeyP) => {
                            self.physics_enabled = !self.physics_enabled;
                            if self.physics_enabled {
                                for actor in &mut self.actors {
                                    if let Some(sess) = &mut actor.physics_session {
                                        sess.reset_to_pose(&actor.skeleton_state);
                                    }
                                }
                            } else {
                                // Immediately re-evaluate clean FK poses without leftover physics matrices.
                                self.evaluate_and_step(0.0);
                            }
                            self.update_window_title();
                        }
                        PhysicalKey::Code(KeyCode::Home) => {
                            self.reset_to_frame_zero();
                        }
                        PhysicalKey::Code(KeyCode::F2) => {
                            self.lookdev.open = !self.lookdev.open;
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

                self.fps_timer += dt;
                self.fps_frames += 1;
                if self.fps_timer >= 0.25 {
                    self.current_fps = (self.fps_frames as f32 / self.fps_timer).round() as u32;
                    self.fps_timer = 0.0;
                    self.fps_frames = 0;
                    self.update_window_title();
                }

                if self.playing
                    || (self.physics_enabled
                        && self.actors.iter().any(|a| a.physics_session.is_some()))
                {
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
                            vp.msaa_view.as_ref(),
                            &vp.depth_view,
                            &vp.gpu_scene,
                            &self.camera,
                            Some(&vp.hdr_targets),
                        );
                        if self.lookdev.open {
                            let raw_input = vp.egui_state.take_egui_input(&vp.window);
                            let full_output = vp.egui_ctx.run(raw_input, |ctx| {
                                self.lookdev.draw(
                                    ctx,
                                    &mut self.shader_spec,
                                    &mut vp.renderer,
                                    &mut self.scene,
                                );
                            });
                            vp.egui_state
                                .handle_platform_output(&vp.window, full_output.platform_output);
                            let tris = vp
                                .egui_ctx
                                .tessellate(full_output.shapes, full_output.pixels_per_point);
                            for (id, delta) in &full_output.textures_delta.set {
                                vp.egui_renderer.update_texture(
                                    &vp.ctx.device,
                                    &vp.ctx.queue,
                                    *id,
                                    delta,
                                );
                            }
                            let screen_desc = egui_wgpu::ScreenDescriptor {
                                size_in_pixels: [vp.config.width, vp.config.height],
                                pixels_per_point: full_output.pixels_per_point,
                            };
                            vp.egui_renderer.update_buffers(
                                &vp.ctx.device,
                                &vp.ctx.queue,
                                &mut encoder,
                                &tris,
                                &screen_desc,
                            );
                            {
                                let rpass =
                                    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                        label: Some("mmn-egui-lookdev-pass"),
                                        color_attachments: &[Some(
                                            wgpu::RenderPassColorAttachment {
                                                view: &color_view,
                                                resolve_target: None,
                                                ops: wgpu::Operations {
                                                    load: wgpu::LoadOp::Load,
                                                    store: wgpu::StoreOp::Store,
                                                },
                                            },
                                        )],
                                        depth_stencil_attachment: None,
                                        timestamp_writes: None,
                                        occlusion_query_set: None,
                                    });
                                let mut rpass_static = rpass.forget_lifetime();
                                vp.egui_renderer
                                    .render(&mut rpass_static, &tris, &screen_desc);
                            }
                            for id in &full_output.textures_delta.free {
                                vp.egui_renderer.free_texture(id);
                            }
                            if let Some(pack) = self.lookdev.pending_shader.take() {
                                if let Err(err) = vp.renderer.apply_shader_spec(&vp.ctx, &pack) {
                                    self.lookdev.status = format!("Shader error: {err}");
                                } else {
                                    self.lookdev.status = format!("Shader: {pack}");
                                }
                            }
                            if self.lookdev.mat_dirty {
                                vp.gpu_scene = vp.renderer.upload_scene(&vp.ctx, &self.scene);
                                self.lookdev.mat_dirty = false;
                            }
                        }
                        vp.ctx.queue.submit(Some(encoder.finish()));
                        frame.present();
                    }
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        vp.surface.configure(&vp.ctx.device, &vp.config);
                    }
                    Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                    Err(wgpu::SurfaceError::Timeout | wgpu::SurfaceError::Other) => {}
                }

                if self.lookdev.pending_toggle_play {
                    self.lookdev.pending_toggle_play = false;
                    self.playing = !self.playing;
                    self.last_tick = Some(Instant::now());
                    self.update_window_title();
                }
                if self.lookdev.pending_toggle_physics {
                    self.lookdev.pending_toggle_physics = false;
                    self.physics_enabled = !self.physics_enabled;
                    if self.physics_enabled {
                        for actor in &mut self.actors {
                            if let Some(sess) = &mut actor.physics_session {
                                sess.reset_to_pose(&actor.skeleton_state);
                            }
                        }
                    } else {
                        self.evaluate_and_step(0.0);
                    }
                    self.update_window_title();
                }
                if self.lookdev.pending_toggle_camera {
                    self.lookdev.pending_toggle_camera = false;
                    if !self.camera_track.is_empty() {
                        self.use_vmd_camera = !self.use_vmd_camera;
                        if !self.use_vmd_camera {
                            let aspect = self.camera.aspect;
                            self.camera = self.default_camera;
                            self.camera.aspect = aspect;
                        }
                        self.update_window_title();
                    }
                }

                if self.playing
                    || (self.physics_enabled
                        && self.actors.iter().any(|a| a.physics_session.is_some()))
                {
                    vp.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn create_msaa_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Option<wgpu::TextureView> {
    if sample_count <= 1 {
        return None;
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mmn-viewport-msaa"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    Some(tex.create_view(&wgpu::TextureViewDescriptor::default()))
}

fn create_depth_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    sample_count: u32,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mmn-viewport-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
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
    physics_backend: Option<PhysicsBackend>,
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

    let physics_session = if let Some(backend) = physics_backend {
        if !m.rigid_bodies.is_empty() {
            let mut sess =
                PmxPhysicsSession::from_pmx(backend, &m.rigid_bodies, &m.joints, &skeleton, 60)?;
            sess.reset_to_pose(&skeleton_state);
            Some(sess)
        } else {
            None
        }
    } else {
        None
    };

    let scene = RenderScene::from_pmx(&m, &skeleton_state, base_dir);
    Ok(LoadedModel {
        scene,
        pmx_model: Some(m),
        skeleton: Some(skeleton),
        skeleton_state,
        ik_chains,
        physics_session,
        has_model: true,
    })
}

fn load_model(
    model_path: Option<&Path>,
    physics_backend: Option<PhysicsBackend>,
) -> Result<LoadedModel> {
    let Some(path) = model_path else {
        return Ok(LoadedModel {
            scene: RenderScene::placeholder_scene(),
            pmx_model: None,
            skeleton: None,
            skeleton_state: SkeletonState::new(0),
            ik_chains: Vec::new(),
            physics_session: None,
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
            load_pmx_bundle(m, path.parent(), physics_backend)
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
                physics_session: None,
                has_model: true,
            })
        }
        _ => match detect_magic(&bytes) {
            MmdAssetKind::Pmx => {
                let m = pmx::parse(&bytes, &Limits::default())?;
                load_pmx_bundle(m, path.parent(), physics_backend)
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
                    physics_session: None,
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

fn load_indexed_motion(
    motion_path: Option<&Path>,
    pmx_model: Option<&pmx::PmxModel>,
) -> Result<Option<IndexedMotion>> {
    let Some(path) = motion_path else {
        return Ok(None);
    };
    let bytes =
        std::fs::read(path).with_context(|| format!("failed to read VMD: {}", path.display()))?;
    let vmd_model = vmd::parse(&bytes, &Limits::default())
        .with_context(|| format!("failed to parse VMD: {}", path.display()))?;

    let bone_lookup: HashMap<&str, usize> = pmx_model
        .map(|m| {
            m.bones
                .iter()
                .enumerate()
                .map(|(i, b)| (b.name_local.as_str(), i))
                .collect()
        })
        .unwrap_or_default();

    let morph_lookup: HashMap<&str, usize> = pmx_model
        .map(|m| {
            m.morphs
                .iter()
                .enumerate()
                .map(|(i, m)| (m.name_local.as_str(), i))
                .collect()
        })
        .unwrap_or_default();

    let mut bone_grouped: HashMap<usize, Vec<BoneKey>> = HashMap::new();
    let mut max_frame = 0u32;
    for kf in &vmd_model.bone_frames {
        max_frame = max_frame.max(kf.frame);
        let Some(&bone_idx) = bone_lookup.get(kf.name.as_str()) else {
            continue;
        };
        let pos = Vec3::from_array(kf.position);
        let rot = Quat::from_array(kf.rotation);
        let rot = if rot.is_finite() && rot.length_squared() > 1e-12 {
            rot.normalize()
        } else {
            Quat::IDENTITY
        };
        bone_grouped
            .entry(bone_idx)
            .or_default()
            .push((kf.frame, pos, rot));
    }
    let mut bone_tracks: Vec<IndexedBoneTrack> = bone_grouped
        .into_iter()
        .map(|(idx, mut keys)| {
            keys.sort_by_key(|(f, _, _)| *f);
            (idx, keys)
        })
        .collect();
    bone_tracks.sort_by_key(|(idx, _)| *idx);

    let mut morph_grouped: HashMap<usize, Vec<(u32, f32)>> = HashMap::new();
    for kf in &vmd_model.morph_frames {
        max_frame = max_frame.max(kf.frame);
        let Some(&morph_idx) = morph_lookup.get(kf.name.as_str()) else {
            continue;
        };
        morph_grouped
            .entry(morph_idx)
            .or_default()
            .push((kf.frame, kf.weight));
    }
    let mut morph_tracks: Vec<(usize, Vec<(u32, f32)>)> = morph_grouped
        .into_iter()
        .map(|(idx, mut keys)| {
            keys.sort_by_key(|(f, _)| *f);
            (idx, keys)
        })
        .collect();
    morph_tracks.sort_by_key(|(idx, _)| *idx);

    Ok(Some(IndexedMotion {
        bone_tracks,
        morph_tracks,
        max_frame,
    }))
}

fn sample_indexed_bones(tracks: &[IndexedBoneTrack], frame: f32, out: &mut [BonePose]) {
    for (bone_idx, keys) in tracks {
        if *bone_idx >= out.len() || keys.is_empty() {
            continue;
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
        out[*bone_idx].translation = translation;
        out[*bone_idx].rotation = rotation;
    }
}

fn sample_indexed_morphs(tracks: &[(usize, Vec<(u32, f32)>)], frame: f32, out: &mut [f32]) {
    for (morph_idx, keys) in tracks {
        if *morph_idx >= out.len() || keys.is_empty() {
            continue;
        }
        let idx = keys.partition_point(|(f, _)| (*f as f32) <= frame);
        out[*morph_idx] = if idx == 0 {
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
        };
    }
}

fn parse_offset_arg(raw: Option<&str>) -> Vec3 {
    let Some(s) = raw else {
        return Vec3::ZERO;
    };
    let parts: Vec<f32> = s
        .split(',')
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    if parts.len() == 3 {
        Vec3::new(parts[0], parts[1], parts[2])
    } else {
        Vec3::ZERO
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    let args = Args::parse();
    let phys_backend = PhysicsBackend::parse_flag(&args.physics).map_err(|e| anyhow::anyhow!(e))?;
    let mut composite_scene = RenderScene::empty();
    let mut actors: Vec<Actor> = Vec::new();
    let has_model = !args.model.is_empty();

    if has_model {
        for (idx, model_path) in args.model.iter().enumerate() {
            let mut loaded = load_model(Some(model_path.as_path()), phys_backend)?;
            if idx == 0 {
                if let Some(emd_path) = &args.emd {
                    let doc = EmdDocument::load(emd_path)
                        .with_context(|| format!("failed to load EMD: {}", emd_path.display()))?;
                    loaded.scene.apply_emd(&doc, emd_path.parent());
                }
            }
            let auto_mmnmat = if idx == 0 { args.mmnmat.clone() } else { None }
                .or_else(|| MaterialSidecar::discover_for_model(model_path));
            if let Some(mat_path) = auto_mmnmat {
                let sidecar = MaterialSidecar::load_from_path(&mat_path)
                    .with_context(|| format!("failed to load mmnmat: {}", mat_path.display()))?;
                loaded.scene.apply_mmnmat(&sidecar);
            }
            let motion = load_indexed_motion(
                args.motion.get(idx).map(|p| p.as_path()),
                loaded.pmx_model.as_ref(),
            )?;
            let offset = parse_offset_arg(args.offset.get(idx).map(|s| s.as_str()));
            if let Some(skeleton) = loaded.skeleton {
                let bone_len = skeleton.len();
                let morph_len = loaded.pmx_model.as_ref().map_or(0, |m| m.morphs.len());
                let poses_buf = vec![BonePose::default(); bone_len];
                let mut state = loaded.skeleton_state;
                let _ = skeleton.evaluate_fk_and_ik_into(
                    &poses_buf,
                    &loaded.ik_chains,
                    &mut state,
                    true,
                );
                if let Some(sess) = &mut loaded.physics_session {
                    sess.reset_to_pose(&state);
                }
                loaded.scene.update_skeleton(&state);
                let slice = composite_scene.append_scene(&loaded.scene);
                actors.push(Actor {
                    pmx_model: loaded.pmx_model,
                    skeleton,
                    skeleton_state: state,
                    ik_chains: loaded.ik_chains,
                    physics_session: loaded.physics_session,
                    motion,
                    poses_buf,
                    morph_weights_buf: vec![0.0; morph_len],
                    slice,
                    offset,
                });
            } else {
                composite_scene.append_scene(&loaded.scene);
            }
        }
    } else {
        let loaded = load_model(None, None)?;
        composite_scene = loaded.scene;
    }

    for stage_path in &args.stage {
        if let Ok(stage_loaded) = load_model(Some(stage_path.as_path()), None) {
            composite_scene.append_scene(&stage_loaded.scene);
        }
    }

    let first_model = args.model.first();
    let effective_shader = if let Some(scene_path) = &args.scene {
        let cfg = mmn_render::SceneSettings::load_from_path(scene_path)
            .with_context(|| format!("failed to load mmnscene: {}", scene_path.display()))?;
        cfg.shader.unwrap_or(args.shader)
    } else {
        args.shader
    };
    let scene_out_path = args.scene.clone().unwrap_or_else(|| {
        first_model
            .map(|p| p.with_extension("mmnscene"))
            .unwrap_or_else(|| PathBuf::from("studio.mmnscene"))
    });
    let mmnmat_out_path = args.mmnmat.clone().unwrap_or_else(|| {
        first_model
            .map(|p| p.with_extension("mmnmat"))
            .unwrap_or_else(|| PathBuf::from("materials.mmnmat"))
    });
    let camera_track = if let Some(cam_path) = &args.camera {
        let bytes = std::fs::read(cam_path)
            .with_context(|| format!("failed to read camera VMD: {}", cam_path.display()))?;
        let parsed = vmd::parse(&bytes, &Limits::default())?;
        VmdCameraTrack::from_frames(parsed.camera_frames)
    } else {
        VmdCameraTrack::default()
    };
    let any_motion = actors.iter().any(|a| a.motion.is_some());
    let audio_player = args
        .audio
        .as_deref()
        .and_then(|p| AudioPlayer::load(p, any_motion));
    let event_loop = EventLoop::new()?;
    let mut app = App::new(
        composite_scene,
        actors,
        has_model,
        camera_track,
        audio_player,
        phys_backend.is_some(),
        effective_shader,
        scene_out_path,
        mmnmat_out_path,
    );
    event_loop.run_app(&mut app)?;
    Ok(())
}
