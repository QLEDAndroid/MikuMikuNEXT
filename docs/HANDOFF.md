# Handoff — M4 → M5

- M4 complete on `milestone/m4`; gate report: `docs/gates/M4-report.md` (awaiting Headmaster `DONE:`).
- `mmn-render`: Lite Raycast WGSL (`raycast.wgsl`, `1024x1024` shadow map, PBR/NPR, SSS, rim, hemisphere IBL, ACES), `mme_adapter.rs` (`.emm`/`.emd`/`.fx`, `.mmnmat` TOML, `MaterialClass`, controller morphs), `Repeat` sampler + 32-bpp TGA alpha fix + DDS/GIF decode caps.
- `shaders/`: 5 standalone MIT WGSL packs (`pdaft-ft`, `pdmm-toon`, `pdx-f2nd`, `pjsk-sekai`, `template-pack`) + `docs/SHADER_PACK_SPEC.md`.
- CLI/App: `--shader toon|raycast|<pack-id>|<dir>`, `--emd`, `--mmnmat` on `mikumikunext` / `mmn snapshot` / `mmn qa`; `mmn shader check`.
- Live-physics polish: loop `reset_to_pose`, `> 4.0` MMD-unit kinematic teleport guard, PMX→Jolt `-ln(1 - d)` damping conversion.
- CI: `.github/workflows/ci-windows.yml` uploads `mikumikunext.exe` + `mmn.exe` to rolling `m4-dev` pre-release (no local `cargo`, ADR-011).
- M5 entry: `egui` + `egui_dock` Light/Dark Studio UI (`docs/UI_DESIGN_SYSTEM.md` + `unslop` redline audit) + Undo/Redo stack.
