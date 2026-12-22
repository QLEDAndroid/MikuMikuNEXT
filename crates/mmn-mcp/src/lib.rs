//! Model Context Protocol (MCP) server for MikuMikuNEXT.
//! Supports `stdio` and Streamable HTTP transports (Milestone M7).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpTransport {
    Stdio,
    StreamableHttp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolDescriptor {
    pub name: &'static str,
    pub description: &'static str,
}

/// Canonical MCP tool registry exposed to Antigravity, Codex, and external agents.
pub fn registered_tools() -> Vec<McpToolDescriptor> {
    vec![
        McpToolDescriptor {
            name: "scene_inspect",
            description: "Return active models, bones, morphs, lights, and timeline range.",
        },
        McpToolDescriptor {
            name: "model_load",
            description: "Load a .pmx/.pmd/.x model into the active scene.",
        },
        McpToolDescriptor {
            name: "motion_load",
            description: "Apply a .vmd motion or .vpd pose to a target model.",
        },
        McpToolDescriptor {
            name: "bone_pose_set",
            description: "Set bone translation/rotation and optionally insert a keyframe.",
        },
        McpToolDescriptor {
            name: "morph_set",
            description: "Set facial/material morph weight at the current frame.",
        },
        McpToolDescriptor {
            name: "raycast_preset_apply",
            description:
                "Apply a built-in Raycast preset or import a legacy ray.conf / controller.",
        },
        McpToolDescriptor {
            name: "physics_bake",
            description: "Run deterministic Jolt physics simulation and bake transforms to VMD.",
        },
        McpToolDescriptor {
            name: "viewport_snapshot",
            description:
                "Render a headless PNG snapshot of the current camera for visual verification.",
        },
        McpToolDescriptor {
            name: "render_export",
            description: "Queue an offline FFmpeg MP4/WebM/PNG sequence export job.",
        },
        McpToolDescriptor {
            name: "inspect_model",
            description:
                "Inspect a PMX/PMD model's material subsets (index, name, texture, alpha) and physics body/joint counts.",
        },
        McpToolDescriptor {
            name: "import_emd",
            description: "Convert a legacy MME `.emd` effect assignment into a `.mmnmat` sidecar.",
        },
        McpToolDescriptor {
            name: "write_mmnmat",
            description: "Write or update a `.mmnmat` TOML material override sidecar file.",
        },
        McpToolDescriptor {
            name: "write_mmnscene",
            description: "Write or update a `.mmnscene` TOML lighting/post-process scene file.",
        },
        McpToolDescriptor {
            name: "texgen",
            description: "Generate Sobel normal, roughness, and AO maps from a diffuse texture and optionally update `.mmnmat`.",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_registry_contains_core_automation_tools() {
        let tools = registered_tools();
        assert!(tools.len() >= 9);
        assert!(tools.iter().any(|t| t.name == "raycast_preset_apply"));
        assert!(tools.iter().any(|t| t.name == "physics_bake"));
    }
}
