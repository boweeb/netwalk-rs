---
id: TASK-0005
title: 'Effort: First playable version'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:56Z'
updated_date: '2026-12-21T17:25:20Z'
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

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
## Session plan (agreed 2026-12-21)

The work stays one branch, one PR, and one commit per subtask. Only implementation and review are split across sessions.

| Part | Subtasks, in order | Ends with |
|---|---|---|
| A | .01, .02, .03, .05, .04 | Protocol and interactive session: games start and the clock runs |
| B | .06, .07, .08 | Suspend and restore, high scores, recording: the session side is finished |
| C | .09, .10, .11 | Terminal setup, board drawing, controls |
| D | .12, .13, .14, .15 | Screens, win animation, commands, README |

.05 comes before .04 because .04 depends on it.

### Each part

- Start by reading these notes and the notes of the earlier subtasks.
- End by recording in the subtask notes what later parts need: interfaces they rely on, choices made, and anything deferred. Update Progress below.
- Run the `reviewer` agent on the part's commits.

### Whole effort

- Before the PR, review the whole branch once more, mainly where the parts meet.
- Hold the push until the end, so a fix found in a later part can be amended into the commit that owns it.
- CI runs only on PRs and pushes to `main`, so the macOS file locations from .05 go unchecked until then. A draft PR after part A would check them earlier, but later fixes to pushed commits would then rewrite shared history (ask first).
- `netwalk` cannot be launched normally until .14. In part C, use a throwaway launcher to check the board and terminal restoration in Ghostty, and leave it out of the commits.

### Progress

- [x] Part A (2026-12-21): committed on jb/playable-version, reviewed, not pushed. .05 stays open for AC #1 (macOS, in CI) and AC #3 (wired in .14).
- [ ] Part B
- [ ] Part C
- [ ] Part D
<!-- SECTION:NOTES:END -->
