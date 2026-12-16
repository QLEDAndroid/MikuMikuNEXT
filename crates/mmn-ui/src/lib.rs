//! Pure-Rust `egui` + `egui_dock` studio UI for MikuMikuNEXT.
//! Enforces `docs/UI_DESIGN_SYSTEM.md` (anti-slop neutral studio tokens).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspacePreset {
    Animate,
    LookDevRaycast,
    Physics,
    Export,
}

/// Canonical color palette tokens matching `docs/UI_DESIGN_SYSTEM.md`.
pub struct StudioPalette;

impl StudioPalette {
    pub const BG_VIEWPORT_FRAME: &str = "#141518";
    pub const BG_PANEL: &str = "#1C1E22";
    pub const BG_SURFACE_ELEVATED: &str = "#25282E";
    pub const ACCENT_PRIMARY: &str = "#39C5BB";
    pub const ACCENT_KEYFRAME: &str = "#E5A93B";
}
