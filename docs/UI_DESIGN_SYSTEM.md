# MikuMikuNEXT UI Design System (Light + Dark, Soft Depth, Anti-Slop)

Every UI PR in `crates/mmn-ui/` is audited against this spec and `.agents/skills/unslop/SKILL.md`.

## 1. Visual Philosophy
- **Clean Light + Dark Studio UI** inspired by iOS 27's calm surface layering and crisp typography, paired with Blender/Cascadeur animation ergonomics—**with zero heavy GPU backdrop blur** so low-end Windows GPUs (ADR-011) stay fast and readable.
- **Strictly Forbidden (AI Slop):**
  - Purple/neon gradient backgrounds, glowing borders, or noisy glassmorphism blurs over busy 3D viewports.
  - Emoji icons in toolbars, tabs, or inspector headers (use one consistent 16px 1.5px-stroke monochrome icon set).
  - Uppercase wide-tracked labels (`INSPECTOR`, `TIMELINE`) — always use clean sentence case (`Inspector`, `Timeline`).
  - Exclamation marks, hype copy, or uneven spacing off the 4px grid.

## 2. Surface & Text Tokens

### Dark Studio Theme (Default for LookDev / Raycast)
- `bg_canvas_frame`: `#14161A`
- `bg_panel`: `#1B1E24`
- `bg_surface_elevated`: `#232730`
- `bg_control`: `#2A2F3A`
- `border_hairline`: `rgba(255, 255, 255, 0.08)` (`#2E333E` opaque fallback)
- `text_primary`: `#ECEFF4`
- `text_secondary`: `#A6B0C2`
- `text_muted`: `#747F94`
- `accent_primary`: `#39C5BB`
- `accent_keyframe`: `#E12885`

### Light Studio Theme (Clean Daylight Mode)
- `bg_canvas_frame`: `#E9EDF2`
- `bg_panel`: `#F4F6F9`
- `bg_surface_elevated`: `#FFFFFF`
- `bg_control`: `#E6EBF1`
- `border_hairline`: `rgba(15, 23, 42, 0.10)` (`#D6DCE5` opaque fallback)
- `text_primary`: `#141820`
- `text_secondary`: `#4B5565`
- `text_muted`: `#768296`
- `accent_primary`: `#1F8F88` (darkened Miku teal for ≥4.5:1 contrast on white)
- `accent_keyframe`: `#C81E74`

## 3. Layout, Depth & Spacing
- **4px spacing grid** (`4, 8, 12, 16, 24` px).
- **Soft depth without heavy blur:** Use clean 1-step surface elevation + 1px hairlines (and a subtle 4px neutral drop shadow ONLY on floating viewport popovers/toolbars).
- **Nested corner radii:** Panels `12px`, floating viewport toolbars `10px`, controls/buttons `6px`, keycaps `4px`.
- **Viewport dominance:** 3D viewport occupies `≥65%` of the window across all presets (`Animate`, `LookDev / Raycast`, `Physics`, `Export`).
- **Typography:** Weights `400` and `500` only (`600` max for rare emphasis); tabular monospace digits (`0.000`) on all bone/camera/timeline numeric scrubbers; full Japanese (CJK) font support for legacy `.pmx`/`.vmd` names.
