//! Canonical `MmnMaterial` intermediate representation (ADR-012) and
//! pluggable standalone WGSL Shader Pack loader/validator (`pack.toml` + `.wgsl`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::scene::RenderMaterial;

/// Semantic material classification used by shader packs (DIVA, SEKAI, Raycast, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MaterialClass {
    #[default]
    Default,
    Skin,
    Hair,
    Cloth,
    Tights,
    Eye,
    Metal,
}

impl MaterialClass {
    /// Stable numeric ID passed in `MaterialUniform.flags_edge_scale.w`.
    pub fn id_number(self) -> u8 {
        match self {
            Self::Default => 0,
            Self::Skin => 1,
            Self::Hair => 2,
            Self::Cloth => 3,
            Self::Tights => 4,
            Self::Eye => 5,
            Self::Metal => 6,
        }
    }
}

/// Engine-canonical material IR decoupling PMX/PMD/.emm/.emd/.fx sources from WGSL packs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MmnMaterial {
    pub name: String,
    pub class: MaterialClass,
    pub albedo_color: [f32; 4],
    pub albedo_tex: Option<PathBuf>,
    pub normal_tex: Option<PathBuf>,
    pub normal_scale: f32,
    pub specular_color: [f32; 3],
    pub roughness: f32,
    pub metalness: f32,
    pub toon_tex: Option<PathBuf>,
    pub shading_hint: f32,
    pub sphere_tex: Option<PathBuf>,
    pub sphere_mode: u8,
    pub lightmap_tex: Option<PathBuf>,
    /// `_H` shadow/skin mask texture used by anime/arcade shader packs.
    pub shadow_mask_tex: Option<PathBuf>,
    pub rim_color: [f32; 3],
    pub rim_power: f32,
    pub sss_strength: f32,
    pub emissive: [f32; 3],
    pub double_sided: bool,
    pub draw_edge: bool,
    pub edge_scale: f32,
    pub edge_color: [f32; 4],
}

impl Default for MmnMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            class: MaterialClass::Default,
            albedo_color: [1.0, 1.0, 1.0, 1.0],
            albedo_tex: None,
            normal_tex: None,
            normal_scale: 1.0,
            specular_color: [0.0, 0.0, 0.0],
            roughness: 0.5,
            metalness: 0.0,
            toon_tex: None,
            shading_hint: 0.0,
            sphere_tex: None,
            sphere_mode: 0,
            lightmap_tex: None,
            shadow_mask_tex: None,
            rim_color: [0.0, 0.0, 0.0],
            rim_power: 4.0,
            sss_strength: 0.0,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
            draw_edge: true,
            edge_scale: 1.0,
            edge_color: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl From<&RenderMaterial> for MmnMaterial {
    fn from(m: &RenderMaterial) -> Self {
        // Approximate perceptual roughness from MMD Blinn-Phong specularity exponent.
        let roughness = (1.0 / (m.specularity.max(1.0).sqrt() + 1.0)).clamp(0.04, 1.0);
        Self {
            name: String::new(),
            class: MaterialClass::Default,
            albedo_color: m.diffuse,
            albedo_tex: m.texture_path.clone(),
            normal_tex: None,
            normal_scale: 1.0,
            specular_color: m.specular,
            roughness,
            metalness: 0.0,
            toon_tex: m.toon_path.clone(),
            shading_hint: 0.0,
            sphere_tex: m.sphere_path.clone(),
            sphere_mode: m.environment_mode,
            lightmap_tex: None,
            shadow_mask_tex: None,
            rim_color: [0.0, 0.0, 0.0],
            rim_power: 4.0,
            sss_strength: 0.0,
            emissive: [0.0, 0.0, 0.0],
            double_sided: m.double_sided,
            draw_edge: m.draw_edge,
            edge_scale: m.edge_scale,
            edge_color: m.edge_color,
        }
    }
}

