---
id: decision-0006
title: Replay text syntax
date: '2026-12-20T21:39:53Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The PRD gives one replay example and leaves the syntax to the implementation. Its example needs times to be optional, snapshots to be named or embedded, and a refusal to be expected.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Keyword-first lines: `replay 1`, optional `rules`, `origin`, `level`, then `start snapshot [FILE]` (embedded up to `end snapshot` when no file is named), then actions and expectations, then an optional closing `elapsed`. Actions are `rotate`, `mark`, `lock tentative`, `clear tentative`, `clear marks`, `undo`, `pause`, `resume`, with an optional leading time. Expectations are `live`, `not live`, `won`, `not won`, and `moves N`. `expect refused` attaches to the directly preceding action and is an error anywhere else. An omitted time stays absent in the parsed replay and is resolved by the player. An expectation naming a cell with no piece fails instead of passing. Puzzle-code starts wait for puzzle codes.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Handwritten scripts stay close to the PRD example, and the writer emits one canonical form so that write then read is stable. A step keeps the line of its action, so failures point at the action rather than at expect refused. There are no comments in scripts yet.
<!-- SECTION:CONSEQUENCES:END -->

