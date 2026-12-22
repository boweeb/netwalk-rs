---
id: decision-0024
title: Play and scores command lines, and exit codes
date: '2026-12-22T00:11:31Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD lists netwalk, play, and scores without their options or exit statuses.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
play takes [LEVEL], --code, or --snapshot, matching generate. --record and --player override the settings. Input is checked before a session starts, and play refuses to start when signals cannot be watched. Exit codes are 0, 1 for an unsaved game or a failed terminal, 2 for invalid settings or input, and 101 for a lost session. scores prints every level or one.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
There is no option that turns recording off when the settings turn it on; the r key does.
<!-- SECTION:CONSEQUENCES:END -->

