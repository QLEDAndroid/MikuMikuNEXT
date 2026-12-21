# MikuMikuNEXT — Master Verified WGSL Shader Specification (MIT Clean-Room)

This specification consolidates verified technical research from official SEGA engineering posts (`pjd技術部`), Colorful Palette Tech Notes, CGWORLD/4Gamer/Famitsu developer interviews, published graphics papers (GPU Gems 3, Scheuermann 2004, Schüler 2013, Ramamoorthi & Hanrahan 2001, Estevez & Kulla 2017, Bjørge 2015, Narkowicz 2016), and **MIT-licensed** shader repositories (`ray-cast/ray-mmd`, `lilxyzw/lilToon`).

All WGSL code below is 100% clean-room MIT/Apache-2.0 compatible (zero proprietary or non-commercial HLSL copied) and budgeted for integrated AMD GPUs (`1280×720 @ 60 FPS`).

## 1. Shared Engine Foundations (`mmn-render`)

Before individual shader packs can look authentic, the renderer must provide six foundational capabilities:

### 1.1 Linear vs. sRGB Texture Loading & Auto-Binding

| Slot | Convention | Format | Address Mode | Notes | 
| ----- | ----- | ----- | ----- | ----- | 
| Diffuse (`_C` / `_D`) | Base albedo | `Rgba8UnormSrgb` | `Repeat` | Preserves wrapped UVs (e.g., PDAFT eyes `v = 1.107..1.893`). | 
| Normal (`_N`) | Tangent-space XYZ | `Rgba8Unorm` (**linear**) | `Repeat` | Auto-discover `*_N.*` / `*_n.*` next to diffuse. | 
| Specular (`_S`) | RGB = spec tint, **A = envcube strength** (PDAFT) OR Shadow color (PJSK) | `Rgba8Unorm` (**linear**) for PDAFT; `Rgba8UnormSrgb` for PJSK `_S` shadow albedo | `Repeat` | Pipeline/pack declares whether `_S` is Specular+Env or Shadow Albedo. | 
| Control Mask (`_H`) | PJSK: `R`=skin, `G`=bloom, `B`=shadow bias, `A`=spec | `Rgba8Unorm` (**linear**) | `Repeat` | Never sample as sRGB; `H.b * 2 - 1` breaks under gamma. | 
| Face SDF / Toon LUT | `_FaceShadowTex` / toon ramp | `Rgba8Unorm` (**linear**) | `ClampToEdge` | Prevent border bleed on LUTs and SDFs. | 

### 1.2 Tangent-Free Screen-Space Cotangent Frame (Required for PMX/PMD)

PMX/PMD models do **not** store vertex tangents. Compute the orthonormalized cotangent frame at the **top of `fs_main` in uniform control flow** (Christian Schüler, 2013):

```
struct CotangentFrame {
    T: vec3<f32>,
    B: vec3<f32>,
    N: vec3<f32>,
};

fn build_cotangent_frame(N: vec3<f32>, pos_ws: vec3<f32>, uv: vec2<f32>, y_flip: f32) -> CotangentFrame {
    let dp1 = dpdx(pos_ws);
    let dp2 = dpdy(pos_ws) * y_flip;
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv) * y_flip;

    let dp2perp = cross(dp2, N);
    let dp1perp = cross(N, dp1);
    let T = dp2perp * duv1.x + dp1perp * duv2.x;
    let B = dp2perp * duv1.y + dp1perp * duv2.y;

    let max_len2 = max(dot(T, T), dot(B, B));
    if (max_len2 < 1e-8) {
        let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(N.y) > 0.99);
        let fT = normalize(cross(up, N));
        return CotangentFrame(fT, cross(N, fT), N);
    }

    let invmax = inverseSqrt(max_len2);
    // Preserves mirrored-UV handedness automatically without re-crossing B
    return CotangentFrame(T * invmax, B * invmax, N);
}

fn perturb_normal(frame: CotangentFrame, tangent_normal: vec3<f32>) -> vec3<f32> {
    return normalize(frame.T * tangent_normal.x + frame.B * tangent_normal.y + frame.N * tangent_normal.z);
}

```

### 1.3 Procedural Studio IBL Cubemap + L2 Spherical Harmonics (Zero Asset Bloat)

Generate a `64×64×6` `Rgba16Float` cubemap (`~0.19 MiB`) with 5 GGX-prefiltered mips and 9 L2 SH coefficients once at startup (Ramamoorthi & Hanrahan 2001):

```
fn eval_studio_env(dir: vec3<f32>) -> vec3<f32> {
    let d = normalize(dir);
    let up = clamp(d.y * 0.5 + 0.5, 0.0, 1.0);
    var col = mix(vec3<f32>(0.08, 0.09, 0.13), vec3<f32>(0.32, 0.36, 0.44), smoothstep(0.0, 0.7, up));
    let key_d = normalize(vec3<f32>(0.55, 0.58, 0.60));
    col += vec3<f32>(4.0, 3.7, 3.3) * pow(max(dot(d, key_d), 0.0), 18.0);
    let rim_d = normalize(vec3<f32>(-0.65, 0.42, -0.63));
    col += vec3<f32>(2.4, 2.8, 3.6) * pow(max(dot(d, rim_d), 0.0), 28.0);
    col += vec3<f32>(1.1, 1.15, 1.3) * pow(max(d.y, 0.0), 10.0);
    return col;
}

// UE4 Analytic Specular DFG (from MIT ray-mmd ibl.fxsub; zero BRDF LUT needed)
fn env_specular_dfg(f0: vec3<f32>, smoothness: f32, nv: f32) -> vec3<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = (1.0 - smoothness) * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

```

### 1.4 Light Conditioning & Anti-Blowout Clamp (MIT `lilToon`)

Apply to **all** anime/cel packs so faces and eyes never wash out or blow out white:

```
fn lil_gray(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(1.0 / 3.0));
}

fn condition_main_light(
    raw_light: vec3<f32>,
    light_min_limit: f32,
    light_max_limit: f32,
    monochrome_lighting: f32,
    as_unlit: f32
) -> vec3<f32> {
    var lc = clamp(raw_light, vec3<f32>(light_min_limit), vec3<f32>(light_max_limit));
    lc = mix(lc, vec3<f32>(lil_gray(lc)), monochrome_lighting);
    return mix(lc, vec3<f32>(1.0), as_unlit);
}

```

* **Face/Skin defaults:** `min = 0.10`, `max = 1.0`, `monochrome = 0.15`, `as_unlit = 0.0`.

* **Eye/Iris/Highlight defaults (`MaterialClass::Eye`):** `min = 0.35`, `max = 1.0`, `shadow_receive = 0.0`, `as_unlit = 0.35` (guarantees vivid irises, never white blowout or grey mud).

### 1.5 Lightweight HDR Post-Processing (720p @ 60 FPS iGPU Budget)

* Single `Rgba16Float` HDR target (**7.03 MiB**) + `Depth24PlusStencil8` (**3.52 MiB**).

* **4-Level Dual-Kawase Bloom** (`640×360` → `320×180` → `160×90` → `80×45`, **0.33×** full-res area):

  * Pre-threshold **5-tap `min()` firefly clamp** (prevents sparkling specular flicker).

  * **5-tap downsample** (`center*4 + 4 diagonal corners / 8`).

  * **8-tap upsample** (`4 axis*1 + 4 diagonal*2 / 12`).

* **Combined Final Fullscreen Pass:** Composite bloom + **Narkowicz ACES Filmic Tonemap** (`(x*(2.51*x+0.03))/(x*(2.43*x+0.59)+0.14)`) directly into `Rgba8UnormSrgb` swapchain (no manual `pow(1/2.2)` double-gamma).

## 2. Exact Per-Style Specifications

### Style A: `pdaft-ft` — Project DIVA Arcade Future Tone (6-Class Stylized Photorealism)

Based on SEGA `pjd技術部` #1–#4 + MIT `ray-mmd` BRDF/IBL math:

1. **`SKIN`**: White dielectric specular (`F0 = 0.028`, never skin-tinted) + exaggerated RGB-shifted SSS (`ray-mmd` analytic pre-integrated skin terminator, warming the red channel past `N·L = 0`) + flat smooth normals.

