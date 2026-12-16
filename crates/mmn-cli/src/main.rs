use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use mmn_core::{ProjectMetadata, SkeletonState};
use mmn_formats::{detect_magic, pmd, pmx, Limits, MmdAssetKind};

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
    }
    Ok(())
}
