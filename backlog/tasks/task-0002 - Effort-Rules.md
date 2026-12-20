---
id: TASK-0002
title: 'Effort: Rules'
status: Done
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:54Z'
updated_date: '2026-12-20T21:14:24Z'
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
- [x] #1 The PRD example snapshot can be loaded, played, and won in a test
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [x] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [x] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [x] #3 New design choices recorded with `backlog decision create`
- [x] #4 Follow-ups filed as tasks or drafts
- [x] #5 Verification evidence in notes or final summary
<!-- DOD:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Verified: fmt, clippy -D warnings, and cargo test --workspace pass. Reviewer findings fixed: move counter saturates, undo of marks emits AnnotationsChanged, and tests pin a locked four-way refusal, blank-line board ending, and interior-space glyphs. Decisions 0003 to 0005 recorded. No follow-ups.
<!-- SECTION:NOTES:END -->
