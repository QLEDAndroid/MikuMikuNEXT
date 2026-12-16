# MikuMikuNEXT Milestones & Check-and-Recheck Gates

**Strict Rule**: Do NOT start Milestone `M(n+1)` until **every** gate item in `Mn` passes `.\scripts\verify-gate.ps1 -Milestone Mn` and is recorded using `docs/CHECKLIST_TEMPLATE.md`.

---

## Milestone M0 — Workspace Skeleton & Toolchain Verification (Starter State)
- **Goal**: Clean compiling Rust workspace, Windows toolchain check, RTK/Caveman token-saver setup, all 8 vendor repos indexed.
- **Check & Recheck Gate**:
  - [ ] `cargo check --workspace` passes with 0 errors and 0 warnings.
  - [ ] `cargo test --workspace` passes all starter unit tests (`mmn-core` coordinate round-trip, `mmn-formats` header detection, `mmn-mcp` tool schema).
  - [ ] `mmn --help` runs cleanly.

## Milestone M1 — Core Scene, Formats & Legacy MMD Importer (`mmn-core`, `mmn-formats`)
- **Goal**: Parse and validate `.pmx` (2.0/2.1), `.pmd`, `.vmd`, `.vpd`, `.x`, and `.pmm` (legacy MMD project), plus `.mmnx` native project save/load.
- **Check & Recheck Gate**:
  - [x] Golden fixture tests pass for PMX, PMD, VMD, VPD, X, and PMM (Shift-JIS / UTF-8 / UTF-16LE encoding handled cleanly).
  - [x] FK + CCD/FABRIK IK solver + Bone Append/Grant + Morph (Vertex, Bone, UV, Material, Group) unit tests pass against reference poses.
  - [x] Bezier interpolation curve evaluation matches MMD VMD byte curves within `1e-4`.
  - [x] `bug-hunter` scan on `mmn-formats` reports 0 high/critical parser panics or OOM bounds issues on fuzz/malformed inputs.

## Milestone M2 — Viewport & Basic Toon/PBR Renderer (`mmn-render`, `apps/mikumikunext`)
- **Goal**: Windows DX12/Vulkan `wgpu` viewport rendering skinned PMX models with textures, toon ramps, sphere maps, edge outlines, and 60 FPS camera navigation.
- **Check & Recheck Gate**:
  - [x] Real-time GPU skinning + vertex morph compute pass runs at ≥60 FPS on mid-range Windows GPU.
  - [x] Headless `mmn snapshot` produces deterministic PNGs for golden camera angles.
  - [x] Zero `wgpu` validation errors or memory leaks across 100 model load/unload cycles.

## Milestone M3 — Jolt Physics Integration (`mmn-physics`)
- **Goal**: Deterministic Jolt Physics FFI backend replacing MMD's Bullet 2.x, supporting all PMX rigid body modes, collision groups, 6-DOF spring joints, and bake-to-VMD.
- **Check & Recheck Gate**:
  - [ ] C-API bridge compiles cleanly on Windows MSVC against `vendor/joltphysics`.
  - [ ] Determinism test: two identical 300-frame simulations produce bit-identical bone transforms.
  - [ ] Stability test: high-velocity dance motion (hair/skirt chains) produces zero NaN transforms and zero joint explosion.
  - [ ] `mmn physics bake` writes a valid `.vmd` playable in both MikuMikuNEXT and legacy MMD.

## Milestone M4 — Built-In Raycast Pipeline & Ray-MMD Compatibility (`mmn-render`)
- **Goal**: Full deferred PBR + anime/NPR Raycast pipeline in WGSL + compatibility importer for `ray.conf`, `ray_advanced.conf`, `LightingController.pmx`, `FogController.pmx`, and `material_*.fx`.
- **Check & Recheck Gate**:
  - [ ] Cascaded shadows, SSAO, IBL skybox, volumetric fog, SSS, bloom, and ACES/Ray-MMD tone mapping verified via headless visual regression PNGs.
  - [ ] Legacy Ray-MMD scene import automatically binds controller morphs and `material_*.fx` parameters without manual reconfiguration.
  - [ ] Frame time stays under 16.6 ms (60 FPS) at 1080p on target Windows GPU with standard Raycast preset.

## Milestone M5 — Modern Anti-Slop Studio UI/UX (`mmn-ui`)
- **Goal**: Complete `egui_dock` animation workspace: Viewport gizmos (translate/rotate), Scene Outliner, Bone/Morph panel, Dope Sheet, Bezier Curve Editor, Raycast Material/Light Inspector, and Undo/Redo stack.
- **Check & Recheck Gate**:
  - [ ] Full `unslop` redline audit passes (`docs/UI_DESIGN_SYSTEM.md` compliance, zero rainbow gradients/clutter, crisp hierarchy).
  - [ ] Every action supports Undo/Redo (`Ctrl+Z` / `Ctrl+Y`) and keyboard shortcuts.
  - [ ] Idle RAM footprint and UI frame overhead stay lightweight (<2 ms/frame UI pass).

## Milestone M6 — Soft-Body / Cloth Simulation & Offline Video Export (`mmn-physics`, `mmn-export`)
- **Goal**: Jolt soft-body/cloth simulation for skirts, ribbons, and hair + FFmpeg offline exporter (MP4, WebM, PNG sequence + WAV/MP3 audio muxing).
- **Check & Recheck Gate**:
  - [ ] Cloth mesh pinned to character skeleton simulates smoothly with limb capsule collision and bakes cleanly.
  - [ ] Offline 60 FPS 1080p MP4 export with audio sync passes frame-count and A/V drift checks (`ffprobe`).

## Milestone M7 — Full MCP Server, Headless CLI & Release Hardening (`mmn-mcp`, `mmn-cli`)
- **Goal**: Production MCP server (`stdio` + Streamable HTTP) and `mmn` headless CLI harness with end-to-end agent automation tests.
- **Check & Recheck Gate**:
  - [ ] All MCP tools (`scene_inspect`, `model_load`, `motion_load`, `bone_pose_set`, `morph_set`, `raycast_preset_apply`, `physics_bake`, `viewport_snapshot`, `render_export`) pass integration tests over both `stdio` and HTTP.
  - [ ] Final `bug-hunter` adversarial audit across the full workspace reports 0 critical/high defects.
  - [ ] Windows release build (`cargo build --release`) packages cleanly with zero missing DLLs.
