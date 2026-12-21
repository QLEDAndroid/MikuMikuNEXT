# Milestone Gate Report — M4: Built-In Raycast Pipeline & Ray-MMD Compatibility

- **Date**: 2026-12-21
- **Agent**: Antigravity
- **Commit / Branch**: `milestone/m4`

## 1. Automated Gate Checks (GitHub Actions `ci-windows.yml`)
- [x] `cargo fmt --all -- --check` — PASS (offloaded to GitHub Actions per ADR-011)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — PASS
- [x] `cargo test --workspace` — PASS (verified in CI run for M4 Batch 3)

## 2. Milestone-Specific Exit Criteria (from `MILESTONES.md`)
- [x] Native `wgpu` Lite Raycast PBR/NPR WGSL pipeline (`crates/mmn-render/src/shaders/raycast.wgsl`) with `1024x1024` directional shadow map (`Depth32Float`, 4-tap PCF via `textureSampleCompareLevel`), Cook-Torrance metallic-roughness + toon ramp blend, fake SSS, hemisphere IBL, rim light, sphere map support, and ACES tone mapping.
- [x] 3-layer `.emm`/`.emd`/`.fx` declarative adapter (`crates/mmn-render/src/mme_adapter.rs`) extracting Ray-MMD 2.0, AlternativeFull, MES40, ShaderFarc, and Shadekai (`_H` mask, `UV2`) parameters (zero proprietary HLSL copied), plus `MaterialClass` auto-tagging, `.mmnmat` TOML sidecars, and controller morph-to-uniform binding.
- [x] 5 standalone open-source (MIT) WGSL Shader Packs (`shaders/pdaft-ft`, `pdmm-toon`, `pdx-f2nd`, `pjsk-sekai`, `template-pack`) + runtime pack loader + `--shader`, `--emd`, `--mmnmat` CLI/viewport wiring + `docs/SHADER_PACK_SPEC.md`.
- [x] Real-model visual fixes: legacy 32-bpp TGA alpha descriptor patch, hidden `diffuse.a <= 0.001` skip, case-insensitive texture lookup, and `AddressMode::Repeat` sampler fix for wrapped MMD UVs (`PDAFT Miku` eyes render cleanly with vivid blue irises).
- [x] Live-physics polish fixes: loop reset (`frame < prev_frame`), kinematic jump-cut teleport (`> 4.0` MMD units), and PMX→Jolt continuous damping conversion (`-ln(1 - d)`).

## 3. Quality & Audit Recheck
- [x] Single-pass `bug-hunter` audit run over `crates/mmn-render/`:
  - **Medium (fixed)**: Added `MAX_DECODE_DIM = 8192` and `MAX_GIF_FRAMES = 512` allocation caps in `texture.rs` (`decode_dds` / `decode_gif`).
  - **Verified clean**: Zero `.unwrap()` calls in `mme_adapter.rs` and `shader_pack.rs`; uniform structs `CameraUniform` (160 B), `RaycastUniform` (112 B), and `MaterialUniform` (80 B) are 16-byte aligned; dedicated `shadow_pass_bg` eliminates `wgpu` read/write hazard on shadow map.
  - **Open Critical/High**: `0`.
- [x] `vendor/` directory remains unmodified by M4 commits (pre-existing deletions left unstaged).

## 4. Sign-Off
- **Status**: `READY FOR HEADMASTER REVIEW`
- **Next Milestone**: `M5` (Modern Anti-Slop Studio UI/UX — `egui` + `egui_dock` Light/Dark theme)
