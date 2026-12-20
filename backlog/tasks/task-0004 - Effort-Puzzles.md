---
id: TASK-0004
title: 'Effort: Puzzles'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:55Z'
updated_date: '2026-12-20T22:53:46Z'
labels:
  - effort
dependencies:
  - TASK-0003
documentation:
  - docs/tdd.md
  - docs/prd.md
type: task
ordinal: 14000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Build step 3. Generates fair, reproducible puzzles and the numbers used to score them.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 netwalk generate prints a reproducible puzzle for every built-in level
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
