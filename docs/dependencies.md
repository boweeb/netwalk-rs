---
title: Toolchain and dependency runbook
status: active
see also:
  - ../scripts/refresh-deps.py
  - "decision-0015: pinned toolchain"
---

# Toolchain and dependencies

## What is pinned

| Input | Where | Form |
|---|---|---|
| Rust, Clippy, rustfmt, cross target | [`rust-toolchain.toml`](../rust-toolchain.toml) | Exact version |
| `rust-version` | [`Cargo.toml`](../Cargo.toml) | Follows the toolchain |
| Direct crates | [`Cargo.toml`](../Cargo.toml) | Latest release as a caret requirement |
| All crates | `Cargo.lock` | Exact, enforced by `--locked` |
| Python for the refresh script | [`scripts/refresh-deps.py`](../scripts/refresh-deps.py) | Minor version, changed by hand |
| GitHub actions | [`.github/workflows/`](../.github/workflows/) | Commit SHA, with the tag in a comment |

Direct crates do not use `=` requirements, because the lockfile already fixes what gets built and `=` can make resolution fail.

The runner images (`ubuntu-latest` and `macos-latest`) float on purpose. The Rust edition, the resolver, and the script's Python version are changed by hand. `uv` is not pinned.

## Refresh

```sh
./scripts/refresh-deps.py --check   # report only
./scripts/refresh-deps.py           # update, then run what CI runs
```

It needs `rustup`, `uv`, and network access. It never commits. It exits 0 on success, 1 when `--check` finds something stale, and 2 on any error, so a failed check is never mistaken for a stale one.

`--check` changes no tracked file, though it does install the pinned toolchain if that is missing. It does not run the build or the tests.

Run it before starting a piece of work, not in the middle of one, and commit the result on its own.

## When it fails

Release lookups finish before any tracked file is written. The toolchain download and `cargo update` come after, so those can leave a partial refresh.

| Failure | What was written | What to do |
|---|---|---|
| `rustup is not on PATH` or `Tools do not match` | Nothing, unless it happens after an `Updated` line | Fix the [machine setup](#machine-setup) |
| A lookup fails | Nothing | Retry. GitHub limits anonymous API requests per hour |
| `cannot pin`, or an unsupported dependency | Nothing | Write the action or dependency in the form the message asks for, or extend the script |
| Toolchain download or `cargo update` | Toolchain, manifest, and workflows | Run the script again |
| Format, Clippy, test, or build | All updates | Fix the code and run the script again. New Clippy lints are the usual cause |

To abandon a refresh, discard the changed files with `but discard`.

The script's checks repeat the commands in [`ci.yml`](../.github/workflows/ci.yml); change both together.

## Holding a crate back

When a new release breaks the build and porting can wait, set its requirement in `Cargo.toml` to the last good version with `=`, and end the line with a reason:

```toml
crc = "=3.4.0" # hold: 4.0 drops the algorithm that puzzle codes use
```

The `=` is what stops `cargo update` from taking a newer release that a caret requirement would allow. The comment is what stops the script from rewriting the requirement.

Then run the script again. Both modes print each held crate. To release it, remove the comment and the `=`.

A transitive crate held back by its parent needs nothing. `cargo update --dry-run --verbose` lists any that have a newer release.

## Machine setup

Use `rustup`, not a distribution's `rust` package, which ignores `rust-toolchain.toml`. On Arch:

```sh
sudo pacman -S rustup       # replaces the `rust` package
rustup default stable       # for work outside this repository, including AUR builds
```

Cargo searches `~/.cargo/bin` before `PATH` for subcommands such as `clippy` and `fmt`. Shims left there by an earlier rustup install can therefore run an old Clippy next to a new compiler. Remove them, but keep any programs that `cargo install` put there.

To confirm, run these in the repository. The version and commit must agree:

```sh
rustc -V && cargo clippy -V && cargo fmt --version
```
