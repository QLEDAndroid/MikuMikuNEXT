//! 3-layer `.emm`/`.emd`/`.fx` community material adapter & `.mmnmat` TOML sidecars (ADR-012).
//!
//! Strictly data-only declarative extractors: parses `#define` and `float`/`float3` parameter
//! assignments without copying or executing proprietary HLSL code.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::shader_pack::{MaterialClass, MmnMaterial};

#[derive(Debug, Error)]
pub enum MmeAdapterError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),
}

/// Detected legacy MME effect format from declarative parameter signatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FxFormat {
    #[default]
    Unknown,
    RayMmd2,
    AlternativeFull,
    Mes40,
    ShaderFarc,
    Shadekai,
}

/// Parsed `.emm` scene effect assignment file (layer 1).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmmDocument {
    pub version: Option<String>,
    pub default_effect: Option<String>,
    pub effects: BTreeMap<String, String>,
    pub raw_sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl EmmDocument {
    /// Parses an `.emm` INI-style document.
    pub fn parse(src: &str) -> Self {
        let mut doc = Self::default();
        let mut current_section = String::new();
        for raw_line in src.lines() {
            let line = strip_ini_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                current_section = sec.trim().to_string();
                doc.raw_sections.entry(current_section.clone()).or_default();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            if key.is_empty() {
                continue;
            }
            doc.raw_sections
                .entry(current_section.clone())
                .or_default()
                .insert(key.to_string(), val.to_string());

            if current_section.eq_ignore_ascii_case("Info") && key.eq_ignore_ascii_case("Version") {
                doc.version = Some(val.to_string());
            } else if current_section.eq_ignore_ascii_case("Effect") {
                if key.eq_ignore_ascii_case("Default") {
                    doc.default_effect = Some(val.to_string());
                } else {
                    doc.effects.insert(key.to_string(), val.to_string());
                }
            }
        }
        doc
    }

    pub fn load(path: &Path) -> Result<Self, MmeAdapterError> {
        let text = std::fs::read_to_string(path)?;
        Ok(Self::parse(&text))
    }
}

/// Parsed `.emd` per-model subset effect assignment file (layer 2).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmdDocument {
    pub version: Option<String>,
    pub default_effect: Option<String>,
    pub visible: Option<bool>,
    /// Per-material subset effect path keyed by PMX material index (`Obj[N] = path.fx`).
    pub subset_effects: BTreeMap<usize, String>,
    /// Per-material subset visibility keyed by PMX material index (`Obj[N].show = false`).
    #[serde(default)]
    pub subset_visibility: BTreeMap<usize, bool>,
}

impl EmdDocument {
    /// Parses an `.emd` INI-style document.
    pub fn parse(src: &str) -> Self {
        let mut doc = Self::default();
        let mut in_info = false;
        let mut in_effect = false;

        for raw_line in src.lines() {
            let line = strip_ini_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                let sec_name = sec.trim();
                in_info = sec_name.eq_ignore_ascii_case("Info");
                in_effect = sec_name.eq_ignore_ascii_case("Effect");
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            if in_info && key.eq_ignore_ascii_case("Version") {
                doc.version = Some(val.to_string());
            } else if in_effect {
                if key.eq_ignore_ascii_case("Obj") {
                    doc.default_effect = Some(normalize_fx_path(val));
                } else if key.eq_ignore_ascii_case("Obj.show") {
                    doc.visible = parse_bool_str(val);
                } else if let Some(idx) = parse_obj_subset_show_index(key) {
                    if let Some(vis) = parse_bool_str(val) {
                        doc.subset_visibility.insert(idx, vis);
                    }
                } else if let Some(idx) = parse_obj_subset_index(key) {
                    doc.subset_effects.insert(idx, normalize_fx_path(val));
                }
            }
        }
        doc
    }

    pub fn load(path: &Path) -> Result<Self, MmeAdapterError> {
        let text = std::fs::read_to_string(path)?;
        Ok(Self::parse(&text))
    }

