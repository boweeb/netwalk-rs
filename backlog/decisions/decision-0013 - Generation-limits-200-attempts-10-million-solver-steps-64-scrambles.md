---
id: decision-0013
title: 'Generation limits: 200 attempts, 10 million solver steps, 64 scrambles'
date: '2026-12-20T23:09:57Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
Limits are part of the generator definition, so they were measured before any golden puzzle was recorded. Measured with `cargo run --release -p netwalk-core --example measure` on an AMD Ryzen 9 8945HS (Linux 7.3, release build), seed 12345.

Per-attempt success with the solver step limit not binding: newbie 98.8% (20000 attempts), normal 95.0%, nerd 69.9%, wrapping 16x16 no four-way tiles 45.7%, 20x20 32.2%, 32x32 8.3% (400 attempts), 48x48 0.5% (200), 64x64 0 of 100.

Time per attempt: newbie 0.006 ms, normal 0.023 ms, nerd 0.08 ms, 32x32 3 ms, 64x64 about 106 ms on average and 350 ms for the slowest, which ran into the 10 million step limit. Only 1 of 100 attempts at 64x64 hit that limit. With a limit of 100000 steps, 238 of 400 attempts at 32x32 were unproven instead of resolved, so the limit matters.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
attempts = 200, solver_steps = 10,000,000, scrambles = 64.

Attempts: the worst built-in level (nerd) succeeds on about 70% of attempts, so the chance that 200 attempts all fail is far below one in a million (a test checks it from a measured rate, lowered by three standard errors). Solver steps: an attempt that runs into the limit at 64x64 took 0.35 s, within the 1 s budget with a margin of nearly 3x for slower machines. Scrambles: no attempt in the measurements failed to scramble.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Large wrapping levels that require uniqueness may fail to generate; at 48x48 and 64x64 they almost always do. That is reported as a failure and never worked around, as the PRD requires, and repair stays a possible later addition. Failing 64x64 generation takes roughly 20 seconds at most. Any change to these values, or to the solver, needs a new generator version.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Limits chosen by time: not reproducible across machines. A lower step limit: leaves most 32x32 attempts unproven.
<!-- SECTION:ALTERNATIVES:END -->

