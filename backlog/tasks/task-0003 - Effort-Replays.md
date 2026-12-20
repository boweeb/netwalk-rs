---
id: TASK-0003
title: 'Effort: Replays'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:55Z'
updated_date: '2026-12-20T21:36:41Z'
labels:
  - effort
dependencies:
  - TASK-0002
documentation:
  - docs/tdd.md
  - docs/prd.md
type: task
ordinal: 10000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Build step 2. Once scripts run, later efforts can use them as tests. This includes a minimal session, because scripts always play inside one.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 netwalk run plays the PRD example replay and reports success
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [ ] #3 New design choices recorded with `backlog decision create`
- [ ] #4 Follow-ups filed as tasks or drafts
- [ ] #5 Verification evidence in notes or final summary
<!-- DOD:END -->
