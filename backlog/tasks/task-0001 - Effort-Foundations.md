---
id: TASK-0001
title: 'Effort: Foundations'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:54Z'
updated_date: '2026-12-20T20:24:40Z'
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
- [ ] #1 Board appearance is settled in a real terminal
- [ ] #2 An empty workspace builds, lints, and tests locally and in CI
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
