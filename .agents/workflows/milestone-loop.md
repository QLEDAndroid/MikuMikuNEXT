# Antigravity + Codex Milestone Execution Loop

For each Milestone `M1..M7`:
1. **Load Context (Low-Token)**: Read `AGENTS.md`, `DECISIONS.md`, and ONLY the target milestone section in `MILESTONES.md`.
2. **Plan (`superpowers/writing-plans` + `agx` `4 Neon (pro)`)**: Offload complex architecture/FFI/WGSL design decisions to `agx` first, then Write a concise task list for the current milestone only.
3. **Implement (`superpowers/test-driven-development`)**: Write failing unit test -> implement in targeted crate -> run `rtk cargo test -p <crate>`.
4. **UI Polish (`unslop`)**: For UI tasks, audit layout/tokens against `docs/UI_DESIGN_SYSTEM.md`.
5. **Adversarial Audit (`bug-hunter` + `agx` second opinion)**: Scan modified crates for panics, FFI safety, memory leaks, or bounds bugs.
6. **Verify Gate (`verify-gate`)**: Run `.\scripts\verify-gate.ps1 -Milestone M<N>`. Fix any failure and recheck until 100% green.
7. **Clean Handoff**: Update `docs/HANDOFF.md` and start a fresh context window for `M<N+1>`.
