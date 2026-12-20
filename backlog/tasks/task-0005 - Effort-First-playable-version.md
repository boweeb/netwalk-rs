---
id: TASK-0005
title: 'Effort: First playable version'
status: To Do
assignee: []
created_date: '2026-12-20T19:25:56Z'
labels:
  - effort
dependencies:
  - TASK-0004
documentation:
  - docs/tdd.md
  - docs/prd.md
type: task
ordinal: 23000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Build step 4. The game becomes playable in a terminal, with progress and scores that persist.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A person can choose a level, play it to a win, see the results, and find the score in the high scores
- [ ] #2 Quitting partway and launching again restores the game, paused
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
