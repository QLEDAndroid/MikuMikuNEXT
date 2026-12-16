use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use glam::{Quat, Vec3};
use mmn_core::{BoneDef, BoneInherit, BonePose, ProjectMetadata, Skeleton, SkeletonState};
use mmn_formats::{detect_magic, pmd, pmx, vmd, Limits, MmdAssetKind};
use mmn_physics::{bake_physics_to_vmd, BakeConfig};

#[derive(Parser)]
#[command(name = "mmn", version, about = "MikuMikuNEXT headless CLI & MCP host")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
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
        } => {
            let bytes = std::fs::read(&model)
                .with_context(|| format!("failed to read model: {}", model.display()))?;
            let ext = model
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase());
            let img = match ext.as_deref() {
                Some("pmx") => {
                    let m = pmx::parse(&bytes, &Limits::default())
                        .with_context(|| format!("failed to parse PMX: {}", model.display()))?;
                    let skel = SkeletonState::new(m.bones.len());
                    mmn_render::render_pmx_snapshot(&m, &skel, model.parent(), width, height)?
                }
                Some("pmd") => {
                    let m = pmd::parse(&bytes, &Limits::default())
                        .with_context(|| format!("failed to parse PMD: {}", model.display()))?;
                    let skel = SkeletonState::new(m.bones.len());
                    mmn_render::render_pmd_snapshot(&m, &skel, model.parent(), width, height)?
                }
                _ => match detect_magic(&bytes) {
                    MmdAssetKind::Pmx => {
                        let m = pmx::parse(&bytes, &Limits::default())?;
                        let skel = SkeletonState::new(m.bones.len());
                        mmn_render::render_pmx_snapshot(&m, &skel, model.parent(), width, height)?
                    }
                    MmdAssetKind::Pmd => {
                        let m = pmd::parse(&bytes, &Limits::default())?;
                        let skel = SkeletonState::new(m.bones.len());
                        mmn_render::render_pmd_snapshot(&m, &skel, model.parent(), width, height)?
                    }
                    _ => bail!(
                        "unsupported model format (expected .pmx or .pmd): {}",
                        model.display()
                    ),
                },
            };
            if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            img.save(&out)
                .with_context(|| format!("failed to write PNG snapshot: {}", out.display()))?;
            println!("Saved {}x{} snapshot to {}", width, height, out.display());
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
            let tracks = input_vmd
                .as_ref()
                .map(build_vmd_tracks)
                .unwrap_or_default();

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
