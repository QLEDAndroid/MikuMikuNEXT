use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

mod qa_overlay;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use glam::{Quat, Vec3};
use mmn_core::{
    BoneDef, BoneInherit, BonePose, IkChain, IkLink, ProjectMetadata, Skeleton, SkeletonState,
};
use mmn_formats::{detect_magic, pmd, pmx, vmd, Limits, MmdAssetKind};
use mmn_physics::{bake_physics_to_vmd, BakeConfig, PhysicsBackend, PmxPhysicsSession};
use mmn_render::{
    wgpu, EmdDocument, MaterialOverride, MaterialSidecar, MmdRenderer, OrbitCamera, RenderContext,
    RenderScene, SceneSettings, VmdCameraTrack,
};
use serde::Serialize;

#[derive(Parser)]
#[command(name = "mmn", version, about = "MikuMikuNEXT headless CLI & MCP host")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
enum Commands {
    /// Print workspace info and default project metadata as JSON
    Info,
    /// List available MCP tools for Antigravity / Codex
    McpTools,
    /// Start the MCP server (wired in Milestone M7)
    Mcp {
        #[arg(long, default_value = "stdio")]
        transport: String,
    },
    /// Render a headless PNG snapshot of a PMX model
    Snapshot {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 512)]
        width: u32,
        #[arg(long, default_value_t = 512)]
        height: u32,
        /// Shading pipeline: `toon`, `raycast`, pack ID in `shaders/`, or pack directory path
        #[arg(long, default_value = "toon")]
        shader: String,
        /// Optional `.emd` per-model effect assignment file
        #[arg(long)]
        emd: Option<PathBuf>,
        /// Optional `.mmnmat` TOML sidecar override file
        #[arg(long)]
        mmnmat: Option<PathBuf>,
        /// Optional `.mmnscene` TOML lighting/bloom/FXAA scene file
        #[arg(long)]
        scene: Option<PathBuf>,
    },
    /// Bake rigid-body physics for a PMX model into a VMD motion file
    BakePhysics {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        motion: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 120)]
        frames: u32,
        #[arg(long, default_value_t = 120)]
        hz: u32,
    },
    /// Run automated QA benchmark & integrity checks on a PMX/PMD model
    Qa {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        motion: Option<PathBuf>,
        #[arg(long, default_value_t = 150)]
        frames: u32,
        #[arg(long, default_value_t = 60)]
        hz: u32,
        #[arg(long, default_value = "qa_out")]
        out_dir: PathBuf,
        #[arg(long, default_value = "0,30,90,149")]
        snapshot_frames: String,
        #[arg(long, default_value_t = 2.0)]
        max_stretch: f32,
        #[arg(long, num_args = 0..=1, default_value_t = true, default_missing_value = "true")]
        overlay: bool,
        #[arg(long)]
        video: Option<PathBuf>,
        #[arg(long, default_value_t = 960)]
        width: u32,
        #[arg(long, default_value_t = 540)]
        height: u32,
        /// Shading pipeline: `toon`, `raycast`, pack ID in `shaders/`, or pack directory path
        #[arg(long, default_value = "toon")]
        shader: String,
        /// Physics backend: `bullet` (default, stock-MMD parity), `jolt`, or `false`
        #[arg(long, default_value = "bullet")]
        physics: String,
    },
    /// Validate and inspect standalone WGSL shader packs
    Shader {
        #[command(subcommand)]
        command: ShaderCommands,
    },
    /// Render a clean offline MP4 video (no QA HUD overlay) with optional camera & audio muxing
    Render {
        /// Repeatable PMX/PMD character model paths
        #[arg(long, required = true)]
        model: Vec<PathBuf>,
        /// Optional repeatable VMD motion paths (matched positionally to `--model`)
        #[arg(long)]
        motion: Vec<PathBuf>,
        /// Optional repeatable stage PMX/PMD model paths (auto-loads sibling `.vmd` if present)
        #[arg(long)]
        stage: Vec<PathBuf>,
        /// Optional repeatable `x,y,z` world offsets (matched positionally to `--model`)
        #[arg(long)]
        offset: Vec<String>,
        #[arg(long)]
        camera: Option<PathBuf>,
        /// Optional VMD light keyframes file (overrides light track in `--camera` when set)
        #[arg(long)]
        light: Option<PathBuf>,
        #[arg(long)]
        audio: Option<PathBuf>,
        /// Shading pipeline: `toon`, `raycast`, pack ID in `shaders/`, or pack directory path
        #[arg(long, default_value = "toon")]
        shader: String,
        /// Optional `.emd` per-model effect assignment file
        #[arg(long)]
        emd: Option<PathBuf>,
        /// Optional `.emm` scene effect assignment file (`PmdN.show=false`, `PmdN[mat]` overrides)
        #[arg(long)]
        emm: Option<PathBuf>,
        /// Optional `.mmnmat` TOML sidecar override file
        #[arg(long)]
        mmnmat: Option<PathBuf>,
        /// Optional `.mmnscene` TOML lighting/bloom/FXAA scene file
        #[arg(long)]
        scene: Option<PathBuf>,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        #[arg(long, default_value_t = 60)]
        fps: u32,
        /// Optional starting frame index (steps physics 0..N-1 without encoding)
        #[arg(long, default_value_t = 0)]
        start_frame: u32,
        /// Total output frames (auto-detected from `--motion` VMD when omitted)
        #[arg(long)]
        frames: Option<u32>,
        /// Physics backend: `bullet` (default, stock-MMD parity), `jolt`, or `false`
        #[arg(long, default_value = "bullet")]
        physics: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Inspect material subsets (index, name, texture, alpha) and physics counts as JSON
    InspectModel {
        #[arg(long)]
        model: PathBuf,
    },
    /// Convert a legacy MME `.emd` effect assignment into a `.mmnmat` TOML sidecar
    ImportEmd {
        #[arg(long)]
        emd: PathBuf,
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Write or update a `.mmnmat` material preset override entry
    WriteMmnmat {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        material: String,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        visible: Option<bool>,
    },
    /// Write a `.mmnscene` TOML lighting/bloom/FXAA/exposure configuration file
    WriteMmnscene {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        shader: Option<String>,
        #[arg(long)]
        shadow_strength: Option<f32>,
        #[arg(long)]
        bloom_threshold: Option<f32>,
        #[arg(long)]
        bloom_intensity: Option<f32>,
        #[arg(long)]
        fxaa: Option<bool>,
        #[arg(long)]
        exposure: Option<f32>,
        #[arg(long)]
        vignette: Option<f32>,
    },
    /// Audit rendered PNGs (white spec clipping / missing tex), .mmnmat sidecars, and QA reports
    QaSuite {
        /// Optional rendered PNG image to inspect for specular clipping / solid-white fallback
        #[arg(long)]
        image: Option<PathBuf>,
        /// Optional `.mmnmat` TOML sidecar to validate (no placeholder textures, visible=false intact)
        #[arg(long)]
        mmnmat: Option<PathBuf>,
        /// Optional `report.json` files emitted by `mmn qa` to enforce hard pass/fail thresholds
        #[arg(long)]
        report: Vec<PathBuf>,
        /// Maximum allowed percentage of near-pure-white pixels (>=250 RGB) among foreground pixels
        #[arg(long, default_value_t = 12.0)]
        max_white_pct: f32,
        /// Maximum allowed locked-joint stretch across physics reports
        #[arg(long, default_value_t = 1.5)]
        max_stretch: f32,
    },
    /// Generate Sobel normal, roughness, and AO PBR maps from a diffuse texture (clean-room)
    Texgen {
        /// Source diffuse/albedo PNG/JPG texture
        #[arg(long)]
        diffuse: PathBuf,
        /// Directory where generated PBR maps will be written
        #[arg(long)]
        out_dir: PathBuf,
        /// Sobel normal-map strength multiplier
        #[arg(long, default_value_t = 1.2)]
        strength: f32,
        /// Optional material name to update inside `--mmnmat`
        #[arg(long)]
        material: Option<String>,
        /// Optional `.mmnmat` sidecar file to create/update with generated map paths
        #[arg(long)]
        mmnmat: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ShaderCommands {
    /// Validate `pack.toml` and all referenced `.wgsl` files in `<pack-dir>`
    Check {
        /// Directory containing `pack.toml` and `.wgsl` shaders
        pack_dir: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Info => {
            let meta = ProjectMetadata::default();
            println!("{}", serde_json::to_string_pretty(&meta)?);
        }
        Commands::McpTools => {
            let tools = mmn_mcp::registered_tools();
            println!("{}", serde_json::to_string_pretty(&tools)?);
        }
        Commands::Mcp { transport } => {
            eprintln!("MikuMikuNEXT MCP server stub ready (transport={transport}). Full JSON-RPC loop lands in Milestone M7.");
        }
        Commands::Snapshot {
            model,
            out,
            width,
            height,
            shader,
            emd,
            mmnmat,
            scene: scene_cfg_path,
        } => {
            let bytes = std::fs::read(&model)
                .with_context(|| format!("failed to read model: {}", model.display()))?;
            let ext = model
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase());
            let mut scene = match ext.as_deref() {
                Some("pmx") => {
                    let m = pmx::parse(&bytes, &Limits::default())
                        .with_context(|| format!("failed to parse PMX: {}", model.display()))?;
                    let skel = SkeletonState::new(m.bones.len());
                    RenderScene::from_pmx(&m, &skel, model.parent())
                }
                Some("pmd") => {
                    let m = pmd::parse(&bytes, &Limits::default())
                        .with_context(|| format!("failed to parse PMD: {}", model.display()))?;
                    let skel = SkeletonState::new(m.bones.len());
                    RenderScene::from_pmd(&m, &skel, model.parent())
                }
                _ => match detect_magic(&bytes) {
                    MmdAssetKind::Pmx => {
                        let m = pmx::parse(&bytes, &Limits::default())?;
                        let skel = SkeletonState::new(m.bones.len());
                        RenderScene::from_pmx(&m, &skel, model.parent())
                    }
                    MmdAssetKind::Pmd => {
                        let m = pmd::parse(&bytes, &Limits::default())?;
                        let skel = SkeletonState::new(m.bones.len());
                        RenderScene::from_pmd(&m, &skel, model.parent())
                    }
                    _ => bail!(
                        "unsupported model format (expected .pmx or .pmd): {}",
                        model.display()
                    ),
                },
            };
            if let Some(emd_path) = emd {
                let doc = EmdDocument::load(&emd_path)
                    .with_context(|| format!("failed to load EMD: {}", emd_path.display()))?;
                scene.apply_emd(&doc, emd_path.parent());
            }
            if let Some(mat_path) = mmnmat.or_else(|| MaterialSidecar::discover_for_model(&model)) {
                let sidecar = MaterialSidecar::load_from_path(&mat_path)
                    .with_context(|| format!("failed to load mmnmat: {}", mat_path.display()))?;
                scene.apply_mmnmat(&sidecar);
            }
            let ctx = RenderContext::new_headless()?;
            let mut renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);
            let scene_cfg = scene_cfg_path
                .as_deref()
                .map(SceneSettings::load_from_path)
                .transpose()
                .context("failed to load .mmnscene")?;
            let effective_shader = scene_cfg
                .as_ref()
                .and_then(|s| s.shader.as_deref())
                .unwrap_or(&shader);
            if let Some(cfg) = &scene_cfg {
                renderer.apply_scene_settings(cfg);
            }
            renderer
                .apply_shader_spec(&ctx, effective_shader)
                .map_err(|e| anyhow::anyhow!(e))?;
            let gpu_scene = renderer.upload_scene(&ctx, &scene);
            let camera = OrbitCamera::frame_bounds(
                scene.bounds_min,
                scene.bounds_max,
                width as f32 / height.max(1) as f32,
            );
            let img = renderer.render_to_image(&ctx, &gpu_scene, &camera, width, height)?;
            if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            img.save(&out)
                .with_context(|| format!("failed to write PNG snapshot: {}", out.display()))?;
            println!(
                "Saved {}x{} {} snapshot to {}",
                width,
                height,
                shader,
                out.display()
            );
        }
        Commands::BakePhysics {
            model,
            motion,
            out,
            frames,
            hz,
        } => {
            let model_bytes = std::fs::read(&model)
                .with_context(|| format!("failed to read model: {}", model.display()))?;
            let pmx_model = pmx::parse(&model_bytes, &Limits::default())
                .with_context(|| format!("failed to parse PMX: {}", model.display()))?;

            let skeleton = build_pmx_skeleton(&pmx_model)?;
            let input_vmd = if let Some(motion_path) = motion {
                let vmd_bytes = std::fs::read(&motion_path)
                    .with_context(|| format!("failed to read VMD: {}", motion_path.display()))?;
                let vmd_model = vmd::parse(&vmd_bytes, &Limits::default())
                    .with_context(|| format!("failed to parse VMD: {}", motion_path.display()))?;
                Some(vmd_model)
            } else {
                None
            };
            let tracks = input_vmd.as_ref().map(build_vmd_tracks).unwrap_or_default();

            let bone_names: Vec<String> = pmx_model
                .bones
                .iter()
                .map(|b| b.name_local.clone())
                .collect();

            let baked = bake_physics_to_vmd(
                &pmx_model.header.name_local,
                &skeleton,
                &pmx_model.rigid_bodies,
                &pmx_model.joints,
                BakeConfig {
                    frames,
                    physics_hz: hz,
                    gravity_y: -9.81,
                },
                input_vmd.as_ref(),
                |frame| sample_vmd_poses(&bone_names, &tracks, frame),
            )?;

            let vmd_bytes = vmd::write(&baked).context("failed to serialize baked VMD")?;
            if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, vmd_bytes)
                .with_context(|| format!("failed to write VMD: {}", out.display()))?;
            println!(
                "Baked {} bone keyframes ({} frames @ {} Hz) to {}",
                baked.bone_frames.len(),
                frames,
                hz,
                out.display()
            );
        }
        Commands::Qa {
            model,
            motion,
            frames,
            hz,
            out_dir,
            snapshot_frames,
            max_stretch,
            overlay,
            video,
            width,
            height,
            shader,
            physics,
        } => {
            let phys_backend =
                PhysicsBackend::parse_flag(&physics).map_err(|e| anyhow::anyhow!(e))?;
            run_qa(
                &model,
                motion.as_deref(),
                frames,
                hz,
                &out_dir,
                &snapshot_frames,
                max_stretch,
                overlay,
                video.as_deref(),
                width,
                height,
                &shader,
                phys_backend,
            )?;
        }
        Commands::Shader { command } => match command {
            ShaderCommands::Check { pack_dir } => {
                let report =
                    mmn_render::validate_shader_pack_dir(&pack_dir).with_context(|| {
                        format!("shader pack validation failed: {}", pack_dir.display())
                    })?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
        },
        Commands::Render {
            model,
            motion,
            stage,
            offset,
            camera,
            light,
            audio,
            shader,
            emd,
            emm,
            mmnmat,
            scene,
            width,
            height,
            fps,
            start_frame,
            frames,
            physics,
            out,
        } => {
            let phys_backend =
                PhysicsBackend::parse_flag(&physics).map_err(|e| anyhow::anyhow!(e))?;
            run_offline_render(
                &model,
                &motion,
                &stage,
                &offset,
                camera.as_deref(),
                light.as_deref(),
                audio.as_deref(),
                &shader,
                emd.as_deref(),
                emm.as_deref(),
                mmnmat.as_deref(),
                scene.as_deref(),
                width,
                height,
                fps,
                start_frame,
                frames,
                phys_backend,
                &out,
            )?;
        }
        Commands::InspectModel { model } => {
            let bytes = std::fs::read(&model)
                .with_context(|| format!("failed to read model: {}", model.display()))?;
            let m = pmx::parse(&bytes, &Limits::default())
                .with_context(|| format!("failed to parse PMX: {}", model.display()))?;
            let materials: Vec<serde_json::Value> = m
                .materials
                .iter()
                .enumerate()
                .map(|(i, mat)| {
                    let tex = mat
                        .texture
                        .and_then(|ti| m.textures.get(ti as usize))
                        .cloned()
                        .unwrap_or_default();
                    serde_json::json!({
                        "index": i,
                        "name": mat.name_local,
                        "texture": tex,
                        "alpha": mat.diffuse[3],
                        "faces": mat.surface_count / 3,
                    })
                })
                .collect();
            let report = serde_json::json!({
                "model": m.header.name_local,
                "vertices": m.vertices.len(),
                "bones": m.bones.len(),
                "rigid_bodies": m.rigid_bodies.len(),
                "joints": m.joints.len(),
                "materials": materials,
            });
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::ImportEmd { emd, model, out } => {
            let bytes = std::fs::read(&model)
                .with_context(|| format!("failed to read model: {}", model.display()))?;
            let m = pmx::parse(&bytes, &Limits::default())?;
            let doc = EmdDocument::load(&emd)
                .with_context(|| format!("failed to load EMD: {}", emd.display()))?;
            let mut sidecar = MaterialSidecar::default();
            for (idx, mat) in m.materials.iter().enumerate() {
                let vis = doc.visible_for_subset(idx);
                if vis == Some(false) {
                    sidecar.materials.insert(
                        mat.name_local.clone(),
                        MaterialOverride {
                            visible: Some(false),
                            ..Default::default()
                        },
                    );
                    continue;
                }
                if let Some(rel_fx) = doc.effect_for_subset(idx) {
                    let fx_path = emd
                        .parent()
                        .map_or_else(|| PathBuf::from(rel_fx), |d| d.join(rel_fx));
                    if let Ok(src) = std::fs::read_to_string(&fx_path) {
                        let params = mmn_render::extract_fx_params(&src);
                        let fx_dir = fx_path.parent();
                        let keep_tex = |p: &std::path::Path| {
                            if !mmn_render::is_placeholder_fx_tex(p) {
                                return true;
                            }
                            fx_dir.is_some_and(|d| d.join(p).is_file())
                        };
                        let albedo_tex = params
                            .albedo_map
                            .filter(|p| keep_tex(p))
                            .map(|p| p.to_string_lossy().to_string());
                        let normal_tex = params
                            .normal_map
                            .filter(|p| keep_tex(p))
                            .map(|p| p.to_string_lossy().to_string());
                        let roughness = params
                            .floats
                            .get("SMOOTHNESS_MAP_VALUE")
                            .map(|s| (1.0 - s.clamp(0.0, 1.0)).clamp(0.04, 1.0));
                        let metalness = params
                            .floats
                            .get("METALNESS_MAP_VALUE")
                            .map(|m| m.clamp(0.0, 1.0));
                        let normal_scale = params.normal_scale;
                        if albedo_tex.is_some()
                            || normal_tex.is_some()
                            || roughness.is_some()
                            || metalness.is_some()
                            || normal_scale.is_some()
                        {
                            let ov = MaterialOverride {
                                albedo_tex,
                                normal_tex,
                                roughness,
                                metalness,
                                normal_scale,
                                visible: vis.filter(|&v| !v),
                                ..Default::default()
                            };
                            sidecar.materials.insert(mat.name_local.clone(), ov);
                        }
                    }
                }
            }
            sidecar.save_to_path(&out)?;
            println!(
                "Exported {} material overrides to {}",
                sidecar.materials.len(),
                out.display()
            );
        }
        Commands::WriteMmnmat {
            out,
            material,
            preset,
            visible,
        } => {
            let mut sidecar = if out.is_file() {
                MaterialSidecar::load_from_path(&out)?
            } else {
                MaterialSidecar::default()
            };
            let entry = sidecar.materials.entry(material).or_default();
            if preset.is_some() {
                entry.preset = preset;
            }
            if visible.is_some() {
                entry.visible = visible;
            }
            sidecar.save_to_path(&out)?;
            println!("Saved .mmnmat to {}", out.display());
        }
        Commands::WriteMmnscene {
            out,
            shader,
            shadow_strength,
            bloom_threshold,
            bloom_intensity,
            fxaa,
            exposure,
            vignette,
        } => {
            let mut cfg = if out.is_file() {
                SceneSettings::load_from_path(&out)?
            } else {
                SceneSettings::default()
            };
            if shader.is_some() {
                cfg.shader = shader;
            }
            if shadow_strength.is_some() {
                cfg.shadow_strength = shadow_strength;
            }
            if bloom_threshold.is_some() {
                cfg.bloom_threshold = bloom_threshold;
            }
            if bloom_intensity.is_some() {
                cfg.bloom_intensity = bloom_intensity;
            }
            if fxaa.is_some() {
                cfg.fxaa = fxaa;
            }
            if exposure.is_some() {
                cfg.exposure = exposure;
            }
            if vignette.is_some() {
                cfg.vignette = vignette;
            }
            cfg.save_to_path(&out)?;
            println!("Saved .mmnscene to {}", out.display());
        }
        Commands::QaSuite {
            image,
            mmnmat,
            report,
            max_white_pct,
            max_stretch,
        } => {
            let mut passed = true;
            let mut checks = Vec::new();

            if let Some(img_path) = &image {
                let img = mmn_render::image::open(img_path)
                    .with_context(|| format!("failed to open image: {}", img_path.display()))?
                    .to_rgb8();
                let (w, h) = img.dimensions();
                let c0 = img.get_pixel(0, 0).0;
                let mut fg_count: u64 = 0;
                let mut white_count: u64 = 0;
                for p in img.pixels() {
                    let [r, g, b] = p.0;
                    let diff = (r as i32 - c0[0] as i32).abs()
                        + (g as i32 - c0[1] as i32).abs()
                        + (b as i32 - c0[2] as i32).abs();
                    if diff > 24 {
                        fg_count += 1;
                        if r >= 250 && g >= 250 && b >= 250 {
                            white_count += 1;
                        }
                    }
                }
                let white_pct = if fg_count > 0 {
                    (white_count as f32 / fg_count as f32) * 100.0
                } else {
                    100.0
                };
                let ok = fg_count > 0 && white_pct <= max_white_pct;
                if !ok {
                    passed = false;
                }
                checks.push(serde_json::json!({
                    "check": "image_pixel_audit",
                    "path": img_path.display().to_string(),
                    "size": format!("{w}x{h}"),
                    "fg_pixels": fg_count,
                    "white_clip_pct": (white_pct * 100.0).round() / 100.0,
                    "max_white_pct": max_white_pct,
                    "passed": ok,
                }));
            }

            if let Some(mat_path) = &mmnmat {
                let sidecar = MaterialSidecar::load_from_path(mat_path)
                    .with_context(|| format!("failed to load mmnmat: {}", mat_path.display()))?;
                let mut bad_placeholders = Vec::new();
                let mut hidden_count = 0usize;
                for (name, ov) in &sidecar.materials {
                    if ov.visible == Some(false) {
                        hidden_count += 1;
                    }
                    for tex in [&ov.albedo_tex, &ov.normal_tex].into_iter().flatten() {
                        if mmn_render::is_placeholder_fx_tex(std::path::Path::new(tex)) {
                            bad_placeholders.push(format!("{name}:{tex}"));
                        }
                    }
                }
                let ok = bad_placeholders.is_empty();
                if !ok {
                    passed = false;
                }
                checks.push(serde_json::json!({
                    "check": "mmnmat_sidecar_audit",
                    "path": mat_path.display().to_string(),
                    "entries": sidecar.materials.len(),
                    "hidden_count": hidden_count,
                    "placeholders": bad_placeholders,
                    "passed": ok,
                }));
            }

            for rp in &report {
                let raw = std::fs::read_to_string(rp)
                    .with_context(|| format!("failed to read report: {}", rp.display()))?;
                let val: serde_json::Value = serde_json::from_str(&raw)?;
                let nans = val["nan_or_inf_bones"].as_u64().unwrap_or(u64::MAX);
                let stretch = val["max_locked_joint_stretch"].as_f64().unwrap_or(999.0) as f32;
                let rep_pass = val["passed"].as_bool().unwrap_or(false);
                let ok = rep_pass && nans == 0 && stretch <= max_stretch;
                if !ok {
                    passed = false;
                }
                checks.push(serde_json::json!({
                    "check": "qa_report_audit",
                    "path": rp.display().to_string(),
                    "nans": nans,
                    "stretch": stretch,
                    "max_stretch": max_stretch,
                    "passed": ok,
                }));
            }

            let out = serde_json::json!({
                "passed": passed,
                "checks": checks,
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
            if !passed {
                anyhow::bail!("qa-suite failed one or more hard thresholds");
            }
        }
        Commands::Texgen {
            diffuse,
            out_dir,
            strength,
            material,
            mmnmat,
        } => {
            std::fs::create_dir_all(&out_dir)
                .with_context(|| format!("failed to create out-dir: {}", out_dir.display()))?;
            let img = mmn_render::image::open(&diffuse)
                .with_context(|| format!("failed to open diffuse: {}", diffuse.display()))?
                .to_rgb8();
            let (w, h) = img.dimensions();
            let stem = diffuse
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("tex");
            let luma_at = |x: i32, y: i32| -> f32 {
                let cx = x.clamp(0, w as i32 - 1) as u32;
                let cy = y.clamp(0, h as i32 - 1) as u32;
                let [r, g, b] = img.get_pixel(cx, cy).0;
                (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
            };

            let mut normal_img = mmn_render::image::RgbImage::new(w, h);
            let mut rough_img = mmn_render::image::RgbImage::new(w, h);
            let mut ao_img = mmn_render::image::RgbImage::new(w, h);
            let s = strength.clamp(0.05, 6.0);

            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let tl = luma_at(x - 1, y - 1);
                    let t = luma_at(x, y - 1);
                    let tr = luma_at(x + 1, y - 1);
                    let l = luma_at(x - 1, y);
                    let c = luma_at(x, y);
                    let r = luma_at(x + 1, y);
                    let bl = luma_at(x - 1, y + 1);
                    let b = luma_at(x, y + 1);
                    let br = luma_at(x + 1, y + 1);

                    let gx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
                    let gy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
                    let mut nx = -gx * s;
                    let mut ny = -gy * s;
                    let mut nz = 1.0_f32;
                    let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
                    nx *= inv;
                    ny *= inv;
                    nz *= inv;
                    normal_img.put_pixel(
                        x as u32,
                        y as u32,
                        mmn_render::image::Rgb([
                            ((nx * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8,
                            ((ny * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8,
                            ((nz * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8,
                        ]),
                    );

                    let edge = (gx * gx + gy * gy).sqrt();
                    let rough = (0.48 + edge * 0.42 + (1.0 - c) * 0.14).clamp(0.18, 0.92);
                    let rv = (rough * 255.0) as u8;
                    rough_img.put_pixel(x as u32, y as u32, mmn_render::image::Rgb([rv, rv, rv]));

                    let avg = (tl + t + tr + l + r + bl + b + br) * 0.125;
                    let occ = (1.0 - ((avg - c).max(0.0) * 1.8)).clamp(0.55, 1.0);
                    let av = (occ * 255.0) as u8;
                    ao_img.put_pixel(x as u32, y as u32, mmn_render::image::Rgb([av, av, av]));
                }
            }

            let normal_path = out_dir.join(format!("{stem}_normal.png"));
            let rough_path = out_dir.join(format!("{stem}_roughness.png"));
            let ao_path = out_dir.join(format!("{stem}_ao.png"));
            normal_img.save(&normal_path)?;
            rough_img.save(&rough_path)?;
            ao_img.save(&ao_path)?;

            if let (Some(mat_name), Some(mat_path)) = (&material, &mmnmat) {
                let mut sidecar = if mat_path.is_file() {
                    MaterialSidecar::load_from_path(mat_path)?
                } else {
                    MaterialSidecar::default()
                };
                let entry = sidecar.materials.entry(mat_name.clone()).or_default();
                entry.normal_map = Some(normal_path.to_string_lossy().to_string());
                entry.roughness_map = Some(rough_path.to_string_lossy().to_string());
                entry.ao_map = Some(ao_path.to_string_lossy().to_string());
                entry.normal_strength = Some(s);
                sidecar.save_to_path(mat_path)?;
            }

            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "diffuse": diffuse.display().to_string(),
                    "normal_map": normal_path.display().to_string(),
                    "roughness_map": rough_path.display().to_string(),
                    "ao_map": ao_path.display().to_string(),
                    "size": format!("{w}x{h}"),
                }))?
            );
        }
    }
    Ok(())
}

fn build_pmx_skeleton(model: &pmx::PmxModel) -> Result<Skeleton> {
    let bone_defs = model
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
    Skeleton::new(bone_defs).context("failed to build PMX skeleton")
}

type VmdTrackMap = HashMap<String, Vec<(u32, Vec3, Quat)>>;

fn build_vmd_tracks(motion: &vmd::VmdModel) -> VmdTrackMap {
    let mut map: VmdTrackMap = HashMap::new();
    for kf in &motion.bone_frames {
        let pos = Vec3::from_array(kf.position);
        let rot = Quat::from_array(kf.rotation);
        let rot = if rot.is_finite() && rot.length_squared() > 1e-12 {
            rot.normalize()
        } else {
            Quat::IDENTITY
        };
        map.entry(kf.name.clone())
            .or_default()
            .push((kf.frame, pos, rot));
    }
    for keys in map.values_mut() {
        keys.sort_by_key(|(f, _, _)| *f);
    }
    map
}

fn sample_vmd_poses(bone_names: &[String], tracks: &VmdTrackMap, frame: u32) -> Vec<BonePose> {
    bone_names
        .iter()
        .map(|name| {
            let Some(keys) = tracks.get(name) else {
                return BonePose::default();
            };
            if keys.is_empty() {
                return BonePose::default();
            }
            let idx = keys.partition_point(|(f, _, _)| *f <= frame);
            let (translation, rotation) = if idx == 0 {
                (keys[0].1, keys[0].2)
            } else if idx >= keys.len() {
                let last = keys[keys.len() - 1];
                (last.1, last.2)
            } else {
                let (f0, p0, r0) = keys[idx - 1];
                let (f1, p1, r1) = keys[idx];
                if f1 <= f0 {
                    (p1, r1)
                } else {
                    let t = (frame - f0) as f32 / (f1 - f0) as f32;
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

#[derive(Debug, Clone, Serialize)]
struct QaReport {
    model: String,
    adapter: String,
    frames: u32,
    physics_hz: u32,
    bone_count: usize,
    rigid_body_count: usize,
    joint_count: usize,
    vmd_eval_ms_avg: f64,
    fk_ik_ms_avg: f64,
    physics_ms_avg: f64,
    max_frame_phys_ms: f64,
    render_ms_avg: f64,
    total_ms_avg: f64,
    total_ms_p95: f64,
    effective_fps: f64,
    nan_or_inf_bones: u64,
    exploded_frames: u64,
    max_bone_drift_ratio: f32,
    worst_bone: Option<String>,
    worst_frame: Option<u32>,
    max_locked_joint_stretch: f32,
    snapshots: Vec<String>,
    passed: bool,
}

#[derive(Debug, Default)]
struct IntegrityAccum {
    nan_or_inf_bones: u64,
    exploded_frames: u64,
    max_bone_drift_ratio: f32,
    worst_bone: Option<String>,
    worst_frame: Option<u32>,
}

fn check_frame_integrity(
    frame: u32,
    state: &SkeletonState,
    bone_names: &[String],
    rest_height: f32,
    accum: &mut IntegrityAccum,
) {
    let height = rest_height.max(1.0);
    let root_idx = bone_names
        .iter()
        .position(|n| {
            matches!(
                n.as_str(),
                "センター" | "center" | "Center" | "グルーブ" | "groove"
            )
        })
        .unwrap_or(0);
    let root_pos = state
        .world_matrices
        .get(root_idx)
        .or_else(|| state.world_matrices.first())
        .map_or(Vec3::ZERO, |m| m.w_axis.truncate());
    let mut frame_exploded = false;
    for (i, wm) in state.world_matrices.iter().enumerate() {
        if !wm.is_finite() {
            accum.nan_or_inf_bones += 1;
            continue;
        }
        let ratio = (wm.w_axis.truncate() - root_pos).length() / height;
        if ratio > accum.max_bone_drift_ratio {
            accum.max_bone_drift_ratio = ratio;
            accum.worst_bone = bone_names.get(i).cloned();
            accum.worst_frame = Some(frame);
        }
        if ratio > 2.5 {
            frame_exploded = true;
        }
    }
    if frame_exploded {
        accum.exploded_frames += 1;
    }
}

fn build_pmx_ik_chains(model: &pmx::PmxModel) -> Vec<IkChain> {
    model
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
        .collect()
}

fn build_pmd_skeleton(model: &pmd::PmdModel) -> Result<Skeleton> {
    let bone_defs = model
        .bones
        .iter()
        .map(|b| {
            BoneDef::new(
                &b.name,
                b.parent.map(usize::from),
                Vec3::from_array(b.position),
            )
        })
        .collect();
    Skeleton::new(bone_defs).context("failed to build PMD skeleton")
}

struct RenderActor {
    pmx_opt: Option<pmx::PmxModel>,
    skeleton: Skeleton,
    ik_chains: Vec<IkChain>,
    bone_names: Vec<String>,
    tracks: VmdTrackMap,
    morph_tracks: HashMap<usize, Vec<(u32, f32)>>,
    morph_weights: Vec<f32>,
    visibility_keys: Vec<(u32, bool)>,
    phys_session: Option<PmxPhysicsSession>,
    state: mmn_core::SkeletonState,
    slice: mmn_render::SceneSlice,
    offset: Vec3,
}

fn accumulate_material_morphs(
    model: &pmx::PmxModel,
    morph_idx: usize,
    weight: f32,
    depth: u32,
    mats: &mut [mmn_render::RenderMaterial],
) {
    if depth > 4 || weight.abs() < 1e-5 {
        return;
    }
    let Some(morph) = model.morphs.get(morph_idx) else {
        return;
    };
    match &morph.kind {
        pmx::PmxMorphKind::Group(offsets) | pmx::PmxMorphKind::Flip(offsets) => {
            for off in offsets {
                accumulate_material_morphs(
                    model,
                    off.morph as usize,
                    weight * off.weight,
                    depth + 1,
                    mats,
                );
            }
        }
        pmx::PmxMorphKind::Material(offsets) => {
            let apply_one = |m: &mut mmn_render::RenderMaterial,
                             off: &pmx::PmxMaterialMorphOffset| {
                if off.operation == 0 {
                    // Multiply: lerp(1.0, val, w)
                    for i in 0..4 {
                        m.diffuse[i] *= 1.0 + (off.diffuse[i] - 1.0) * weight;
                        m.edge_color[i] *= 1.0 + (off.edge_color[i] - 1.0) * weight;
                    }
                    for i in 0..3 {
                        m.specular[i] *= 1.0 + (off.specular[i] - 1.0) * weight;
                        m.ambient[i] *= 1.0 + (off.ambient[i] - 1.0) * weight;
                    }
                    m.specularity *= 1.0 + (off.specularity - 1.0) * weight;
                } else {
                    // Add: base + val * w
                    for i in 0..4 {
                        m.diffuse[i] = (m.diffuse[i] + off.diffuse[i] * weight).max(0.0);
                        m.edge_color[i] = (m.edge_color[i] + off.edge_color[i] * weight).max(0.0);
                    }
                    for i in 0..3 {
                        m.specular[i] = (m.specular[i] + off.specular[i] * weight).max(0.0);
                        m.ambient[i] = (m.ambient[i] + off.ambient[i] * weight).max(0.0);
                    }
                    m.specularity = (m.specularity + off.specularity * weight).max(0.0);
                }
            };
            for off in offsets {
                if let Some(mi) = off.material {
                    if let Some(m) = mats.get_mut(mi as usize) {
                        apply_one(m, off);
                    }
                } else {
                    for m in mats.iter_mut() {
                        apply_one(m, off);
                    }
                }
            }
        }
        _ => {}
    }
}

fn has_material_morphs(model: &pmx::PmxModel) -> bool {
    model.morphs.iter().any(|m| {
        matches!(
            m.kind,
            pmx::PmxMorphKind::Material(_)
                | pmx::PmxMorphKind::Group(_)
                | pmx::PmxMorphKind::Flip(_)
        )
    })
}

fn visible_at(keys: &[(u32, bool)], frame: u32) -> bool {
    if keys.is_empty() {
        return true;
    }
    let pos = keys.partition_point(|(f, _)| *f <= frame);
    if pos == 0 {
        keys[0].1
    } else {
        keys[pos - 1].1
    }
}

fn parse_offset_vec(raw: Option<&str>) -> Vec3 {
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

#[allow(clippy::type_complexity)]
fn load_model_scene(
    model_path: &std::path::Path,
    emd_path: Option<&std::path::Path>,
    mmnmat_path: Option<&std::path::Path>,
) -> Result<(
    Option<pmx::PmxModel>,
    Skeleton,
    Vec<IkChain>,
    Vec<String>,
    RenderScene,
)> {
    let model_bytes = std::fs::read(model_path)
        .with_context(|| format!("failed to read model: {}", model_path.display()))?;
    let ext = model_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());

    let (pmx_opt, pmd_opt) = match ext.as_deref() {
        Some("pmx") => (Some(pmx::parse(&model_bytes, &Limits::default())?), None),
        Some("pmd") => (None, Some(pmd::parse(&model_bytes, &Limits::default())?)),
        _ => match detect_magic(&model_bytes) {
            MmdAssetKind::Pmx => (Some(pmx::parse(&model_bytes, &Limits::default())?), None),
            MmdAssetKind::Pmd => (None, Some(pmd::parse(&model_bytes, &Limits::default())?)),
            _ => bail!("unsupported model format: {}", model_path.display()),
        },
    };

    let (skeleton, ik_chains, bone_names, mut render_scene) = if let Some(m) = &pmx_opt {
        let skel = build_pmx_skeleton(m)?;
        let chains = build_pmx_ik_chains(m);
        let names: Vec<String> = m.bones.iter().map(|b| b.name_local.clone()).collect();
        let state = skel.evaluate_fk(&vec![BonePose::default(); skel.len()], true)?;
        let scene = RenderScene::from_pmx(m, &state, model_path.parent());
        (skel, chains, names, scene)
    } else if let Some(m) = &pmd_opt {
        let skel = build_pmd_skeleton(m)?;
        let names: Vec<String> = m.bones.iter().map(|b| b.name.clone()).collect();
        let state = skel.evaluate_fk(&vec![BonePose::default(); skel.len()], true)?;
        let scene = RenderScene::from_pmd(m, &state, model_path.parent());
        (skel, Vec::new(), names, scene)
    } else {
        unreachable!()
    };

    if let Some(ep) = emd_path {
        let doc = EmdDocument::load(ep)?;
        render_scene.apply_emd(&doc, ep.parent());
    }
    if let Some(mp) = mmnmat_path
        .map(PathBuf::from)
        .or_else(|| MaterialSidecar::discover_for_model(model_path))
    {
        let sidecar = MaterialSidecar::load_from_path(&mp)?;
        render_scene.apply_mmnmat(&sidecar);
    }

    Ok((pmx_opt, skeleton, ik_chains, bone_names, render_scene))
}

#[allow(clippy::too_many_arguments)]
fn run_offline_render(
    model_paths: &[PathBuf],
    motion_paths: &[PathBuf],
    stage_paths: &[PathBuf],
    offsets: &[String],
    camera_path: Option<&std::path::Path>,
    light_path: Option<&std::path::Path>,
    audio_path: Option<&std::path::Path>,
    shader_spec: &str,
    emd_path: Option<&std::path::Path>,
    emm_path: Option<&std::path::Path>,
    mmnmat_path: Option<&std::path::Path>,
    scene_path: Option<&std::path::Path>,
    width: u32,
    height: u32,
    fps: u32,
    start_frame: u32,
    frames_opt: Option<u32>,
    phys_backend: Option<PhysicsBackend>,
    out_path: &std::path::Path,
) -> Result<()> {
    let fps = fps.max(1);
    let mut composite_scene = RenderScene::empty();
    let mut actors: Vec<RenderActor> = Vec::with_capacity(model_paths.len());
    let mut max_vmd_frame = 0u32;

    for (idx, model_path) in model_paths.iter().enumerate() {
        let ep = if idx == 0 { emd_path } else { None };
        let mp = if idx == 0 { mmnmat_path } else { None };
        let (pmx_opt, skeleton, ik_chains, bone_names, actor_scene) =
            load_model_scene(model_path, ep, mp)?;
        let offset = parse_offset_vec(offsets.get(idx).map(|s| s.as_str()));

        let motion_path = motion_paths.get(idx);
        let (tracks, morph_tracks, visibility_keys, this_max_f) = if let Some(mpath) = motion_path {
            let vmd_bytes = std::fs::read(mpath)
                .with_context(|| format!("failed to read VMD: {}", mpath.display()))?;
            let vmd_model = vmd::parse(&vmd_bytes, &Limits::default())?;
            let max_f = vmd_model
                .bone_frames
                .iter()
                .map(|k| k.frame)
                .chain(vmd_model.morph_frames.iter().map(|k| k.frame))
                .max()
                .unwrap_or(0);
            let btracks = build_vmd_tracks(&vmd_model);
            let morph_lookup: HashMap<&str, usize> = pmx_opt
                .as_ref()
                .map(|m| {
                    m.morphs
                        .iter()
                        .enumerate()
                        .map(|(i, mf)| (mf.name_local.as_str(), i))
                        .collect()
                })
                .unwrap_or_default();
            let mut mtracks: HashMap<usize, Vec<(u32, f32)>> = HashMap::new();
            for kf in &vmd_model.morph_frames {
                if let Some(&midx) = morph_lookup.get(kf.name.as_str()) {
                    mtracks.entry(midx).or_default().push((kf.frame, kf.weight));
                }
            }
            for keys in mtracks.values_mut() {
                keys.sort_by_key(|(f, _)| *f);
            }
            let mut vis_keys: Vec<(u32, bool)> = vmd_model
                .ik_frames
                .iter()
                .map(|k| (k.frame, k.display))
                .collect();
            vis_keys.sort_by_key(|(f, _)| *f);
            (btracks, mtracks, vis_keys, max_f)
        } else {
            (HashMap::new(), HashMap::new(), Vec::new(), 0)
        };
        max_vmd_frame = max_vmd_frame.max(this_max_f);

        let mut phys_session = if let (Some(backend), Some(m)) = (phys_backend, &pmx_opt) {
            if !m.rigid_bodies.is_empty() {
                Some(PmxPhysicsSession::from_pmx(
                    backend,
                    &m.rigid_bodies,
                    &m.joints,
                    &skeleton,
                    fps.max(60),
                )?)
            } else {
                None
            }
        } else {
            None
        };

        let mut state = mmn_core::SkeletonState::new(skeleton.len());
        let mut f0_poses = sample_vmd_poses(&bone_names, &tracks, 0);
        if f0_poses.is_empty() {
            f0_poses.clear();
        }
        skeleton.evaluate_fk_and_ik_into(&f0_poses, &ik_chains, &mut state, true)?;
        if let Some(sess) = &mut phys_session {
            sess.reset_to_pose(&state);
        }

        let mut slice_scene = actor_scene;
        slice_scene.update_skeleton(&state);
        let slice = composite_scene.append_scene(&slice_scene);
        let morph_len = pmx_opt.as_ref().map_or(0, |m| m.morphs.len());
        actors.push(RenderActor {
            pmx_opt,
            skeleton,
            ik_chains,
            bone_names,
            tracks,
            morph_tracks,
            morph_weights: vec![0.0_f32; morph_len],
            visibility_keys,
            phys_session,
            state,
            slice,
            offset,
        });
    }

    for spath in stage_paths {
        let (pmx_opt, skeleton, ik_chains, bone_names, stage_scene) =
            load_model_scene(spath, None, None)?;
        let sibling_vmd = spath.with_extension("vmd");
        let (tracks, morph_tracks, visibility_keys) = if sibling_vmd.is_file() {
            let sbytes = std::fs::read(&sibling_vmd)
                .with_context(|| format!("failed to read stage VMD: {}", sibling_vmd.display()))?;
            let smodel = vmd::parse(&sbytes, &Limits::default())?;
            let btracks = build_vmd_tracks(&smodel);
            let morph_lookup: HashMap<&str, usize> = pmx_opt
                .as_ref()
                .map(|m| {
                    m.morphs
                        .iter()
                        .enumerate()
                        .map(|(i, mf)| (mf.name_local.as_str(), i))
                        .collect()
                })
                .unwrap_or_default();
            let mut mtracks: HashMap<usize, Vec<(u32, f32)>> = HashMap::new();
            for kf in &smodel.morph_frames {
                if let Some(&midx) = morph_lookup.get(kf.name.as_str()) {
                    mtracks.entry(midx).or_default().push((kf.frame, kf.weight));
                }
            }
            for keys in mtracks.values_mut() {
                keys.sort_by_key(|(f, _)| *f);
            }
            let mut vis_keys: Vec<(u32, bool)> = smodel
                .ik_frames
                .iter()
                .map(|k| (k.frame, k.display))
                .collect();
            vis_keys.sort_by_key(|(f, _)| *f);
            (btracks, mtracks, vis_keys)
        } else {
            (HashMap::new(), HashMap::new(), Vec::new())
        };

        let mut state = mmn_core::SkeletonState::new(skeleton.len());
        let f0_poses = sample_vmd_poses(&bone_names, &tracks, 0);
        skeleton.evaluate_fk_and_ik_into(&f0_poses, &ik_chains, &mut state, true)?;
        let mut slice_scene = stage_scene;
        slice_scene.update_skeleton(&state);
        let slice = composite_scene.append_scene(&slice_scene);
        let morph_len = pmx_opt.as_ref().map_or(0, |m| m.morphs.len());
        actors.push(RenderActor {
            pmx_opt,
            skeleton,
            ik_chains,
            bone_names,
            tracks,
            morph_tracks,
            morph_weights: vec![0.0_f32; morph_len],
            visibility_keys,
            phys_session: None,
            state,
            slice,
            offset: Vec3::ZERO,
        });
    }

    let (camera_track, mut light_frames) = if let Some(cpath) = camera_path {
        let cbytes = std::fs::read(cpath)
            .with_context(|| format!("failed to read camera VMD: {}", cpath.display()))?;
        let cmodel = vmd::parse(&cbytes, &Limits::default())?;
        (
            VmdCameraTrack::from_frames(cmodel.camera_frames),
            cmodel.light_frames,
        )
    } else {
        (VmdCameraTrack::default(), Vec::new())
    };
    if let Some(lpath) = light_path {
        let lbytes = std::fs::read(lpath)
            .with_context(|| format!("failed to read light VMD: {}", lpath.display()))?;
        let lmodel = vmd::parse(&lbytes, &Limits::default())?;
        if !lmodel.light_frames.is_empty() {
            light_frames = lmodel.light_frames;
        }
    }
    light_frames.sort_by_key(|k| k.frame);

    let total_frames = frames_opt.unwrap_or_else(|| {
        if !motion_paths.is_empty() {
            ((max_vmd_frame as f64 + 1.0) * (fps as f64 / 30.0))
                .ceil()
                .max(1.0) as u32
        } else {
            1
        }
    });

    let ctx = RenderContext::new_headless()?;
    let mut renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);
    let scene_cfg = scene_path
        .map(SceneSettings::load_from_path)
        .transpose()
        .context("failed to load .mmnscene")?;
    let effective_shader = scene_cfg
        .as_ref()
        .and_then(|s| s.shader.as_deref())
        .unwrap_or(shader_spec);
    if let Some(cfg) = &scene_cfg {
        renderer.apply_scene_settings(cfg);
    }
    renderer
        .apply_shader_spec(&ctx, effective_shader)
        .map_err(|e| anyhow::anyhow!(e))?;
    let mut emm_fx_hidden = vec![false; composite_scene.materials.len()];
    if let Some(emm_p) = emm_path {
        if let Ok(emm_src) = std::fs::read_to_string(emm_p) {
            let emm_doc = mmn_render::EmmDocument::parse(&emm_src);
            let emm_dir = emm_p.parent();
            if let Some(obj_sec) = emm_doc.raw_sections.get("Object") {
                let all_paths: Vec<&PathBuf> =
                    model_paths.iter().chain(stage_paths.iter()).collect();
                for (pmd_key, raw_path) in obj_sec {
                    let target_name = std::path::Path::new(raw_path.trim())
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase());
                    let Some(target_name) = target_name else {
                        continue;
                    };
                    let show_key = format!("{pmd_key}.show");
                    let model_hidden = emm_doc
                        .effects
                        .get(&show_key)
                        .is_some_and(|v| v.eq_ignore_ascii_case("false"));
                    for (ai, p) in all_paths.iter().enumerate() {
                        let fname = p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_ascii_lowercase());
                        if fname.as_deref() != Some(target_name.as_str()) {
                            continue;
                        }
                        if let Some(actor) = actors.get(ai) {
                            if model_hidden {
                                let s = actor.slice.material_offset;
                                let e = (s + actor.slice.material_count).min(emm_fx_hidden.len());
                                for f in &mut emm_fx_hidden[s.min(e)..e] {
                                    *f = true;
                                }
                            } else {
                                for mi in 0..actor.slice.material_count {
                                    let gidx = actor.slice.material_offset + mi;
                                    let mat_show_key = format!("{pmd_key}[{mi}].show");
                                    let mat_fx_key = format!("{pmd_key}[{mi}]");
                                    let hide_mat = emm_doc
                                        .effects
                                        .get(&mat_show_key)
                                        .is_some_and(|v| v.eq_ignore_ascii_case("false"))
                                        || emm_doc
                                            .effects
                                            .get(&mat_fx_key)
                                            .is_some_and(|v| v.eq_ignore_ascii_case("none"));
                                    if hide_mat {
                                        if let Some(f) = emm_fx_hidden.get_mut(gidx) {
                                            *f = true;
                                        }
                                        continue;
                                    }
                                    // Resolve `PmdN[mat] = *.fx` (absolute or relative to `.emm` dir)
                                    // and apply parsed Raycast 2.0 PBR scalar/texture overrides.
                                    if let Some(fx_raw) = emm_doc.effects.get(&mat_fx_key) {
                                        let fx_path_buf = std::path::PathBuf::from(fx_raw.trim());
                                        let resolved = if fx_path_buf.is_file() {
                                            Some(fx_path_buf)
                                        } else if let (Some(dir), Some(rel_idx)) = (
                                            emm_dir,
                                            fx_raw
                                                .to_ascii_lowercase()
                                                .find("\\fx\\")
                                                .or_else(|| fx_raw.to_ascii_lowercase().find("/fx/")),
                                        ) {
                                            let cand = dir.join(&fx_raw[rel_idx + 1..]);
                                            cand.is_file().then_some(cand)
                                        } else {
                                            None
                                        };
                                        if let (Some(fxp), Some(cmat)) =
                                            (resolved, composite_scene.materials.get_mut(gidx))
                                        {
                                            if let Ok(fx_src) = std::fs::read_to_string(&fxp) {
                                                let params = mmn_render::extract_fx_params(&fx_src);
                                                if let Some(&sm) =
                                                    params.floats.get("SMOOTHNESS_MAP_VALUE")
                                                {
                                                    cmat.roughness_override =
                                                        (1.0 - sm).clamp(0.04, 1.0);
                                                }
                                                if let Some(&mt) =
                                                    params.floats.get("METALNESS_MAP_VALUE")
                                                {
                                                    cmat.metalness_override = mt.clamp(0.0, 1.0);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut gpu_scene = renderer.upload_scene(&ctx, &composite_scene);
    let mut forced_hidden = emm_fx_hidden;
    for (mi, &h) in forced_hidden.iter().enumerate() {
        if h {
            gpu_scene.set_slice_hidden(mi, 1, true);
        }
    }
    // Hide flat unlit volumetric-beam placeholder planes (e.g. `CZ_lightShaft`,
    // `S1R1CZ_windowLight_02`) when rendering with Raycast so they don't appear as
    // milky opaque trapezoids.
    if effective_shader.eq_ignore_ascii_case("raycast") {
        for (mi, mat) in composite_scene.materials.iter().enumerate() {
            let lower = mat.name.to_ascii_lowercase();
            if lower.contains("lightshaft") || lower.contains("windowlight") {
                if let Some(f) = forced_hidden.get_mut(mi) {
                    *f = true;
                }
                gpu_scene.set_slice_hidden(mi, 1, true);
            }
        }
    }
    let aspect = width as f32 / height.max(1) as f32;
    let default_cam = OrbitCamera::frame_bounds(
        composite_scene.bounds_min,
        composite_scene.bounds_max,
        aspect,
    );

    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let res_str = format!("{width}x{height}");
    let fps_str = fps.to_string();
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &res_str, "-r", &fps_str, "-i", "-",
    ]);
    if let Some(apath) = audio_path {
        cmd.arg("-i").arg(apath);
    }
    cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18"]);
    if audio_path.is_some() {
        cmd.args(["-c:a", "aac", "-shortest"]);
    }
    let mut ffmpeg = cmd
        .arg(out_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to spawn ffmpeg for mmn render")?;

    let dt = 1.0 / fps as f32;
    let use_parallel = actors.len() > 1;

    for frame_idx in 0..(start_frame + total_frames) {
        let vmd_frame = (frame_idx as f32 * (30.0 / fps as f32)).round() as u32;
        if use_parallel {
            std::thread::scope(|s| {
                for actor in &mut actors {
                    s.spawn(move || {
                        let poses = sample_vmd_poses(&actor.bone_names, &actor.tracks, vmd_frame);
                        let include_after = actor.phys_session.is_none();
                        let _ = actor.skeleton.evaluate_fk_and_ik_into(
                            &poses,
                            &actor.ik_chains,
                            &mut actor.state,
                            include_after,
                        );
                        if let Some(sess) = &mut actor.phys_session {
                            sess.step_and_sync(&actor.skeleton, &mut actor.state, dt, 2);
                            actor.skeleton.evaluate_after_physics_into(
                                &poses,
                                &actor.ik_chains,
                                &mut actor.state,
                            );
                        }
                    });
                }
            });
        } else if let Some(actor) = actors.first_mut() {
            let poses = sample_vmd_poses(&actor.bone_names, &actor.tracks, vmd_frame);
            let include_after = actor.phys_session.is_none();
            let _ = actor.skeleton.evaluate_fk_and_ik_into(
                &poses,
                &actor.ik_chains,
                &mut actor.state,
                include_after,
            );
            if let Some(sess) = &mut actor.phys_session {
                sess.step_and_sync(&actor.skeleton, &mut actor.state, dt, 2);
                actor.skeleton.evaluate_after_physics_into(
                    &poses,
                    &actor.ik_chains,
                    &mut actor.state,
                );
            }
        }

        if frame_idx < start_frame {
            continue;
        }

        for actor in &mut actors {
            composite_scene.update_slice_bones_offset(actor.slice, &actor.state, actor.offset);
            if let Some(m) = &actor.pmx_opt {
                if !actor.morph_tracks.is_empty() {
                    actor.morph_weights.fill(0.0);
                    for (&midx, keys) in &actor.morph_tracks {
                        if keys.is_empty() || midx >= actor.morph_weights.len() {
                            continue;
                        }
                        let pos = keys.partition_point(|(f, _)| *f <= vmd_frame);
                        actor.morph_weights[midx] = if pos == 0 {
                            keys[0].1
                        } else if pos >= keys.len() {
                            keys[keys.len() - 1].1
                        } else {
                            let (f0, w0) = keys[pos - 1];
                            let (f1, w1) = keys[pos];
                            if f1 <= f0 {
                                w1
                            } else {
                                let t = (vmd_frame - f0) as f32 / (f1 - f0) as f32;
                                w0 + (w1 - w0) * t
                            }
                        };
                    }
                    composite_scene.apply_vertex_morphs_slice(actor.slice, m, &actor.morph_weights);
                }
            }
        }
        gpu_scene.update_pose(&ctx.queue, &composite_scene);

        let vmd_frame_f = frame_idx as f32 * (30.0 / fps as f32);
        let camera = if !camera_track.is_empty() {
            camera_track.sample(vmd_frame_f, aspect, default_cam)
        } else {
            default_cam
        };
        if !light_frames.is_empty() {
            let pos = light_frames.partition_point(|k| (k.frame as f32) <= vmd_frame_f);
            let dir = if pos == 0 {
                Vec3::from_array(light_frames[0].position)
            } else if pos >= light_frames.len() {
                Vec3::from_array(light_frames[light_frames.len() - 1].position)
            } else {
                let a = &light_frames[pos - 1];
                let b = &light_frames[pos];
                let t = if b.frame > a.frame {
                    ((vmd_frame_f - a.frame as f32) / (b.frame - a.frame) as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                Vec3::from_array(a.position).lerp(Vec3::from_array(b.position), t)
            };
            if dir.length_squared() > 1e-6 {
                renderer.light_dir = dir.normalize();
            }
        }

        for actor in &actors {
            let actor_hidden =
                !actor.visibility_keys.is_empty() && !visible_at(&actor.visibility_keys, vmd_frame);
            if actor_hidden {
                gpu_scene.set_slice_hidden(
                    actor.slice.material_offset,
                    actor.slice.material_count,
                    true,
                );
                continue;
            }
            if !actor.visibility_keys.is_empty() {
                for mi in 0..actor.slice.material_count {
                    let gidx = actor.slice.material_offset + mi;
                    let hide = forced_hidden.get(gidx).copied().unwrap_or(false);
                    gpu_scene.set_slice_hidden(gidx, 1, hide);
                }
            }
            if let Some(m) = &actor.pmx_opt {
                if !actor.morph_tracks.is_empty() && has_material_morphs(m) {
                    let start = actor.slice.material_offset;
                    let end = start
                        .saturating_add(actor.slice.material_count)
                        .min(composite_scene.materials.len());
                    let mut mats = composite_scene.materials[start.min(end)..end].to_vec();
                    for (midx, &w) in actor.morph_weights.iter().enumerate() {
                        if w.abs() > 1e-5 {
                            accumulate_material_morphs(m, midx, w, 0, &mut mats);
                        }
                    }
                    for (li, mat) in mats.iter().enumerate() {
                        let gidx = start + li;
                        let u = mat.to_uniform();
                        let hidden = mat.diffuse[3] <= 0.001
                            || forced_hidden.get(gidx).copied().unwrap_or(false);
                        let is_trans = mat.diffuse[3] < 0.98;
                        gpu_scene.update_material_uniform(&ctx.queue, gidx, &u, hidden, is_trans);
                    }
                }
            }
        }

        let img = renderer.render_to_image(&ctx, &gpu_scene, &camera, width, height)?;
        if let Some(stdin) = ffmpeg.stdin.as_mut() {
            stdin
                .write_all(img.as_raw())
                .context("failed to pipe rendered frame to ffmpeg")?;
        }
    }

    drop(ffmpeg.stdin.take());
    let output = ffmpeg.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "ffmpeg render failed ({}): {}",
            output.status,
            stderr.trim()
        );
    }
    println!(
        "Rendered {} frames ({}x{} @ {} fps, shader={}) to {}",
        total_frames,
        width,
        height,
        fps,
        shader_spec,
        out_path.display()
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_qa(
    model_path: &std::path::Path,
    motion_path: Option<&std::path::Path>,
    frames: u32,
    hz: u32,
    out_dir: &std::path::Path,
    snapshot_frames_arg: &str,
    max_stretch: f32,
    overlay: bool,
    video_path: Option<&std::path::Path>,
    width: u32,
    height: u32,
    shader_spec: &str,
    phys_backend: Option<PhysicsBackend>,
) -> Result<()> {
    let model_bytes = std::fs::read(model_path)
        .with_context(|| format!("failed to read model: {}", model_path.display()))?;
    let ext = model_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());

    let (pmx_opt, pmd_opt) = match ext.as_deref() {
        Some("pmx") => (Some(pmx::parse(&model_bytes, &Limits::default())?), None),
        Some("pmd") => (None, Some(pmd::parse(&model_bytes, &Limits::default())?)),
        _ => match detect_magic(&model_bytes) {
            MmdAssetKind::Pmx => (Some(pmx::parse(&model_bytes, &Limits::default())?), None),
            MmdAssetKind::Pmd => (None, Some(pmd::parse(&model_bytes, &Limits::default())?)),
            _ => bail!("unsupported model format: {}", model_path.display()),
        },
    };

    let (skeleton, ik_chains, bone_names, mut render_scene, rb_count, joint_count) =
        if let Some(m) = &pmx_opt {
            let skel = build_pmx_skeleton(m)?;
            let chains = build_pmx_ik_chains(m);
            let names: Vec<String> = m.bones.iter().map(|b| b.name_local.clone()).collect();
            let state = skel.evaluate_fk(&vec![BonePose::default(); skel.len()], true)?;
            let scene = RenderScene::from_pmx(m, &state, model_path.parent());
            (
                skel,
                chains,
                names,
                scene,
                m.rigid_bodies.len(),
                m.joints.len(),
            )
        } else if let Some(m) = &pmd_opt {
            let skel = build_pmd_skeleton(m)?;
            let names: Vec<String> = m.bones.iter().map(|b| b.name.clone()).collect();
            let state = skel.evaluate_fk(&vec![BonePose::default(); skel.len()], true)?;
            let scene = RenderScene::from_pmd(m, &state, model_path.parent());
            (skel, Vec::new(), names, scene, 0, 0)
        } else {
            unreachable!()
        };

    let tracks = if let Some(mpath) = motion_path {
        let vmd_bytes = std::fs::read(mpath)
            .with_context(|| format!("failed to read VMD: {}", mpath.display()))?;
        let vmd_model = vmd::parse(&vmd_bytes, &Limits::default())?;
        build_vmd_tracks(&vmd_model)
    } else {
        HashMap::new()
    };

    let mut phys_session = if let (Some(backend), Some(m)) = (phys_backend, &pmx_opt) {
        if !m.rigid_bodies.is_empty() {
            Some(PmxPhysicsSession::from_pmx(
                backend,
                &m.rigid_bodies,
                &m.joints,
                &skeleton,
                hz.max(30),
            )?)
        } else {
            None
        }
    } else {
        None
    };

    let rest_height = (render_scene.bounds_max.y - render_scene.bounds_min.y).max(1.0);
    let mut state = mmn_core::SkeletonState::new(skeleton.len());
    let f0_poses = sample_vmd_poses(&bone_names, &tracks, 0);
    skeleton.evaluate_fk_and_ik_into(&f0_poses, &ik_chains, &mut state, true)?;
    if let Some(sess) = &mut phys_session {
        sess.reset_to_pose(&state);
    }

    let snapshot_set: HashSet<u32> = snapshot_frames_arg
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect();

    std::fs::create_dir_all(out_dir)?;
    let ctx = RenderContext::new_headless()?;
    let mut renderer = MmdRenderer::new(&ctx, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer
        .apply_shader_spec(&ctx, shader_spec)
        .map_err(|e| anyhow::anyhow!(e))?;
    let gpu_scene = renderer.upload_scene(&ctx, &render_scene);
    let camera = OrbitCamera::default();
    let adapter_name = ctx.adapter_summary();
    let model_label = model_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("model")
        .to_string();

    let res_str = format!("{width}x{height}");
    let mut ffmpeg_child: Option<Child> = if let Some(vpath) = video_path {
        if let Some(parent) = vpath.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        match Command::new("ffmpeg")
            .args([
                "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &res_str, "-r", "30", "-i", "-",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "20",
            ])
            .arg(vpath)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => Some(child),
            Err(e) => {
                eprintln!(
                    "Warning: failed to launch ffmpeg ({e}); falling back to PNG snapshots only."
                );
                None
            }
        }
    } else {
        None
    };

    let mut vmd_ms_sum = 0.0f64;
    let mut fk_ik_ms_sum = 0.0f64;
    let mut phys_ms_sum = 0.0f64;
    let mut max_frame_phys_ms = 0.0f64;
    let sync_before_ms_sum = 0.0f64;
    let mut jolt_step_ms_sum = 0.0f64;
    let sync_after_ms_sum = 0.0f64;
    let mut stretch_check_ms_sum = 0.0f64;
    let mut render_ms_sum = 0.0f64;
    let mut total_ms_samples = Vec::with_capacity(frames as usize);
    let mut accum = IntegrityAccum::default();
    let mut max_locked_stretch = 0.0f32;
    let mut worst_stretch_joint: Option<usize> = None;
    let mut worst_stretch_frame: u32 = 0;
    let mut snapshots = Vec::new();

    for frame in 0..frames {
        let t_total = Instant::now();

        let t0 = Instant::now();
        let poses = sample_vmd_poses(&bone_names, &tracks, frame);
        let vmd_ms = t0.elapsed().as_secs_f64() * 1000.0;
        vmd_ms_sum += vmd_ms;

        let t1 = Instant::now();
        let include_after = phys_session.is_none();
        let _ = skeleton.evaluate_fk_and_ik_into(&poses, &ik_chains, &mut state, include_after);
        let fk_ik_ms = t1.elapsed().as_secs_f64() * 1000.0;
        fk_ik_ms_sum += fk_ik_ms;

        let t2 = Instant::now();
        if let Some(sess) = &mut phys_session {
            // Match live `mikumikunext.exe` and `mmn render`: 1 step per frame.
            let frame_dt = 1.0 / hz.max(1) as f32;
            let tj = Instant::now();
            sess.step_and_sync(&skeleton, &mut state, frame_dt, 2);
            skeleton.evaluate_after_physics_into(&poses, &ik_chains, &mut state);
            jolt_step_ms_sum += tj.elapsed().as_secs_f64() * 1000.0;
            let tc = Instant::now();
            let (frame_stretch, frame_joint) = sess.locked_joint_max_stretch_detail();
            if frame_stretch > max_locked_stretch {
                max_locked_stretch = frame_stretch;
                worst_stretch_joint = frame_joint;
                worst_stretch_frame = frame;
            }
            stretch_check_ms_sum += tc.elapsed().as_secs_f64() * 1000.0;
        }
        let phys_ms = t2.elapsed().as_secs_f64() * 1000.0;
        phys_ms_sum += phys_ms;
        if phys_ms > max_frame_phys_ms {
            max_frame_phys_ms = phys_ms;
        }

        check_frame_integrity(frame, &state, &bone_names, rest_height, &mut accum);

        let t3 = Instant::now();
        let need_snapshot = snapshot_set.contains(&frame);
        let need_video = ffmpeg_child.is_some();
        if need_snapshot || need_video {
            render_scene.update_skeleton(&state);
            gpu_scene.update_pose(&ctx.queue, &render_scene);
            let mut img = renderer.render_to_image(&ctx, &gpu_scene, &camera, width, height)?;
            if overlay {
                let done_frames = (frame + 1) as f64;
                let pre_render_ms = t3.elapsed().as_secs_f64() * 1000.0;
                let inst_total = vmd_ms + fk_ik_ms + phys_ms + pre_render_ms;
                let sum_so_far: f64 = total_ms_samples.iter().sum::<f64>() + inst_total;
                let avg_ms = sum_so_far / done_frames;
                let mut sorted = total_ms_samples.clone();
                sorted.push(inst_total);
                sorted.sort_by(|a, b| a.total_cmp(b));
                let p95_idx = ((sorted.len() as f64) * 0.95)
                    .floor()
                    .min((sorted.len().saturating_sub(1)) as f64)
                    as usize;
                let p95_ms = sorted.get(p95_idx).copied().unwrap_or(avg_ms);
                let recent_start = sorted.len().saturating_sub(60);
                let _ = recent_start;
                let mut recent_slice: Vec<f64> =
                    total_ms_samples.iter().rev().take(59).copied().collect();
                recent_slice.reverse();
                recent_slice.push(inst_total);

                let telemetry = qa_overlay::QaOverlayTelemetry {
                    model_name: &model_label,
                    adapter: &adapter_name,
                    msaa_samples: 4,
                    frame,
                    total_frames: frames,
                    instant_fps: if inst_total > 0.0 {
                        1000.0 / inst_total
                    } else {
                        0.0
                    },
                    avg_fps: if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 },
                    total_ms_avg: avg_ms,
                    total_ms_p95: p95_ms,
                    vmd_ms,
                    fk_ik_ms,
                    phys_ms,
                    render_ms: pre_render_ms,
                    rigid_body_count: rb_count,
                    joint_count,
                    max_drift: accum.max_bone_drift_ratio,
                    locked_stretch: max_locked_stretch,
                    nan_count: accum.nan_or_inf_bones,
                    exploded_frames: accum.exploded_frames,
                    recent_frame_ms: &recent_slice,
                };
                let (w, h) = (img.width(), img.height());
                qa_overlay::draw_qa_overlay(img.as_mut(), w, h, &telemetry);
            }
            if let Some(child) = ffmpeg_child.as_mut() {
                if let Some(stdin) = child.stdin.as_mut() {
                    if let Err(e) = stdin.write_all(img.as_raw()) {
                        eprintln!(
                            "Warning: ffmpeg stdin write failed ({e}); stopping video capture."
                        );
                        ffmpeg_child = None;
                    }
                }
            }
            if need_snapshot {
                let snap_name = format!("frame_{frame:03}.png");
                img.save(out_dir.join(&snap_name))?;
                snapshots.push(snap_name);
            }
        }
        render_ms_sum += t3.elapsed().as_secs_f64() * 1000.0;

        total_ms_samples.push(t_total.elapsed().as_secs_f64() * 1000.0);
    }

    if let Some(mut child) = ffmpeg_child.take() {
        drop(child.stdin.take());
        match child.wait_with_output() {
            Ok(out) if out.status.success() => {
                if let Some(vpath) = video_path {
                    println!("Saved QA video: {}", vpath.display());
                }
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                eprintln!(
                    "Warning: ffmpeg exited with {}: {}",
                    out.status,
                    stderr.trim()
                );
            }
            Err(e) => {
                eprintln!("Warning: failed waiting for ffmpeg: {e}");
            }
        }
    }

    let n = frames.max(1) as f64;
    let total_sum: f64 = total_ms_samples.iter().sum();
    let total_avg = total_sum / n;
    total_ms_samples.sort_by(|a, b| a.total_cmp(b));
    let p95_idx = ((total_ms_samples.len() as f64) * 0.95)
        .floor()
        .min((total_ms_samples.len().saturating_sub(1)) as f64) as usize;
    let total_p95 = total_ms_samples.get(p95_idx).copied().unwrap_or(0.0);
    let effective_fps = if total_avg > 0.0 {
        1000.0 / total_avg
    } else {
        0.0
    };
    let passed = accum.nan_or_inf_bones == 0
        && accum.exploded_frames == 0
        && max_locked_stretch <= max_stretch;

    let report = QaReport {
        model: model_path.display().to_string(),
        adapter: ctx.adapter_summary(),
        frames,
        physics_hz: hz,
        bone_count: skeleton.len(),
        rigid_body_count: rb_count,
        joint_count,
        vmd_eval_ms_avg: vmd_ms_sum / n,
        fk_ik_ms_avg: fk_ik_ms_sum / n,
        physics_ms_avg: phys_ms_sum / n,
        max_frame_phys_ms,
        render_ms_avg: render_ms_sum / n,
        total_ms_avg: total_avg,
        total_ms_p95: total_p95,
        effective_fps,
        nan_or_inf_bones: accum.nan_or_inf_bones,
        exploded_frames: accum.exploded_frames,
        max_bone_drift_ratio: accum.max_bone_drift_ratio,
        worst_bone: accum.worst_bone,
        worst_frame: accum.worst_frame,
        max_locked_joint_stretch: max_locked_stretch,
        snapshots,
        passed,
    };

    let json = serde_json::to_string_pretty(&report)?;
    std::fs::write(out_dir.join("report.json"), json)?;
    println!(
        "QA {} | {:.1} FPS | phys {:.2}ms | drift {:.2} | stretch {:.4} | NaNs {} | {}",
        model_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model"),
        report.effective_fps,
        report.physics_ms_avg,
        report.max_bone_drift_ratio,
        report.max_locked_joint_stretch,
        report.nan_or_inf_bones,
        if report.passed { "PASS" } else { "FAIL" }
    );

    let worst_joint_name = worst_stretch_joint
        .and_then(|idx| {
            pmx_opt
                .as_ref()
                .and_then(|m| m.joints.get(idx))
                .map(|j| format!("#{idx} {}", j.name_local))
        })
        .unwrap_or_else(|| "none".to_string());
    println!(
        "  phys split: sync_before={:.2}ms jolt_step={:.2}ms sync_after={:.2}ms stretch_check={:.2}ms | worst_joint=[{}] @ f{}",
        sync_before_ms_sum / n,
        jolt_step_ms_sum / n,
        sync_after_ms_sum / n,
        stretch_check_ms_sum / n,
        worst_joint_name,
        worst_stretch_frame
    );

    if !report.passed {
        bail!(
            "QA failed: nan_or_inf_bones={}, exploded_frames={}, max_locked_joint_stretch={:.4} (limit {:.4})",
            report.nan_or_inf_bones,
            report.exploded_frames,
            report.max_locked_joint_stretch,
            max_stretch
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;

    #[test]
    fn qa_integrity_detects_exploded_and_nan_bones_and_serializes_report() {
        let names = vec!["root".to_string(), "skirt_0".to_string()];
        let mut state = SkeletonState::new(2);
        state.world_matrices[0] = Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0));
        state.world_matrices[1] = Mat4::from_translation(Vec3::new(0.0, 70.0, 0.0)); // 60 / 20 = 3.0 > 2.5

        let mut accum = IntegrityAccum::default();
        check_frame_integrity(42, &state, &names, 20.0, &mut accum);
        assert_eq!(accum.exploded_frames, 1);
        assert_eq!(accum.worst_bone.as_deref(), Some("skirt_0"));
        assert_eq!(accum.worst_frame, Some(42));
        assert!((accum.max_bone_drift_ratio - 3.0).abs() < 1e-4);

        state.world_matrices[1] = Mat4::from_translation(Vec3::new(f32::NAN, 0.0, 0.0));
        check_frame_integrity(43, &state, &names, 20.0, &mut accum);
        assert_eq!(accum.nan_or_inf_bones, 1);

        let report = QaReport {
            model: "test.pmx".into(),
            adapter: "test-adapter".into(),
            frames: 2,
            physics_hz: 60,
            bone_count: 2,
            rigid_body_count: 1,
            joint_count: 0,
            vmd_eval_ms_avg: 0.1,
            fk_ik_ms_avg: 0.2,
            physics_ms_avg: 0.3,
            max_frame_phys_ms: 0.5,
            render_ms_avg: 0.4,
            total_ms_avg: 1.0,
            total_ms_p95: 1.5,
            effective_fps: 1000.0,
            nan_or_inf_bones: accum.nan_or_inf_bones,
            exploded_frames: accum.exploded_frames,
            max_bone_drift_ratio: accum.max_bone_drift_ratio,
            worst_bone: accum.worst_bone,
            worst_frame: accum.worst_frame,
            max_locked_joint_stretch: 0.01,
            snapshots: vec!["frame_000.png".into()],
            passed: false,
        };
        let json = serde_json::to_string_pretty(&report).unwrap();
        assert!(json.contains("\"exploded_frames\": 1"));
        assert!(json.contains("\"worst_bone\": \"skirt_0\""));
    }
}