/// Optional entry-point names declared in a shader pack's `pack.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderEntryPoints {
    #[serde(default = "default_vs_main")]
    pub vs_main: String,
    #[serde(default = "default_fs_main")]
    pub fs_main: String,
    #[serde(default)]
    pub vs_edge: Option<String>,
    #[serde(default)]
    pub fs_edge: Option<String>,
}

fn default_vs_main() -> String {
    "vs_main".to_string()
}

fn default_fs_main() -> String {
    "fs_main".to_string()
}

impl Default for ShaderEntryPoints {
    fn default() -> Self {
        Self {
            vs_main: default_vs_main(),
            fs_main: default_fs_main(),
            vs_edge: None,
            fs_edge: None,
        }
    }
}

/// Manifest schema for standalone WGSL Shader Packs (`shaders/<pack-id>/pack.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderPackManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    #[serde(default)]
    pub description: String,
    pub shaders: Vec<String>,
    #[serde(default)]
    pub entry_points: ShaderEntryPoints,
}

impl ShaderPackManifest {
    pub fn from_toml_str(toml_src: &str) -> Result<Self, ShaderPackError> {
        let manifest: Self = toml::from_str(toml_src)?;
        if manifest.id.trim().is_empty() {
            return Err(ShaderPackError::InvalidManifest(
                "field `id` must not be empty".to_string(),
            ));
        }
        if manifest.license.trim().is_empty() {
            return Err(ShaderPackError::InvalidManifest(
                "field `license` must not be empty".to_string(),
            ));
        }
        if manifest.shaders.is_empty() {
            return Err(ShaderPackError::InvalidManifest(
                "field `shaders` must list at least one .wgsl file".to_string(),
            ));
        }
        Ok(manifest)
    }

    pub fn load_from_dir(dir: &Path) -> Result<Self, ShaderPackError> {
        let manifest_path = dir.join("pack.toml");
        if !manifest_path.exists() {
            return Err(ShaderPackError::MissingManifest(manifest_path));
        }
        let text = std::fs::read_to_string(&manifest_path)?;
        Self::from_toml_str(&text)
    }
}

/// Summary produced by validating a shader pack directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderPackReport {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub validated_shaders: Vec<String>,
}

/// Registry holding discovered standalone shader packs keyed by `manifest.id`.
#[derive(Debug, Default)]
pub struct ShaderPackRegistry {
    packs: BTreeMap<String, (PathBuf, ShaderPackManifest)>,
}

impl ShaderPackRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Scans direct subdirectories under `root_dir` for valid `pack.toml` manifests.
    pub fn discover(root_dir: &Path) -> Result<Self, ShaderPackError> {
        let mut registry = Self::new();
        if !root_dir.exists() {
            return Ok(registry);
        }
        for entry in std::fs::read_dir(root_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join("pack.toml").exists() {
                let manifest = ShaderPackManifest::load_from_dir(&path)?;
                registry.register(path, manifest);
            }
        }
        Ok(registry)
    }

    pub fn register(&mut self, dir: PathBuf, manifest: ShaderPackManifest) {
        self.packs.insert(manifest.id.clone(), (dir, manifest));
    }

    pub fn get(&self, id: &str) -> Option<&ShaderPackManifest> {
        self.packs.get(id).map(|(_, m)| m)
    }

    pub fn get_dir(&self, id: &str) -> Option<&Path> {
        self.packs.get(id).map(|(d, _)| d.as_path())
    }

    pub fn list(&self) -> Vec<&ShaderPackManifest> {
        self.packs.values().map(|(_, m)| m).collect()
    }
}

#[derive(Debug, Error)]
pub enum ShaderPackError {
    #[error("missing pack.toml at {0}")]
    MissingManifest(PathBuf),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("invalid shader pack manifest: {0}")]
    InvalidManifest(String),
    #[error("missing referenced shader file: {0}")]
    MissingShader(PathBuf),
    #[error("WGSL parse error in {file}: {message}")]
    WgslParse { file: String, message: String },
    #[error("WGSL validation error in {file}: {message}")]
    WgslValidation { file: String, message: String },
}

