# MikuMikuNEXT Brand Guidelines

## 1. Unslop Direction (5 Lines)
- **Product:** A lightweight, deterministic 3D character animation studio for MMD creators on Windows.
- **Character:** `crisp, kinetic, welcoming`
- **World:** Modern 3D animation studios (Blender/Cinema 4D craft) meeting Vocaloid stage motion and calm iOS-inspired tactile surfaces.
- **Moments:** The live Raycast 3D viewport, keyframe curves, and the sculpted Play-Triad emblem carry the color; surrounding UI chrome stays calm and neutral.
- **Signature:** The faceted **magenta keyframe diamond** (`#E12885`) paired with **Miku teal** (`#39C5BB`) active playhead/selection indicators.

## 2. Primary Emblem — Play-Triad Ribbon (Semi-Flat 2.5D)
- **Master Assets:**
  - `assets/branding/logo-master.png` — Transparent RGBA (1024×1024) for splash screens, docs, and overlays.
  - `assets/branding/icons/mikumikunext.ico` — Multi-resolution Windows executable & taskbar icon (`16, 24, 32, 48, 64, 128, 256`).
  - `assets/branding/icons/icon-*.png` — Pre-rendered raster sizes (`16` to `512` px).
- **Meaning:** The continuous interlocking Miku-teal and silver-white ribbon represents fluid 3D character motion and playback; the centered faceted magenta octahedron represents keyframe precision.
- **Rules:**
  - Keep at least `12%` clearspace around the emblem.
  - Never add drop-shadow neon glows, rainbow gradients, or distorted aspect ratios.
  - On tiny monochrome UI spots (`≤16px`), use a crisp solid single-color silhouette of the triangular loop + diamond.

## 3. Wordmark & Typography
- **Product Name:** Always written **`MikuMikuNEXT`** (capital `M`, `M`, and `NEXT`) in titles/headers; CLI command is `mmn`; file extension is `.mmnx`.
- **Primary UI Font:** `Inter` / `Segoe UI Variable` (with `Noto Sans JP` fallback for Japanese `.pmx`/`.vmd` bone & morph names).
- **Numeric / Code Font:** `JetBrains Mono` (strictly `tabular-nums` for frame counters, bone XYZ/quaternion values, and FPS/Hz readouts).

## 4. Brand Color Palette
| Role | Hex | Usage |
| --- | --- | --- |
| **Miku Teal (Primary Accent)** | `#39C5BB` | Active selection, playhead, primary focus ring, emblem ribbon. |
| **Miku Teal Dark (Light-Mode Text/Ink)** | `#1F8F88` | High-contrast teal ink on Light Mode surfaces (WCAG AA+). |
| **Keyframe Magenta (Secondary Accent)** | `#E12885` | Keyframe diamonds, recording indicator, emblem core. |
| **Physics Cobalt (Semantic)** | `#4C8BF5` | Rigid-body/joint/cloth wireframe overlays. |
| **Warning Amber (Semantic)** | `#D99B26` | Unbaked physics warnings, missing texture alerts. |
| **Danger Red (Semantic)** | `#DC4C4C` | Destructive actions, validation errors. |
