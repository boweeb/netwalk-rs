---
id: decision-0014
title: netwalk generate exit codes and self-test count
date: '2026-12-20T23:11:03Z'
status: proposed
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The generate command is meant for scripts and for checking the generator, like netwalk run.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Exit 0 on success, 1 when generation runs out of attempts, 2 for an unknown level, bad code, or a code from another generator version, 101 if the system gives no seed. The snapshot goes to standard output and diagnostics to standard error. The self-test is an ordinary integration test of the core, with six puzzles per level by default and NETWALK_SELF_TEST=COUNT to run longer.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Only built-in levels can be named until custom level files are read in a later task.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
A self-test subcommand: adds a user-facing command for something developers run.
<!-- SECTION:ALTERNATIVES:END -->

