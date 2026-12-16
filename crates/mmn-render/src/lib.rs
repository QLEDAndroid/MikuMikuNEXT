//! Built-in Raycast deferred PBR + anime/NPR renderer (`wgpu` / WGSL)
//! and `ray-mmd-reforge` compatibility importer (`ray.conf`, controller `.pmx`, `material_*.fx`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToneMapMode {
    Linear,
    Reinhard,
    Filmic,
    Aces,
    RayMmdLegacy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaycastSettings {
    pub shadow_cascade_res: u32,
    pub ssao_enabled: bool,
    pub ssr_enabled: bool,
    pub volumetric_fog_enabled: bool,
    pub bloom_intensity: f32,
    pub exposure: f32,
    pub tonemap: ToneMapMode,
}

impl Default for RaycastSettings {
    fn default() -> Self {
        Self {
            shadow_cascade_res: 2048,
            ssao_enabled: true,
            ssr_enabled: false,
            volumetric_fog_enabled: true,
            bloom_intensity: 0.35,
            exposure: 1.0,
            tonemap: ToneMapMode::Aces,
        }
    }
}
