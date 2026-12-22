---
updated_date: '2026-12-22T00:04:46Z'
id: decision-0021
title: 'Terminal colors: a hand-picked 256-color table'
date: '2026-12-21T18:47:08Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD said a terminal without 24-bit color gets the nearest of the 256 standard colors. Mapped that way, the locked, tentative, and selected plain backgrounds all become color 237, and at the compact size marks differ only by background.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Each theme color carries a 24-bit value and a hand-chosen 256-color index, so every background stays distinct. A test enforces it. 24-bit color is used only when COLORTERM is truecolor or 24bit.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Changing a theme color means choosing both values. The 256-color tints are more saturated than the 24-bit ones.
<!-- SECTION:CONSEQUENCES:END -->

