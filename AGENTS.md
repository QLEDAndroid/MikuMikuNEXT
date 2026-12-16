# AGENTS.md — MikuMikuNEXT Engineering & Agent Protocol

Applies to **Antigravity**, **Codex**, and any subagent operating in this repository.

## 1. Non-Negotiable Principles
1. **Zero Guessing**: Check `DECISIONS.md`, `ARCHITECTURE.md`, and `MILESTONES.md` before designing or coding. If a requirement is genuinely ambiguous, ask the user once with concise options.
2. **Check & Recheck Gate**: NEVER advance from Milestone `Mn` to `M(n+1)` until every exit criterion in `MILESTONES.md` passes `.\scripts\verify-gate.ps1 -Milestone Mn` AND a gate report using `docs/CHECKLIST_TEMPLATE.md` is verified.
3. **Token Discipline**: Follow `TOKEN_BUDGET.md`, `.agents/skills/token-saver-caveman/SKILL.md`, and `.agents/skills/token-saver-rtk/SKILL.md` on every turn.
4. **Zero AI-Slop UI**: Any change touching `crates/mmn-ui/` MUST follow `docs/UI_DESIGN_SYSTEM.md` and pass an `.agents/skills/unslop/SKILL.md` redline review.
5. **Adversarial Audit Before Milestone Close**: Run `.agents/skills/bug-hunter/SKILL.md` (scan-only first) on newly completed milestone crates before marking a milestone complete.

## 2. Token-Saving Execution Rules (Mandatory)
- **Prefix noisy commands with `rtk`** when installed (`rtk cargo check`, `rtk cargo test -p <crate>`, `rtk git status`, `rtk git diff`). If `rtk` is unavailable, use `-q` flags (`cargo test -q -p mmn-core`, `git diff --stat`).
- **Scope every cargo command to a single crate** (`cargo test -p mmn-formats`) during iteration; run full `--workspace` only at the milestone gate.
- **Never dump entire `vendor/` trees into context.** Read only targeted files (e.g., a single Jolt header or a single `ray-mmd-reforge` `.fx`/`.conf` file) with line ranges.
- **Terse status output (Caveman Lite/Full)**: State facts, file:line edits, and pass/fail results. Skip filler intros, play-by-play narration, and closing recaps. Keep code, comments, commit messages, and docs in clean normal English.

## 3. Repository Map
- `crates/mmn-core` — Scene graph, LH/RH coordinate transforms, timeline/Bezier curves, `.mmnx` project schema.
- `crates/mmn-formats` — `.pmx`, `.pmd`, `.vmd`, `.vpd`, `.x`, `.pmm`, audio metadata parsers & writers.
- `crates/mmn-physics` — `PhysicsWorld` trait + Jolt Physics FFI (`vendor/joltphysics`), PMX rigid-body/joint mapper, bake-to-VMD, M6 soft-body/cloth.
- `crates/mmn-render` — `wgpu` (DX12/Vulkan) deferred PBR + anime/NPR Raycast pipeline + `ray-mmd-reforge` compat importer.
- `crates/mmn-ui` — `egui` + `egui_dock` studio interface.
- `crates/mmn-export` — FFmpeg video/PNG sequence exporter + audio muxing.
- `crates/mmn-mcp` — Model Context Protocol server (`stdio` + Streamable HTTP).
- `crates/mmn-cli` — `mmn` headless CLI harness (`CLI-Anything` pattern).
- `apps/mikumikunext` — Windows-first desktop executable.
- `vendor/` — Bundled read-only references (`joltphysics`, `ray-mmd-reforge`, `craft-anything`, `superpowers`, `unslop`, `bug-hunter`, `rea`, `cli-anything`). **Never edit files inside `vendor/`.**

## 4. Installed Skills (`.agents/skills/`)
- `token-saver-caveman` — Concise agent responses without losing technical precision.
- `token-saver-rtk` — Compresses noisy CLI/cargo/git output via RTK proxy.
- `verify-gate` — Mandatory Check & Recheck verification loop before milestone sign-off.
- `superpowers` — Structured planning, TDD, systematic debugging, verification-before-completion.
- `unslop` — Redline UI/UX audit to eliminate generic AI-generated UI slop.
- `bug-hunter` — Adversarial code & security audit before closing a milestone.
- `reverse-engineer-anything` — Clean-room binary/format inspection (for legacy `.pmm` / MMD behavior).
- `ray-mmd-mme` — Ray-MMD / MME shader reference skills from `ray-mmd-reforge`.
- `cli-anything-harness` — Headless CLI & agent-harness design guidelines.

## 5. BMad Method v7 & Legacy Reference Builds
- **BMad Method v7 (`vendor/bmad-method/`)**: Use BMad for milestone-level story slicing and architecture checks (avoid heavy multi-agent ceremony for small bug fixes to conserve tokens).
- **Legacy Reference Builds (`tools/legacy-mmd/`, gitignored)**: Contains original MMD 9.32 x64, MME 0.37 x64, and MikuMikuMoving 1.2.9.2 x64 for clean-room `rea` inspection and side-by-side visual/format verification. Never commit `tools/legacy-mmd/` or copy proprietary binaries into `crates/`.

## 6. Available Tool: `agx` (Gemini Web MCP Subagent)
`agx` is installed globally (`C:\Users\Habibul\.local\bin\agx.cmd`), authenticated, and configured as an MCP server (`agx`) in both Antigravity (`C:\Users\Habibul\.gemini\config\mcp_config.json`) and Codex.

- **Available models via `agx`**: `4 Neon (pro)` (default, max effort), `4 Hydrogen (fast)`, `Auto (flash-lite)`.
- **How to use it**: Treat `agx` MCP tools as a second-brain subagent backed by the user's Gemini Web quota. Offload heavy reasoning, deep debugging, architecture/code reviews, or second opinions to `agx`, then apply the resulting edits and terminal commands locally yourself.
- **When to use it**: Proactively call `agx` for complex or high-token reasoning tasks (Jolt FFI issues, Ray-MMD WGSL shader porting, `.pmm` reverse-engineering analysis, pre-gate reviews), or whenever the user asks to "ask agx" / "offload to agx".
- **If auth fails**: Tell the user to run `agx login` in PowerShell to refresh session cookies.

## 7. Low-End PC & GitHub Actions CI Offload (ADR-011)
- The user's desktop has low-end specs and limited storage. **Do NOT run heavy local `cargo build --workspace` or Jolt C++ builds on the user's PC** unless explicitly asked.
- Push commits to GitHub and offload `cargo fmt`, `clippy`, `cargo test --workspace`, and Windows `.exe` builds to **GitHub Actions** (`.github/workflows/ci-windows.yml` via `.\scripts\ci-gate.ps1`).
- Keep runtime defaults lightweight: **Lite Raycast preset** (1024px shadow map, half-res SSAO, SSR off, optional 1024px viewport texture cap) and **60 Hz live Jolt physics** (reserving High/Ultra Raycast and 120/240 Hz physics for offline export/baking).
