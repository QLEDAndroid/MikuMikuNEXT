# Architectural Decision Records (Locked)

All decisions below were confirmed by the project owner before scaffolding. Do not override without explicit user approval.

| ID | Topic | Decision | Rationale |
| --- | --- | --- | --- |
| **ADR-001** | Product Name | **MikuMikuNEXT** (workspace `mikumikunext`, CLI `mmn`, native project `.mmnx`) | Clean, timeless product brand; avoids tying the public name to implementation language. |
| **ADR-002** | Platform Priority | **Windows-first** (`wgpu` DX12 primary, Vulkan fallback) | Matches legacy MMD ecosystem and Windows GPU drivers while keeping `wgpu` portable later. |
| **ADR-003** | Legacy File Formats | **Full legacy compatibility**: `.pmx` (2.0/2.1), `.pmd`, `.vmd`, `.vpd`, `.x`, `.pmm` (legacy project import), `.wav`/`.mp3`, plus native `.mmnx` | Preserves existing MMD projects and assets while providing a clean versioned native format. |
| **ADR-004** | Physics Engine | **Jolt Physics** (`vendor/joltphysics`) via Rust FFI (`joltc` C-API bridge) | Multithreaded, deterministic, production-grade rigid-body & constraint solver—vastly more stable than legacy Bullet 2.x. |
| **ADR-005** | Soft-Body / Cloth | **Planned in Milestone M6** (using Jolt `SoftBodyCreationSettings` / XPBD) | Enables realistic skirts, ribbons, and hair beyond standard PMX rigid-body chains. |
| **ADR-006** | Built-In Raycast | **Native `wgpu` (WGSL) deferred PBR + anime/NPR hybrid pipeline** WITH **Ray-MMD compatibility layer** | Imports `ray.conf`, `ray_advanced.conf`, `LightingController.pmx`, `FogController.pmx`, `SkyVisibilityController.pmx`, and `material_*.fx` parameter values without needing legacy MME/DX9. |
| **ADR-007** | Offline Video Export | **FFmpeg-backed exporter (`mmn-export`)** supporting MP4, WebM, PNG sequence, and audio muxing | Industry-standard, deterministic offline frame rendering independent of real-time FPS. |
| **ADR-008** | UI/UX Stack | **Pure Rust `wgpu` + `egui` (`egui_dock`)** + `unslop` design audit | Single lightweight binary, zero WebView RAM overhead, responsive 60+ FPS viewport, zero AI-slop aesthetics. |
| **ADR-009** | MCP & Automation | **Full MCP (`stdio` + Streamable HTTP) + Headless CLI (`mmn`)** | Enables Antigravity/Codex/external agents to inspect, pose, light, bake physics, render, and run visual regression tests. |
| **ADR-010** | Token Conservation | **RTK + Caveman skills + scoped cargo/file hygiene** | Keeps agent sessions fast and inexpensive across long multi-milestone builds. |
| **ADR-011** | Low-End Hardware & CI Offload | **GitHub Actions (`ci-windows.yml`)** for compilation/tests + **Lite runtime defaults** (8 GB RAM, integrated GPU 2–4 GB VRAM, 1024px shadows, half-res SSAO, 60 Hz live Jolt) | Keeps local disk free of multi-GB `target/` builds and ensures smooth editing on low-end PCs while reserving Ultra Raycast/120 Hz physics for offline export. |
| **ADR-012** | Pluggable Shader Packs & Material IR | Standalone open-source (MIT/Apache-2.0) WGSL **Shader Packs** (`shaders/<pack-id>/pack.toml` + `.wgsl`), canonical **`MmnMaterial` IR**, declarative `.emm`/`.emd`/`.fx` parameter extractors (no proprietary HLSL copied), and `.mmnmat` per-model overrides | Decouples look-dev (DIVA, Project SEKAI, Raycast) from core engine pipelines and keeps the repository 100% free of redistributed proprietary MME/DX9 HLSL code. |
