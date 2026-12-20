---
id: decision-0007
title: Playback failures report a resumed snapshot
date: '2026-12-20T21:41:30Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
A failure report must show the game, but a snapshot cannot be taken while paused, because a paused game hides its board. The runner also needs to know which line failed, and an omitted time depends on the previous step.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
The session builds the failure report itself from its own game. When the game is paused it snapshots a resumed copy and says so on the first line. The runner resolves omitted times and gives the session a concrete time and the script line with every step. The supplied clock is set exactly to each step's time and never refuses a backward move, so the game's own time check stays the only one.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
A report is always readable, at the cost of showing a board the player could not see. Playback stops at the first failure. The session module is private, so its internal messages cannot be reached from outside the crate.
<!-- SECTION:CONSEQUENCES:END -->

