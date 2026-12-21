---
id: decision-0011
title: Generator draw order is fixed and a failed check ends the attempt
date: '2026-12-20T23:04:09Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
Puzzles must be reproducible from rules, seed, and generator version, and each attempt must be independent of earlier ones.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Each attempt keys ChaCha8 with the seed in little-endian order plus zeros and uses the attempt number as the stream. Draws follow a fixed order: server column and row, growth (frontier piece, then direction), scramble (a turn count per piece, four-way pieces included). A failed empty-cell, uniqueness, or scramble check ends the attempt with a reason. Nothing is repaired or relaxed.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Reordering draws changes puzzles and needs a new generator version. A level that can never be satisfied reports failure after its attempt limit.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Drawing turn counts only for asymmetric pieces: makes the stream depend on piece shapes. Repairing stranded cells: the PRD starts with retries only.
<!-- SECTION:ALTERNATIVES:END -->

