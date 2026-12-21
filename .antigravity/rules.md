# Antigravity Project Rules — MikuMikuNEXT

1. Always read `AGENTS.md` and `TOKEN_BUDGET.md` first.
2. Activate `.agents/skills/token-saver-caveman/SKILL.md` and `.agents/skills/token-saver-rtk/SKILL.md` on every session.
3. Follow `.agents/workflows/milestone-loop.md` strictly—never skip a milestone gate in `MILESTONES.md`.
4. Never modify files inside `vendor/`. Treat `vendor/` as read-only reference material.
5. Use `tools/legacy-mmd/` strictly as a read-only, gitignored clean-room reference.
6. Proactively offload heavy reasoning, deep debugging, and architecture/code reviews to the global `agx` MCP subagent (`.agents/skills/token-saver-agx/SKILL.md`); if auth fails, ask the user to run `agx login` in PowerShell.
7. Respect ADR-011 (low-end PC & tight storage): offload full Rust/Jolt builds and milestone gate tests to GitHub Actions (`.github/workflows/ci-windows.yml` / `.\scripts\ci-gate.ps1`) instead of filling local disk with `target/`.

## Token-Saver Stack (Match 9Router Settings)
- **RTK (Tool Output Compression):** Always prefix noisy shell commands (`git`, `rg`, `ls`, `gh`) with `rtk` (or pass `-q` / `Select-Object -Last 30` if unavailable). Do not run local `cargo` (ADR-011); validate via `.\scripts\ci-gate.ps1`. Never dump whole files or scan `vendor/` / `tools/`.
- **Caveman (Full Mode, synced from `JuliusBrussee/caveman`):** Answer first, zero ceremony, articles optional, one idea per sentence (`<=20` words). Never drop negations (`not`/`never`/`no`/`only`/`except`), keep code/commands/paths/numbers/errors verbatim, avoid invented abbreviations or arrows, bounded tool status, never perform caveman. Keep code, comments, docs, commits, PRs, and third-party messages in clean normal English; break terse mode for security warnings, irreversible actions, step order, confusion, or user questions/options.
- **Lazy Senior Dev / Ponytail (Full Mode — Ladder Enforced):**
  1. Reuse Rust `std` and already-installed workspace crates (`glam`, `serde`, `thiserror`) before adding any new dependency.
  2. Strict YAGNI: write the smallest working, well-tested implementation for the current milestone story—no speculative abstractions, no unused traits/helpers, prefer deleting dead code over adding layers.
  3. Keep edits minimal and localized so diffs stay small and reviewable.