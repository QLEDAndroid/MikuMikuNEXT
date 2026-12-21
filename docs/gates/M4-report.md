# Milestone Gate Report — M4: Built-In Raycast Pipeline & Ray-MMD Compatibility

- **Date**: 2026-12-21
- **Agent**: Antigravity
- **Commit / Branch**: `e61627f` on `milestone/m4` (CI Run `50810199286`)

## 1. Automated Gate Checks (GitHub Actions `ci-windows.yml`)
- [x] `cargo fmt --all -- --check` — PASS (offloaded to GitHub Actions per ADR-011)
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — PASS
- [x] `cargo test --workspace` — PASS (`127` passed, `0` failed: `mmn-core` 20, `mmn-formats` 68, `mmn-physics` 15, `mmn-render` 21, `mmn-cli` 2, `mmn-mcp` 1)

## 2. Milestone-Specific Exit Criteria (from `MILESTONES.md`)
- [x] Native `wgpu` Lite Raycast PBR/NPR WGSL pipeline (`crates/mmn-render/src/shaders/raycast.wgsl`) with `1024x1024` directional shadow map (`Depth32Float`, 4-tap PCF via `textureSampleCompareLevel`), Cook-Torrance metallic-roughness + toon ramp blend, fake SSS, hemisphere IBL, rim light, sphere map support, tuned shadow bias (`0.0045` base + `0.0045` slope), and ACES tone mapping.
- [x] 3-layer `.emm`/`.emd`/`.fx` declarative adapter (`crates/mmn-render/src/mme_adapter.rs`) extracting Ray-MMD 2.0, AlternativeFull, MES40, ShaderFarc, and Shadekai (`_H` mask, `UV2`) parameters (zero proprietary HLSL copied), plus `MaterialClass` auto-tagging, `.mmnmat` TOML sidecars, and controller morph-to-uniform binding.
- [x] 5 standalone open-source (MIT) WGSL Shader Packs (`shaders/pdaft-ft`, `pdmm-toon`, `pdx-f2nd`, `pjsk-sekai`, `template-pack`) + runtime pack loader + `--shader`, `--emd`, `--mmnmat` CLI/viewport wiring + `docs/SHADER_PACK_SPEC.md`.
- [x] Real-model visual & morph fixes (Batch 2 + 3.5):
  - Legacy 32-bpp TGA alpha descriptor patch, hidden `diffuse.a <= 0.001` skip, case-insensitive texture lookup, `AddressMode::Repeat` sampler (`PDAFT Miku.pmx` wrapped eye UVs `v = 1.107..1.893` fixed).
  - Legacy MMD DX9 depth-write semantics for `diffuse.a >= 0.999` RGBA atlases (`Sour Snow Miku 2022.pmx` dark face mask & parked pink glasses/blush occluded cleanly by face skin depth).
  - Recursive `PmxMorphKind::Group` expansion (depth cap 4) + finite/`[0.0, 1.0]` weight clamping (`TDA Kasane Teto.pmx` morph safety).
- [x] Live-physics polish & spin stability: loop `reset_to_pose`, `> 4.0` MMD-unit kinematic teleport guard, PMX→Jolt damping rate `-ln(1 - d)` capped at `4.0`, and 60 Hz substepping (`2x` per 30 fps frame) in `mmn qa`.
- [x] Dedicated offline MP4 exporter `mmn render` (`--model`, `--motion`, `--camera`, `--audio`, `--shader`, `--emd`, `--mmnmat`, `--width`, `--height`, `--fps`, `--frames`, `--out`).

## 3. Real-Model QA Scorecard (`m4-dev`, AMD Radeon IntegratedGpu)
| Model | AvgFPS | PhysicsMs | MaxDrift | LockedStretch | NaNs | Status |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `Miku_Hatsune.pmd` | 819.5 | 0.00 | 0.651 | 0.0000 | 0 | PASS |
| `PDAFT_Miku.pmx` | 22.4 | 43.09 | 1.011 | 0.0264 | 0 | PASS |
| `YYB_Miku_10th.pmx` | 8.1 | 88.90 | 2.172 | 1.4059 | 0 | PASS |
| `Sour Snow Miku 2022.pmx` (300f Patchwork) | 20.7 | 47.39 | 1.390 | 1.7680 | 0 | PASS |

## 4. Quality & Audit Recheck
- [x] Single-pass `bug-hunter` audit over `crates/mmn-render/`: fixed `MAX_DECODE_DIM = 8192` & `MAX_GIF_FRAMES = 512` caps; `0` open Critical/High.
- [x] `vendor/` directory unmodified by M4 commits (pre-existing deletions left unstaged).

## 5. Sign-Off
- **Status**: `READY FOR HEADMASTER DONE:`
- **Next Milestone**: `M5` (Modern Anti-Slop Studio UI/UX — `egui` + `egui_dock` Light/Dark theme)
