---
name: token-saver-agx
description: Offload heavy reasoning, deep debugging, architecture design, and code/shader reviews to the user's global `agx` (Gemini Web MCP Subagent) to save Antigravity/Codex API tokens.
---
# Token Saver: `agx` (Gemini Web MCP Subagent)

`agx` is installed globally (`C:\Users\Habibul\.local\bin\agx.cmd`), authenticated, and configured as an MCP server (`agx`) for both Antigravity and Codex (backed by the user's Gemini Web quota).

## Model Routing
| Model | Best Used For |
| --- | --- |
| `4 Neon (pro)` *(default, max effort)* | Heavy architecture planning, Jolt FFI / memory-safety debugging, Ray-MMD HLSL-to-WGSL math translation, and milestone-end `bug-hunter` second-opinion reviews. |
| `4 Hydrogen (fast)` | Medium-complexity code reviews, PMX/PMM binary struct verification, and UI layout critiques (`unslop`). |
| `Auto (flash-lite)` | Quick summarization of long logs, vendor docs, or lightweight lookups. |

## How to Use
1. **Offload thinking, execute locally**: Send focused context (exact file snippets, error trace, or target question—never giant unfiltered dumps) to `agx` MCP tools, then apply the resulting edits and run `rtk cargo` commands locally yourself.
2. **Proactive triggers**: Call `agx` automatically for multi-crate design forks, stubborn compiler/FFI/GPU bugs, or whenever the user says "ask agx" / "offload to agx".
3. **Auth failure recovery**: If `agx` returns an auth/cookie error, stop and tell the user to run `agx login` in PowerShell to refresh session cookies.
