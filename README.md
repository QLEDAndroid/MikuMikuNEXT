# MikuMikuNEXT

A modern, lightweight, Windows-first rebuild of **MikuMikuDance** in **Rust**, featuring:

- **Jolt Physics (`vendor/joltphysics`)** via Rust FFI for deterministic, multithreaded rigid-body + 6-DOF spring joint simulation (and soft-body/cloth in Milestone M6).
- **Built-in Raycast (`wgpu` / WGSL)** deferred PBR + anime/NPR hybrid renderer with a compatibility layer for `ray-mmd-reforge` (`ray.conf`, `ray_advanced.conf`, `LightingController.pmx`, `FogController.pmx`, and `material_*.fx` parameter values).
- **Legacy MMD Compatibility**: `.pmx` (2.0/2.1), `.pmd`, `.vmd`, `.vpd`, `.x`, `.pmm` project import, `.wav`/`.mp3` audio, plus a clean native `.mmnx` project format.
- **Modern Anti-Slop UI/UX**: Pure Rust `wgpu` + `egui` (`egui_dock`) with Blender/Cascadeur ergonomics and MMD's fast pose/morph/keyframe speed—audited with `unslop`.
- **Offline Video Export**: FFmpeg pipeline for MP4, WebM, and PNG sequences with audio muxing.
- **Full MCP + Headless CLI (`mmn`)**: Model Context Protocol server (`stdio` + Streamable HTTP) and `CLI-Anything`-style headless automation for batch rendering, physics baking, and visual regression testing.
- **Token-Saver First**: Pre-configured with **RTK (Rust Token Killer)** + **Caveman** terse-output skills + strict verification gates so Antigravity and Codex never burn tokens or skip checks.

## Quick Start (Windows PowerShell)

```powershell
# 1. Verify toolchain & install optional token-saver CLIs (RTK + Caveman)
.\scripts\setup-windows.ps1

# 2. Verify the workspace compiles and passes M0 gate
.\scripts\verify-gate.ps1 -Milestone M0

# 3. Run headless CLI or desktop shell stub
cargo run -p mmn-cli -- --help
cargo run -p mikumikunext
```

## Key Project Files

| File | Purpose |
| --- | --- |
| `AGENTS.md` / `CLAUDE.md` | Master rules for Antigravity and Codex (token discipline, verification gates, anti-slop) |
| `ARCHITECTURE.md` | Crate dependency graph, Jolt FFI, Raycast WGSL pipeline, MCP & CLI design |
| `MILESTONES.md` | Phased M0–M7 roadmap with mandatory **Check & Recheck** gates |
| `DECISIONS.md` | Locked ADRs (ADR-001 to ADR-010) from project kickoff |
| `TOKEN_BUDGET.md` | Token-saving rules, RTK + Caveman usage, and context hygiene |
| `docs/RAY_MMD_COMPAT_MAP.md` | Mapping from `ray-mmd-reforge` files to native WGSL uniforms |
| `docs/UI_DESIGN_SYSTEM.md` | Anti-slop UI specification for `mmn-ui` |
| `vendor/MANIFEST.md` | Inventory of all 8 bundled reference/skill repositories |
