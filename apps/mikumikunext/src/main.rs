use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use clap::Parser;
use mmn_core::SkeletonState;
use mmn_formats::{detect_magic, pmd, pmx, Limits, MmdAssetKind};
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
    /// Optional PMX model path to load at startup
    #[arg(long)]
    model: Option<PathBuf>,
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

struct App {
    scene: RenderScene,
    camera: OrbitCamera,
    default_camera: OrbitCamera,
    viewport: Option<GpuViewport>,
    rmb_down: bool,
    mmb_down: bool,
    modifiers: ModifiersState,
    last_cursor: Option<(f64, f64)>,
}

impl App {
    fn new(scene: RenderScene) -> Self {
        let camera = OrbitCamera::frame_bounds(scene.bounds_min, scene.bounds_max, 1280.0 / 720.0);
        Self {
            scene,
            camera,
            default_camera: camera,
            viewport: None,
            rmb_down: false,
            mmb_down: false,
            modifiers: ModifiersState::empty(),
            last_cursor: None,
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
        let Some(vp) = self.viewport.as_mut() else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    return;
                }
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
                        vp.window.request_redraw();
                    } else if self.rmb_down {
                        self.camera.orbit(-dx * 0.006, dy * 0.006);
                        vp.window.request_redraw();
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
                    vp.window.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::KeyR)
                {
                    let aspect = self.camera.aspect;
                    self.camera = self.default_camera;
                    self.camera.aspect = aspect;
                    vp.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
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

fn load_scene(model_path: Option<&Path>) -> Result<RenderScene> {
    let Some(path) = model_path else {
        return Ok(RenderScene::placeholder_scene());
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
            let skel = SkeletonState::new(m.bones.len());
            Ok(RenderScene::from_pmx(&m, &skel, path.parent()))
        }
        Some("pmd") => {
            let m = pmd::parse(&bytes, &Limits::default())
                .with_context(|| format!("failed to parse PMD: {}", path.display()))?;
            let skel = SkeletonState::new(m.bones.len());
            Ok(RenderScene::from_pmd(&m, &skel, path.parent()))
        }
        _ => match detect_magic(&bytes) {
            MmdAssetKind::Pmx => {
                let m = pmx::parse(&bytes, &Limits::default())?;
                let skel = SkeletonState::new(m.bones.len());
                Ok(RenderScene::from_pmx(&m, &skel, path.parent()))
            }
            MmdAssetKind::Pmd => {
                let m = pmd::parse(&bytes, &Limits::default())?;
                let skel = SkeletonState::new(m.bones.len());
                Ok(RenderScene::from_pmd(&m, &skel, path.parent()))
            }
            _ => bail!(
                "unsupported model format (expected .pmx or .pmd): {}",
                path.display()
            ),
        },
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    let args = Args::parse();
    let scene = load_scene(args.model.as_deref())?;
    let event_loop = EventLoop::new()?;
    let mut app = App::new(scene);
    event_loop.run_app(&mut app)?;
    Ok(())
}
