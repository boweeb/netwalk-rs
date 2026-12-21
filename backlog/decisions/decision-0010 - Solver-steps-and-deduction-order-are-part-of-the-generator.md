---
updated_date: '2026-12-21T15:30:58Z'
id: decision-0010
title: Solver steps and deduction order are part of the generator
date: '2026-12-20T23:01:42Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The generator accepts a puzzle only when the solver proves it unique within a step limit, so what the solver can settle within that limit decides which puzzles a seed gives.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Steps are counted each time side agreement examines a cell (narrowed or not), per whole-board pass (one per piece), per assumed orientation, and per search node. The queue is first in, first out: every cell in row-major order, then the neighbors of each narrowed cell in north, east, south, west order, skipping any already queued. Rule 3 also forces a group's only remaining way out. Orientations are deduplicated by symmetry. The search is iterative and picks the fewest-options cell. Changing any of these requires a new generator version.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Every solver improvement has a puzzle-compatibility cost, so improvements are batched with generator version bumps.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Counting wall-clock time: not reproducible across machines. Counting only search nodes: ignores the cost of deduction.
<!-- SECTION:ALTERNATIVES:END -->

