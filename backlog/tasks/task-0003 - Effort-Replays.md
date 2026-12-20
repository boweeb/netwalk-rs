---
id: TASK-0003
title: 'Effort: Replays'
status: Done
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:55Z'
updated_date: '2026-12-20T22:08:30Z'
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
- [x] #1 netwalk run plays the PRD example replay and reports success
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
Evidence: cargo run -p netwalk -- run crates/netwalk/tests/fixtures/prd.replay prints ok and exits 0; integration test the_prd_replay_passes_from_any_directory. Reviewer findings fixed: runner cursor no longer moves backward on a refused earlier time; from_file validates paths; header rejects leading whitespace; TDD notes scripts are trusted.

Review follow-up (PR #5, sourcery-ai): paths escaped in CLI output, 64 MiB file cap, late descriptive headers rejected, empty position lists fail, bidi/invisible format characters rejected in codes, untimed actions follow the game's own time, closing elapsed reported.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Replays effort complete across TASK-3.01 to 3.03: core replay format, minimal session and runner, and the netwalk run command. fmt, clippy, and workspace tests pass.
<!-- SECTION:FINAL_SUMMARY:END -->