2. **`HAIR`**: Dual-lobe Scheuermann/Kajiya-Kay angel-ring highlight using `frame.B` (or `frame.T`) shifted along `N`:

   * `T_s = normalize(T + shift * N); sinTH = sqrt(max(1.0 - dot(T_s, H)^2, 0.0)); spec = smoothstep(-1.0, 0.0, dot(T_s, H)) * pow(sinTH, exp)`

   * Primary narrow white lobe + secondary broad hair-albedo-tinted lobe.

3. **`TIGHTS`**: Grazing-angle hosiery transmission + **Charlie Sheen BRDF** (Estevez & Kulla 2017):

   * Facing camera (`N·V → 1`): warmer skin bleed-through; grazing silhouette (`N·V → 0`): higher opacity + `0.72×` darker saturated fabric edge + additive `d_charlie * v_neubelt` nylon sheen.

4. **`EYEBALL`**: Glass-doll-eye Snell parallax refraction (`ior = 1.0 / 1.376`, grazing stabilizer `rz = max(-dot(R, N) + 0.42, 0.25)`) + unshadowed iris diffuse + sharp dual-lobe cornea catchlight (`pow(nh, 256) * 1.8 + pow(nh, 48) * 0.25`) + cubemap reflection.

5. **`CLOTH` vs `ITEM`**: Both use `_N` normal + `_S.rgb` specular tint + **`_S.a` cubemap reflection strength** (giving vinyl sleeves/boots their wet arcade gloss). `ITEM` enables `Emission.rgb` bloom contribution (`> 1.0` in HDR target).

6. **Outlines**: Disabled by default (`0.0`).

### Style B: `pdmm-toon` — Project DIVA MegaMix (High-Key Anime Cel)

Based on SEGA TGS 2019 dev notes + MIT `lilToon` 2-band/3-band cel math:

1. **`CLOTH` vs `ITEM` split**: `CLOTH` uses crisp 2-band `lilToon` `toon_scale(N·L * 0.5 + 0.5, border, blur)` with cool-tinted shadow color (`indirect = mix(albedo, sh_col, strength)`), while **`ITEM` retains shaded specular & emissive glow** (never flattened).

2. **Backlight-safe face shading**: Uses `lilToon`'s flat-normal face blend (`flat_n = normalize((model * vec4(0.0, 0.25, 1.0, 0.0)).xyz)`) so nose/mouth stay legible and faces never go muddy under backlighting.

3. **Highlight & Eye safety**: Clamps specular via `condition_main_light`; `MaterialClass::Eye` sets `shadow_receive = 0.0` and `as_unlit = 0.35`.

4. **Outlines**: Clean inverted-hull outline (`1.0–1.4×` balanced width, albedo-darkened tint, Z-biased slightly away from camera to prevent eye/brow seam poking).

### Style C: `pdx-f2nd` — Project DIVA X HD / F 2nd (Toon-Albedo + PBR Hybrid)

Based on CGWORLD vol. 220 (DIVA X HD) + MIT `ray-mmd` Burley/GGX:

1. **Never wash out into milky grey:** Keep rich darks on sleeves/boots/skirts! Instead of lifting shadow floors globally, use **Burley diffuse + GGX specular + subtle IBL + soft 3-point studio fill** on toon-authored albedo.

2. **Smooth luminous skin & hair**: Soft warm skin terminator + broad soft hair sheen + delicate warm rim + gentle HDR Dual-Kawase bloom.

3. **Eyes**: Extra cornea gloss lobe (`EYEBALL` catchlight) with unshadowed iris.

4. **Outlines**: Very thin (`0.5×`) soft albedo-tinted outline (or off).

### Style D: `pjsk-sekai` — Project SEKAI: Colorful Stage! (3DMV Cel + Colored Shadows + Rim)

Based on Colorful Palette Tech Notes + `mos9527` Toon-V3 spec + MIT `lilToon`:

1. **Texture channels (`_C`, `_S`, `_H`)**:

   * `lit = clamp(dot(N, L) * 0.5 + 0.5 + (H.b * 2.0 - 1.0), 0.0, 1.0)`

   * `H.r >= 0.5`: 3-stop skin SSS shadow ramp (`Shadow2Skin` → `Shadow1Skin` → `DefaultSkin`).

   * Non-skin: binary/soft `toon_scale` step between `_C` and `mix(_C, _S, weight) * shadow_tint`.

   * `H.a`: Blinn-Phong specular mask; `H.g`: additive bloom emission intensity.

2. **Face & Eyes-Through-Hair**:

   * Supports `_FaceShadowTex` SDF shadow (`dot(headRight_xz, L_xz)` UV flip + `smoothstep`) with `lilToon` flat-normal fallback when no SDF map is present.

   * **Method 4 Stencil (`Depth24PlusStencil8`):** Per-character bitmask (`1 << charId`) so eyelashes/eyes draw cleanly through the character's own bangs without bleeding through eyelids or other characters.

3. **Rim & Stage Ambient**: Fresnel rim masked by `COLOR0.y` (never hitting `MaterialClass::Eye`), Hard-Light/Overlay stage ambient around `0.5`, plus **2D Diffusion glow** (`screen(base², blur²)`, `max(screen, base)`).

4. **Outlines**: Inverted-hull scaled by `COLOR0.x` + camera-distance lerp, tinted from darkened/saturated base albedo (with PMX default edge lines disabled to prevent clashes).

## 3. Attribution & License Compliance

Include in `THIRD_PARTY_NOTICES.md` and each pack's `LICENSE`:

* `ray-cast/ray-mmd` — MIT License (`Copyright (C) 2016-2018 Rui`) — Burley diffuse, GGX, analytic pre-integrated skin SSS, UE4 analytic DFG, firefly-clamped bloom threshold.

* `lilxyzw/lilToon` — MIT License (`Copyright (c) 2020-2024 lilxyzw`) — 2-band/3-band `toon_scale`, light min/max conditioning, SDF/flat-normal face fallback, dual-lobe anisotropic hair, lit outline tinting.

* `ACESFilm` curve — Krzysztof Narkowicz (CC0 / MIT).


---

## 4. Advanced Anime Shadowing, Tonemapping & Color Grading

### 4.1 Screen-Space Hair-on-Face Cast Shadow (Zero Shadow-Map Acne)
Render hair/bangs to a lightweight depth buffer (`hair_depth_tex`, `1.0×` or `0.5×` viewport), then sample it on face pixels along the view-space light direction scaled inversely by `face_z`:

```wgsl
fn linearize_depth_01(d: f32, near_z: f32, far_z: f32) -> f32 {
    return (near_z * far_z) / max(far_z - d * (far_z - near_z), 1e-6);
}

fn sample_hair_face_shadow(
    frag_uv: vec2<f32>,
    face_ndc_depth: f32,
    light_dir_view: vec3<f32>, // normalized, pointing TOWARD light in view space
    hair_depth_tex: texture_depth_2d,
    hair_samp: sampler,
    offset_scale: f32,         // e.g. 0.015–0.035 world units
    depth_bias: f32,           // e.g. 0.0005
    max_thickness: f32,        // e.g. 0.15 (prevents distant hair from shadowing face)
    near_z: f32,
    far_z: f32,
) -> f32 {
    let face_z = linearize_depth_01(face_ndc_depth, near_z, far_z);
    let uv_offset = vec2<f32>(light_dir_view.x, -light_dir_view.y) * (offset_scale / max(face_z, 0.05));
    let sample_uv = clamp(frag_uv + uv_offset, vec2<f32>(0.0), vec2<f32>(1.0));
    let hair_ndc = textureSampleLevel(hair_depth_tex, hair_samp, sample_uv, 0);
    if (hair_ndc >= 1.0) { return 1.0; }
    let delta = face_z - linearize_depth_01(hair_ndc, near_z, far_z);
    return select(1.0, 0.0, (delta > depth_bias) && (delta < max_thickness));
}
```

### 4.2 Normal-Offset Shadow Bias + 4-Tap Rotated Poisson PCF
Offset the shadow lookup along the **geometric vertex normal** by `normal_bias_texels * texel_world_size * sin(theta)` (`normal_bias_texels = 1.0..2.0`, `texel_world_size = ortho_width / shadow_res`), eliminating both face acne and collar/skirt Peter Panning. Use `textureSampleCompareLevel` with a 4-tap per-pixel rotated Poisson disk so `wgpu` uniform-control-flow validation passes cleanly.

