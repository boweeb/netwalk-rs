---
id: TASK-0006
title: 'Effort: Local clients'
status: To Do
assignee: []
created_date: '2026-12-20T19:25:58Z'
labels:
  - effort
dependencies:
  - TASK-0005
documentation:
  - docs/tdd.md
  - docs/prd.md
type: task
ordinal: 39000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Build step 5. Other programs on the same machine can watch or play, which makes scripts and frontends much easier to develop.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 An observer in a second terminal can follow a game without affecting it
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
