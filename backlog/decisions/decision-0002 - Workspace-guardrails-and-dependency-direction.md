---
id: decision-0002
title: Workspace guardrails and dependency direction
date: '2026-12-20T20:26:09Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The TDD says crate boundaries and lints enforce the architecture, so they have to exist before the code they constrain.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Crates live under `crates/` and share package fields, dependencies, and lints through the workspace. Lints are `unsafe_code = "forbid"`, `missing_docs = "warn"`, Clippy pedantic, and `unwrap_used` and `expect_used` set to deny, with `clippy.toml` allowing both in tests. CI turns warnings into errors.

A dependency that is declared for the intended direction but not yet used is marked with `use some_crate as _;` in that crate, so the real unused-dependency warning of Cargo stays on. Each line is deleted when the crate first uses the dependency.

`netwalk-core` depends on `chacha20` with default features off and only `rng`, which leaves out the cipher traits.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
`allow-unwrap-in-tests` covers test functions and `#[cfg(test)]` modules, but not helper functions in integration test files. Those need a local `#[allow]` with a reason.

The minimum Rust version of 1.85 comes from `chacha20` and is not tested in CI, because CI builds with stable only.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
`[workspace.lints.cargo] unused_dependencies = "allow"`: shorter, but hides genuinely unused dependencies for good.
<!-- SECTION:ALTERNATIVES:END -->

