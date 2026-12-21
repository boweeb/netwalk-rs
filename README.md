# NetWalk

A from-scratch Rust implementation of NetWalk, a single-player puzzle game. A server sits in a grid of cable pieces that are in the right places but may be turned the wrong way. Rotate pieces until every one is connected to the server.

> [!NOTE]
> This project is in early development. The workspace and its checks are in place, but there is no game yet.

## Highlights

- **Always solvable.** Puzzles are made by scrambling a known solution, and levels can require exactly one solution.
- **Thinking aids.** Lock pieces you're sure of, mark the ones you're not, and commit or abandon a whole chain of marks at once.
- **Scored on efficiency as well as speed.** Each puzzle has a par, and you can sometimes beat it.
- **Playable without a screen.** Scripts, tests, and other programs drive the game through the same interface as the terminal frontend. Observers can watch any running game.
- **Deterministic.** The rules live in a pure `no_std` core, so a puzzle code or replay always gives the same result.

## Requirements

- Linux or macOS
- A terminal with 24-bit or 256-color support and a [Nerd Font](https://www.nerdfonts.com/). Development targets Ghostty with FiraCode Nerd Font.

## Development

[`rust-toolchain.toml`](rust-toolchain.toml) pins the Rust toolchain, which `rustup` installs on first use. Before sending a change, run what continuous integration runs:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

To update the toolchain, crates, and actions, see [`docs/dependencies.md`](docs/dependencies.md).

## Documentation

- [Game design (PRD)](docs/prd.md): what the game does
- [Technical design](docs/tdd.md): how it is built
- Work is tracked with [Backlog.md](https://github.com/MrLesk/Backlog.md) in [`backlog/`](backlog/)
