---
name: token-saver-rtk
description: Use RTK (Rust Token Killer) CLI proxy to compress noisy terminal output (git, rg, gh) before it enters agent context.
---
# Token Saver: RTK (Rust Token Killer)

Use `rtk` (https://github.com/rtk-ai/rtk) to filter verbose command output before reading it into context.
Per ADR-011, do NOT run local `cargo` commands on this PC; validate builds and tests via `.\scripts\ci-gate.ps1`.

## Command Mapping
| Instead of | Run |
| --- | --- |
| `git status` | `rtk git status` |
| `git diff` | `rtk git diff` |
| `rg <pattern>` | `rtk grep <pattern> crates/` |
| local `cargo check`/`test`/`clippy` | `.\scripts\ci-gate.ps1` |

## Fallback (if `rtk` is not installed yet)
- Use `git status -sb` and `git diff --stat` before inspecting specific hunks.
- Pipe long logs through `Select-Object -Last 40` (PowerShell) or `tail -n 40`.
- Never run unbounded searches across `vendor/`.
