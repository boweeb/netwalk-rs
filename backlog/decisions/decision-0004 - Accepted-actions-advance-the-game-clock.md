---
id: decision-0004
title: Accepted actions advance the game clock
date: '2026-12-20T21:10:10Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The situation table refuses a time earlier than the last action, but does not say whether an action that changes nothing counts as one.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Any accepted action, including a no-op, sets the game's latest time. The time check runs first, so a backward time is refused even when the game is won or paused. The elapsed time freezes at the win.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
A replay of the log, which omits no-ops, can only see later times than the original, so it never trips the backward-time refusal.
<!-- SECTION:CONSEQUENCES:END -->

