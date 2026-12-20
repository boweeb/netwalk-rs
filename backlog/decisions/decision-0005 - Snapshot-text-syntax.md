---
id: decision-0005
title: Snapshot text syntax
date: '2026-12-20T21:13:05Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The PRD leaves the snapshot syntax to the implementation and gives only an example.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Keyword-first lines in any order, an indented board whose empty cells are the middle dot, repeatable locked and tentative lines, a puzzle line kept as written, and a not live line that is checked for syntax and then ignored. Errors carry a line number from one, and a missing required line is blamed on the line after the last.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Hand-edited snapshots stay forgiving about order and blank lines, while the writer always emits one canonical order. The core takes and returns strings, so reading files stays the session's job.
<!-- SECTION:CONSEQUENCES:END -->

