use serde::{Deserialize, Serialize};

/// Root metadata for native `.mmnx` project files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMetadata {
    pub schema_version: u32,
    pub title: String,
    pub fps: f32,
    pub physics_substeps_hz: u32,
}

impl Default for ProjectMetadata {
    fn default() -> Self {
        Self {
            schema_version: 1,
            title: "Untitled MikuMikuNEXT Project".to_string(),
            fps: 30.0,
            physics_substeps_hz: 120,
        }
    }
}