    /// Resolves the assigned effect path for material subset `index`, falling back to `Obj`.
    pub fn effect_for_subset(&self, index: usize) -> Option<&str> {
        self.subset_effects
            .get(&index)
            .or(self.default_effect.as_ref())
            .map(|s| s.as_str())
    }

    /// Resolves visibility for material subset `index`, falling back to `Obj.show`.
    pub fn visible_for_subset(&self, index: usize) -> Option<bool> {
        self.subset_visibility.get(&index).copied().or(self.visible)
    }
}

/// Extracted declarative material parameters from a `.fx` file (layer 3).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FxExtractedParams {
    pub format: FxFormat,
    pub albedo_map: Option<PathBuf>,
    pub normal_map: Option<PathBuf>,
    pub smoothness_map: Option<PathBuf>,
    pub metalness_map: Option<PathBuf>,
    pub occlusion_map: Option<PathBuf>,
    pub alpha_map: Option<PathBuf>,
    pub custom_a_map: Option<PathBuf>,
    pub emissive_map: Option<PathBuf>,
    pub toon_threshold_map: Option<PathBuf>,
    /// Shadekai `_H` shadow/skin mask texture.
    pub shadow_mask_map: Option<PathBuf>,
    pub uses_uv2: bool,
    pub normal_scale: Option<f32>,
    pub soft_shadow_param: Option<f32>,
    pub self_shadow_power: Option<f32>,
    pub shadow_darkness: Option<f32>,
    pub under_skin_diffuse: Option<f32>,
    pub toon_power: Option<f32>,
    pub over_bright: Option<f32>,
    pub specular_scale: Option<f32>,
    pub rim_strength: Option<f32>,
    pub default_shadow_color: Option<[f32; 3]>,
    pub defines: BTreeMap<String, String>,
    pub floats: BTreeMap<String, f32>,
    pub float3s: BTreeMap<String, [f32; 3]>,
}

impl FxExtractedParams {
    /// Applies extracted declarative parameters onto a canonical `MmnMaterial`.
    pub fn apply_to(&self, mat: &mut MmnMaterial, base_dir: Option<&Path>) {
        let resolve = |p: &PathBuf| -> PathBuf {
            match base_dir {
                Some(dir) => dir.join(p),
                None => p.clone(),
            }
        };

        if let Some(p) = &self.albedo_map {
            mat.albedo_tex = Some(resolve(p));
        }
        if let Some(p) = &self.normal_map {
            mat.normal_tex = Some(resolve(p));
        }
        if let Some(p) = &self.toon_threshold_map {
            mat.toon_tex = Some(resolve(p));
        }
        if let Some(p) = &self.shadow_mask_map {
            mat.shadow_mask_tex = Some(resolve(p));
        }
        if let Some(ns) = self.normal_scale {
            mat.normal_scale = ns.max(0.0);
        }
        if let Some(sss) = self.under_skin_diffuse {
            mat.sss_strength = sss.clamp(0.0, 1.0);
        }
        if let Some(rim) = self.rim_strength {
            mat.rim_power = rim.clamp(0.1, 16.0);
        }
        if let Some(spec) = self.specular_scale {
            mat.specular_color = [
                mat.specular_color[0] * spec,
                mat.specular_color[1] * spec,
                mat.specular_color[2] * spec,
            ];
        }
    }
}

