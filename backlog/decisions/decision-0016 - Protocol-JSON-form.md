---
id: decision-0016
title: Protocol JSON form
date: '2026-12-21T17:13:07Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD gives examples of the messages but not every shape, and clients in other languages depend on the exact form.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Messages are objects tagged by type. An accepted reply carries at most one extra key named for its payload. A refusal is a word or a one-key object. Unknown keys in client messages are refused, so no time can be supplied. The board is three parallel row layers: snapshot glyphs, # or . for power, and L, ?, or . for marks. Golden tests fix all of it.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Any change to the form changes a golden test, and one an older client cannot read also raises PROTOCOL_VERSION.
<!-- SECTION:CONSEQUENCES:END -->

