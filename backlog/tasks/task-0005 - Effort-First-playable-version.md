---
id: TASK-0005
title: 'Effort: First playable version'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-20T19:25:56Z'
updated_date: '2026-12-22T00:29:01Z'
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
- [x] #1 A person can choose a level, play it to a win, see the results, and find the score in the high scores
- [x] #2 Quitting partway and launching again restores the game, paused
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
## Session plan (agreed 2026-12-21, branching changed the same day)

One commit per subtask. Each part after A has its own branch and GitButler worktree, stacked on the part before, and the effort ships as stacked PRs instead of one. This replaces the original plan of one branch and one PR.

| Part | Branch | Stacked on |
|---|---|---|
| A | jb/playable-version | main |
| B | jb/playable-version-b | jb/playable-version |
| C | jb/playable-version-c | jb/playable-version-b |
| D | jb/playable-version-d (to be created) | jb/playable-version-c |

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

- Before the PRs, review the whole stack once more, mainly where the parts meet.
- Hold the push until the end, so a fix found in a later part can be amended into the commit that owns it, on whichever branch holds it.
- After part D, create the PRs with `but pr`, not `gh`, so that each gets the right base.
- CI runs only on PRs and pushes to `main`, so the macOS file locations from .05 go unchecked until then. A draft PR after part A would check them earlier, but later fixes to pushed commits would then rewrite shared history (ask first).
- `netwalk` cannot be launched normally until .14. In part C, use a throwaway launcher to check the board and terminal restoration in Ghostty, and leave it out of the commits.

### Progress

- [x] Part A (2026-12-21): committed on jb/playable-version, reviewed, not pushed. .05 stays open for AC #1 (macOS, in CI) and AC #3 (wired in .14).
- [x] Part B (2026-12-21): committed on jb/playable-version-b, reviewed, not pushed. Details below.
- [x] Part C (2026-12-21): committed on jb/playable-version-c, reviewed, not pushed. Details below.
- [ ] Part D

### Part B (2026-12-21)

Subtasks .06, .07, and .08 are done and committed on jb/playable-version-b, stacked on jb/playable-version, not pushed. A separate commit fixes a race in a part A session test. No subtask owned signal handling, so it went into .06; .14 must call SessionHandle::shut_down_on_signals() and handle ShutdownError. Decisions 0018 to 0020 are proposed. Interfaces for parts C and D are in the notes of .06, .07, and .08.

Review of part B: the swallowed signal and the cleared write warning are fixed. Left open: the score lock has no time limit, so a stopped process holding it stalls a session; save does not enforce the 64 MiB read limit; SIGHUP is watched even when it was ignored at launch (decision-0018).

### Part C (2026-12-21)

Subtasks .09, .10, and .11 are done. netwalk-tui draws the board and handles every board control against the protocol alone; netwalk-session gained save_snapshot. Decisions 0021 and 0022 are proposed. Interfaces for part D are in the notes of .09, .10, and .11.

Review of part C: fixed a hang at full CPU when the terminal closed, updates undoing a wheel scroll, a panic report being overwritten, a second q hiding the quit answer, and Alt-C quitting. Left open: status lines are cut off instead of wrapped on narrow terminals; on a very short terminal the footer buttons crowd out the board; if the terminal hangs up without a SIGHUP while nothing is being drawn, the frontend does not notice.

Review of part D and of the seams between parts: fixed custom level ids with capitals on the command line, a frontend panic skipping the save, snapshots and old codes not checked before start, a high score screen stuck on Loading, and an unreadable snapshot leaving no list. Left open: on short terminals help and the score table are cut off.

PRs #8 to #11 are open. Sourcery review fixes for all four parts are new commits on jb/playable-version-d (#11), so no reviewed commit was rewritten. Merge the whole stack to get them. Not fixed, and worth revisiting with a socket transport: unbounded client inbox, canceled generation workers finishing one attempt, replies going ahead of updates, and the frontend trusting its session.
<!-- SECTION:NOTES:END -->
