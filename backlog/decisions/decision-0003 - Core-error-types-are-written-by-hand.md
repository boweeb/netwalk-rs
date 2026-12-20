---
id: decision-0003
title: Core error types are written by hand
date: '2026-12-20T21:08:42Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
netwalk-core is no_std. The design lists thiserror for error types, but the core's errors are small enums and core::error::Error is stable since Rust 1.81, below the workspace minimum of 1.85.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Implement Display and core::error::Error by hand for core error types. Add proptest as the only new dependency, for tests, declared in the workspace manifest.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
Core has no new runtime dependency. Each new error enum needs a short Display impl.
<!-- SECTION:CONSEQUENCES:END -->

