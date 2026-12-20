---
id: TASK-0001
title: 'Effort: Foundations'
status: Done
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:54Z'
updated_date: '2026-12-20T20:34:36Z'
labels:
  - effort
dependencies: []
documentation:
  - docs/tdd.md
  - docs/prd.md
type: task
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Settle the one visual risk and put the workspace and its guardrails in place before any rules are written. The architecture relies on the compiler enforcing crate boundaries and purity, so that enforcement has to exist first.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Board appearance is settled in a real terminal
- [x] #2 An empty workspace builds, lints, and tests locally and in CI
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [x] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [x] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [x] #3 New design choices recorded with `backlog decision create`
- [x] #4 Follow-ups filed as tasks or drafts
- [x] #5 Verification evidence in notes or final summary
<!-- DOD:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Board appearance settled in Ghostty (TASK-0001.01); the empty workspace builds, lints, and tests locally and in CI on Linux and macOS (PR #2), with a no-std build of the core.
<!-- SECTION:FINAL_SUMMARY:END -->
