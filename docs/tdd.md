---
title: "NetWalk: Technical Design"
status: draft
date: 2026-12-20
scope: Architecture and technology choices for the Rust implementation
see_also: prd.md
---

# NetWalk: Technical Design

This document describes how the Rust implementation is built. The [PRD](prd.md) defines what the game does and takes precedence wherever the two disagree.

The choices that most affected the outcome, and the reasons for them, are collected under [Settled Decisions](#settled-decisions).

## Summary

- A **pure core** holds every rule. It is deterministic and performs no I/O.
- A **session** wraps the core. One thread owns the game and handles one message at a time.
- **Frontends** are thin. They send requests and draw what they receive, and they never link to the core directly.
- The session is embedded in whichever program starts the game. A standalone host runs the same session without a display.
- It is written in Rust, with plain threads and channels instead of an async runtime.

```mermaid
flowchart LR
    TUI[Terminal frontend] <-->|in-process channels| S
    R[Remote interactive client] <-->|local socket| S
    S -->|latest state only| P[Publisher] --> O[Observers]
    subgraph Host program
        S[Session thread] --> C[Pure core]
        S --> F[Storage]
        S <--> G[Generation worker]
        P
    end
```

At any moment, only one of the two interactive clients shown can hold control.

### Why This Shape

Determinism is the requirement that drives most of the others: replays, tests, puzzle codes, and scripts all need the same input to give the same result. Keeping time, randomness, and I/O outside the core makes that a property of the design instead of a habit.

Alternatives considered:

| Alternative | Why not |
|---|---|
| Entity-component system or game engine | Built for many independent moving things. This is one board that changes when the player acts |
| Game loop in the core | Nothing happens between actions. Only an animating frontend needs frames |
| Full event sourcing with separate read models | The action log already gives replay and recovery. The rest is overhead at this size |
| Async runtime | There are few connections, and one thread each is simpler to read and debug |

## Platforms

1. **Linux** is the primary target.
2. **macOS** comes second. Continuous integration (GitHub Actions) builds and tests it from the start, so that Linux-only assumptions do not build up.
3. **Windows** may never be supported. Platform-specific code stays in `netwalk-session`, but no other effort is made for it.

## Workspace

A Cargo workspace, with crate boundaries enforcing the architecture:

| Crate | Responsibility | May depend on |
|---|---|---|
| `netwalk-core` | Rules, levels, generator, solver, scoring, puzzle codes, and the snapshot and replay formats | No other workspace crate |
| `netwalk-protocol` | Message types shared by the session and its clients | No other workspace crate |
| `netwalk-session` | Session thread, clock, storage, recording, and both ends of each transport | `core`, `protocol` |
| `netwalk-tui` | Terminal frontend | `protocol` |
| `netwalk` | The executable: command line, configuration, and wiring | All of the above |

Two consequences are worth protecting:

- **A frontend cannot reach around the session**, because it has no dependency on the core. The host program gives it a function that opens a connection and returns two things: a channel for sending requests, and a function that waits for the next message. The frontend does not know whether the session behind them is embedded or remote, and it calls the function again if it needs to reconnect.
- **The core can be refactored without breaking clients**, because the protocol has its own types. The session translates between them. This costs some mapping code.

### Enforcing Purity

`netwalk-core` is declared `#![no_std]` and uses only `core` and `alloc`. The compiler then rejects any use of files, clocks, threads, or sockets in the crate. It also removes the standard `HashMap`, whose random iteration order is an easy way to lose determinism; `BTreeMap` takes its place.

This is a strong guardrail, not a proof. A contributor could still add `extern crate std` or an impure dependency, so new core dependencies deserve scrutiny. Tests may use the standard library.

A throwaway prototype confirmed that the approach works, and that reading the clock fails to compile. The workspace repeats the check with `chacha20`, which replaces the prototype's `rand_chacha`: it builds in the core, and a test pins its ChaCha8 output for a given key and stream.

Continuous integration also builds the core for `thumbv7m-none-eabi`, a target that ships no `std`. A dependency that quietly requires `std` therefore fails the build instead of passing on the development machine.

## Core

### Domain Types

Types follow the PRD's vocabulary. Each validates its input when constructed, so the rest of the code never handles an invalid value.

| Type | Notes |
|---|---|
| `Piece` | A non-empty set of open sides, stored in the low four bits of a byte. Rotation is a four-bit rotation |
| `Pos` | Column and row, counting from zero at the top left |
| `Board` | Size, wrap setting, server position, and an optional piece per cell. Fields are private |
| `LevelRules` | The generation rules alone. A `Level` adds an identifier, name, and description |
| `Puzzle` | Starting board, par, and puzzle code |
| `PlayTime` | Elapsed play time in whole milliseconds |
| `Game` | Board, annotations, moves, status, undo history, and action log |
| `Action`, `Event`, `Refusal` | What a player attempts, what happened, and why an attempt was turned down |

Liveness is computed from the board by a flood fill from the server. The result may be cached after each move, but it is never accepted as input.

### Applying Actions

```rust
impl Game {
    pub fn apply(&mut self, action: Action, at: PlayTime) -> Result<Vec<Event>, Refusal>;
}
```

- **Mutation stays contained.** `&mut self` means that the caller has exclusive access, so updating in place is as predictable as returning a new value, and avoids copying the board and history.
- **A refusal changes nothing.** All checks come before the first change.
- **Time is an argument.** `at` is the elapsed play time. Every accepted action, including one with nothing to do, moves the game's latest time forward to `at`, and the time check comes before every other check. The clock freezes at a win.
- **Matching is exhaustive.** Matches on `Action` have no catch-all arm, so adding an action fails to compile until every case is handled.

| Situation | Result | Logged | Undo step |
|---|---|---|---|
| Piece rotated or annotation changed | Events | yes | yes |
| Undo | Events | yes | removes one |
| Pause or resume | Events | yes | no |
| Nothing to do: four-way piece rotated, annotation unchanged, undo with no history, pause while paused, or resume while playing | No events | no | no |
| Locked piece rotated, board action or undo while paused, any action after a win, an action on an empty cell or outside the board, or a time earlier than the last accepted action | Refusal | no | no |

Undo history holds the previous value of whatever changed. A bulk annotation action stores all its changes as one step.

### Scoring

Scores use integer arithmetic, so that every machine agrees. With times in milliseconds, the PRD's formula becomes:

```text
numerator   = 2000 × par × target
denominator = moves × (target + elapsed)
score       = (2 × numerator + denominator) / (2 × denominator)
```

The division rounds down, which makes the whole expression round to nearest. Intermediate values use 128 bits. The target time is 3000 milliseconds for every piece that is not four-way, the server included. Efficiency and speed are also available on their own, each in thousandths rounded to the nearest, for the results screen. The score is computed from the exact values, not from those rounded ones. A game with no par, or no moves, has no score.

### Randomness

The generator uses ChaCha8 from the `chacha20` crate, whose output is reproducible across machines. The `rand` project is moving to this crate and expects to discontinue `rand_chacha`. The session obtains a seed from the operating system and passes it in.

- **The key is defined here, not by a library helper.** ChaCha needs 32 bytes: the 8-byte seed in little-endian order, followed by zeros.
- **Range selection is our own small function.** The `rand` crate's helpers can produce different values after an upgrade, which would silently change every puzzle.
- **Each attempt uses its own random stream**, chosen by attempt number. Attempts are independent of how much randomness earlier ones used.

### Generator

The generator follows the PRD's steps. Each attempt grows a tree, checks the empty-cell rule, and then checks uniqueness when required. A failed check moves on to the next attempt. Repair is not included.

The core exposes one attempt at a time, and the caller loops over attempt numbers until one succeeds or the limit is reached. The generation worker can therefore check for cancellation between attempts without the core knowing about threads. Canceling never affects which puzzle a seed produces, because it only discards the result.

The order of random draws is fixed. A random server takes its column and then its row, each from the inner cells. Growth then repeats: pick a frontier piece, remove it from the frontier if it is full or has no empty neighbor, and otherwise pick one of its empty neighbors in north, east, south, west order. A level with empty cells stops growing when a tenth of the cells, rounded to the nearest, remain empty, and a level without them rejects the attempt if any cell is left. Scrambling draws a turn count from zero to three for every piece in row-major order, four-way pieces included, and draws again if every piece is live. Range selection discards values below `2^32 mod n` so every result is equally likely.

Work is limited by the number of attempts, solver steps per attempt, and scrambles per board. Their values were set by measurement before the first golden puzzles were recorded (200 attempts, 10 million solver steps, 64 scrambles; see decision-0013 for the evidence and `examples/measure.rs` to repeat it), and they must keep a single attempt short enough for canceling to feel prompt.

The limits are part of the generator's definition: changing any of them can change which puzzle a seed produces, and so requires a new generator version. **The same is true of the solver's deduction order and the way it counts steps.** A better solver can settle a board that used to reach the limit, so that an earlier attempt succeeds. Golden tests rarely catch this, because few boards reach the limit.

Golden tests hold the expected puzzle for a fixed set of codes. If one fails, either the change was a mistake or the generator version must increase.

### Solver

```rust
pub enum Outcome {
    NoSolution,
    Unique(Solution),
    Multiple(Solution, Solution),
    LimitReached(Option<Solution>),
}
```

The solver takes the board's shapes and ignores their current orientation. Each cell starts with a small set of possible orientations, with duplicates from symmetry removed.

1. Apply the side-agreement, loop, and sealed-group rules until nothing changes. A union-find structure tracks which pieces are already connected.
2. Try each remaining orientation, and drop those that lead to a contradiction.
3. If undecided cells remain, branch on one with the fewest options, and stop after finding a second solution.

Work is counted in steps: one each time side agreement examines a cell, whether or not that narrows it, one per piece each time the loop and sealed-group rules run over the whole board, one for each orientation the try-each-orientation rule assumes, and one for each search node. The queue is first in, first out: it starts with every cell in row-major order, and a narrowed cell then queues its neighbors in north, east, south, west order, skipping any already queued. The sealed-group rule also forces the only remaining way out of a group, and the search picks the undecided cell with the fewest options, first in row-major order among equals. Each of these is part of the generator's definition.

`LimitReached` is a separate outcome so that a caller cannot mistake it for an answer. It includes the first solution, if one was found before the limit.

### Puzzle Codes

A puzzle code packs the code format version, generator version, width, height, rule flags, seed, and a checksum into 15 bytes. In Crockford base32 that is 24 characters, shown in groups of four. The alphabet avoids easily confused letters, and the checksum catches typing mistakes.

- Width and height each take one byte. The maximum board size is 64×64.
- The flags hold each yes-or-no rule and the server placement. The checksum is 16 bits.
- The bytes are, in order: the code format (1), the generator version, width, height, the flags, the seed in little-endian order, and the checksum in big-endian order. The flags are, from the lowest bit: wrap, four-way tiles, four-way server, unique, empty cells, random server. Bits above those must be zero. The checksum is CRC-16/IBM-3740 of the first 13 bytes.
- Decoding accepts any case, ignores spaces and hyphens, and reads `O` as zero and `I` or `L` as one. Problems are reported in this order: length, character, checksum, format, flags, size. The checksum comes before everything it protects, so a typo is reported as a typo.
- A replay can start from a code with `start puzzle CODE`. The puzzle is made when the script is loaded, which fails for a code from another generator version, because no board is stored.
- Only the current generator version is supported. An older code is refused with a message that says so. Only generating is refused: reading a code out of a snapshot, recording, or suspended game still works, because those also store the board.

### Text Formats

Snapshots and replays are parsed in the core, which takes and returns strings. Reading files is the session's job. Both formats are line-based, so they use a small hand-written parser instead of a parsing library.

The PRD leaves the exact syntax to the implementation. This design adds to its examples:

- **Times allow up to three decimal places** and are always written with three. Rounding to tenths would change scores on replay.
- **Snapshot lines are keyword-first.** After `snapshot 1`, the lines `wrap`, `server`, `moves`, `time`, `par`, `puzzle`, and `board` each appear at most once, in any order, and `wrap`, `server`, and `board` are required. Missing `moves` and `time` mean zero. `locked` and `tentative` may repeat and list several positions each. Blank lines are ignored.
- **Board rows are indented, and `·` is an empty cell.** Rows are the lines that follow `board` and start with whitespace. A blank line ends the board.
- **`not live` is checked for syntax and then ignored**, because liveness is always recomputed.
- **`par` is at least one**, and `board` takes no value. A puzzle code may not contain control characters, and error messages escape them, so that printing a snapshot's text cannot drive a terminal.
- **The `puzzle` line keeps the code as written**, trimmed. Decoding arrives with puzzle codes.
- **Snapshots can be embedded** between `start snapshot` and `end snapshot`, so that recordings and suspended games are single files. When a script names a file instead, the session reads it and passes its text to the core.
- **Times and move counts continue from the starting snapshot**, instead of restarting at zero.
- **A `rules` line records the version of the game rules.** Recordings and suspended games always include it. A handwritten script may omit it, which means the current version. The generator version does not cover a change to how moves or wins work.
- **An `origin` line records whether the game began as a puzzle or a snapshot**, for suspended games. Both may contain a puzzle code, but only the first can be ranked. A `level` line keeps the level's identifier, when there is one.
- **An `elapsed` line closes a suspended game**, because time passes after the last action.
- **Replay lines are keyword-first, like snapshots.** After `replay 1` come the optional `rules`, `origin`, and `level` lines and the required `start` line, all before the first action. Then come actions and expectations, one per line, and an optional closing `elapsed`. Nothing may follow `elapsed`. Blank lines are ignored.
- **An action is an optional time followed by its words:** `rotate COL,ROW left|right`, `mark COL,ROW none|tentative|locked`, `lock tentative`, `clear tentative`, `clear marks`, `undo`, `pause`, or `resume`. A first word containing a colon is the time.
- **An expectation is `expect` followed by** `live POS...`, `not live POS...`, `won`, `not won`, or `moves N`. A position that holds no piece is a failed expectation, so a typo cannot pass quietly.
- **An omitted time is resolved by whoever plays the replay**, because it depends on the game's starting time, which a named snapshot file supplies. The parser keeps it absent.
- **A named snapshot is the rest of the `start snapshot` line,** so the path may contain spaces. Errors inside an embedded snapshot report the replay's line number.
- **`expect refused`** states that the action on the line before it should be turned down. The parser attaches it to that action, and rejects it anywhere else. The script fails if the action is accepted, and an action without it fails the script if refused.

Snapshot boards follow the same size limits and server placement rule as levels.

## Session

### Threads

| Thread | Work |
|---|---|
| Main | Runs the frontend, or waits for shutdown in the standalone host |
| Session | Owns the game, clock, storage, and client list |
| Generation worker | Runs one generation, then reports back |
| Publisher | Encodes the latest state for observers |
| Signals | Turns termination signals into shutdown messages |
| Listener and connection threads | Accept connections, and read and write for each client |

The frontend keeps the main thread because some platforms require windows to live there.

The session has a single inbox, a standard library channel. Requests, connections, disconnections, finished generations, and shutdown all arrive there. It waits with a timeout, so the same loop also handles periodic publishing. Because only this thread touches the game, the game needs no locks.

### Clock

The session measures play time and passes it to the core. The source is chosen when the session is created:

- **Real:** uses the system's monotonic clock and stops while paused.
- **Supplied:** advances only when told to, for tests and replay playback. Only code inside the host process can do this.

No protocol message carries a time from a client, so a remote client cannot influence the clock.

### Starting a Game

The source is checked before anything changes, so an unknown level, a bad code, or a bad snapshot is refused and the current game plays on. A snapshot needs no generation: it replaces the game at once, and the steps below about the worker do not apply.

1. A request to start a game while another is unfinished is refused, unless the request explicitly says to discard it. Every frontend must therefore confirm with the player. An interactive or host session that holds the suspended slot restores its game, paused, as soon as it starts, so the same rule protects a suspended game. A session without the slot ignores it.
2. The current game is paused, and generation runs on the worker. Until it finishes, updates show the status as generating, and start requests and game actions are refused as busy. Canceling and quitting are still accepted.
3. On success, the new game replaces the old one. If the client has left in the meantime, the new game starts paused. On failure or cancellation, the old game remains, paused.
4. The reply to the start request is sent only now, and says which of these happened. Other requests may be answered before it.

### Interactive Clients

The session grants control to one client at a time, as the PRD requires. An embedded frontend uses the same path as a remote one.

Replies go through a bounded queue. State updates use a single slot that always holds the latest one, as they do for observers, so a briefly stalled client misses intermediate updates instead of falling behind. Both live in one small type, the `Outbox`: a mutex and condition variable around the queued replies and the latest update. Every client has one, whether embedded, remote, or observing. It exists because the standard library cannot wait on two channels at once. If the reply queue fills, the client is treated as lost: the session disconnects it and pauses the game. A stalled client can never block the session.

The reply queue holds 64 messages, and a waiting reply is delivered before a waiting update. A second greeting, or a request before the greeting, ends the connection. An embedded client also disconnects by dropping either end.

An embedded frontend that loses control this way opens a new connection and asks for it again once it recovers.

### Observers

After each change, the session places the latest visible state in a single shared slot and moves on. The publisher takes whatever is there, encodes it once, and offers it to each observer's own slot. A newer update replaces an unsent older one.

The session does the same small amount of work whether there are no observers or many. Slow observers skip updates, which is the behavior the PRD asks for. When nothing changes, the state is published once per second.

Observers are capped at a fixed number, so that a misbehaving program cannot exhaust the host's threads. Connections that have not finished their greeting have a separate cap and a deadline. An observer over the cap is told so in a refusal that names the limit, and is then disconnected. The cap is a constant, not a setting, and a refused attach changes nothing for anyone else. The observer cap does not apply to the interactive client. The cap on unfinished greetings applies to every socket connection, because a client's role is unknown until it greets, so a remote player may have to wait for the greeting deadline. An embedded frontend is affected by neither.

### Scripts and Playback

`netwalk run` always plays its script inside a session, where the replay runner holds the interactive role. Observers can therefore attach to any script, at any pace. Only unit tests call the core directly.

The runner is part of `netwalk-session`. It drives the session with an internal *step* message, which is not part of the protocol and cannot arrive from a client. A step is one of:

- **An action with its time**, and whether it should be refused. They travel together, because sending them separately could stamp an action with the wrong time and make results vary between runs.
- **An expectation.** The session checks it against the game itself. The runner could not do so reliably from outside, because state updates may be skipped.

An action with no time happens at the game's latest time, which is the starting snapshot's time at first. An action that was turned down does not move it. A closing `elapsed` line is reported as the final time unless the game was won, because a win stops the clock. The runner resolves this and sends the session a concrete time. When a step fails, playback stops there. The report shows the game as a snapshot, using a resumed copy when the game is paused, because a paused game cannot be saved.

Playback runs at full speed by default. `--pace` sets a delay between actions. `--watch` shows the script in the terminal frontend, embedded as an observer, and uses a moderate pace unless one is given. Closing that display does not stop the script: it finishes at full speed and reports as usual, because an observer must never affect the result.

`netwalk run` exits with 0 if the script passes, 1 if an expectation fails or an action is unexpectedly refused, and 2 if the input is invalid. A failure prints the script's line number and a snapshot of the game. An internal fault, where the session stops unexpectedly, exits with 101. The pass line, the failure report, and its snapshot go to standard output. Diagnostics for invalid input go to standard error. Script and snapshot files larger than 64 MiB are refused before they are read. Paths are printed with control characters escaped. Scripts are trusted input: a named snapshot is read from wherever the path leads, so confine it before running scripts from untrusted sources. A snapshot file the script names is found relative to the script, not to the working directory.

### Shutdown

On a normal quit, terminal hangup, or termination signal (`SIGHUP`, `SIGINT`, or `SIGTERM`), the session suspends the unfinished game before exiting. Playback and test sessions never do. During generation, the previous game is the one suspended. The session saves first, and only then abandons the generation and answers its start request as canceled. If the quit is refused, the generation continues.

If the game cannot be saved, because writing fails or another session holds the suspended slot, a quit request is refused with the reason. The frontend then offers to quit without saving, which sends the request again with an explicit instruction to discard the game. The session then exits without trying to save. An earlier save of the same game is left in place, so the next launch returns to that point instead of losing everything, and the frontend says so. A signal leaves no one to ask, so the session hands the problem to the host, which logs it and exits with an error. The host asks the session to watch for signals. A repeated signal is ignored for five seconds, because a hangup can arrive twice at once, and after that it takes its default action, so a stuck program can still be stopped. It does so at once when the session has already ended.

In an attached frontend, the quit control only disconnects, which pauses the game and leaves the host running. The host ends on a signal, or on a quit request sent by another kind of client, such as a script.

## Protocol

Messages are JSON, one per line. This can be inspected with ordinary tools and is easy to support from Python or a browser.

```text
→ {"type":"hello","protocol":1,"role":"interactive"}
← {"type":"welcome","protocol":1,"session":"4f2a"}
→ {"type":"action","id":7,"action":{"rotate":{"x":2,"y":0,"turn":"left"}}}
← {"type":"accepted","id":7,"update":42,"events":[{"rotated":{"x":2,"y":0}}]}
← {"type":"update","number":42,"status":"playing","moves":8,"elapsed_ms":15230,"board":{...}}
```

- **The client speaks first.** Until a valid greeting arrives, the session sends nothing except a `rejected` message that gives the reason and the supported version. The connection is then closed.
- **Unknown keys in a client message are errors**, so a time, or a misspelled option, cannot be silently ignored.
- **An accepted reply carries at most one extra key**, named for what it holds: `events`, `levels`, `scores`, or `snapshot`. A refused reply carries `refusal`, a word such as `"busy"` or an object such as `{"locked":{"x":2,"y":1}}`.
- **Every request gets one reply**, either accepted or refused, matched by `id`. An `id` belongs to one connection and is not remembered afterward. If a connection is lost, the session does not resend replies or recognize a repeated `id`. A reconnecting client compares its last action with the next update, which carries the complete visible state (status, moves, annotations, and the board unless paused), and decides from that whether the action took effect before sending it again. Some actions cannot be told apart this way, such as pausing while already paused, and repeating them is harmless. An accepted reply lists the events it caused, and gives the number of the first update that includes its effect, because replies and updates travel separately.
- **Snapshots are a request.** The reply contains the snapshot text, and the client decides where to save it. The request is refused whenever updates omit the board, which includes while generating.
- **Updates carry the complete visible state** and a sequence number. All clients receive the same updates. While paused, the board is absent.
- **The board is sent as rows of text**, using snapshot notation for pieces and parallel rows for liveness (`#` or `.`) and annotations (`L`, `?`, or `.`). This keeps large boards compact.
- **The JSON form is fixed by golden tests** in `crates/netwalk-protocol/tests/golden.rs`.
- **An incompatible protocol version is refused**, and the reply states the supported version.
- **Incoming lines have a maximum length**, and the greeting has a deadline.

Within one process, the same Rust types travel over channels without being encoded.

### Requests

Only the interactive client may send these. An observer that sends anything after its greeting is disconnected.

| Request | Accepted reply contains |
|---|---|
| Action: rotate, annotate, bulk annotation, undo, pause, or resume | Events |
| Start a game from a level, puzzle code, or snapshot text, optionally discarding an unfinished game | Nothing further. Sent when generation ends |
| Cancel generation | Nothing further. The start request is then refused as canceled |
| List levels | Identifier, name, description, and rules of each level |
| High scores for a level | The ranked entries |
| Take a snapshot | Snapshot text |
| Turn recording on or off | Nothing further |
| Quit, optionally discarding an unfinished game | Nothing further. The session then ends |

### Updates

| Field | Notes |
|---|---|
| Number | Increases with every update |
| Status | No game, generating, playing, paused, or won |
| Board, liveness, annotations | Absent while paused or generating |
| Moves, elapsed time | Always present when there is a game |
| Clock running | False while paused or generating, without a game, after a win, and whenever the clock is supplied instead of real |
| Recording | Whether games are being recorded |
| Level, par, puzzle code | When known |
| Result | After a win: score, efficiency, speed, and rank, as far as each applies |
| Warnings | Everything currently wrong that the player should know, such as a skipped level, a recording that stopped, or a suspended slot held by another session |

Warnings are part of the state instead of separate messages, so a lost update cannot lose one.

## Transports

### Local Socket

A Unix domain socket, using the standard library. It works on Linux and macOS. Windows would need named pipes behind the same internal interface.

- Every session started by `netwalk`, `play`, `run`, or `host` listens by default. With `--listen`, failing to open the socket is an error instead of a warning.
- Sockets live in `$XDG_RUNTIME_DIR/netwalk/`, one per session. If that variable is unset, as is normal on macOS, a per-user directory under `$TMPDIR` or `/tmp` is used. Names are kept short, because operating systems limit a socket's path to roughly 100 bytes.
- The directory must be a real directory, owned by the current user, with access for that user only. The standard library cannot report the current user's ID without `unsafe` code, so `rustix` provides it. This check is what keeps other users out.
- `netwalk sessions` lists running sessions by greeting each socket as an observer. Sockets that refuse connections are skipped, and removed the next time a session starts. Opening a socket and removing dead ones both happen under one directory-wide lock, so a session that is still starting cannot lose its socket.

### Network

WebSocket, because browsers support it. It carries the same messages. It is off by default and comes after the first release. `tungstenite` cannot read and write one connection from separate threads, so each WebSocket needs a single thread that alternates between them, using a read timeout.

Listening only on the local machine is not sufficient protection: any website open in the player's browser can attempt to connect to a local port, and so can other users on the machine. Therefore:

- **A token is always required**, even from the same machine. It is random, created per session, and sent in the greeting, because browser scripts cannot set WebSocket headers. The session writes it to a file next to its local socket, in the owner-only directory described above, with access for that user only. It also prints it once to the real standard error, before a frontend takes the terminal, and never logs it. The file is removed when the session exits, and stale ones are removed with dead sockets. If the directory fails its checks, the network transport does not start, because the token would have nowhere safe to go. The player or a launcher script passes the token to the client, so only someone who could already reach the local socket can obtain it.
- **The browser's `Origin` header is checked** against an allowed list. Clients that are not browsers send no such header, and rely on the token alone.
- **The first version accepts connections only from the same machine.** Remote use goes through an SSH tunnel. Listening more widely would expose the token and the game in plain text, so it waits for a decision on encryption.

### Guards and Failure

| Guard | If it fails |
|---|---|
| Socket directory ownership and permissions | Closed: no socket. The game continues with a warning, or stops if the socket was explicitly requested |
| Network token or origin | Closed: the connection is refused before any game data is sent |
| Protocol version, line length, greeting deadline | Closed: the connection is dropped, after a refusal message where possible |
| Observer limit | Closed to new observers. The interactive client and existing observers are unaffected |
| Suspended game is unreadable | The file is set aside and reported, and play continues |
| Suspending fails | A quit request is refused until the player agrees to discard the game. On a signal, the problem is logged and the program exits with an error |
| High scores are unreadable | The file is left untouched, and scores are not saved until it is fixed |
| Configuration is invalid | The program stops and names the problem |
| A custom level is invalid, or repeats an identifier | That level is skipped with a reason, and the rest load |
| The custom levels file is not valid TOML | No custom levels load. The game continues with a warning |

## Storage

Locations follow the XDG conventions on both Linux and macOS:

| File | Location | Format |
|---|---|---|
| Settings | `config/netwalk/config.toml` | TOML |
| Custom levels | `config/netwalk/levels.toml` | TOML |
| High scores | `data/netwalk/scores.json` | JSON, versioned |
| Suspended game | `state/netwalk/suspended.replay` | Replay text |
| Saved snapshots | `data/netwalk/snapshots/`, named by date and time | Snapshot text |
| Recordings | `state/netwalk/recordings/` | Replay text |
| Logs | `state/netwalk/` | Text |

- **Replacing a file is atomic.** New content is written to a temporary file in the same directory, flushed to disk, then renamed over the old one.
- **Locks are held on separate lock files** that are never renamed or deleted. Locking the data file itself would fail, because replacing it leaves other programs waiting on the old copy.
- **High scores are read, changed, and written while holding their lock**, because two sessions can finish at once. Each entry gets the player name from the host's settings file and the date from its system clock. Entries are keyed by level identifier and packed level rules, so changing a level's rules starts a new table without deleting the old one. The date is the day in UTC, because local time would need another dependency. A table keeps every entry, and entries equal in score, time, and date stay in the order they were made. The warning about an unreadable file appears at startup and lasts until the file can be read again. The warning about a failed write lasts until a later score is written. A session waits at most two seconds for that lock, and then reports that the score was not saved. Nothing larger than the 64 MiB read limit is written.
- **A suspended game is a replay.** Restoring it plays the log through the core, which rebuilds the undo history with no separate save format. The restored game is always paused. It starts from the stored snapshot, so a new generator version does not break it. A different rules version does, and the file is then set aside. It is deleted only after the game is won or replaced. A file that cannot be restored is renamed with a `.bad-N` suffix, using the first number not taken, so nothing is overwritten. If it cannot be renamed, the session leaves the slot alone.
- **Only one session may use the suspended slot.** The first takes its lock and holds it. Later ones can play, but warn at startup that they cannot restore or suspend a game.
- **Recordings are written one whole line at a time** as actions happen. The session applies an action, then writes its line straight to the file with no buffering that outlives the call, before it handles the next message. The write is the commit point: a program crash loses at most the one action that was being applied, and a recording that ends in a partial line is read up to the last whole line. A power failure could lose the last few lines, because the file is not synced after every action. Only actions that change the game are written, because refused attempts and no-ops leave the game as it was. Turning recording on partway through a game first writes the starting position and every action so far. If writing fails, recording stops with a warning and the game continues. Each game has its own file, named by its UTC date and time. The start and earlier actions are written atomically, so only an appended line can be partial. An unterminated last line that cannot be parsed is dropped from a file that has a `rules` line and only actions; any other script keeps its error.

Command-line options override the settings file, which overrides the defaults. The file has two keys: `player`, a name of 1 to 32 printable characters that defaults to the login name, and `record`, which defaults to `false`. Unknown keys are errors. A missing file means the defaults.

A lock file has the data file's name with `.lock` appended. A replaced file is readable by its owner only.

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
four_way_server = true
server = "random"
unique = true
empty_cells = false
```

Only `id`, `name`, `width`, and `height` are required. A missing `description` is empty, and a missing rule takes the default of a plain bounded board: `wrap = false`, `four_way_tiles = true`, `four_way_server = true`, `server = "centered"`, `unique = true`, and `empty_cells = false`. An `id` is 1 to 32 letters, digits, hyphens, or underscores. Names and descriptions are single lines of printable text.

Unknown keys are errors, so that a misspelled rule is not silently ignored. The file is first parsed as generic TOML, and each level is then converted separately. Converting the whole file at once would let one bad level reject the rest. Built-in levels use the same format, compiled into the program, and their identifiers cannot be reused. The core reads the generic TOML with the `toml` crate, which works without the standard library, and returns the levels that loaded together with a list of skipped ones and the reason for each. Text that is not valid TOML returns an error and no levels.

A puzzle code contains rules but no level name. When its rules match a known level, the game counts toward that level's scores. If several match, built-in levels come first, then custom levels in file order. A game started by choosing a level always belongs to that level. Otherwise it is scored but not ranked.

## Terminal Frontend

The first frontend runs in the terminal. It needs no graphics library, works over SSH, and is a natural fit for a grid of line-drawing characters. It uses `ratatui` for layout and `crossterm` for input.

- **It looks like a game, not a text dump.** Color, Unicode line drawing, and icons are all used freely. There is no ASCII or monochrome mode.
- **Boards have two sizes**, described below. The larger is used when it fits, and the player can switch. A board that does not fit even at the compact size scrolls to follow the selected cell.
- **A status line** describes the selected cell in words.
- **The wrap hint** highlights the opposite edge cells when an edge cell is selected on a wrapping board.
- **Mouse and keyboard are both complete.** See [Controls](#controls).
- **It redraws only when something changes**, except while win pulses are animating. The visible clock counts as a change. When an update says that the clock is running, the frontend advances the display itself, because updates alone would make it appear to skip seconds.
- **High scores and results have their own screens.** Warnings appear in the status line until dismissed.
- **The terminal is always restored**, including after a panic. A panic on the drawing thread restores it at once. A panic on another thread, such as the session's, is held and printed after the frontend has given the screen back.
- **A lost connection is opened again once.** A connection that closes before its welcome means that the session has ended, and the frontend exits.
- **Logging never stops the game.** If the log file cannot be opened, nothing is logged and the status line says so.

The frontend also has one inbox and one loop. The inbox is a small bounded channel that two threads feed: one forwards key and mouse events, and the other forwards messages from the client's `Outbox`. When the channel is full, only the forwarding threads wait, and the `Outbox` goes on replacing old updates with new ones.

### Controls

These are a starting point, defined in one table in the code.

| Action | Keyboard | Mouse |
|---|---|---|
| Select | Arrows or `h` `j` `k` `l` | Point |
| Scroll a board that does not fit | Follows the selection | Wheel, with Shift for sideways |
| Rotate left, right | `a`, `d` | Left click, right click |
| Lock or unlock | Space | Middle click steps through tentative, locked, and unmarked |
| Tentative mark | `t` | As above |
| Lock all tentative, clear all tentative, clear all marks | `L`, `T`, `X` | Footer buttons |
| Undo, pause, switch size, new game, help, quit | `u`, `p`, `z`, `n`, `?`, `q` | Footer buttons |
| Save a snapshot, turn recording on or off, high scores | `s`, `r`, `H` | Footer buttons |
| Cancel generation, dismiss a warning, close a screen | Escape | On-screen button |

On a wrapping board the keyboard moves the selection across the edges. Ctrl-C quits like `q`. The status line answers a refused request until the next command, and then returns to the oldest warning not yet dismissed.

After a win, selecting a piece with a click, Space, or Enter launches another pulse. The results screen waits for the first pulse to end, so that the pulse is seen. On a board with long paths a pulse lights several distances at once, so that it never takes more than about three seconds.

Choosing a game, confirming a replacement or an unsaved quit, results, high scores, and help are screens drawn over the board. A screen does not pause the game. A game is chosen from the list of levels, by typing a puzzle code, or by typing the path of a snapshot file. Without a game, the list opens by itself.

The host program reads that file for the frontend, and tells the frontend where to save snapshots. As an observer, the frontend sends nothing after its greeting and offers only the controls that affect its own display: selecting, scrolling, switching size, help, and quit.

### Board Appearance

The target font is FiraCode Nerd Font, which the player's terminal must supply. Every symbol below was confirmed to exist in it. Both sizes were checked in Ghostty 1.4 with the font's Mono version at 12 points, and approved. Ghostty draws box characters itself, so they join cleanly across cells. The exact colors are a starting point.

| Element | Full size | Compact size |
|---|---|---|
| Cell | 5 columns × 3 rows | 3 columns × 1 row |
| Dead cable | Light lines (`─ │ ┌ ┼`) in gray | Same |
| Live cable | Heavy lines (`━ ┃ ┏ ╋`) in a bright color | Same |
| Terminal | Light bulb on a cable: outlined when dead, filled and lit when live (`md-lightbulb_outline`, `md-lightbulb`) | A short line stub |
| Server | Server icon on a colored block (`md-server`) | Double lines (`═ ║ ╔ ╬`) in the server's color. A single open side uses a triangle pointing out of it (`▲ ▶ ▼ ◀`) |
| Locked | Tinted cell with a padlock in the corner (`md-lock`) | Tinted cell |
| Tentative | Differently tinted cell with a question mark in the corner (`md-help`) | Differently tinted cell |
| Selection, wrap hint | Cell background brightened, whatever its tint. Selection brightens more than the wrap hint, but not so much that dead lines fade | Same |

The compact size drops icons because an icon would cover the lines that show which way a piece points. It fits every built-in level in an 80×24 terminal. At full size, a 10×9 board needs 50×27 plus room for the status line.

- **Power, terminals, and the server never depend on color alone**, as the PRD requires. Line weight and shape show them too. Marks have icons at full size, but differ only by tint at the compact size. The status line also names the selected cell's mark.
- **At the compact size, background color means annotation.** Selection and the wrap hint only brighten it, so a locked, selected server still shows all three.
- **Line weight is a weak signal on its own.** Heavy lines are only about three times as thick as light ones. Color and the filled bulb carry most of the difference, and weight backs them up.
- **A triangle does not reach the cell edge**, so a single-side server pointing up or down leaves a small gap before its neighbor's cable. This was accepted, because the server is meant to stand out.
- **Icons need room to the right.** In the standard version of the font, many icons are drawn wider than one column, although the terminal counts them as one. The layout therefore leaves the next column blank or part of the same colored block. The bulbs fit in one column, so cables can touch them. This also works with the font's "Mono" version, where every icon fits.
- **Colors come from a small named theme** in one place: live, dead, server, locked, tentative, and selection. It uses 24-bit color when the terminal reports support for it through `COLORTERM`, and 256 standard colors otherwise. Those are picked by hand, because the nearest match is the same gray for a locked cell, a tentative cell, and a selected plain one.
- **Symbols are defined in the same place**, so changing an icon is a one-line edit.

### Later Frontends

| Frontend | Connects by | Notes |
|---|---|---|
| Graphical (Rust) | Embedded or local socket | Toolkit undecided. `sdl3` is familiar from earlier work but needs a C library; `macroquad` and `egui` are the main alternatives |
| Python | Local socket | A good test of whether the protocol really is language-neutral |
| Browser | WebSocket | Always needs a running session |

## Command Line

| Command | Purpose |
|---|---|
| `netwalk` | Resume the suspended game, or choose a level |
| `netwalk play` | Start from a level, puzzle code, or snapshot |
| `netwalk host` | Run a session without a frontend |
| `netwalk attach` | Connect to a running session, as an observer by default |
| `netwalk sessions` | List running sessions |
| `netwalk run` | Play a script and report the result. `--watch` shows it, and `--pace` slows it down |
| `netwalk scores` | Print the high scores |
| `netwalk generate` | Print a new puzzle as a snapshot |

`netwalk generate LEVEL [--seed N]` or `netwalk generate --code CODE` prints the puzzle as a snapshot, with its par and puzzle code. Without a seed, one comes from the operating system. It exits with 0 on success, 1 when generation runs out of attempts, 2 when the level or code is invalid (including a code from another generator version), and 101 if the system supplies no seed. Only built-in levels can be named until custom levels are loaded from the settings directory.

`netwalk play [LEVEL]` takes a level, or `--code CODE`, or `--snapshot FILE`, and without any of them does what `netwalk` does. `--record` and `--player NAME` work with both, and override the settings file, which overrides the defaults. Settings, level, code, and snapshot file are checked before a session starts. Both exit with 0 after a normal quit, hangup, or termination signal, 1 when the game cannot be saved or the terminal fails, 2 when the settings or input are invalid, and 101 when the session stops unexpectedly. Without a signal watch they refuse to start, because a termination signal would then leave the terminal unusable.

`netwalk scores [LEVEL]` prints every level's table, or one. It exits with 0 on success, 1 when the scores cannot be read, and 2 when there is no such level.

Results go to standard output. Logs and diagnostics go to standard error, except while the terminal frontend is running, when they go to a file so that they do not corrupt the display.

## Dependencies

| Need | Choice |
|---|---|
| Reproducible randomness | `chacha20` |
| Operating system randomness | `getrandom` |
| Base32, checksum | `data-encoding`, `crc` |
| Error types | `thiserror` |
| Serialization | `serde`, `serde_json`, `toml` |
| Command line | `clap` |
| File locations, temporary files | `etcetera`, `tempfile` |
| Current user ID | `rustix` |
| Signals | `signal-hook` |
| Logging | `tracing`, `tracing-subscriber` |
| Terminal | `ratatui`, `crossterm` |
| WebSocket, when added | `tungstenite` |
| Property-based tests | `proptest` |

Channels, threads, file locks, and Unix sockets come from the standard library. `Cargo.lock` is committed. The toolchain and CI actions are pinned too; see [`dependencies.md`](dependencies.md).

## Error Handling

- Expected failures are values: a `Refusal` for a rejected action, and a specific error type for parsing, generation, and storage.
- Library code does not panic on bad input. `unwrap` and `expect` are disallowed outside tests by lint, with local exceptions that explain why failure is impossible.
- A panic is a bug. If the session thread panics, the frontend restores the terminal, reports it, and exits with an error.

## Testing

| Layer | Approach |
|---|---|
| Rules | Property tests over generated games, plus scripts in replay format for specific cases |
| Generator | Property tests for each structural rule, plus golden puzzles |
| Solver | Compared with brute force on small boards |
| Formats | Round trips, and arbitrary text never causes a panic |
| Session | Supplied clock and in-process clients, with no waiting on real time. Includes canceling a generation and failing to suspend |
| Protocol | Golden messages, and an observer that never reads |
| Frontend | Rendered to an in-memory terminal and compared with stored output |

Properties worth stating from the start:

- Undoing every step of an unfinished game restores the starting board, annotations, and move count.
- A refused action leaves the game unchanged.
- Rotation never changes the total number of open sides.
- Turning every piece back by its par cost wins a unique puzzle in exactly par moves. Other puzzles may be won sooner, by passing through another solution.
- Replaying a game's log reproduces the game.
- Every generated puzzle is solvable and starts unsolved. It is also unique when its level requires that.
- A session gives the same result with and without observers.

The PRD's self-test, generating puzzles and playing the solver's solutions, runs as an ordinary test with a small count and can be run longer on demand. It is `crates/netwalk-core/tests/self_test.rs`, and `NETWALK_SELF_TEST=COUNT` sets the number of puzzles for each level.

## Code Style

The code should teach as well as work. Prefer clear names, small functions, and plain data types over clever ones.

- Use the 2024 edition, `rustfmt` defaults, and Clippy's pedantic lints. Warnings fail the build in continuous integration.
- Forbid `unsafe` code throughout the workspace. Lint levels live in the workspace manifest, and every crate inherits them.
- Introduce a trait only when there are two real implementations, or when a test needs one.
- Avoid macros of our own, and explicit lifetimes where an owned value would do.
- Document every public item. Comments explain why, not what.
- Name intermediate values in dense arithmetic, such as scoring and generation.

## Build Order

Each step ends with something that can be run. Before the first, a throwaway program draws both board sizes in Ghostty, to settle the [board's appearance](#board-appearance) while it is cheap to change.

1. **Rules:** pieces, boards, liveness, actions, undo, and snapshots. The PRD's example can be loaded and won in a test.
2. **Replays:** scripts with expectations, and `netwalk run`. This includes a minimal session: the thread, inbox, supplied clock, and replay runner, without clients, storage, or sockets. Later steps can use scripts as tests.
3. **Puzzles:** solver, generator, par, scoring, puzzle codes, and `netwalk generate`.
4. **First playable version:** protocol, real clock, interactive client, storage, and the terminal frontend.
5. **Local clients:** socket, observers, `host`, `attach`, `sessions`, and `run --watch`.
6. **Later:** WebSocket and the other frontends, in any order.

The protocol types are designed in step 4, because the embedded frontend already uses them. Step 2 does not need them, because the runner's steps are internal to the session.

## Settled Decisions

These cover the first release. The open questions are listed [after the table](#open-questions).

| Decision | Choice | Why |
|---|---|---|
| Old puzzle codes after a generator change | Refused | Supporting them would mean keeping every old generator and solver working. The cost is that codes in old high scores stop being playable |
| Puzzle code that matches no known level | Scored, not ranked | A table needs a level to belong to. A player who cares can define a custom level |
| Maximum board size | 64×64 | Raising it later breaks nothing, but lowering it would. It is a cap, not a promise that a unique board of that size can be generated |
| Publishing interval when idle | Once per second | It is cheap, and observers catch up quickly. It is a constant, not a setting |

### Open Questions

| Question | Why it is open |
|---|---|
| Toolkit for the graphical frontend | Decided in its own task, after the terminal frontend exists |
| Encryption for network access beyond the local machine | The first version accepts only the same machine, so remote use goes through an SSH tunnel |
