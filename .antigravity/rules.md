# Antigravity Project Rules — MikuMikuNEXT

1. Always read `AGENTS.md` and `TOKEN_BUDGET.md` first.
2. Activate `.agents/skills/token-saver-caveman/SKILL.md` and `.agents/skills/token-saver-rtk/SKILL.md` on every session.
3. Follow `.agents/workflows/milestone-loop.md` strictly—never skip a milestone gate in `MILESTONES.md`.
4. Never modify files inside `vendor/`. Treat `vendor/` as read-only reference material.
5. Use `vendor/bmad-method/` for milestone story sizing and `tools/legacy-mmd/` strictly as a read-only, gitignored clean-room reference.
6. Proactively offload heavy reasoning, deep debugging, and architecture/code reviews to the global `agx` MCP subagent (`.agents/skills/token-saver-agx/SKILL.md`); if auth fails, ask the user to run `agx login` in PowerShell.
7. Respect ADR-011 (low-end PC & tight storage): offload full Rust/Jolt builds and milestone gate tests to GitHub Actions (`.github/workflows/ci-windows.yml` / `.\scripts\ci-gate.ps1`) instead of filling local disk with `target/`.