/// Declaratively extracts `#define`, `float`, and `float3` parameters from a `.fx` source.
/// Supports Ray-MMD 2.0, AlternativeFull, MES40, ShaderFarc, and Shadekai conventions.
pub fn extract_fx_params(src: &str) -> FxExtractedParams {
    let mut out = FxExtractedParams::default();

    for raw_line in src.lines() {
        let line = strip_c_line_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#define") {
            let rest = rest.trim();
            if rest.is_empty() {
                continue;
            }
            let (name, val) = match rest.split_once(char::is_whitespace) {
                Some((n, v)) => (n.trim(), v.trim()),
                None => (rest, "1"),
            };
            let cleaned = strip_quotes(val);
            out.defines.insert(name.to_string(), cleaned.to_string());
            continue;
        }

        if let Some(rest) = line.strip_prefix("float3 ") {
            if let Some((name, vals)) = parse_float3_decl(rest) {
                out.float3s.insert(name, vals);
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("float ") {
            if let Some((name, val)) = parse_float_decl(rest) {
                out.floats.insert(name, val);
            }
        }
    }

    // Detect community shader format from declarative keys.
    out.format = detect_fx_format(&out.defines, &out.floats, &out.float3s);

    // Ray-MMD 2.0 mappings (skipping generic missing placeholders via caller check).
    if let Some(v) = non_empty_define(&out.defines, "ALBEDO_MAP_FILE") {
        out.albedo_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "NORMAL_MAP_FILE") {
        out.normal_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "SMOOTHNESS_MAP_FILE") {
        out.smoothness_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "METALNESS_MAP_FILE") {
        out.metalness_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "OCCLUSION_MAP_FILE") {
        out.occlusion_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "ALPHA_MAP_FILE") {
        out.alpha_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "CUSTOM_A_MAP_FILE") {
        out.custom_a_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(v) = non_empty_define(&out.defines, "EMISSIVE_MAP_FILE") {
        out.emissive_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    if let Some(val) = parse_define_f32(&out.defines, "SMOOTHNESS_MAP_VALUE") {
        out.floats
            .entry("SMOOTHNESS_MAP_VALUE".to_string())
            .or_insert(val);
    }
    if let Some(val) = parse_define_f32(&out.defines, "METALNESS_MAP_VALUE") {
        out.floats
            .entry("METALNESS_MAP_VALUE".to_string())
            .or_insert(val);
    }

    // AlternativeFull mappings.
    if out.normal_map.is_none() {
        if let Some(v) = non_empty_define(&out.defines, "TEXTURE_NORMALMAP") {
            out.normal_map = Some(PathBuf::from(normalize_fx_path(v)));
        }
    }
    if let Some(v) = non_empty_define(&out.defines, "TEXTURE_THRESHOLD") {
        out.toon_threshold_map = Some(PathBuf::from(normalize_fx_path(v)));
    }
    out.soft_shadow_param = out.floats.get("SoftShadowParam").copied();
    out.self_shadow_power = out.floats.get("SelfShadowPower").copied();
    out.default_shadow_color = out.float3s.get("DefaultModeShadowColor").copied();
    out.normal_scale = out
        .floats
        .get("NormalMapResolution")
        .or_else(|| out.floats.get("NORMAL_MAP_SUB_SCALE"))
        .copied()
        .or_else(|| parse_define_f32(&out.defines, "NORMAL_MAP_SUB_SCALE"));

    // MES40 / SeriousShader-style declarative scalars.
    out.shadow_darkness = parse_define_f32(&out.defines, "ShadowDarkness")
        .or_else(|| out.floats.get("ShadowDarkness").copied());
    out.under_skin_diffuse = parse_define_f32(&out.defines, "UnderSkinDiffuse")
        .or_else(|| out.floats.get("UnderSkinDiffuse").copied());
    out.toon_power = parse_define_f32(&out.defines, "ToonPower")
        .or_else(|| out.floats.get("ToonPower").copied());
    out.over_bright = parse_define_f32(&out.defines, "OverBright")
        .or_else(|| out.floats.get("OverBright").copied());

    // ShaderFarc declarative scalars.
    out.specular_scale = out
        .floats
        .get("SPECULAR_SCALE")
        .copied()
        .or_else(|| parse_define_f32(&out.defines, "SPECULAR_SCALE"));
    out.rim_strength = out
        .floats
        .get("RIM_STRENGTH")
        .copied()
        .or_else(|| parse_define_f32(&out.defines, "RIM_STRENGTH"));

    // Shadekai `_H` shadow mask and UV2 support.
    if let Some(v) = non_empty_define(&out.defines, "SHADOW_MASK_FILE") {
        out.shadow_mask_map = Some(PathBuf::from(normalize_fx_path(v)));
    } else if out.shadow_mask_map.is_none() {
        for val in out.defines.values() {
            let upper = val.to_ascii_uppercase();
            if upper.contains("_H.") {
                out.shadow_mask_map = Some(PathBuf::from(normalize_fx_path(val)));
                break;
            }
        }
    }
    out.uses_uv2 = out.defines.keys().any(|k| {
        let ku = k.to_ascii_uppercase();
        ku == "UV2" || ku == "USE_UV2" || ku == "LIGHTMAP_UV2" || ku == "USE_UV2_LIGHTMAP"
    });

    out
}

/// Auto-classifies unlabeled PMX material names (Japanese & English) into `MaterialClass`.
pub fn classify_material_name(name: &str) -> MaterialClass {
    let lower = name.to_ascii_lowercase();

    if contains_any(name, &["目", "瞳", "虹彩", "白目", "ハイライト"])
        || contains_any(&lower, &["eye", "iris", "cornea", "sclera", "pupil"])
    {
        return MaterialClass::Eye;
    }
    if contains_any(name, &["タイツ", "ストッキング", "靴下"])
        || contains_any(&lower, &["tights", "stocking", "pantyhose", "nylon"])
    {
        return MaterialClass::Tights;
    }
    if contains_any(
        name,
        &["肌", "顔", "体", "腕", "脚", "手", "首", "耳", "唇"],
    ) || contains_any(
        &lower,
        &["skin", "face", "body", "hand", "arm", "leg", "lip"],
    ) {
        return MaterialClass::Skin;
    }
    if contains_any(name, &["髪", "前髪", "後髪", "横髪", "ツインテ", "ヘア"])
        || contains_any(&lower, &["hair", "bang", "fringe", "ponytail", "twintail"])
    {
        return MaterialClass::Hair;
    }
    if contains_any(
        name,
        &["金属", "金", "銀", "鉄", "ボタン", "バックル", "ヘッドホン"],
    ) || contains_any(
        &lower,
        &[
            "metal",
            "gold",
            "silver",
            "iron",
            "steel",
            "chrome",
            "buckle",
            "button",
            "headphone",
        ],
    ) {
        return MaterialClass::Metal;
    }
    if contains_any(
        name,
        &[
            "服",
            "スカート",
            "シャツ",
            "袖",
            "ネクタイ",
            "リボン",
            "フリル",
            "上着",
            "ブーツ",
        ],
    ) || contains_any(
        &lower,
        &[
            "cloth", "skirt", "shirt", "sleeve", "jacket", "vest", "tie", "ribbon", "frill",
            "dress", "boot",
        ],
    ) {
        return MaterialClass::Cloth;
    }

    MaterialClass::Default
}

/// Non-destructive per-material override block stored inside a `.mmnmat` TOML sidecar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<MaterialClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub albedo_tex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_tex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metallic_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ao_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_strength: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_intensity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_mask_tex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metalness: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rim_power: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sss_strength: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_sided: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_edge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_scale: Option<f32>,
}

/// Unified `.mmnscene` TOML configuration for shader, lighting, bloom, FXAA, and tonemap settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_dir: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_strength: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom_threshold: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom_intensity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fxaa: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vignette: Option<f32>,
}

impl SceneSettings {
    pub fn from_toml_str(src: &str) -> Result<Self, MmeAdapterError> {
        Ok(toml::from_str(src)?)
    }

    pub fn to_toml_string(&self) -> Result<String, MmeAdapterError> {
        Ok(toml::to_string_pretty(self)?)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, MmeAdapterError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_toml_str(&text)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), MmeAdapterError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let text = self.to_toml_string()?;
        std::fs::write(path, text)?;
        Ok(())
    }
}