/// Parses and validates a single WGSL shader source using `naga`.
pub fn validate_wgsl_source(file_label: &str, source: &str) -> Result<(), ShaderPackError> {
    let module = naga::front::wgsl::parse_str(source).map_err(|e| ShaderPackError::WgslParse {
        file: file_label.to_string(),
        message: e.emit_to_string(source),
    })?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    validator
        .validate(&module)
        .map_err(|e| ShaderPackError::WgslValidation {
            file: file_label.to_string(),
            message: e.to_string(),
        })?;
    Ok(())
}

/// Validates a shader pack directory: `pack.toml` schema + every referenced `.wgsl` file.
pub fn validate_shader_pack_dir(dir: &Path) -> Result<ShaderPackReport, ShaderPackError> {
    let manifest = ShaderPackManifest::load_from_dir(dir)?;
    let mut validated_shaders = Vec::with_capacity(manifest.shaders.len());

    for rel in &manifest.shaders {
        let shader_path = dir.join(rel);
        if !shader_path.exists() {
            return Err(ShaderPackError::MissingShader(shader_path));
        }
        let source = std::fs::read_to_string(&shader_path)?;
        validate_wgsl_source(rel, &source)?;
        validated_shaders.push(rel.clone());
    }

    Ok(ShaderPackReport {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        license: manifest.license,
        validated_shaders,
    })
}

/// Validates and loads combined WGSL source from a standalone shader pack directory.
pub fn load_pack_wgsl_source(dir: &Path) -> Result<(ShaderPackManifest, String), ShaderPackError> {
    let manifest = ShaderPackManifest::load_from_dir(dir)?;
    let mut combined = String::new();

    for rel in &manifest.shaders {
        let shader_path = dir.join(rel);
        if !shader_path.exists() {
            return Err(ShaderPackError::MissingShader(shader_path));
        }
        let source = std::fs::read_to_string(&shader_path)?;
        validate_wgsl_source(rel, &source)?;
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(&source);
    }

    Ok((manifest, combined))
}

/// Resolves a `--shader` pack ID or custom directory path into an existing pack directory.
pub fn resolve_shader_pack_dir(spec: &str) -> Option<PathBuf> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = PathBuf::from(trimmed);
    if direct.is_dir() && direct.join("pack.toml").exists() {
        return Some(direct);
    }
    let rel_shaders = PathBuf::from("shaders").join(trimmed);
    if rel_shaders.is_dir() && rel_shaders.join("pack.toml").exists() {
        return Some(rel_shaders);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            let exe_shaders = exe_dir.join("shaders").join(trimmed);
            if exe_shaders.is_dir() && exe_shaders.join("pack.toml").exists() {
                return Some(exe_shaders);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_WGSL: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(idx), 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
"#;

    #[test]
    fn shader_pack_manifest_and_wgsl_validate_cleanly() {
        let dir = std::env::temp_dir().join(format!("mmn_shader_pack_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp pack dir");

        let toml_text = r#"
id = "test-pack"
name = "Test Shader Pack"
version = "0.1.0"
license = "MIT"
shaders = ["main.wgsl"]
"#;
        std::fs::write(dir.join("pack.toml"), toml_text).expect("write pack.toml");
        std::fs::write(dir.join("main.wgsl"), VALID_WGSL).expect("write main.wgsl");

        let report = validate_shader_pack_dir(&dir).expect("pack should validate");
        assert_eq!(report.id, "test-pack");
        assert_eq!(report.license, "MIT");
        assert_eq!(report.validated_shaders, vec!["main.wgsl"]);

        let registry =
            ShaderPackRegistry::discover(dir.parent().unwrap_or(&dir)).expect("registry discover");
        assert!(registry.get("test-pack").is_some());

        // Broken WGSL must fail validation.
        let bad = validate_wgsl_source("bad.wgsl", "fn broken( { not wgsl");
        assert!(bad.is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
