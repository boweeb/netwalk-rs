---
updated_date: '2026-12-22T00:04:45Z'
id: decision-0020
title: 'Recording: updates report it, and each game has a file'
date: '2026-12-21T18:20:12Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
A frontend could not know whether to ask for recording on or off, for example when the settings file turns it on, or after reconnecting.
The TDD does not name recording files or say how a partial line is told from a mistake in a script.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Updates carry recording: bool.
Each game has its own file, YYYY-MM-DD-HHMMSS.replay in UTC, with a number added on a collision.
An unterminated, unreadable last line is dropped only from a file with a rules line and nothing but actions.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
The update message gains a field before protocol version 1 is released.
Recording files accumulate until the player removes them.
A hand-edited recording with a typo on an unterminated last line passes without that line.
<!-- SECTION:CONSEQUENCES:END -->