/// `.mmnmat` TOML sidecar storing non-destructive per-material overrides for a PMX/PMD model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialSidecar {
    #[serde(default = "default_sidecar_version")]
    pub version: u32,
    #[serde(default)]
    pub materials: BTreeMap<String, MaterialOverride>,
}

fn default_sidecar_version() -> u32 {
    1
}

impl Default for MaterialSidecar {
    fn default() -> Self {
        Self {
            version: default_sidecar_version(),
            materials: BTreeMap::new(),
        }
    }
}

impl MaterialSidecar {
    pub fn from_toml_str(src: &str) -> Result<Self, MmeAdapterError> {
        Ok(toml::from_str(src)?)
    }

    pub fn to_toml_string(&self) -> Result<String, MmeAdapterError> {
        Ok(toml::to_string_pretty(self)?)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, MmeAdapterError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_toml_str(&text)
    }

    /// Looks for `<model_stem>.mmnmat` beside a `.pmx`/`.pmd` model file.
    pub fn discover_for_model(model_path: &Path) -> Option<PathBuf> {
        let candidate = model_path.with_extension("mmnmat");
        candidate.is_file().then_some(candidate)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), MmeAdapterError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let text = self.to_toml_string()?;
        std::fs::write(path, text)?;
        Ok(())
    }

    /// Applies any matching override (by exact material name) onto `mat`.
    pub fn apply_to(&self, mat: &mut MmnMaterial) -> bool {
        let Some(ov) = self.materials.get(&mat.name) else {
            return false;
        };
        if let Some(c) = ov.class {
            mat.class = c;
        }
        if let Some(p) = &ov.albedo_tex {
            mat.albedo_tex = Some(PathBuf::from(p));
        }
        if let Some(p) = &ov.normal_tex {
            mat.normal_tex = Some(PathBuf::from(p));
        }
        if let Some(p) = &ov.shadow_mask_tex {
            mat.shadow_mask_tex = Some(PathBuf::from(p));
        }
        if let Some(v) = ov.roughness {
            mat.roughness = v.clamp(0.04, 1.0);
        }
        if let Some(v) = ov.metalness {
            mat.metalness = v.clamp(0.0, 1.0);
        }
        if let Some(v) = ov.normal_scale {
            mat.normal_scale = v.max(0.0);
        }
        if let Some(v) = ov.rim_power {
            mat.rim_power = v.clamp(0.1, 16.0);
        }
        if let Some(v) = ov.sss_strength {
            mat.sss_strength = v.clamp(0.0, 1.0);
        }
        if let Some(v) = ov.double_sided {
            mat.double_sided = v;
        }
        if let Some(v) = ov.draw_edge {
            mat.draw_edge = v;
        }
        if let Some(v) = ov.edge_scale {
            mat.edge_scale = v.max(0.0);
        }
        true
    }
}

