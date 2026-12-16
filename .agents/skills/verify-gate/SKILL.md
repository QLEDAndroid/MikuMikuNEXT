---
name: verify-gate
description: Mandatory Check & Recheck verification gate before advancing from Milestone Mn to M(n+1) in MikuMikuNEXT.
---
# Mandatory Check & Recheck Gate

Never declare a milestone done or start the next milestone until all 4 steps succeed:

1. **Automated Gate**: Run `.\scripts\verify-gate.ps1 -Milestone M<N>` (formats, clippy `-D warnings`, unit/integration tests).
2. **Exit Criteria Check**: Verify every checkbox for `M<N>` in `MILESTONES.md` with concrete command output (no assumptions).
3. **Targeted Audits**:
   - Run `bug-hunter` (scan-only first) on modified crates.
   - If `crates/mmn-ui/` changed, run `unslop` redline check against `docs/UI_DESIGN_SYSTEM.md`.
4. **Recheck & Handoff**: Fill `docs/CHECKLIST_TEMPLATE.md` into `docs/gates/M<N>-report.md` and write a ≤10-line summary in `docs/HANDOFF.md` for the next clean session.
