# Handoff — M1 → M2

- M1 complete on `milestone/m1`; gate report: `docs/gates/M1-report.md`. Not merged to `main` (awaiting Headmaster `DONE:`).
- `mmn-core`: `Skeleton` FK + Bone Append/Grant, CCD + FABRIK IK, morph evaluation, Bezier, `.mmnx` scene.
- `mmn-formats`: PMX/PMD/VMD/VPD/X/PMM readers (writers for PMD/VMD/VPD), `SafeReader` + `Limits`, adversarial corpus harness.
- Parser rule: size preallocation via `SafeReader::bounded_capacity`; never `with_capacity(untrusted)`.
- IK limits are not applied by FABRIK; CCD applies per-link Euler limits.
- No local cargo (ADR-011): verify with `.\scripts\ci-gate.ps1`.
- M2 entry: `crates/mmn-render` + `apps/mikumikunext` (wgpu viewport, GPU skinning from `SkeletonState::skin_matrices`).
- Check `MILESTONES.md` M2 gate before starting; run `verify-gate.ps1 -Milestone M1` evidence first.
