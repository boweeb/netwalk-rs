---
updated_date: '2026-12-22T00:04:45Z'
id: decision-0019
title: 'High score file: UTC dates and uncapped tables'
date: '2026-12-21T18:18:16Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD asks for versioned JSON keyed by level and rules, with a date from the system clock. It does not say which time zone, or how long a table may grow.
The standard library has no time zones.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
scores.json holds a version and a list of tables, each with a level identifier, rules packed as in a puzzle code (width, height, flags), and ranked entries.
Dates are UTC days. Tables are not capped.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
A game finished in the evening can carry the next day's date.
The file grows with every ranked win, and the scores screen decides how many to show. A cap can be added later, but dropped entries could not be recovered.
<!-- SECTION:CONSEQUENCES:END -->