/// Raycast lighting parameters driven by controller `.pmd`/`.pmx` morph weights.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ControllerUniforms {
    pub light_intensity: f32,
    pub shadow_strength: f32,
    pub rim_strength: f32,
    pub exposure: f32,
}

impl Default for ControllerUniforms {
    fn default() -> Self {
        Self {
            light_intensity: 1.35,
            shadow_strength: 0.55,
            rim_strength: 0.22,
            exposure: 1.05,
        }
    }
}

/// Binds controller `.pmd`/`.pmx` morph weights to `ControllerUniforms`.
pub fn bind_controller_morphs(
    morph_weights: &[(String, f32)],
    base: ControllerUniforms,
) -> ControllerUniforms {
    let mut u = base;
    for (name, w_raw) in morph_weights {
        let w = w_raw.clamp(0.0, 1.0);
        if w <= 1e-6 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "light+" | "sun+" | "sunlight+" | "light_intensity+" => u.light_intensity += w,
            "light-" | "sun-" | "sunlight-" | "light_intensity-" => {
                u.light_intensity = (u.light_intensity - w).max(0.0);
            }
            "shadow+" | "shadow_strength+" | "selfshadow+" => {
                u.shadow_strength = (u.shadow_strength + w * 0.5).clamp(0.0, 1.0);
            }
            "shadow-" | "shadow_strength-" | "selfshadow-" => {
                u.shadow_strength = (u.shadow_strength - w * 0.5).clamp(0.0, 1.0);
            }
            "rim+" | "rim_strength+" | "rimlight+" => {
                u.rim_strength = (u.rim_strength + w * 0.6).clamp(0.0, 2.0);
            }
            "rim-" | "rim_strength-" | "rimlight-" => {
                u.rim_strength = (u.rim_strength - w * 0.6).clamp(0.0, 2.0);
            }
            "exposure+" | "exp+" => {
                u.exposure = (u.exposure + w * 0.8).clamp(0.1, 4.0);
            }
            "exposure-" | "exp-" => {
                u.exposure = (u.exposure - w * 0.8).clamp(0.1, 4.0);
            }
            _ => {}
        }
    }
    u
}