### 4.3 Hue-Preserving Anime Tonemapping & 3D LUT Color Grading
ACES 1.x bends bright **cyan-teal hair** toward white/magenta and **red ribbons** toward orange-yellow. Provide selectable tonemappers per pack:
- **Uchimura / Gran Turismo (`pdaft-ft`, `pdx-f2nd`, `pjsk-sekai`):** Preserves crisp, saturated anime hues over the linear midsection (`P=1.0, a=1.0, m=0.22, l=0.4, c=1.33, b=0.0`).
- **Minimal AgX (MIT, IOLITE 7th-order fit):** Smooth highlight desaturation without ACES's yellow/magenta hue bends (verify `agx_outset * agx_inset ≈ I` in a unit test).
- **3D LUT Strip (`16×16×16` or `32×32×32`, layout `(N*N) × N`):** Apply half-texel correction (`scale = (N-1)/N`, `offset = 0.5/N`) and manually `mix()` adjacent blue slices in WGSL (`sample_lut_strip`).

---

## 5. Exact PMX 2.0/2.1 Material, Sphere Map & `MaterialMorph` Parity

### 5.1 PMX Sphere Map & Exact Combining Order
- View-space sphere UV: `sphere_uv = normalize((view * vec4(normal_ws, 0.0)).xyz).xy * vec2(0.5, -0.5) + 0.5`.
- Exact MMD order:
  1. `base = saturate(diffuse.rgb * light_diffuse + ambient.rgb)`, `alpha = diffuse.a`
  2. Multiply by `main_tex` (tinted by `tex_mul` / `tex_add`), `alpha *= main_tex.a`
  3. Apply `sphere_mode`: `1` = Multiply (`.sph`), `2` = Additive (`.spa`), `3` = Sub-texture on `extra_uv[0].xy` multiplied into RGB **and** alpha before specular
  4. Multiply by `toon_tex` (tinted by `toon_mul` / `toon_add`)
  5. Add Blinn-Phong specular **last** (never darkened by toon shadow)

### 5.2 Exact PMX `MaterialMorph` Evaluation Order (Multiply First, Then Add)
Each frame, reset `mul = 1.0` and `add = 0.0` per material (handling `material_index == -1` wildcard across all materials):
- `op_type == 0` (Multiply): `mul.field *= 1.0 + (offset.field - 1.0) * weight`
- `op_type == 1` (Add): `add.field += offset.field * weight`
- Final value: `final.field = clamp(base.field * mul.field + add.field, ...)`
*(Critical for Sour/TDA/YYB expression overlays that hide/show blush, gloom, glasses, and glowing trims cleanly without ghost outlines.)*

### 5.3 `O(N)` Welded Smooth Normals for Crack-Free Inverted-Hull Outlines
At PMX load time in Rust, hash each vertex position to a quantized grid (`INV_EPS = 10_000.0`, ~`0.008 mm` in MMD scale), sum normalized vertex normals per cell, and normalize into a compact `Snorm8x4` (4 bytes/vert) vertex attribute transformed by the same skinning matrix as the mesh normal so outlines never split at UV seams or hard edges.

---

## 6. Low-End AMD iGPU Outlines, Transparency & Anti-Aliasing (`720p @ 60 FPS`)

### 6.1 Screen-Space 4-Direction Laplacian Depth + Normal Outlines (MegaMix Inner Creases)
5-tap cross stencil (`|4*C - (L+R+U+D)| / max(z_c, 0.1)` + 4-neighbor normal squared-diff + distance fade), gated by `normal_tex.a` (`0.0` on cheeks/eyes, `1.0` on cloth creases) to match SEGA's 4-direction Laplacian contour style without false edges on smooth faces.

### 6.2 Transparency Strategy on `wgpu`
- **Hair tips / bangs / lace fringes:** `fwidth`-sharpened cutout (`discard`) on single-sample HDR, or `alpha_to_coverage_enabled: true` when 4× MSAA is enabled.
- **Soft cornea / blush / translucent ribbons:** Sorted alpha blending (`depth_write_enabled: false`, `SrcAlpha`/`OneMinusSrcAlpha`).

### 6.3 FXAA 3.11 Quality Lite vs. 4× MSAA Resolve
- **Default for AMD iGPU:** Single-sample `Rgba16Float` (**7.03 MiB**) → Dual-Kawase Bloom → Tonemap (writing perceptual luma `dot(srgb, vec3(0.299, 0.587, 0.114))` to `.a`) → **FXAA 3.11 Quality Lite** (`PS=5`, offsets `1.0, 1.5, 2.0, 4.0, 12.0`). Saves **~31.6 MiB** of shared-RAM target memory vs. 4× MSAA HDR (`42.19 MiB`) and anti-aliases cel-ramp interior edges & specular shimmer that geometry-only MSAA misses.
- **Optional High-Quality Toggle:** 4× MSAA + `alpha_to_coverage_enabled`, resolved to single-sample `Rgba16Float` before Bloom.


## 7. VMD Camera, Light & Concert-Stage Planar Floor Reflections (`mmn-render` / `mmn-vmd`)

