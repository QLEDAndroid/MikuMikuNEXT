use anyhow::Result;
use clap::{Parser, Subcommand};
use mmn_core::ProjectMetadata;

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
    }
    Ok(())
}
