# NetWalk

A from-scratch Rust implementation of NetWalk, a single-player puzzle game. A server sits in a grid of cable pieces that are in the right places but may be turned the wrong way. Rotate pieces until every one is connected to the server.

> [!NOTE]
> This project is in early development. The game is playable in a terminal. Watching or joining a running game from another program is not built yet.

## Highlights

- **Always solvable.** Puzzles are made by scrambling a known solution, and levels can require exactly one solution.
- **Thinking aids.** Lock pieces you're sure of, mark the ones you're not, and commit or abandon a whole chain of marks at once.
- **Scored on efficiency as well as speed.** Each puzzle has a par, and you can sometimes beat it.
- **Playable without a screen.** Scripts and tests drive the same session and rules as the terminal frontend.
- **Deterministic.** The rules live in a pure `no_std` core, so a puzzle code or replay always gives the same result.

## Requirements

- Linux or macOS
- A terminal with 24-bit or 256-color support and a [Nerd Font](https://www.nerdfonts.com/). Development targets Ghostty with FiraCode Nerd Font.

The font is required: the server, terminals, and marks are Nerd Font icons, and there is no plain-text fallback.

## Installing

Build and install from a clone with [`rustup`](https://rustup.rs/), which fetches the pinned toolchain on first use:

```sh
cargo install --path crates/netwalk --locked
```

## Playing

| Command | Does |
|---|---|
| `netwalk` | Resumes the suspended game, or asks for a level |
| `netwalk play normal` | Starts a level |
| `netwalk play --code CODE` | Starts the puzzle with this code |
| `netwalk play --snapshot FILE` | Starts from a saved position |
| `netwalk scores [LEVEL]` | Prints the high scores |
| `netwalk generate LEVEL` | Prints a new puzzle as a snapshot |
| `netwalk run SCRIPT` | Plays a replay script and reports the result |

The built-in levels are `newbie` (5×5), `normal` (10×9), and `nerd` (10×9, wrapping). `--record` records every game, and `--player NAME` sets the name on high scores. Quitting saves an unfinished game, and it comes back paused.

## Controls

| Action | Keyboard | Mouse |
|---|---|---|
| Select | Arrows or `h` `j` `k` `l` | Point |
| Rotate left, right | `a`, `d` | Left click, right click |
| Lock or unlock | Space | Middle click steps through tentative, locked, and unmarked |
| Tentative mark | `t` | Middle click |
| Lock all tentative, clear all tentative, clear all marks | `L`, `T`, `X` | Footer buttons |
| Undo, pause or resume | `u`, `p` | Footer buttons |
| Switch board size | `z` | Footer button |
| Scroll a board that does not fit | Follows the selection | Wheel, with Shift for sideways |
| New game, high scores, help | `n`, `H`, `?` | Footer buttons |
| Save a snapshot, turn recording on or off | `s`, `r` | Footer buttons |
| Cancel, close a screen, dismiss a warning | Escape | Footer button |
| Answer a question | `y`, `n` | Footer buttons |
| Launch another pulse on a solved board | Space or Enter | Click a piece |
| Quit | `q` or Ctrl-C | Footer button |

## Settings and Files

NetWalk follows the XDG directories on both Linux and macOS. `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, and `XDG_STATE_HOME` move them.

| Default location | Holds |
|---|---|
| `~/.config/netwalk/config.toml` | Settings |
| `~/.config/netwalk/levels.toml` | Custom levels |
| `~/.local/share/netwalk/scores.json` | High scores |
| `~/.local/share/netwalk/snapshots/` | Saved snapshots |
| `~/.local/state/netwalk/suspended.replay` | The suspended game |
| `~/.local/state/netwalk/recordings/` | Recordings |
| `~/.local/state/netwalk/netwalk.log` | The log |

Both settings are optional. An unknown key or a bad value stops the program and says what is wrong.

```toml
player = "Ada"   # Defaults to your login name
record = false
```

### Custom Levels

```toml
[[level]]
id = "torus"
name = "Torus"
description = "Wraps around, with a hidden server"
width = 12
height = 12
wrap = true
four_way_tiles = false
server = "random"
```

Only `id`, `name`, `width`, and `height` are required. A level that cannot be used is skipped with a warning. See [Custom Levels](docs/tdd.md#custom-levels) for every key and its default.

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
