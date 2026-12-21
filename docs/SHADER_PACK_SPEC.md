# MikuMikuNEXT Shader Pack Specification (v1)

MikuMikuNEXT supports standalone, open-source (**MIT** or **Apache-2.0**) WGSL shader packs under `shaders/<pack-id>/` (ADR-012). Shader packs decouple look-development (Project DIVA, Project SEKAI, Raycast, custom anime cel styles) from the core engine without redistributing proprietary MME/DX9 HLSL code.

## 1. Directory Layout

```text
shaders/<pack-id>/
├── pack.toml    # Required manifest
├── LICENSE      # Required open-source license (MIT / Apache-2.0)
├── README.md    # Recommended overview & usage
└── main.wgsl    # One or more WGSL shader files listed in pack.toml
```

Built-in packs shipped with MikuMikuNEXT:
- `pdaft-ft` — Arcade/Future Tone PBR/NPR hybrid with split `MaterialClass` shading
- `pdmm-toon` — Stepped cel/toon anime shading with crisp specular bands
- `pdx-f2nd` — Half-Lambert diffuse with warm fake SSS and pastel rim light
- `pjsk-sekai` — Bright mobile-anime look with `uv2` shadow-hint modulation
- `template-pack` — Heavily commented community starter pack

## 2. `pack.toml` Schema

```toml
id = "my-pack"
name = "My Custom Pack"
version = "0.1.0"
license = "MIT" # or "Apache-2.0"
description = "Short description of the shading style."
shaders = ["main.wgsl"]

[entry_points]
vs_main = "vs_main"
fs_main = "fs_main"
vs_edge = "vs_edge"
fs_edge = "fs_edge"
```

Required fields: `id`, `name`, `version`, `license`, `shaders` (non-empty array).
Every shader pack **must** also provide a `vs_shadow` vertex entry point for the directional shadow map pass.

## 3. WGSL Binding Contract

### Group 0 — Per-Frame Uniforms & Directional Shadow Map

| Binding | Type | Description |
| --- | --- | --- |
| `0` | `var<uniform> camera: CameraUniform` | `view_proj`, `view`, `eye_edge` (`xyz` eye pos, `w` outline factor), `light_dir_pad` (`xyz` light direction) |
| `1` | `var<uniform> raycast: RaycastUniform` | `light_view_proj`, `params` (`x` light intensity, `y` shadow strength, `z` rim strength, `w` exposure), `sky_color` (`rgb` sky, `w` shadow bias), `ground_color` (`rgb` ground, `w` `1.0 / shadow_res`) |
| `2` | `texture_depth_2d` | Directional shadow map (`1024x1024` Lite default, `Depth32Float`) |
| `3` | `sampler_comparison` | `LessEqual` hardware comparison sampler (use `textureSampleCompareLevel`) |

### Group 1 — Per-Material Uniforms & Textures (`MmnMaterial`)

| Binding | Type | Description |
| --- | --- | --- |
| `0` | `var<uniform> material: MaterialUniform` | `diffuse`, `specular_power` (`w` exponent), `ambient_env` (`w` sphere mode: `0`=off, `1`=mul, `2`=add), `edge_color`, `flags_edge_scale` (`x` edge scale, `y` draw edge, `z` has sphere, `w` `MaterialClass` ID) |
| `1` | `texture_2d<f32>` | Albedo / diffuse texture (bound with `AddressMode::Repeat` for wrapped MMD UVs) |
| `2` | `texture_2d<f32>` | Toon ramp texture (clamp lookup UV to `[0.01, 0.99]`) |
| `3` | `texture_2d<f32>` | Sphere map texture (clamp lookup UV to `[0.01, 0.99]`) |
| `4` | `sampler` | Filtering linear sampler |

### Vertex Attributes (`SkinnedVertex`)

| Location | Type | Description |
| --- | --- | --- |
| `0` | `vec4<f32>` | `pos_edge`: `xyz` skinned world position, `w` per-vertex edge scale |
| `1` | `vec4<f32>` | `normal_pad`: `xyz` skinned world normal |
| `2` | `vec4<f32>` | `uv_pad`: `xy` primary UV, `zw` secondary `uv2` (e.g. shadow-hint / lightmap channel) |

### `MaterialClass` IDs (`material.flags_edge_scale.w`)

| ID | Variant | Typical Materials |
| --- | --- | --- |
| `0` | `Default` | Unclassified / props |
| `1` | `Skin` | 肌, 顔, 体, face, skin, hand, leg |
| `2` | `Hair` | 髪, 前髪, 後髪, hair, bangs, twintail |
| `3` | `Cloth` | 服, スカート, 袖, jacket, shirt, skirt |
| `4` | `Tights` | タイツ, ストッキング, tights, stockings |
| `5` | `Eye` | 目, 瞳, eye, iris, cornea |
| `6` | `Metal` | 金属, 金, 銀, metal, headphone, buckle |

## 4. Validation & Testing

```bash
# Validate pack.toml schema and naga-check all referenced .wgsl files
mmn shader check shaders/my-pack

# Render a headless PNG snapshot using your pack
mmn snapshot --model model.pmx --out preview.png --shader my-pack

# Launch the desktop viewport with your pack and optional .emd / .mmnmat overrides
mikumikunext --model model.pmx --shader shaders/my-pack --emd model.emd --mmnmat model.mmnmat
```

## 5. Licensing & Clean-Room Rule

All community and bundled packs must be released under **MIT** or **Apache-2.0** (or compatible permissive license) and written purely in native WGSL. Never embed proprietary MME/DX9 HLSL code inside a shader pack.
