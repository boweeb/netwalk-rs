---
id: decision-0023
title: 'Frontend screens: snapshots by path, and no pause'
date: '2026-12-22T00:08:06Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
A frontend that knows only the protocol needs snapshot text to start from a snapshot, and the TDD does not say how a player picks one. Screens hide the board while the clock runs.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
The player types the path of a snapshot file, which the host reads, up to the file size limit and only from a regular file. Opening a screen sends nothing, so the game keeps running until the player pauses it. Replacing a game is confirmed when the session refuses the start, so the session stays the judge of what is unfinished.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
No file browser, and no new protocol message. Time spent reading help or scores counts against the player.
<!-- SECTION:CONSEQUENCES:END -->