fn detect_fx_format(
    defines: &BTreeMap<String, String>,
    floats: &BTreeMap<String, f32>,
    float3s: &BTreeMap<String, [f32; 3]>,
) -> FxFormat {
    if defines.contains_key("ALBEDO_MAP_FILE")
        || defines.contains_key("SMOOTHNESS_MAP_FILE")
        || defines.contains_key("METALNESS_MAP_FILE")
    {
        return FxFormat::RayMmd2;
    }
    if defines.contains_key("TEXTURE_NORMALMAP")
        || defines.contains_key("TEXTURE_THRESHOLD")
        || floats.contains_key("SoftShadowParam")
        || float3s.contains_key("DefaultModeShadowColor")
    {
        return FxFormat::AlternativeFull;
    }
    if defines.contains_key("SHADOW_MASK_FILE")
        || defines.contains_key("USE_SHADOW_MASK")
        || defines
            .keys()
            .any(|k| k.to_ascii_uppercase().contains("UV2"))
    {
        return FxFormat::Shadekai;
    }
    if defines.contains_key("SHADER_FARC")
        || floats.contains_key("RIM_STRENGTH")
        || defines.contains_key("SPECULAR_SCALE")
    {
        return FxFormat::ShaderFarc;
    }
    if defines.contains_key("ShadowDarkness")
        || defines.contains_key("UnderSkinDiffuse")
        || defines.contains_key("ToonPower")
        || defines.contains_key("USE_LIGHTMAP")
    {
        return FxFormat::Mes40;
    }
    FxFormat::Unknown
}

fn strip_ini_comment(line: &str) -> &str {
    match line.find(';') {
        Some(i) => &line[..i],
        None => line,
    }
}

fn strip_c_line_comment(line: &str) -> &str {
    match line.find("//") {
        Some(i) => &line[..i],
        None => line,
    }
}

fn strip_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    trimmed
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(trimmed)
}

fn normalize_fx_path(raw: &str) -> String {
    strip_quotes(raw).replace('\\', "/")
}

fn parse_bool_str(val: &str) -> Option<bool> {
    match val.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn parse_obj_subset_index(key: &str) -> Option<usize> {
    let inner = key
        .strip_prefix("Obj[")
        .or_else(|| key.strip_prefix("obj["))?
        .strip_suffix(']')?;
    inner.trim().parse::<usize>().ok()
}

fn parse_obj_subset_show_index(key: &str) -> Option<usize> {
    let lower = key.to_ascii_lowercase();
    let inner = lower.strip_prefix("obj[")?.strip_suffix("].show")?;
    inner.trim().parse::<usize>().ok()
}

fn non_empty_define<'a>(defines: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    defines
        .get(key)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
}

/// Returns `true` for generic Ray-MMD placeholder texture filenames when absent on disk.
pub fn is_placeholder_fx_tex(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "albedo.png"
            | "normal.png"
            | "smoothness.png"
            | "metalness.png"
            | "specular.png"
            | "emissive.png"
            | "null.png"
    )
}

fn parse_define_f32(defines: &BTreeMap<String, String>, key: &str) -> Option<f32> {
    defines
        .get(key)?
        .trim()
        .trim_end_matches('f')
        .parse::<f32>()
        .ok()
}

fn parse_float_decl(rest: &str) -> Option<(String, f32)> {
    let (lhs, rhs) = rest.split_once('=')?;
    let name = lhs.trim();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let val_str = rhs.split(';').next()?.trim().trim_end_matches('f');
    let val = val_str.parse::<f32>().ok()?;
    Some((name.to_string(), val))
}

