# MikuMikuNEXT — Product Requirements Document (PRD)

**Version:** 1.0 (Locked)  
**Product Name:** MikuMikuNEXT (CLI: `mmn`, Project format: `.mmnx`)  
**Platform Target:** Windows-first (DX12 primary, Vulkan fallback via `wgpu`)  
**Hardware Baseline (ADR-011):** Smooth daily editing on low-end Windows PCs (8 GB RAM, integrated GPU / 2–4 GB VRAM); full-quality Raycast & high-substep Jolt physics available for offline export.

## 1. Vision & Problem Statement
Original **MikuMikuDance (MMD 9.32)** remains beloved for its fast character-posing workflow and massive community ecosystem, but it is frozen on 32/64-bit DirectX 9, unstable Bullet 2.x physics, fragile MME `.fx` shader pipelines, and dated UI ergonomics.

**MikuMikuNEXT** rebuilds MMD from scratch in **Rust** to deliver:
1. **Drop-in Legacy Compatibility** with existing `.pmx`, `.pmd`, `.vmd`, `.vpd`, `.x`, `.pmm`, and Ray-MMD scenes.
2. **Production-Grade Deterministic Physics** via **Jolt Physics** (plus soft-body/cloth simulation in M6).
3. **Built-In Raycast Rendering** (`wgpu` / WGSL) with a native compatibility importer for `ray-mmd-reforge` settings and controllers.
4. **Modern, Calm, Anti-Slop Studio UI** (`egui` + `egui_dock`) with Light & Dark themes, soft depth, crisp typography, and beginner-friendly MMD speed.
5. **First-Class AI & Automation Support** via a native **MCP server** (`stdio` + Streamable HTTP) and **headless CLI (`mmn`)**.

## 2. Target Users
- **MMD Animators & Video Creators:** Want their existing `.pmx` models, `.vmd` dances, `.pmm` projects, and Ray-MMD looks to open cleanly without DX9 crashes or hair/skirt physics explosions.
- **3D Hobbyists on Mid/Low-End Windows PCs:** Need a lightweight single binary that stays responsive at 60 FPS in Lite viewport mode while exporting cinematic 1080p/4K Raycast videos offline via FFmpeg.
- **Technical Artists & AI-Assisted Creators:** Use MCP tools and the `mmn` CLI for batch rendering, automated physics baking, camera scripting, and visual regression workflows.

## 3. Core Functional Requirements

| Area | Requirement | Milestone |
| --- | --- | --- |
| **Legacy Formats** | Read/write `.pmx` (2.0/2.1), `.pmd`, `.vmd`, `.vpd`; read `.x` and `.pmm` (flat binary); native versioned `.mmnx` project save/load. | M1 |
| **Rigging & Animation** | Deform-layer-accurate FK, CCD/FABRIK IK, Bone Append/Grant, Vertex/Bone/UV/Material/Group Morphs, and VMD Bezier interpolation curves. | M1 |
| **Viewport & Rendering** | Real-time `wgpu` GPU skinning + morph compute pass, toon ramps, sphere maps, edge outlines, and headless `mmn snapshot` PNG output. | M2 |
| **Physics Engine** | Deterministic Jolt Physics (`vendor/joltphysics`) rigid bodies, collision groups, 6-DOF spring joints, zero-NaN stability, and bake-to-VMD. | M3 |
| **Built-In Raycast** | Native WGSL deferred PBR + anime/NPR hybrid pipeline (cascaded shadows, SSAO, IBL skybox, volumetric fog, SSS, bloom, ACES/Ray-MMD tone mapping) + `ray.conf` / controller `.pmx` / `material_*.fx` importer. | M4 |
| **Studio UI/UX** | Pure-Rust `egui_dock` workspace (Viewport ≥65%, Outliner, Bone/Morph panel, Dope Sheet, Bezier Curve Editor, Raycast/Physics Inspector, Undo/Redo, Light & Dark themes). | M5 |
| **Cloth & Offline Export** | Jolt soft-body/cloth simulation for skirts/hair + FFmpeg offline exporter (MP4/H.264, WebM/VP9, PNG sequence + WAV/MP3 audio muxing). | M6 |
| **MCP & Headless CLI** | Full MCP server (`stdio` + Streamable HTTP) + `mmn` CLI harness exposing `scene_inspect`, `model_load`, `motion_load`, `bone_pose_set`, `morph_set`, `raycast_preset_apply`, `physics_bake`, `viewport_snapshot`, `render_export`. | M7 |

## 4. Non-Functional Requirements & Guardrails
- **Performance (Low-End Baseline):** Default **Lite Raycast preset** (1024px shadows, half-res SSAO, SSR off, optional 1024px texture cap) and **60 Hz live Jolt physics** (120/240 Hz reserved for offline bake).
- **Determinism:** Identical scene + seed + timestep produces bit-identical physics and reproducible headless renders.
- **Security & Robustness:** Zero parser panics or unbounded allocations on malformed binary files (verified by `bug-hunter` and fuzz corpus).
- **Visual Craft (`unslop`):** Clean Light & Dark studio surfaces with soft depth, zero heavy GPU blur, zero neon/purple AI-slop, WCAG AA/AAA text contrast.
- **CI-First Build Workflow:** Full Rust/Jolt compilation and milestone gates run on GitHub Actions (`.github/workflows/ci-windows.yml`).

## 5. Success Criteria (v1.0 Release)
- Legacy `.pmx` + `.vmd` + `.pmm` + Ray-MMD projects load and render cleanly without manual shader rewriting.
- High-velocity dance simulations complete 300+ frames with zero NaN transforms and bake cleanly back to `.vmd`.
- Offline 60 FPS 1080p MP4 export matches audio sync (`ffprobe` drift = 0 frames).
- Antigravity and Codex can load a scene, pose bones, apply a Raycast preset, bake physics, and capture a viewport PNG end-to-end via MCP.
