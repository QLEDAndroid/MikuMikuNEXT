# Handoff — M3 → M4

- M3 complete on `milestone/m3`; gate report: `docs/gates/M3-report.md` (awaiting Headmaster `DONE:`).
- `mmn-physics`: Jolt Physics C++ FFI (`csrc/jolt_bridge.{h,cpp}`, `JPH_CROSS_PLATFORM_DETERMINISTIC`), RAII `JoltPhysicsWorld`, `PmxPhysicsRig` (Before/AfterPhysics, `DynamicBonePos`, `reset_to_pose`), `bake_physics_to_vmd`.
- `mmn-cli`: `mmn bake-physics --model <pmx> [--motion <vmd>] --out <baked.vmd> --frames <N> [--hz 120]`.
- `mmn-formats`: PMD `1.0` header (`0x3F800000`) fixed and regression-tested.
- CI: `.github/workflows/ci-windows.yml` uploads `mikumikunext.exe` + `mmn.exe` to rolling `m3-dev` pre-release.
- No local cargo (ADR-011): verify via `.\scripts\ci-gate.ps1`.
- M4 entry: Built-in Raycast WGSL pipeline + standalone Shader Packs (`pdaft-ft`/`pdmm-toon`/`pdx-f2nd`/`pjsk-sekai`) + `.emm`/`.emd`/`.fx` adapter + `.dds`/`.gif` + alpha sorting.
