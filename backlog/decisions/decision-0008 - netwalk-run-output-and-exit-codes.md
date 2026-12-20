---
id: decision-0008
title: netwalk run output and exit codes
date: '2026-12-20T21:42:44Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD fixes exit codes 0, 1, and 2 and says results go to standard output, but not what counts as a result, or what an internal fault exits with.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
A pass line and a failure report with its snapshot are results and go to standard output. Invalid input is a diagnostic and goes to standard error with exit 2, as does an unusable command line. A named snapshot file resolves relative to the script. A session that stops unexpectedly exits 101 and says so on standard error. The command line uses clap, as the TDD chose.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
A caller can capture a failure report from standard output while keeping diagnostics separate. A script runs the same from any working directory. A new exit code for an internal fault leaves 1 meaning only that the script failed.
<!-- SECTION:CONSEQUENCES:END -->

