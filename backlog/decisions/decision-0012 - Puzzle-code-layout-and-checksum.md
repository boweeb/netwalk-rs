---
id: decision-0012
title: Puzzle code layout and checksum
date: '2026-12-20T23:06:32Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
Codes are typed by hand and shared, so the layout is a permanent contract and typos must be caught.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
15 bytes: format 1, generator, width, height, flags, seed (little-endian), CRC-16/IBM-3740 (big-endian) over the first 13 bytes. 24 Crockford base32 characters shown in groups of four with hyphens. Decoding is case-insensitive, ignores spaces and hyphens, and maps O to 0 and I or L to 1. The checksum is verified before format, flags, and size are read. A code from another generator decodes but cannot generate.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Changing the layout needs a new format number. Replays can start from a puzzle code, and generating one from another generator version fails at load time with a message naming both versions.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Checking the format byte first: a typo in the first character would be reported as an unsupported format instead of a typo.
<!-- SECTION:ALTERNATIVES:END -->

