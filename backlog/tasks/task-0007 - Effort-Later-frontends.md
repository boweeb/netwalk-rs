---
id: TASK-0007
title: 'Effort: Later frontends'
status: To Do
assignee: []
created_date: '2026-12-20T19:25:59Z'
labels:
  - effort
dependencies:
  - TASK-0006
documentation:
  - docs/tdd.md
  - docs/prd.md
priority: low
type: task
ordinal: 44000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Build step 6, in any order, after the first release. Deliberately coarse: refine each task when it is picked up.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Each frontend plays a full game using only the protocol
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
