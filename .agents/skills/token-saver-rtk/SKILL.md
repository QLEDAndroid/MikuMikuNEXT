---
name: token-saver-rtk
description: Use RTK (Rust Token Killer) CLI proxy to compress noisy terminal output (cargo, git, rg, test runners) before it enters agent context.
---
# Token Saver: RTK (Rust Token Killer)

Use `rtk` (https://github.com/rtk-ai/rtk) to filter verbose command output before reading it into context.

## Command Mapping
| Instead of | Run |
| --- | --- |
| `cargo check` | `rtk cargo check -p <crate>` |
| `cargo test` | `rtk cargo test -p <crate>` |
| `cargo clippy` | `rtk cargo clippy -p <crate>` |
| `git status` | `rtk git status` |
| `git diff` | `rtk git diff` |
| `rg <pattern>` | `rtk grep <pattern> crates/` |

## Fallback (if `rtk` is not installed yet)
- Always pass `-q` to cargo (`cargo test -q -p <crate>`).
- Use `git status -sb` and `git diff --stat` before inspecting specific hunks.
- Pipe long logs through `Select-Object -Last 40` (PowerShell) or `tail -n 40`.
- Never run unbounded searches across `vendor/`.
