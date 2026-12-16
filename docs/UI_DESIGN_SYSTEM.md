# MikuMikuNEXT UI Design System (Anti-Slop Specification)

Every UI PR in `crates/mmn-ui/` is audited against this document and `.agents/skills/unslop/SKILL.md`.

## 1. Visual Direction
- **North Star**: Blender 4.x + Cascadeur precision with MMD's fast bone/morph/frame workflow.
- **Strictly Forbidden (AI Slop)**:
  - Purple/neon gradient backgrounds, glowing borders, glassmorphism blur cards.
  - Emoji icons inside toolbars, tabs, or inspector headers (use crisp monochrome vector/SDF icons).
  - Decorative marketing banners, empty filler stats, or giant rounded pill buttons.
  - Inconsistent padding or cramped 1px text collisions.

## 2. Color Tokens (Neutral Studio Dark — Default)
- `bg_viewport_frame`: `#141518`
- `bg_panel`: `#1C1E22`
- `bg_surface_elevated`: `#25282E`
- `border_subtle`: `#2E323B`
- `text_primary`: `#E6E8EC` (WCAG AAA on `#1C1E22`)
- `text_muted`: `#949BA8`
- `accent_primary`: `#39C5BB` (restrained Miku teal — used ONLY for active selection, playhead, and primary focus ring)
- `accent_keyframe`: `#E5A93B` (keyframe diamond)
- `accent_physics`: `#6EA8FE` (physics rigid-body/joint overlay)
- `accent_danger`: `#E05A5A`

## 3. Layout & Density
- **4px spacing grid** (`4`, `8`, `12`, `16` px).
- **Viewport dominance**: 3D viewport occupies ≥65% of the default window.
- **Dockable workspaces (`egui_dock`)**: `Animate` (default), `LookDev / Raycast`, `Physics`, `Export`.
- **Numeric controls**: Scrubbable drag-values with monospace tabular digits (`0.000`) and direct keyboard entry.
