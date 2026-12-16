# MikuMikuNEXT Architecture Blueprint

## 1. Crate Dependency Graph

```text
apps/mikumikunext (winit + wgpu + egui_dock + embedded MCP)
  ├── mmn-ui        (egui panels, timeline/dope sheet, curve editor, gizmos, inspector)
  ├── mmn-render    (wgpu DX12/Vulkan deferred PBR+NPR Raycast pipeline + ray_compat)
  ├── mmn-physics   (PhysicsWorld trait + Jolt FFI backend + PMX rigid/joint mapper + M6 cloth)
  ├── mmn-export    (headless frame readback + FFmpeg pipe for MP4/WebM/PNG + audio mux)
  ├── mmn-mcp       (MCP JSON-RPC server: stdio + Streamable HTTP)
  └── mmn-core      (Scene, Skeleton/IK, Morphs, Timeline/Bezier, CoordinateSystem, .mmnx)
        └── mmn-formats (PMX/PMD/VMD/VPD/X/PMM/WAV/MP3 parsers & writers)

crates/mmn-cli (headless `mmn` binary — CLI-Anything pattern)
  ├── mmn-core
  ├── mmn-formats
  ├── mmn-physics
  ├── mmn-render    (headless wgpu adapter for offscreen render & snapshot diffing)
  ├── mmn-export
  └── mmn-mcp
```

## 2. Coordinate System Contract (`mmn-core`)
- **MMD native**: Left-handed Y-up (`+X` right, `+Y` up, `+Z` into screen), units ≈ `1 MMD unit = 0.08 meters` (configurable scale factor `MMD_TO_METERS = 0.08`).
- **Jolt Physics**: Right-handed Y-up, SI meters (`1.0 = 1 meter`).
- **Rule**: All coordinate/unit conversions live in ONE module (`mmn-core::coords`) with round-trip unit tests. Never scatter ad-hoc `-z` flips across crates.

## 3. Physics Engine (`mmn-physics` + `vendor/joltphysics`)
- **Abstraction**: `PhysicsBackend` trait (`step`, `sync_kinematic_bones`, `read_dynamic_bones`, `reset`, `bake_range`).
- **Backend**: `JoltBackend` compiled via `cc`/`cmake` C-API bridge against `vendor/joltphysics` (deterministic fixed timestep: 60 Hz / 120 Hz / 240 Hz substeps).
- **PMX Mapping**:
  - RigidBody mode `0` (Follow Bone) -> Jolt `EMotionType::Kinematic`
  - RigidBody mode `1` (Physics) -> Jolt `EMotionType::Dynamic`
  - RigidBody mode `2` (Physics + Bone Position Alignment) -> Jolt `Dynamic` with post-step bone-position blend
  - Collision groups (`0..15`) + non-collision mask (`u16`) -> Jolt `ObjectLayerPairFilter` + `GroupFilterTable`
  - PMX 6-DOF Spring Joint -> Jolt `SixDOFConstraintSettings` with linear/angular limits + spring stiffness/damping
- **Soft-Body / Cloth (Milestone M6)**: Jolt `SoftBodySharedSettings` + `SoftBodyCreationSettings` driven by pinned bone vertices and capsule colliders derived from character limbs.

## 4. Built-In Raycast & Compatibility (`mmn-render` + `vendor/ray-mmd-reforge`)
- **Render Graph (`wgpu` / WGSL)**:
  1. Shadow Map Pass (Cascaded Directional + Spot/Point shadow atlas)
  2. G-Buffer Pass (Albedo/BaseColor, Normal/Roughness, Specular/Metalness, Subsurface/MaterialID, Velocity)
  3. SSAO / Contact Shadow Pass
  4. Deferred Lighting Pass (PBR BRDF + Anime/NPR Toon ramp hybrid + IBL environment cubemap)
  5. Volumetric Fog & Light Scattering Pass
  6. Forward Transparent / Outline / Edge Pass (MMD toon edge thickness preserved)
  7. Post-Processing Pass (Bloom, Auto-Exposure, Color Grading, ACES/Filmic/Ray-MMD Tone Mapping, FXAA/TAA)
- **Ray-MMD Compatibility Layer (`mmn-render::ray_compat`)**:
  - Parses `ray.conf` / `ray_advanced.conf` quality & feature toggles.
  - Maps `LightingController.pmx`, `FogController.pmx`, `SkyVisibilityController.pmx`, `DirectionalLight.pmx`, `PointLight.pmx`, `DiskLight.pmx` morph weights directly to WGSL uniform buffers.
  - Parses `material_*.fx` `#define` blocks (albedo, smoothness, metalness, SSS, emissive, normal map paths) into native `PbrMaterial` structs—no DX9/HLSL runtime required.
  - Full mapping table in `docs/RAY_MMD_COMPAT_MAP.md`.

## 5. Modern Anti-Slop UI (`mmn-ui`)
- Pure Rust `egui` + `egui_dock` docked directly over a native `wgpu` viewport texture.
- **Layout**: Viewport-first (≥65% screen area), left Scene Outliner & Model/Bone/Morph browser, right Inspector (Transform, Material/Raycast, Physics), bottom Timeline (Dope Sheet + Bezier Interpolation Curve Editor).
- **Design Discipline**: Enforced via `docs/UI_DESIGN_SYSTEM.md` and `.agents/skills/unslop/SKILL.md`.

## 6. MCP Server & Headless CLI (`mmn-mcp`, `mmn-cli`)
- **MCP Tools**: `scene_inspect`, `model_load`, `motion_load`, `bone_pose_set`, `morph_set`, `keyframe_insert`, `raycast_preset_apply`, `physics_bake`, `viewport_snapshot`, `render_export`.
- **Transports**: `stdio` (default for Antigravity/Codex) and Streamable HTTP (`--transport http --port 7788`).
- **Headless CLI (`mmn`)**: Follows `CLI-Anything` JSON-output + deterministic exit-code conventions for batch rendering and CI visual diffs.
