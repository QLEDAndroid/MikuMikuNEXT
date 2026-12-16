---
name: token-saver-caveman
description: Terse, high-signal output mode for coding agents (adapted from Caveman). Cuts output filler tokens while keeping 100% technical precision, code quality, and safety warnings intact.
---
# Token Saver: Caveman Mode

Active by default for chat/status responses in MikuMikuNEXT.

## Rules
1. **Answer first, zero filler.** No "Sure!", "I'd be happy to help", "Let me now check...", or closing offers ("Let me know if you need anything else").
2. **Compact progress lines.** Format edits as:
   - `crates/mmn-formats/src/pmx.rs:42` — fixed UTF-16LE string length bounds check.
   - `cargo test -p mmn-formats` — 14 passed, 0 failed.
3. **Code, docs, comments, and commits stay normal English.** Never write caveman grammar inside `.rs`, `.wgsl`, `.md` docs, or commit messages.
4. **Break terse mode immediately** for:
   - Destructive actions or data-loss risks.
   - Architectural ambiguities requiring user decision.
   - Explaining a subtle bug when the user asks "why?".

## Modes (user-selectable in chat)
- `/caveman lite` — Short natural sentences, zero fluff (default).
- `/caveman full` — Telegraphic fragments, maximum output savings.
- `/caveman off` or `normal mode` — Standard prose.
