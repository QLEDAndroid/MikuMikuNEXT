# Token Budget & Conservation Protocol

This project is configured to minimize LLM token burn across long Antigravity and Codex sessions without sacrificing code quality.

## 1. Installed Token-Saver Layers

| Layer | Tool / Skill | What It Saves |
| --- | --- | --- |
| **Heavy Reasoning Offload** | **`agx` MCP Subagent** (`.agents/skills/token-saver-agx/SKILL.md`) | Offloads deep architecture, debugging, shader porting, and code reviews to Gemini Web quota (`4 Neon (pro)` / `4 Hydrogen (fast)` / `Auto (flash-lite)`). |
| **CLI Output Compression** | **RTK (Rust Token Killer)** (`.agents/skills/token-saver-rtk/SKILL.md`) | Filters noisy `cargo`, `git`, `rg`, and test logs before they enter model context. |
| **Terse Agent Output** | **Caveman Skill** (`.agents/skills/token-saver-caveman/SKILL.md`) | Strips filler greetings, narration, and verbose recaps while preserving exact code, paths, and facts. |
| **Context Hygiene** | **Scoped Reads & Crate Targeting** (below) | Prevents the #1 real cause of token burn: reading huge files or running full-workspace logs every turn. |

## 2. Hard Rules for Every Agent Turn
1. **Never `ls -R` or `rg` across `vendor/`** unless targeting one specific file (e.g., `vendor/ray-mmd-reforge/ray.conf` or `vendor/joltphysics/Jolt/Physics/Constraints/SixDOFConstraint.h`).
2. **Use crate-scoped cargo commands**: `rtk cargo test -p mmn-formats` instead of `cargo test --workspace` during inner loops.
3. **Read with line bounds**: Request 50–150 lines around the target symbol rather than dumping 1,500-line files.
4. **Start a fresh agent session per milestone**: After passing a milestone gate, write a 10-line handoff summary in `docs/HANDOFF.md` and start a clean session for the next milestone so old tool outputs don't bloat prompt cache.
5. **Run `rtk gain`** periodically (or `.\scripts\check-tokens.ps1`) to verify savings.

## 3. Installing Optional Local Binaries (Windows)
Run `.\scripts\setup-windows.ps1` or install directly:
```powershell
# RTK (Rust Token Killer) — https://github.com/rtk-ai/rtk
cargo install --git https://github.com/rtk-ai/rtk rtk
# Caveman CLI (optional proxy) — https://github.com/JuliusBrussee/caveman
npx @caveman-ai/cli@latest
```
