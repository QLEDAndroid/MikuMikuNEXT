# Milestone Gate Report — M2: Viewport & Basic Toon/PBR Renderer

- **Date**: 2026-12-16
- **Agent**: Antigravity
- **Commit / Branch**: `8b850de` / `milestone/m2`
- **CI Run**: [#49815168898](https://github.com/QLEDAndroid/MikuMikuNEXT/actions/runs/49815168898) (Windows x64)
- **Pre-Release**: `m2-dev` (`mikumikunext.exe`, `mmn.exe`)

## 1. Automated Gate Checks (`.\scripts\ci-gate.ps1`)
- [x] `cargo fmt --all -- --check` — PASS
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — PASS
- [x] `cargo test --workspace` — PASS (`92` passed, `0` failed: `20` `mmn-core`, `67` `mmn-formats`, `5` `mmn-render`)
- [x] `cargo build --release -p mikumikunext -p mmn-cli` + `gh release` upload to `m2-dev` — PASS

## 2. Milestone-Specific Exit Criteria (from `MILESTONES.md`)
- [x] Real-time GPU skinning + vertex morph compute pass (`skin_morph.wgsl` + `toon.wgsl` in `crates/mmn-render/`) — PASS (`wgpu` 24.0 DX12/Vulkan + `winit` 0.30 desktop viewport in `apps/mikumikunext/`)
- [x] Headless `mmn snapshot` produces deterministic PNGs (`crates/mmn-cli/src/main.rs` supports `.pmx` + `.pmd` + magic fallback; `headless_rigged_quad_renders_png_without_validation_errors` and `headless_pmd_model_renders_png_without_validation_errors` in `crates/mmn-render/src/lib.rs`) — PASS
- [x] Zero `wgpu` validation errors or memory leaks across 100 model load/unload cycles (`hundred_cycle_load_unload_has_no_validation_errors` + `edge_cases_empty_non64_zeroweight_missing_tex` in `crates/mmn-render/src/lib.rs`) — PASS

## 3. Quality & Audit Recheck
- [x] `bug-hunter` single-pass audit on `mmn-render`, `mmn-cli`, `apps/mikumikunext` — PASS:
  - Verified 16-byte WGSL uniform/storage alignment (`BaseVertex` 80B, `SkinnedVertex` 48B, `CameraUniform` 160B, `MaterialUniform` 80B).
  - Hardened zero-size resize/surface handling, `SurfaceError::Lost | Outdated` recovery, `caps.formats`/`alpha_modes` safe indexing, and `device.limits().max_texture_dimension_2d` texture caps.
  - Clamped material `index_offset`/`index_count` against `indices.len()` and removed non-test `expect()` in `render_to_image`.
- [x] `vendor/` directory remains unmodified in commits (`git diff` scoped to `crates/`, `apps/`, `.github/`, `docs/`, `MILESTONES.md`).

## 4. Sign-Off
- **Status**: `APPROVED (CI #49815168898 GREEN; awaiting Headmaster DONE:)`
- **Next Milestone**: `M3 — Jolt Physics Integration (mmn-physics)`
