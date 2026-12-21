---
id: TASK-0004
title: 'Effort: Puzzles'
status: Done
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:55Z'
updated_date: '2026-12-20T23:13:28Z'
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
- [x] #1 netwalk generate prints a reproducible puzzle for every built-in level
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
Reviewer pass fixed: code decode checks length before characters (and reports the typed character); property tests no longer pass vacuously when generation fails; BLESS flag needs =1. Verified: fmt, clippy -D warnings, workspace tests; netwalk generate prints reproducible snapshots for newbie, normal, nerd.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
All eight subtasks done: levels from TOML, deduction solver, search/uniqueness, generator, puzzle codes, measured limits with golden puzzles, scoring, and netwalk generate with a self-test. Decisions 0009 to 0014.
<!-- SECTION:FINAL_SUMMARY:END -->