fn parse_float3_decl(rest: &str) -> Option<(String, [f32; 3])> {
    let (lhs, rhs) = rest.split_once('=')?;
    let name = lhs.trim();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let body = rhs
        .split(';')
        .next()?
        .trim()
        .strip_prefix('{')?
        .strip_suffix('}')?;
    let mut parts = body.split(',').map(|p| p.trim().trim_end_matches('f'));
    let x = parts.next()?.parse::<f32>().ok()?;
    let y = parts.next()?.parse::<f32>().ok()?;
    let z = parts.next()?.parse::<f32>().ok()?;
    Some((name.to_string(), [x, y, z]))
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_emm_and_emd_assignments() {
        let emm = r#"
[Info]
Version = 3
[Effect]
Default = effects/default.fx
Miku = effects/miku.fx
"#;
        let emm_doc = EmmDocument::parse(emm);
        assert_eq!(emm_doc.version.as_deref(), Some("3"));
        assert_eq!(
            emm_doc.default_effect.as_deref(),
            Some("effects/default.fx")
        );
        assert_eq!(
            emm_doc.effects.get("Miku").map(String::as_str),
            Some("effects/miku.fx")
        );

        let emd = r#"
[Info]
Version = 3
[Effect]
Obj = FX\NormalMaps\PDA FT Miku.fx
Obj.show = true
Obj[3].show = false
Obj[4] = FX\Boots\1.fx
Obj[11].show = false
Obj[21] = FX\NormalMaps\fx.fx
"#;
        let emd_doc = EmdDocument::parse(emd);
        assert_eq!(emd_doc.visible, Some(true));
        assert_eq!(emd_doc.visible_for_subset(3), Some(false));
        assert_eq!(emd_doc.visible_for_subset(11), Some(false));
        assert_eq!(emd_doc.visible_for_subset(4), Some(true));
        assert_eq!(emd_doc.effect_for_subset(4), Some("FX/Boots/1.fx"));
        assert_eq!(emd_doc.effect_for_subset(21), Some("FX/NormalMaps/fx.fx"));
        assert_eq!(
            emd_doc.effect_for_subset(0),
            Some("FX/NormalMaps/PDA FT Miku.fx")
        );
    }

    #[test]
    fn extracts_ray_mmd_and_alternative_full_params() {
        let ray_fx = r#"
#define ALBEDO_MAP_FILE "textures/skin_d.png"
#define NORMAL_MAP_FILE "textures/skin_n.png"
#define SMOOTHNESS_MAP_FILE "textures/skin_s.png"
#define METALNESS_MAP_FILE "textures/skin_m.png"
#define NORMAL_MAP_SUB_SCALE 1.5
"#;
        let ray = extract_fx_params(ray_fx);
        assert_eq!(ray.format, FxFormat::RayMmd2);
        assert_eq!(
            ray.albedo_map.as_deref(),
            Some(Path::new("textures/skin_d.png"))
        );
        assert_eq!(
            ray.normal_map.as_deref(),
            Some(Path::new("textures/skin_n.png"))
        );
        assert_eq!(
            ray.smoothness_map.as_deref(),
            Some(Path::new("textures/skin_s.png"))
        );
        assert_eq!(
            ray.metalness_map.as_deref(),
            Some(Path::new("textures/skin_m.png"))
        );
        assert_eq!(ray.normal_scale, Some(1.5));

        let alt_fx = r#"
#define TEXTURE_THRESHOLD "shading_hint.png"
#define TEXTURE_NORMALMAP "1.png"
float SoftShadowParam = 1.25;
float SelfShadowPower = 0.8;
float3 DefaultModeShadowColor = {0.9, 0.8, 0.85};
"#;
        let alt = extract_fx_params(alt_fx);
        assert_eq!(alt.format, FxFormat::AlternativeFull);
        assert_eq!(alt.normal_map.as_deref(), Some(Path::new("1.png")));
        assert_eq!(
            alt.toon_threshold_map.as_deref(),
            Some(Path::new("shading_hint.png"))
        );
        assert_eq!(alt.soft_shadow_param, Some(1.25));
        assert_eq!(alt.self_shadow_power, Some(0.8));
        assert_eq!(alt.default_shadow_color, Some([0.9, 0.8, 0.85]));
    }

    #[test]
    fn extracts_shadekai_and_mes40_and_shaderfarc_params() {
        let sk_fx = r#"
#define SHADOW_MASK_FILE "char_H.png"
#define UV2
"#;
        let sk = extract_fx_params(sk_fx);
        assert_eq!(sk.format, FxFormat::Shadekai);
        assert_eq!(sk.shadow_mask_map.as_deref(), Some(Path::new("char_H.png")));
        assert!(sk.uses_uv2);

        let mes_fx = r#"
#define ShadowDarkness 1.6
#define UnderSkinDiffuse 0.15
#define ToonPower 0.5
"#;
        let mes = extract_fx_params(mes_fx);
        assert_eq!(mes.format, FxFormat::Mes40);
        assert_eq!(mes.shadow_darkness, Some(1.6));
        assert_eq!(mes.under_skin_diffuse, Some(0.15));
        assert_eq!(mes.toon_power, Some(0.5));

        let farc_fx = r#"
#define SHADER_FARC
float RIM_STRENGTH = 0.75;
"#;
        let farc = extract_fx_params(farc_fx);
        assert_eq!(farc.format, FxFormat::ShaderFarc);
        assert_eq!(farc.rim_strength, Some(0.75));
    }

    #[test]
    fn classifies_japanese_and_english_material_names() {
        assert_eq!(classify_material_name("肌"), MaterialClass::Skin);
        assert_eq!(classify_material_name("Miku_Face"), MaterialClass::Skin);
        assert_eq!(classify_material_name("前髪"), MaterialClass::Hair);
        assert_eq!(classify_material_name("HairTail"), MaterialClass::Hair);
        assert_eq!(classify_material_name("スカート"), MaterialClass::Cloth);
        assert_eq!(classify_material_name("Miku_Sleeve"), MaterialClass::Cloth);
        assert_eq!(classify_material_name("タイツ"), MaterialClass::Tights);
        assert_eq!(classify_material_name("Stockings"), MaterialClass::Tights);
        assert_eq!(classify_material_name("瞳"), MaterialClass::Eye);
        assert_eq!(classify_material_name("Miku_EyeDetail"), MaterialClass::Eye);
        assert_eq!(classify_material_name("金属"), MaterialClass::Metal);
        assert_eq!(classify_material_name("Headphone"), MaterialClass::Metal);
        assert_eq!(classify_material_name("MiscObj"), MaterialClass::Default);
    }

    #[test]
    fn mmnmat_sidecar_round_trips_and_applies_overrides() {
        let mut sidecar = MaterialSidecar::default();
        sidecar.materials.insert(
            "Miku_Face".to_string(),
            MaterialOverride {
                class: Some(MaterialClass::Skin),
                roughness: Some(0.65),
                sss_strength: Some(0.3),
                draw_edge: Some(false),
                ..Default::default()
            },
        );

        let toml_text = sidecar.to_toml_string().expect("serialize mmnmat");
        let parsed = MaterialSidecar::from_toml_str(&toml_text).expect("deserialize mmnmat");
        assert_eq!(parsed, sidecar);

        let mut mat = MmnMaterial {
            name: "Miku_Face".to_string(),
            ..Default::default()
        };
        assert!(parsed.apply_to(&mut mat));
        assert_eq!(mat.class, MaterialClass::Skin);
        assert!((mat.roughness - 0.65).abs() < 1e-5);
        assert!((mat.sss_strength - 0.3).abs() < 1e-5);
        assert!(!mat.draw_edge);
    }

    #[test]
    fn controller_morphs_bind_to_raycast_uniforms() {
        let base = ControllerUniforms::default();
        let morphs = vec![
            ("Light+".to_string(), 0.5),
            ("Shadow+".to_string(), 0.4),
            ("Rim+".to_string(), 0.5),
            ("Exposure-".to_string(), 0.2),
        ];
        let out = bind_controller_morphs(&morphs, base);
        assert!(out.light_intensity > base.light_intensity);
        assert!(out.shadow_strength > base.shadow_strength);
        assert!(out.rim_strength > base.rim_strength);
        assert!(out.exposure < base.exposure);
    }
}
