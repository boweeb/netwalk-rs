---
id: decision-0009
title: Level files default missing keys and restrict identifiers
date: '2026-12-20T22:55:22Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
Custom levels are hand-written TOML. The TDD example lists every key, but requiring all of them makes small levels tedious, and identifiers are written into replays and used as score keys.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Only id, name, width, and height are required. Missing rules default to a plain bounded board: no wrap, four-way tiles and server allowed, centered server, unique, no empty cells. An id is 1 to 32 ASCII letters, digits, hyphens, or underscores. Unknown keys skip only their level. Unknown top-level keys are reported as a problem without rejecting levels. Not-valid TOML yields no levels and an error.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Changing a default later changes what existing level files mean, so defaults are part of the file format. Built-in levels spell out every key and so are unaffected.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Requiring every key: unambiguous but verbose. Free-form identifiers: would need escaping in replays and score keys.
<!-- SECTION:ALTERNATIVES:END -->

