# Milestone Gate Report — [M# : Name]

- **Date**: YYYY-MM-DD
- **Agent**: Antigravity / Codex
- **Commit / Branch**: `<hash>`

## 1. Automated Gate Checks (`scripts/verify-gate.ps1`)
- [ ] `cargo fmt --all -- --check` — PASS
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` — PASS
- [ ] `cargo test --workspace` — PASS (`X` passed, `0` failed)

## 2. Milestone-Specific Exit Criteria (from `MILESTONES.md`)
- [ ] Criterion 1: `<evidence / command output>`
- [ ] Criterion 2: `<evidence / command output>`
- [ ] Criterion 3: `<evidence / command output>`

## 3. Quality & Audit Recheck
- [ ] `bug-hunter` adversarial scan run on changed crates (`0` critical/high open)
- [ ] `unslop` UI redline audit run (required for `mmn-ui` changes)
- [ ] `vendor/` directory remains unmodified

## 4. Sign-Off
- **Status**: `APPROVED` / `BLOCKED`
- **Next Milestone**: `M#+1`
