---
id: TASK-0002
title: 'Effort: Rules'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:54Z'
updated_date: '2026-12-20T21:04:54Z'
labels:
  - effort
dependencies:
  - TASK-0001
documentation:
  - docs/tdd.md
  - docs/prd.md
type: task
ordinal: 5000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Build step 1. The rules are the center of the model, and everything else translates to or from them.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The PRD example snapshot can be loaded, played, and won in a test
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
