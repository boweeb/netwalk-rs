---
id: TASK-0008
title: Pin the Rust toolchain and script the dependency refresh
status: Done
assignee:
  - '@claude'
created_date: '2026-12-21T16:17:37Z'
updated_date: '2026-12-21T16:30:21Z'
labels:
  - ci
  - docs
dependencies: []
ordinal: 50000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
A local Clippy older than CI let a lint failure reach a pull request. Local and CI tools must be the same version, and refreshing versions must be repeatable without rediscovering the steps.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Local and CI builds use the exact toolchain named in rust-toolchain.toml
- [x] #2 Direct dependencies, the lockfile, and CI actions are at their latest releases, with actions pinned by commit SHA
- [x] #3 A script refreshes every pin, is idempotent, and can report staleness without writing
- [x] #4 A runbook covers machine setup, the refresh, and failure handling
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [x] #1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [x] #2 Docs updated where affected, including `docs/prd.md` and `docs/tdd.md`
- [x] #3 New design choices recorded with `backlog decision create`
- [x] #4 Follow-ups filed as tasks or drafts
- [x] #5 Verification evidence in notes or final summary
<!-- DOD:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Add rust-toolchain.toml and use it in CI
2. Pin actions/checkout by SHA
3. Write scripts/refresh-deps.py (stdlib only, run with uv) and run it
4. Write docs/dependencies.md, a decision superseding decision-0001, and README and TDD links
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Verified locally: scripts/refresh-deps.py passes format, Clippy, tests, and the no-std build; a rerun changes nothing; --check exits 0. Self-test passed with 200 puzzles per level; golden puzzles unchanged.
Review findings fixed: hold marker, fail-closed tool match, exit 2 on errors, quoted uses, partial-write wording.
No follow-ups filed. AC 1 stays open until CI runs on this change.

CI passed on PR 7; both runners used 1.100.1 from rust-toolchain.toml.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Pinned Rust 1.100.1 and actions/checkout, updated proptest and the lockfile, and added scripts/refresh-deps.py with docs/dependencies.md. rust-version follows the pin, which needed four Clippy fixes in netwalk-core. Verified locally and in CI. Pins age until someone runs the script.
<!-- SECTION:FINAL_SUMMARY:END -->
