---
id: decision-0017
title: Settings file keys
date: '2026-12-21T17:16:58Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD names a settings file and puts the player name and a recording setting in it, but not its keys.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
config.toml has player (1 to 32 printable characters, default the login name, else 'player') and record (default false). Unknown keys and wrong types are errors.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
A new setting is a new key; older programs refuse a file that uses it.
<!-- SECTION:CONSEQUENCES:END -->