### 7.1 Exact `VmdCameraFrame` (61 Bytes) & Bezier Interpolation
- **Binary Layout (Little-Endian):** `frame: u32`, `distance: f32` (negative = eye in front of target), `position: [f32; 3]` (target/look-at in MMD LH space), `rotation: [f32; 3]` (Euler radians), `interpolation: [u8; 24]`, `fov: u32` (vertical FOV degrees), `perspective: u8` (`0` = perspective ON).
  - Source: [MMD Wiki VMD Format](https://mikumikudance.fandom.com/wiki/VMD_file_format), [MMDX12 MCP Docs](https://github.com/digital8150/MMDX12/blob/master/docs/mcp.md).
- **24-Byte Bezier Layout:** 6 channels in order **`X, Y, Z, Rotation, Distance, FOV`** (4 bytes each), stored on the **destination** keyframe (`cur_frame`).
  - Channel byte order: `[x1, x2, y1, y2]` normalized by `/ 127.0` (`P0=(0,0), P1=(x1/127, y1/127), P2=(x2/127, y2/127), P3=(1,1)`). Solve `Bx(t) = x` via 8–16 binary-search/Newton iterations and evaluate `By(t)`.
  - Interpolate camera `rotation` **component-wise in Euler radians** (not slerp) for exact MMD parity.
- **LH → RH `wgpu` Rig Reconstruction (`glam` `0..1` Depth):**
  ```rust
  let target_rh = Vec3::new(pos.x, pos.y, -pos.z);
  let rot = Quat::from_euler(EulerRot::YXZ, -r.y, r.x, r.z); // Validate sign on reference PV keyframe
  let eye = target_rh + rot * Vec3::new(0.0, 0.0, -distance);
  let view = Mat4::look_at_rh(eye, target_rh, rot * Vec3::Y);
  let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, near, far);
  ```

### 7.2 `VmdLightFrame` (28 Bytes) & `VmdShadowFrame` (9 Bytes)
- **`VmdLightFrame`:** `frame: u32`, `color: [f32; 3]` (`[0.0, 1.0]`, default MMD neutral gray `154/255 ≈ 0.602`), `location: [f32; 3]` (default `(-0.5, -1.0, +0.5)` = incoming ray direction).
- **Light Vector `L` (pointing toward light in RH `wgpu`):** `L_rh = normalize(Vec3::new(-dir.x, -dir.y, dir.z))`.
- **Classic MMD Split:** `color = tex * (material.ambient + material.diffuse * light_term) + specular + sphere` ([LearnMMD PMXE Materials](https://learnmmd.com/http:/learnmmd.com/understanding-pmxe-materials/)).
- **`VmdShadowFrame`:** `frame: u32`, `mode: u8` (`0` = off, `1` = fixed near range, `2` = distance-adapted), `distance: f32`.

### 7.3 Planar Concert-Stage Mirror Floor Reflection (`WorkingFloor`-Style in `wgpu`)
- **Reflection Matrix across `Y = 0`:** `REFLECT_Y0 = diag(1.0, -1.0, 1.0, 1.0)`. Render with `view_reflected = view * REFLECT_Y0` and reflected light direction `vec3(L.x, -L.y, L.z)`.
- **Winding Flip:** Because `det(REFLECT_Y0) = -1`, flip pipeline culling to **`wgpu::Face::Front`** (or `FrontFace::Cw`) in the reflection pass.
- **Portable Clip-Plane Culling (No GPU Extension Needed):** In the reflection fragment shader, discard geometry below the floor: `if (in.world_pos_orig.y < 0.0) { discard; }`.
- **AMD iGPU Budget (`0.5×` Resolution):** Render reflection target at `0.5×` viewport (`640×360` at 720p, 4× fillrate savings), skip completely when `camera_pos.y <= 0.0`, apply 1–2 lightweight separable blur passes for glossy floors, and blend via Schlick Fresnel + exponential distance fade:
  ```wgsl
  let ndotv = clamp(dot(N, V), 0.0, 1.0);
  let fresnel = f0 + (1.0 - f0) * pow(1.0 - ndotv, 5.0);
  let dist_fade = exp(-cam_to_hit_dist * fade_rate);
  let refl_weight = clamp(fresnel * reflectivity * dist_fade, 0.0, max_refl);
  let out_rgb = mix(floor_base_rgb, refl_rgb, refl_weight);
  ```

---

## 8. AutoLuminous Glow, PMX SDEF Skinning & DirectX `.x` Stage Parity

### 8.1 AutoLuminous Ver.4.1 Selective Emissive Convention
- **Exact Trigger ([AutoLuminous Readme.txt](https://github.com/MoePus/k3ls/blob/master/AutoLuminous/Readme.txt)):** `dot(specular_rgb, specular_rgb) < 1e-6` (pure black specular) **AND** `specularity > 100.0` (`110.0` = standard `1.0×` intensity).
- **Dynamic Morph Parity:** `MaterialMorph` edits to `specularity` and `diffuse.a` dynamically fade or toggle glow. Skip Blinn-Phong specular when active.
- **Zero-Extra-Pass WGSL (Direct to HDR / Bloom MRT):**
  ```wgsl
  let is_al_emissive = (dot(mat.specular_rgb, mat.specular_rgb) < 1e-6) && (mat.specularity > 100.0);
  if (is_al_emissive) {
      let al_intensity = (mat.specularity - 100.0) * 0.1; // 110.0 -> 1.0x
      let al_color = max(mat.diffuse.rgb, mat.ambient_rgb) * tex_rgba.rgb;
      bloom_out += al_color * al_intensity * tex_rgba.a * mat.diffuse.a;
  }
  ```

### 8.2 Exact PMX SDEF (Spherical Deform) Skinning Math
- **Verified Open-Source Formula ([`three-mmd-loader/docs/sdef.md`](https://github.com/takahirox/three-mmd-loader/blob/main/docs/sdef.md), `babylon-mmd` parity):**
  - Inputs (`weight_type == 3`): `bone0`, `bone1`, `w0` (`w1 = 1.0 - w0`), skinning matrices `M0`, `M1`, morph-displaced `p`, normal `n`, SDEF vectors `C, R0, R1` (all Z-negated consistently for LH→RH conversion; morphs modify `p` **before** SDEF and never modify `C, R0, R1`):
    $$R_w = w_0 R_0 + w_1 R_1, \qquad CR_0 = C + \frac{R_0 - R_w}{2}, \qquad CR_1 = C + \frac{R_1 - R_w}{2}$$
    $$q = \mathrm{slerp}_{\text{shortest}}(\mathrm{rot}(M_0),\, \mathrm{rot}(M_1),\, w_1)$$
    $$p' = \mathrm{rotate}(q,\, p - C) + w_0 (M_0 \cdot CR_0) + w_1 (M_1 \cdot CR_1), \qquad n' = \mathrm{rotate}(q,\, n)$$
  - **Outline Rule:** Also rotate the welded `smooth_normal` by `q` so inverted-hull outlines on bent elbows/shoulders/knees stay smooth and pinch-free.

### 8.3 DirectX `.x` Accessory & Stage Conventions
- **Material Template ([DirectX X-File Spec](https://paulbourke.net/dataformats/directx/)):** `faceColor` (diffuse RGBA), `power` (specular exponent; triggers AutoLuminous when `> 100.0` and `specularColor == 0`), `specularColor`, `emissiveColor`, `TextureFilename`.
- **MMD Panel Semantics:** `world_scale = Si * 10.0`; `Tr ∈ [0.0, 1.0]` multiplies `faceColor.a` and texture alpha.
- **`*`-Separated Texture & Sphere Paths:** Split `TextureFilename` on `*` (e.g. `"diffuse.png*metal.sph"` → diffuse + `sphere_mode = 1` Multiply; `"*glow.spa"` → `sphere_mode = 2` Additive); normalize `\` → `/` and resolve Shift-JIS/UTF-8 case-insensitively.

---

## 9. Stage Depth Fog, Volumetric Spotlights, 60 FPS Dual-Use DoF & Jolt 6-DOF Parity

### 9.1 1D-Ramp Stage Depth Fog & Soft Volumetric Spotlight Cones
- **1D-Ramp Fog (`128×1` `Rgba8UnormSrgb`/`Rgba16Float` LUT, `ClampToEdge`):** Linearize `[0, 1]` forward-Z NDC depth via `linear_z = (z_near * z_far) / max(z_far - ndc_z * (z_far - z_near), 1e-5)`, sample the 1D ramp with `textureSampleLevel(..., 0.0)`, optionally combine with exponential height mist, and clamp by `max_opacity` (lower on characters/faces so fog never washes out skin). Apply in linear HDR before Bloom/Tonemap.
- **Additive Fresnel + Soft Depth-Fade Spotlight Cones ([GPU Gems 3, Ch. 23](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-23-high-speed-screen-particles)):**
  - `edge_fade = pow(clamp(abs(dot(N, V)), 0.0, 1.0), fresnel_pow)` (`1.5..4.0`), `axial_fade = smoothstep(0.0, 0.12, cone_v) * pow(1.0 - cone_v, 1.6)`, `near_fade = smoothstep(0.35, 1.2, view_z)`.
  - Soft intersection against opaque depth buffer: `depth_fade = clamp((scene_z - view_z) * inv_soft_dist, 0.0, 1.0)`.
  - Pipeline state: additive blend `(SrcAlpha, One)`, `depth_write_enabled = false`, `cull_mode = None`.

### 9.2 Lightweight 60 FPS Gaussian DoF Reusing Blur for 2D Diffusion
- **Budgeted 4-Step Pipeline (`1280×720` → `640×360` half-res):**
  1. Downsample HDR + CoC into half-res `Rgba16Float` (`.rgb = HDR`, `.a = CoC`). Near/far CoC per [GPU Gems 3, Ch. 28](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-28-practical-post-process-depth-field).
  2. **5-tap bilinear-optimized 7-tap-equivalent separable Gaussian blur** (offsets `±1.38461538`, `±3.23076923`; weights `[0.22702703, 0.31621622, 0.07027027]`) outputting `half_blur_tex` (`.rgb = blurred HDR`, `.a = blurred CoC db`).
  3. **Foreground CoC Dilation (GPU Gems 3 Ch. 28):** `coc = clamp(2.0 * max(d0_coc, half_blur_sample.a) - d0_coc, 0.0, 1.0)` — prevents sharp foreground halos.
  4. **Dual-Use Composite:** Blend `dof_col = mix(sharp_hdr, half_blur_sample.rgb, coc)`, then reuse the **exact same `half_blur_sample.rgb`** for `ray-mmd`-style 2D Diffusion (`mix(dof_col, max(dof_col, half_blur_sample.rgb), diffusion_strength)` with `diffusion_strength = 0.15..0.20`; cf. [ray-mmd PostProcessDiffusion.fxsub](https://www.google.com/search?q=https%3A%2F%2Fraw.githubusercontent.com%2Fray-cast%2Fray-mmd%2Fmaster%2FShader%2FPostProcessDiffusion.fxsub)) — saves ~0.5–0.8 ms on AMD iGPU.

### 9.3 PMX Bullet → Jolt 6-DOF Joint Coordinate & Axis Parity (Root Cause of Floating Scarves/Twintails)
Grounded in [JoltPhysics/Jolt/Physics/Constraints/SixDOFConstraint.h](https://www.google.com/search?q=https%3A%2F%2Fraw.githubusercontent.com%2Fjrouwe%2FJoltPhysics%2Fmaster%2FJolt%2FPhysics%2FConstraints%2FSixDOFConstraint.h) (MIT) and [benikabocha/saba/src/Saba/Model/MMD/MMDPhysics.cpp](https://www.google.com/search?q=https%3A%2F%2Fraw.githubusercontent.com%2Fbenikabocha%2Fsaba%2Fmaster%2Fsrc%2FSaba%2FModel%2FMMD%2FMMDPhysics.cpp) (MIT):

1. **`ESwingType::Pyramid` (Primary Root Cause of Sideways-Sticking Chains):** Jolt `SixDOFConstraintSettings` defaults to **`ESwingType::Cone`**, which requires `RotationY/Z ∈ [0, π]` and assumes **symmetric** `min = -max`! Passing asymmetric or negative PMX limits (ubiquitous on scarves/twintails like Sour Snow Miku 2022) causes Jolt to clamp/lock joints off-center. **Always set `settings.mSwingType = ESwingType::Pyramid;`** to match Bullet's asymmetric `[-π, π]` box limits (`MakeFixedAxis` for locked DOFs).
2. **Full `InvZ` Similarity Transform on Joint Frames:** Mirroring only position `(x, y, -z)` leaves the joint basis mirrored. Apply `R_rh = diag(1, 1, -1) * R_lh * diag(1, 1, -1)` (quaternion `(-x, -y, z, w)`) and extract `col0 → mAxisX`, `col1 → mAxisY` in `EConstraintSpace::WorldSpace`.
3. **Angular & Linear Limit Sign Flips under `InvZ`:** Negate and swap min/max for flipped axes:
   - `limX = [-max.x, -min.x]`, `limY = [-max.y, -min.y]`, `limZ = [min.z, max.z]`
   - `linX = [min.x, max.x]`, `linY = [min.y, max.y]`, `linZ = [-max.z, -min.z]`
4. **No Soft Angular Limits in `mLimitsSpringSettings`:** Jolt `SixDOFConstraint::mLimitsSpringSettings` only supports **translation** axes (`EAxis::NumTranslation`), not rotation. Implement PMX angular springs via Jolt `MotorSettings` (position motor with `SpringSettings(freq, damping)` toward identity orientation), deriving frequency from inertia `f = sqrt(k / I) / (2π)` clamped below substep Nyquist.
5. **`rigid_body.mode == 2` (`DynamicAndBoneMerge`) Writeback:** Per `saba` `MMDPhysics.cpp` (lines 273–307, 583–588), compute `btGlobal = InvZ(world) * m_invOffset`, then **overwrite ONLY the translation column** with the animated bone's current world position (`btGlobal[3] = boneGlobal[3]`) while keeping physics rotation! Writing full rigid-body translation on `mode == 2` root links causes scarves/twintails to detach or drag sideways behind animated shoulders.


## 10. Anime Face Shading, PMX Morph Order & Blink-Safe Eye Catchlights

### 10.1 Procedural Face Normal Smoothing vs. 2D Face SDF Shadow Maps
- **Strategy A — Procedural Spherical/Ellipsoidal Normal Projection (for arbitrary PMX models like TDA/Sour/PDAFT without custom SDF maps):**
  - Project face normals radially from a head-center pivot (`head_center_ws`, offset slightly behind/down from the `Head` bone) to eliminate triangle-edge shadows across the nose bridge and cheeks (matching the smooth-normal goal of [`lilToon` Shadow docs](https://lilxyzw.github.io/lilToon/ja_JP/color/shadow.html)):
  ```wgsl
  let raw_rel = (pos_ws - head_center_ws) / head_radii; // e.g. vec3(1.0, 1.15, 0.9)
  let sphere_n = normalize(raw_rel);
  let face_n = normalize(mix(orig_normal_ws, sphere_n, face_normal_blend));
  ```
- **Strategy B — 2D Face SDF Shadow Map (for PJSK v2 / Genshin-style authored SDF heads):**
  - Project head forward and light onto the horizontal XZ plane; mirror `uv.x` by the sign of `dot(cross(fwd_xz, light_xz), up_ws) < 0.0`, sample `sdf_val`, and compare against `threshold = acos(clamp(dot(fwd_xz, light_xz), -1.0, 1.0)) / PI` (constant angular sweep speed; cf. [mos9527 CG index](https://mos9527.com/categories/cg/)) with `smoothstep(threshold - aa, threshold + aa, sdf_val)` where `aa = max(fwidth(sdf_val) * 0.5, sdf_feather)`.

### 10.2 Exact PMX 2.0/2.1 Morph Evaluation Order & `Additional UV` (`uv1..uv4`)
- **Enum ([PMX 2.0/2.1 Spec](https://gist.github.com/felixjones/f8a06bd48f9da9a4539f)):** `0=Group`, `1=Vertex`, `2=Bone`, `3=UV`, `4..7=UV ext1..4`, `8=Material`, `9=Flip` (2.1), `10=Impulse` (2.1).
- **Strict Per-Frame Order:**
  1. Reset accumulators (`vertex_delta=0`, `uv_delta=0`, `mul_mat=1`, `add_mat=0`).
  2. Recursively expand meta-morphs **`Group (0)`** and **`Flip (9)`** with cycle/depth guard.
  3. Apply leaf morphs: **`Vertex (1)`** (strictly **before** BDEF/SDEF skinning) → **`UV / ExtUV 1..4 (3..7)`** (`vec4` deltas) → **`Bone (2)`** (before FK/Append/IK) → **`Material (8)`** (`base * mul + add`, `-1` wildcard) → **`Impulse (10)`** (into physics step).
- **`extra_uv[0]` Standard Uses:** `sphere_mode == 3` sub-texture UV; PMX 2.1 material bit `0x20` RGBA vertex color; community extensions (AutoLuminous v2.0+ vertex glow, PJSK MMD vertex color slot).

### 10.3 Eye Catchlight Follow & Blink-Safe Stencil Draw Order
- **Virtual Eye Catchlight:** Blend the directional light toward a camera-up-right vector and clamp pitch so iris catchlights never die when VMD light goes behind the head:
  ```wgsl
  let cam_catch_dir = normalize(cam_right * 0.35 + cam_up * 0.55 - cam_forward * 0.75);
  let clamped_scene = normalize(vec3<f32>(scene_l.x, clamp(scene_l.y, 0.15, 0.75), scene_l.z));
  let eye_light_dir = normalize(mix(clamped_scene, cam_catch_dir, eye_follow_camera));
  ```
- **Blink-Safe Queue Order ([Colorful Palette Tech Note](https://media.colorfulpalette.co.jp/n/n927a776b6b35)):** Order draw queues `Face (2000) → Eyebrow/Eyelash (2001) → Eye/Pupil (2002) → Hair (2451)`. In the Method 4 overlay pass (`ZTest Always`, `ZWrite Off`), draw `Eyebrow/Eyelash` **before** `Eye/Pupil` with `Pass = Zero` on `1 << formation_id` so pupils never bleed over closed eyelids or eyelashes during blinks.

---

## 11. MMD `.pmm` Scene Import & MME `.emm` / `.emd` Auto-Adapter

### 11.1 `.pmm` Binary Project Format (`v0002`, `v0001`, MMD `9.24+`/`9.32`)
Verified against [hatoghx/pmm-editor `03-pmm-format.md`](https://github.com/hatoghx/pmm-editor/blob/main/docs/03-pmm-format.md) and [yohawing/mmd-anim](https://github.com/yohawing/mmd-anim):
- **Header & Encoding:** Little-endian; magic `[u8; 30]` starting with `"Polygon Movie maker 0002\0"` (`'1'` for `v0001`). Strings use host ANSI code page (CP932/Shift-JIS on JP Windows), either `str8` (`u8` len) or `fix(N)` (read to first `0x00`; bone/morph names truncate at 19 bytes).
- **Sequential Block Order:** Header (`width, height, fov_deg, ui_state[7]`) → Models → Camera → Light → Accessories → Edit/Playback/BG/Render (`audio_path`, `bg_video_path`, `post_draw_split_order`, `physics_mode`) → Gravity Keys → Self-Shadow (`ui_value = round(10000.0 - range_file * 100000.0)`) → Color & Camera-Follow → Extension Block (`MMD 9.24+`).
- **Critical Parser Traps:**
  1. **Linked-List Keyframes:** Every animated track stores `initial_records` + `extra_count` + `extra_records`, linked via `frame, previous, next` (`0` terminates).
  2. **Accessory Key vs. Current State Field Reorder:** Keyframe (51 B) stores **`pos, rot, scale`**, whereas Current State (39 B) stores **`rot, scale, pos`**! `vis_alpha: u8` packs `visible = bit 0`, `transparency = bits 1..=7` (`opacity = (100 - tr) / 100.0`).
  3. **PMM vs. VMD Bezier Byte Order:** PMM 4-byte curves store **`(x1, y1, x2, y2)`** (`0..=127`), unlike VMD camera curves (`[x1, x2, y1, y2]`).

### 11.2 MME `.emm` / `.emd` Native `wgpu` Pass Auto-Mapping
Parse companion `.emm` / `.emd` Shift-JIS INI files (`[Info]`, `[Object]`, `[Effect]`, `[Effect@OffscreenRT]`, subset syntax `Model.pmx[0-3,5] = shader.fx` / `none`) and map well-known legacy HLSL `fx_2_0` controllers to native MIT `wgpu` passes:
- `WorkingFloor*` → Planar `Y = 0` `0.5×` mirror floor reflection pass (Section 7.3).
- `AutoLuminous*` / `AL_*` → Selective HDR emissive + Dual-Kawase Bloom (Section 8.1).
- `ray.x` / `ray_controller` → Linear HDR PBR + Studio IBL + AgX/Uchimura tonemap (Sections 1 & 4).
- `ikBokeh*` → Half-res Gaussian DoF + 2D Diffusion composite (Section 9.2).
- `ExcellentShadow*` → `2048×2048` Normal-Offset + 4-tap rotated Poisson PCF (Section 4).
- `SvSSAO*` → Half-res SSAO composited into indirect/ambient term.

---

## 12. Exact MMD CCD-IK / Append Bone Pipeline & 60 FPS Instanced Stage Particles

### 12.1 Exact MMD Bone, Grant/Append & CCD-IK Pipeline (Zero Knee-Pop / Foot-Slide)
Verified directly against MIT-licensed **`benikabocha/saba`** ([`MMDModel.cpp`](https://raw.githubusercontent.com/benikabocha/saba/master/src/Saba/Model/MMD/MMDModel.cpp), [`PMXModel.cpp`](https://raw.githubusercontent.com/benikabocha/saba/master/src/Saba/Model/MMD/PMXModel.cpp), [MMDIkSolver.cpp](https://www.google.com/search?q=https%3A%2F%2Fraw.githubusercontent.com%2Fbenikabocha%2Fsaba%2Fmaster%2Fsrc%2FSaba%2FModel%2FMMD%2FMMDIkSolver.cpp), [MMDNode.cpp](https://www.google.com/search?q=https%3A%2F%2Fraw.githubusercontent.com%2Fbenikabocha%2Fsaba%2Fmaster%2Fsrc%2FSaba%2FModel%2FMMD%2FMMDNode.cpp)):
1. **Top-Level Frame Order:** `VMD Evaluate` → `UpdateMorphAnimation` → `UpdateNodeAnimation(afterPhysics = false)` → `UpdatePhysicsAnimation` → `UpdateNodeAnimation(afterPhysics = true)`.
2. **Stably Sorted `deformDepth` Pass:** Stably sort bones by `m_deformDepth` ascending (preserving PMX index order on ties). Inside each `UpdateNodeAnimation(afterPhysics)` pass:
   - (a) `UpdateLocalTransform()` on all matching bones → (b) depth-first `UpdateGlobalTransform()` from roots → (c) **interleaved** Append (`UpdateAppendTransform() + UpdateGlobalTransform()`) and IK (`IKSolver::Solve() + UpdateGlobalTransform()`) in sorted `deformDepth` order → (d) final root `UpdateGlobalTransform()`.
   - *Why this prevents glitches:* Running all Append bones strictly before or strictly after all IK bones breaks models whose Grant bones read `m_appendNode->GetIKRotate() * appendRotate`.
3. **CCD-IK Stability Rules (`MMDIkSolver.cpp`):**
   - **Best-Distance Rollback:** After each iteration, if `length(targetPos - ikPos) < bestDist`, snapshot `m_saveIKRot` for all chain links; otherwise restore `m_saveIKRot` and `break` (eliminates late-iteration oscillation/knee-popping).
   - **Single-Axis Hinge Solver (`SolvePlane`):** For single-axis-constrained joints (knees: default `min = (0.5°, 0, 0)`, `max = (180°, 0, 0)`), test `±angle` around `RotateAxis`; on **`iteration == 0` only**, if `newAngle` falls outside `[min, max]`, flip its sign if `-newAngle` is inside or closer to `(min + max) * 0.5` — guarantees knees bend backward instead of locking straight.
   - **General 3-Axis Clamp:** Decompose `chainRot` to XYZ Euler picking the branch closest to `m_prevAngle`, clamp to `[min, max]`, rate-limit per-iteration delta by `±m_limitAngle`, rebuild quaternion, and immediately update global transforms.

### 12.2 Lightweight 60 FPS Instanced Stage Particles (`KiraKira` / Snow / Sakura / Confetti)
- **32-Byte Static Storage Buffer (Zero Compute Barrier, Zero CPU Upload):** `Particle { origin: vec3<f32>, phase: f32, velocity: vec3<f32>, seed_size: u32 }` (`4,096` particles = `128 KB`). Render all particles of a preset in **1 instanced draw call** (`draw(0..4, 0..N)` triangle strip).
- **Analytic Curl-Like Flutter:** Seamless vertical wrap `base_y + fract((pos.y - base_y) / height) * height` plus dual-frequency Lissajous sway (`sin/cos` at irrational frequency ratios `1.15/2.37/1.83/0.92`).
- **Dual Quad Modes:**
  - `mode == 0` (**KiraKira / Snow**): Camera-facing billboard (`cam_right * rxy.x + cam_up * rxy.y`) with twinkle modulation, additive blend `(SrcAlpha, One)` (no CPU depth-sorting required).
  - `mode == 1` (**Sakura / Confetti**): 3D-tumbling `rot_xyz` quad (`aspect = (1.0, 0.55)`, `cull_mode = None`), standard alpha blend.
- **Soft Depth-Fade ([GPU Gems 3, Ch. 23](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-23-high-speed-screen-particles)):** Single `textureLoad` on opaque `scene_depth_tex`, `depth_fade = clamp((scene_z - view_z) * inv_soft_dist, 0.0, 1.0)` with `depth_write_enabled = false` so petals and sparkles never slice harshly into the stage floor or Miku's skirt.


## 13. Native Rust VMD Proportion Retargeting (`mmn retarget` / `VmdSizing`-Style)

Clean-room mathematical blueprint grounded in [VMDサイジング overview (`ar1919098`)](https://site.nicovideo.jp/ch/userblomaga_thanks/archive/ar1919098), [MoCap Online A-Pose/T-Pose Retargeting](https://mocaponline.com/blogs/mocap-news/a-pose-or-t-pose-conversion-ue4-retarget-manager), and [Blender-Vmd-Retargeting](https://github.com/butaixianran/Blender-Vmd-Retargeting):

### 13.1 Leg-Length Ratio, Translation Scaling & Foot-Ground Pinning
- **Target Translation Bones:** `全ての親`, `センター`, `グルーブ`, `左/右足IK親`, `左/右足ＩＫ`, `左/右つま先ＩＫ`.
- **Leg-Length Ratio (`s_leg`):**
  ```rust
  let src_leg = (src_pos("左足") - src_pos("左ひざ")).length()
              + (src_pos("左ひざ") - src_pos("左足首")).length();
  let dst_leg = (dst_pos("左足") - dst_pos("左ひざ")).length()
              + (dst_pos("左ひざ") - dst_pos("左足首")).length();
  let s_leg = dst_leg / src_leg.max(1e-5);
  ```
- **Ground-Contact Pinning (Zero Foot-Sliding / Floating):** Scale `全ての親`/`センター`/`グルーブ` XZ by `s_xz` (`s_leg` for solo, unified scale for multi-dancer formations) and `Y` by `s_leg`. For `足ＩＫ`: if `src_ik_world_pos.y <= ground_eps`, pin `dst_ik_y = dst_rest_ankle_y`; otherwise `dst_rest_ankle_y + (src_ik_world_pos.y - src_rest_ankle_y) * s_leg`.
- **Twist Distribution:** When target models have semi-standard twist bones (`腕捩`, `手捩`), split local X-axis roll out of `腕`/`ひじ`/`手首` into the twist bones to prevent candy-wrapper pinching.

### 13.2 Arm Stance (A-Pose vs. T-Pose), Chest-Clip Avoidance & Hand Contact
- **Rest-Pose Quaternion Delta:** Compute `q_delta = Quat::from_rotation_arc(d_src, d_dst)` between source and target rest-pose upper-arm vectors (`左ひじ - 左腕`), aligning animated world rotations via `q_dst_world = q_anim_world * q_rest_src.inverse() * q_rest_dst`. Skip automatic arm-stance correction if either model defines `腕IK`/`うでIK` unless explicitly overridden.
- **Two-Stage Arm Correction (Order: Collision Avoidance → Contact Alignment):**
  1. **Chest-Clip Avoidance:** Probe 5 arm points (index fingertip, wrist, forearm mid, elbow, upper-arm mid) against torso/chest/head capsules; push penetrating points outward by `-d + margin` and re-solve 2-bone analytic arm IK.
  2. **Hand-to-Hand / Hand-to-Head Contact:** When source wrist-to-anchor distance drops below contact threshold (clapping, praying, head-touch, floor-touch), target the 2-bone arm IK toward the destination model's corresponding anchor point.

### 13.3 VMD Camera Height & Distance Retargeting
- Compute `s_y = dst_head_y / src_head_y.max(1e-5)` (using head/eye rest height, not bounding box, so hats/ahoge don't skew framing).
- Scale each camera keyframe: `dst.target.y = src.target.y * s_y`, `dst.target.xz = src.target.xz * s_leg`, `dst.distance = src.distance * s_y`, keeping `rotation` and `fov` unchanged.

---

## 14. Jolt Physics 16-Group PMX Collision Filter & XPBD Skinned SoftBody (M6)

Grounded in official MIT [JoltPhysics `GroupFilter`](https://jrouwe.github.io/JoltPhysics/class_group_filter.html) and [JoltPhysics `SoftBodySharedSettings`](https://jrouwe.github.io/JoltPhysicsDocs/5.0.0/class_soft_body_shared_settings.html) ([source](https://jrouwe.github.io/JoltPhysics/_soft_body_shared_settings_8h_source.html)):

### 14.1 Exact PMX 16-Group Collision Mask via Custom `JPH::GroupFilter`
- Subclass `JPH::GroupFilter` (`PmxGroupFilter`) and override `bool CanCollide(const CollisionGroup &g1, const CollisionGroup &g2) const`:
  - Pack `(model_id << 8) | pmx_group_index` into `CollisionGroup::mGroupID` (`u32`) and the active 16-bit PMX collision bitmask into `CollisionGroup::mSubGroupID` (`u32`).
  - Return `((mask1 & (1u << group2)) != 0) && ((mask2 & (1u << group1)) != 0)` (optionally gating cross-model collisions via `model_id`). This gives exact Bullet-equivalent 16-group filtering so skirt/hair chains never self-explode while still colliding cleanly with thighs and torso.

### 14.2 Native Jolt XPBD Skinned Cloth (`SoftBodySharedSettings`)
- Build cloth/skirt/ribbon meshes via `SoftBodySharedSettings::CreateConstraints` (XPBD edge + dihedral/distance bend constraints) plus `LRA` (`mMaxDistance`) and `mVertexRadius` for anti-tunneling thickness.
- **Anti-Leg-Clipping Backstop (`mSkinnedConstraints`):** Populate per-vertex `SoftBodySharedSettings::Skinned { mVertex, mMaxDistance, mBackStopDistance, mBackStopRadius }` tied to the animated skeleton so anime skirts follow dance motion smoothly and physically cannot penetrate thighs during high kicks.

---

## 15. `egui_wgpu` Studio Viewport, Async FFmpeg Ring-Buffer & Audio Master-Clock Sync (M5–M6)

### 15.1 Zero-Copy `wgpu` Viewport Inside `egui_dock`
Verified against [emilk/egui egui-wgpu/src/renderer.rs](https://www.google.com/search?q=https%3A%2F%2Fraw.githubusercontent.com%2Femilk%2Fegui%2Fmaster%2Fcrates%2Fegui-wgpu%2Fsrc%2Frenderer.rs):
- **Required Format:** Resolve/tonemap HDR into an **`Rgba8Unorm`** (`RENDER_ATTACHMENT | TEXTURE_BINDING`) viewport target before calling `egui_renderer.register_native_texture(device, &view, wgpu::FilterMode::Linear)`.
- **Leak-Free / Flicker-Free Resize:** Convert `logical_size * ctx.pixels_per_point()` clamped to `[1, max_texture_dimension_2d]` (prevents `0×0` DX12/Vulkan panics when collapsing docks). On size change: allocate new color+depth textures first → call **`update_egui_texture_from_wgpu_texture(..., self.egui_tex_id)`** in-place (reusing the same `TextureId`, zero flicker) → drop old `wgpu::Texture` handles safely. Only call `free_texture` on permanent viewport teardown.
- **Input Gating:** Allocate exact viewport rect via `ui.allocate_exact_size(available, Sense::click_and_drag())`; gate orbit/pan/zoom strictly on `response.hovered()` / `response.dragged_by(...)` and `!ctx.wants_keyboard_input()` so timeline/inspector widgets never leak into the 3D camera.

### 15.2 Zero-Stall 3-Slot Staging Ring for `mmn render` (FFmpeg Pipe)
- Align row stride to [`wgpu::COPY_BYTES_PER_ROW_ALIGNMENT`](https://docs.rs/wgpu/latest/wgpu/constant.COPY_BYTES_PER_ROW_ALIGNMENT.html) (`256` bytes): `padded_bpr = ((width * 4 + 255) / 256) * 256` (`1280×720` = `5120`, `1920×1080` = `7680` — zero padding; arbitrary widths strip padding per row).
- **3-Slot Ring (`~10.5 MiB` at 720p, `~23.7 MiB` at 1080p):** Keep 3 `COPY_DST | MAP_READ` buffers rotating per frame. On frame `N`: drain slot `cursor` (blocking only if GPU is >3 frames behind), encode `copy_texture_to_buffer` into slot `cursor`, submit queue, immediately call `map_async` + non-blocking `device.poll(Maintain::Poll)`, and advance `cursor`. Drain remaining slots after loop exit before closing FFmpeg `stdin`.
- **FFmpeg Pipe:** `ffmpeg -y -f rawvideo -pix_fmt rgba -s 1280x720 -r 60 -i - -i song.wav -c:v libx264 -preset fast -crf 18 -pix_fmt yuv420p -c:a aac -b:a 192k -shortest -movflags +faststart output.mp4`.

### 15.3 Zero-Drift Audio Master-Clock Sync (`symphonia` + `cpal` / `rodio`)
- **Why `Instant::now()` drifts:** Audio DAC crystals drift ±50–200 ppm relative to OS monotonic clocks (12–48 ms over a 4-minute song — visibly desyncing lip-sync).
- **Lock-Free Sample Clock:** Inside the `cpal` output callback, increment `played_frames: AtomicU64` and record hardware buffer latency from [`cpal::OutputCallbackInfo::timestamp()`](https://docs.rs/cpal/latest/cpal/struct.OutputCallbackInfo.html) (`playback.duration_since(&callback)`, clamped to `[0.0, 0.25] s`). Drive VMD evaluation on the render thread via `vmd_frame = ((played_frames / sample_rate - dac_latency).max(0.0) * 30.0) as f32` (or [`rodio::source::TrackPosition::get_pos()`](https://docs.rs/rodio/latest/rodio/source/struct.TrackPosition.html)).


## 16. Native `.mmnx` Project Format & Memory-Efficient Undo/Redo Stack (M5)

### 16.1 Lightweight `.mmnx` Container & Windows Atomic Save
- **Recommended Layout (JSON-in-ZIP, e.g. `.kra`/`.ora` pattern; [craft-libs](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fstorytold%2Fcraft-libs%2Fblob%2Fmain%2FREADME.md), [zip::write::ZipWriter](https://www.google.com/search?q=https%3A%2F%2Fdocs.rs%2Fzip%2Flatest%2Fzip%2Fwrite%2Fstruct.ZipWriter.html)):**
  - Single-file `.mmnx` archive storing `manifest.json`, `scene.json`, `timeline.json`, `overrides/*.mmnmat`, and `preview.png`.
  - Keep **large binary assets (PMX/VMD/WAV/textures) linked externally** by default so saves stay fast and RAM stays low on 8 GB systems. Optional "Collect & Pack" export uses `CompressionMethod::Stored` for already-compressed PNG/JPG/WAV.
- **Windows Atomic Save (`temp → sync_all → retry persist`):**
  - Create temp file in the **same directory** as target (`NamedTempFile::new_in(dir)`, never `%TEMP%` to avoid cross-volume rename failures; [tempfile::TempPath](https://www.google.com/search?q=https%3A%2F%2Fdocs.rs%2Ftempfile%2Flatest%2Ftempfile%2Fstruct.TempPath.html)).
  - Call `flush()` + `sync_all()`, then `persist(target)` with a bounded retry loop (5 attempts, 25–100 ms backoff) to ride out transient Windows Defender/indexer locks ([photocraft #6617](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fstorytold%2Fphotocraft%2Fissues%2F6617)).
- **Portable Asset Refs:** Store `{ rel_path, fallback_name, byte_size, blake3_hash }`. Resolve: (1) `project_dir.join(rel_path)` → (2) local folder match on `fallback_name + byte_size` → (3) lazy `blake3` verify → (4) prompt user relink.
- **Forward-Compatible Schema Versioning:** Never use `#[serde(deny_unknown_fields)]` ([serde container attrs](https://www.google.com/search?q=https%3A%2F%2Fserde.rs%2Fcontainer-attrs.html)); annotate post-v1 fields with `#[serde(default)]` ([serde field attrs](https://www.google.com/search?q=https%3A%2F%2Fserde.rs%2Ffield-attrs.html)); run explicit `schema_version` migrations (`v1 → v2 → ...`) on `serde_json::Value` before typed deserialization.

### 16.2 Delta Command Stack with Transaction Coalescing
- **No Full Scene Snapshots:** Store minimal typed deltas (`32–256` bytes each) inside a dual-capped `VecDeque<Box<dyn Command>>` enforcing both `max_commands` and `max_bytes`.
- **Gesture Coalescing:** Hash `(entity_id, property_id)` as a `merge_key`; while dragging a gizmo or scrubbing a `.mmnmat` slider, `try_merge` updates `self.after` while preserving original `self.before` so the entire drag collapses to **1 undo step**. Call `history.break_coalesce()` on `pointer_up`.
- **Core Diff Variants:** `SetMaterialParam`, `SetBoneTransform`, and `PatchKeyframe { track_id, frame, before: Option<Keyframe>, after: Option<Keyframe> }` (unifies insert, delete, and modify).

---

## 17. Rust MCP Server Architecture (`mmn mcp`, M7)

Verified against [modelcontextprotocol/rust-sdk](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fmodelcontextprotocol%2Frust-sdk) (MCP `2026-07-28`):
- **Crates & Transport:** `rmcp` + `rmcp-macros` (`features = ["server", "macros", "transport-io"]`), `schemars = "1"`. Route **all `tracing`/logs strictly to `stderr`** (`.with_writer(std::io::stderr).with_ansi(false)`) so `stdout` carries pure JSON-RPC 2.0 frames. Never use `println!` in `mmn mcp`.
- **Returning Screenshots to AI Clients (`ContentBlock::image`):** Return structured JSON metadata alongside the base64 PNG in `CallToolResult::success(vec![ContentBlock::text(meta_json), ContentBlock::image(png_base64, "image/png")])` (note: `ContentBlock::image` on `rmcp` `main`/3.x; `Content::image` on older releases). Return `Ok(CallToolResult::error(...))` for recoverable user/tool errors so AI agents can self-correct.
- **Unified Studio + Headless Bridge:** Bounded `tokio::sync::mpsc::channel::<SceneCommand>(16)` + `oneshot` reply channel.
  - **Live Studio:** Run `rmcp` on a background `tokio` thread; drain commands non-blockingly on the UI/render thread via `while let Ok(cmd) = cmd_rx.try_recv()`. Offload PNG encoding to a worker thread after `map_async` finishes so 60 FPS UI never stalls.
  - **Headless CLI (`mmn mcp`):** Dedicated render loop calls `cmd_rx.blocking_recv()` (zero idle CPU).

---

## 18. VRM 1.0 (`MToon`, `SpringBone`, Humanoid) Interop

Verified against official [vrm-c/vrm-specification](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fvrm-c%2Fvrm-specification):

### 18.1 `VRMC_materials_mtoon` 1.0 → `MmnMaterial` IR
- **Packed Linear Mask Texture:** `shadingShiftTexture` = **R**, `outlineWidthMultiplyTexture` = **G**, `uvAnimationMaskTexture` = **B**.
- **Direct Shading Ramp ([VRMC\_materials\_mtoon-1.0](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fvrm-c%2Fvrm-specification%2Fblob%2Fmaster%2Fspecification%2FVRMC_materials_mtoon-1.0%2FREADME.md)):**
  - `shading = linearstep(-1.0 + shadingToonyFactor, 1.0 - shadingToonyFactor, dot(N, L) + shadingShiftFactor + texR * scale)`
  - `color = lerp(shadeColorTerm, baseColorTerm, shading) * lightColor + gi_equalized * litColor + rim`
- **GI Equalization:** `gi = lerp(rawGi(N), 0.5 * (rawGi(+Y) + rawGi(-Y)), giEqualizationFactor)`.
- **MatCap + Parametric Rim:** `worldViewX = normalize(vec3(V.z, 0.0, -V.x))`, `worldViewY = cross(V, worldViewX)`, `matcapUv = vec2(dot(worldViewX, N), dot(worldViewY, N)) * 0.495 + 0.5`; `parametricRim = pow(saturate(1.0 - dot(N, V) + rimLift), max(rimFresnelPower, 1e-5))`.
- **Render Queue Order:** `OPAQUE` → `MASK` → `BLEND (ZWrite on, +0..+9)` → `BLEND (ZWrite off, -9..0)`; outlines always front-face culled.

### 18.2 `VRMC_springBone` 1.0 Physics
- **Joint Params ([VRMC\_springBone-1.0](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fvrm-c%2Fvrm-specification%2Fblob%2Fmaster%2Fspecification%2FVRMC_springBone-1.0%2FREADME.md)):** `hitRadius`, `stiffness`, `gravityPower`, `gravityDir`, `dragForce`, optional `center` node, and one-way `sphere`/`capsule` colliders.
- **Recommended Solver:** Run the exact ~60-line Verlet tail solver (`inertia + stiffness + gravity` → length constrain → collider push-out → `fromToQuaternion`) *after* Humanoid → LookAt → Expressions → `VRMC_node_constraint` for 1:1 UniVRM parity with microsecond CPU cost.

### 18.3 Coordinate Conversion & Humanoid Bone Mapping (`.vmd` on VRM 1.0)
- **Z-Reflection (glTF 2.0 RH `+Z` front ↔ MMD LH `-Z` front):** Mirror `(x, y, z) → (x, y, -z)`, flip triangle winding `(i0, i1, i2) → (i0, i2, i1)`, and conjugate quaternions `(qx, qy, qz, qw) → (-qx, -qy, qz, qw)`. Compensate VRM **T-pose** vs. MMD **A-pose** rest delta on `leftUpperArm`/`rightUpperArm`.
- **Key Bone Map ([VRMC\_vrm-1.0/humanoid.md](https://www.google.com/search?q=https%3A%2F%2Fgithub.com%2Fvrm-c%2Fvrm-specification%2Fblob%2Fmaster%2Fspecification%2FVRMC_vrm-1.0%2Fhumanoid.md)):** `hips → センター`, `spine → 上半身`, `chest → 上半身2` (merge into `spine` if absent), `neck → 首`, `head → 頭`, `left/rightUpperLeg → 左/右足`, `LowerLeg → ひざ`, `Foot → 足首` (solve 2-bone IK from `足ＩＫ`), `Shoulder → 肩`, `UpperArm → 腕`, `LowerArm → ひじ`, `Hand → 手首`, plus all 15 fingers per hand.