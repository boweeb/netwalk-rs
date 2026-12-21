---
updated_date: '2026-12-21T16:19:18Z'
id: decision-0015
title: Pinned Rust toolchain and scripted dependency refresh
date: '2026-12-21T16:19:09Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
A local Clippy older than CI let a lint failure reach a pull request. The floating toolchain of decision-0001 gave no way to say which version both sides should run.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Pin the exact toolchain in rust-toolchain.toml, used by rustup locally and in CI, and set rust-version to match it. Pin GitHub actions by commit SHA; runner images stay on -latest.

scripts/refresh-deps.py moves every pin to the latest release. docs/dependencies.md is the runbook. The script uses only the Python standard library, so it has nothing of its own to pin.

Carried over from decision-0001: CI runs on GitHub Actions with the rustup the runners provide and only the first-party actions/checkout, all cargo steps use --locked, and a no-std job builds netwalk-core for thumbv7m-none-eabi.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
New lints arrive only with a deliberate refresh. Nothing prompts for one, so pins age until someone runs the script.

Development needs rustup; a distribution rust package ignores the pin.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Floating stable with a check that local tools match: still lets a release between runs surprise CI.

cargo-edit for manifest upgrades: another tool to install and keep current.
<!-- SECTION:ALTERNATIVES:END -->

