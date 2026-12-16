# Handoff — M2 → M3

- M2 complete on `milestone/m2`; gate report: `docs/gates/M2-report.md` (awaiting Headmaster `DONE:`).
- `mmn-render`: `wgpu` 24.0 (`DX12 | VULKAN` + software fallback), `OrbitCamera`, `RenderScene` (`PmxModel` + `SkeletonState`), `skin_morph.wgsl` compute pass (BDEF1/2/4, SDEF fallback, vertex morphs), `toon.wgsl` (toon ramp, diffuse, sphere map, edge pass), PNG readback.
- `apps/mikumikunext`: `winit` 0.30 desktop viewport (`#14161A` clear, `--model`, RMB orbit, MMB/Shift+RMB pan, scroll zoom, `R` reset).
- `mmn-cli`: `mmn snapshot --model <path> --out <png> --width 512 --height 512`.
- CI: `.github/workflows/ci-windows.yml` uploads `mikumikunext.exe` + `mmn.exe` to rolling `m2-dev` GitHub Pre-Release.
- No local cargo (ADR-011): verify via `.\scripts\ci-gate.ps1`.
- M3 entry: `crates/mmn-physics` — Jolt Physics FFI (`vendor/joltphysics` `joltc` bridge), PMX rigid-body/joint mapper, bake-to-VMD.
