---
superseded_by: decision-15
updated_date: '2026-12-21T16:19:19Z'
id: decision-0001
title: Continuous integration runs on GitHub Actions with a floating stable toolchain
date: '2026-12-20T20:26:08Z'
status: superseded
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The repository is public on GitHub, so hosted Linux and macOS runners are free. The TDD requires both platforms from the start, and a build of the core for a target without std.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
Use GitHub Actions. Jobs install Rust with the rustup that the runners already provide, and use only the first-party `actions/checkout`. All cargo steps use `--locked`.

The toolchain is the current stable release and is not pinned, which matches the rolling development machine. The no-std job builds `netwalk-core` for `thumbv7m-none-eabi`, a target that ships no `std`; being 32-bit, it also catches assumptions about `usize`.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
A new stable release can fail the build when it adds a Clippy lint. That is treated as a prompt to fix the code, and pinning with `rust-toolchain.toml` is the way out if it becomes noise.

No third-party action needs reviewing or updating. There is no build cache yet, which is fine at this size.
<!-- SECTION:CONSEQUENCES:END -->

## Alternatives

<!-- SECTION:ALTERNATIVES:BEGIN -->
Pinned toolchain: reproducible, but diverges from the local toolchain and needs manual bumps.

`dtolnay/rust-toolchain` or `Swatinem/rust-cache`: convenient, but each is another dependency to maintain.
<!-- SECTION:ALTERNATIVES:END -->

