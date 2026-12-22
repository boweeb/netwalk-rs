---
updated_date: '2026-12-22T00:04:45Z'
id: decision-0018
title: 'Suspended game: set-aside names and repeated signals'
date: '2026-12-21T18:16:16Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD says that a save which cannot be restored is set aside, but not under what name.
A terminal hangup can deliver SIGHUP twice, and catching a signal removes its default action.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
A bad save is renamed to suspended.replay.bad-N with the first unused N. If it cannot be renamed, the session neither overwrites nor deletes it.
SIGHUP, SIGINT, and SIGTERM shut the session down. Further signals are ignored for five seconds, then take their default action, as does any signal once the session has ended.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Set-aside files accumulate until the player removes them. A stuck program needs a second signal after five seconds, or SIGKILL.
A signal that was ignored when the program started, as under nohup, is watched all the same. Revisit this with netwalk host.
<!-- SECTION:CONSEQUENCES:END -->

