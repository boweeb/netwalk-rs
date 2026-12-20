---
title: "NetWalk: Game Design PRD"
status: draft
date: 2026-12-20
scope: The game itself, independent of language, platform, and toolkit
---

# NetWalk: Game Design PRD

This document describes the game, not an application. It is meant to support a from-scratch implementation in any language.

## Concept

NetWalk is a single-player logic puzzle. A server sits within a grid of cable pieces, each in the right place but possibly the wrong orientation. The player rotates pieces until everything is connected to the server. There is no fail state.

### Pillars

- **One verb:** rotate. Everything else supports reasoning about rotation.
- **Always solvable:** puzzles are made by scrambling a known solution.
- **Immediate truth:** power flow updates after every move.
- **Thinking aids are first-class:** large boards depend on the player's marks.
- **Playable without a screen:** the whole game can be driven and observed by a program.
- **Reward efficiency as well as speed:** a score reflects how well a puzzle was solved, not only how fast.

## Domain Model

| Concept | Definition |
|---|---|
| **Board** | A W×H grid of cells, either bounded or wrapping (a torus) |
| **Cell** | A position on the board. Holds one piece, or nothing if the level allows empty cells |
| **Piece** | A non-empty set of open sides from {N, E, S, W}. Its shape is fixed; only its orientation changes. Every piece is either a tile or the server |
| **Tile** | Any piece other than the server |
| **Terminal** | A tile with exactly one open side. It is a shape, not a separate type |
| **Server** | The one piece that is the origin of all power. It occupies a single cell |
| **Connection** | Exists between adjacent pieces only when *both* have open sides facing each other |
| **Live** | Reachable from the server through connections. Always derived, never set directly |
| **Annotation** | A player's mark on a piece: none, tentative, or locked. A piece has only one at a time |
| **Level** | A named set of generation rules |
| **Puzzle** | A scrambled starting board, identified by level rules, seed, and generator version |
| **Game** | One attempt at a puzzle: current board, annotations, moves, undo history, elapsed time, and status |
| **Action** | Anything a player can do to a game: rotate, annotate, undo, pause, or resume |
| **Snapshot** | A readable text picture of a game at one moment |
| **Replay** | A starting position plus an ordered list of actions |
| **Par** | The moves needed to undo the scramble efficiently. A benchmark that can sometimes be beaten, as in golf |

### The Server

The server is an ordinary piece with a special role. It occupies one cell, and it rotates, locks, and takes marks like any tile.

The server is never on the edge of the grid, even when the board wraps. Within that constraint, the level chooses its placement:

- **Centered:** column `width / 2` and row `height / 2`, counting from zero and rounding down.
- **Random:** any non-edge cell, chosen uniformly from the puzzle's seed.

## Rules

1. A move rotates one piece by a quarter-turn in either direction.
2. Liveness is recomputed after every move.
3. The game is won when **every** piece is live, not just every terminal.
4. Winning ends the game: the board, clock, and move count freeze.

### What Counts as a Move

- Each quarter-turn is one move, so a half-turn costs two.
- Only rotations that change a piece's orientation count. Rotating a four-way piece does nothing and costs nothing.
- Marking, locking, and bulk annotation actions are free.
- Trying to rotate a locked piece is refused. Nothing changes and it costs nothing. The interface may tell the player why, and a script can state that it expects the refusal.
- Empty cells cannot be rotated or marked. Trying to is refused in the same way.
- Undoing a rotation refunds its move.

### Structural Invariant

The solution is a tree, and rotation preserves the number of open sides. There are only just enough open sides to connect every piece, so a won board cannot contain loops or loose ends. Two consequences:

- Players and the solver can use "no loops" and "no loose ends" as deductions.
- The win check only needs to test reachability.

## Levels

A level is data, not code. Players can define their own.

| Property | Meaning |
|---|---|
| Identifier | Stable key for scores and settings |
| Name, description | Display text |
| Width, height | Board dimensions. At least 3×3, so the server can avoid the edge. Each implementation must also set and validate a maximum |
| Wrap | Opposite edges are adjacent |
| Allow four-way tiles | Tiles may have all four sides open |
| Allow four-way server | The server may have all four sides open. Independent of the rule for tiles |
| Server placement | Centered or random |
| Require unique solution | The puzzle must have exactly one solution. See [Uniqueness](#uniqueness) |
| Allow empty cells | Generation leaves about 10% of cells without a piece. When off, every cell is filled |

These properties are independent. The proportion of empty cells is a fixed tuning value of the generator, not a level property.

An invalid custom level is rejected with a clear reason and does not prevent the game or other levels from loading.

### Built-in Levels

Size, wrap, and four-way tiles come from the original game.

| Level | Size | Wrap | Four-way tiles | Four-way server | Server placement | Unique | Empty cells |
|---|---|---|---|---|---|---|---|
| Newbie | 5×5 | no | yes | yes | centered | yes | no |
| Normal | 10×9 | no | yes | yes | centered | yes | no |
| Nerd | 10×9 | yes | no | yes | random | yes | no |

### How the Levers Affect Difficulty

- **Size** adds work and lengthens deduction chains.
- **Wrap** removes edges and corners, which are the easiest starting deductions.
- **Disallowing four-way tiles** removes pieces that need no solving. The same applies to a four-way server.
- **Random server placement** removes a familiar starting point.
- **Not requiring uniqueness** can leave positions that logic alone cannot settle. Any valid solution wins.
- **Empty cells** act like extra walls, giving the player extra deductions.

## Puzzle Generation

1. Place the server according to the level's placement rule.
2. Grow a random tree outward from the server by repeatedly extending a random frontier piece into an empty neighboring cell (randomized Prim's algorithm). Stop when no piece can extend. If the level allows empty cells, stop early, once only 10% of cells (rounded to the nearest whole cell) remain empty.
3. While growing, stop extending a piece at three open sides if the level disallows four-way pieces of its kind (tile or server).
4. Enforce the level's empty-cell and uniqueness rules.
5. Give every piece a random rotation. If the result is already solved, scramble again.
6. Calculate par from the scramble.

### Requirements

- **Deterministic:** the same level rules, seed, and generator version always produce the same puzzle, including any retries.
- **Per-puzzle seeds:** a seed belongs to one puzzle, not a session. Every new puzzle gets its own.
- **Shareable:** a seed alone is not enough to reproduce a puzzle. Players share a *puzzle code* that also captures the level rules and generator version.
- **Bounded:** generation always terminates. If a level's rules cannot be met within the limit, report the failure; never silently relax a rule. Limits are a fixed amount of work, never elapsed time, so that results do not depend on the machine. A uniqueness check that hits its limit counts as "not proven unique", not as a pass.
- **Cancelable:** the player can abandon a generation in progress and keep the current game, paused.

### Par

Par is the sum, over all pieces, of the fewest quarter-turns in either direction that return the piece to its generated orientation:

- Three quarter-turns one way equal one the other way, so no piece costs more than two.
- Symmetry counts. A straight piece costs at most one, and a four-way piece costs nothing.

Par needs no solver. It is exact when a puzzle has one solution. When there are several, another solution may be closer to the starting position, so a player can finish under par. That is allowed and rewarded.

Par is always at least 1, because no puzzle starts solved.

### Notes for Implementers

- Disallowing four-way tiles can occasionally strand an empty cell, because all of its neighbors are already full. When empty cells are disallowed, such a board must be repaired or regenerated. When they are allowed, a few extra empty cells are harmless.
- Allowing empty cells has to be deliberate. Left to run, the basic algorithm almost always fills the board.
- Stopping early leaves empty cells mostly near the edges on bounded boards, because growth reaches them last. If they should be scattered throughout instead, block out random cells before growing the tree, making sure that no region is cut off from the server.
- Uniqueness is a property of the tile shapes and layout, not the scramble. Check it before scrambling.
- Orientations that look identical are the same orientation. A straight tile turned 180° is not a second solution.

## Solver

The solver has no dependency on presentation. Given a board, it must:

- Find a solution, or report that there is none.
- Determine whether the solution is unique. Finding a second solution is enough; it need not count them all.

Only the uniqueness rule depends on the solver. Play, par, and scoring do not.

### Deduction

The solver works by deduction first and searches only when deduction runs out. Each piece starts with every orientation its shape allows, and these rules remove the impossible ones:

1. **Sides must agree.** If one side of a border between cells is certainly open or closed, the other side must match. Grid edges (without wrapping) and empty cells are always closed.
2. **No loops.** Two pieces that are already connected, however indirectly, cannot gain another connection between them.
3. **No sealed-off groups.** A connected group with no remaining open ends must be the entire network. For example, two terminals can never face each other, unless they are the whole puzzle.
4. **Try each orientation.** Assume one, follow the consequences through the first three rules, and reject it if they lead to a contradiction.

When one orientation remains, the piece is settled. In a prototype, these rules alone solved every sampled unique board at the built-in level sizes, without guessing.

### Uniqueness

Neither winning nor scoring needs a unique solution: any valid solution wins, and par can be beaten. What uniqueness adds is fairness, because a unique puzzle never forces an arbitrary choice between equally valid arrangements. Each level chooses whether to require it.

The cost depends on board size. These are approximate results from a prototype of this generator with a centered server and a four-way server allowed:

| Board | Unique without extra work |
|---|---|
| 5×5, bounded, four-way tiles | nearly all |
| 10×9, bounded, four-way tiles | 90% |
| 10×9, wrapping, no four-way tiles | 50% |
| 20×18, wrapping, no four-way tiles | 10% |
| 32×32, wrapping, no four-way tiles | under 1% |

- **Checking is cheap.** Deduction plus a little search settled every sampled board quickly, even at 32×32.
- **Retrying is enough for small and medium boards.** At 10%, about ten attempts are needed on average.
- **Large boards need repair.** A simple prototype repeatedly rerouted a connection in an ambiguous area and kept changes that did not increase the ambiguity. It made about half of the sampled 32×32 and 50×50 wrapping boards unique within its work limit. This is feasible, but it needs refinement or restarts to be dependable.

Start with retries only, which covers every built-in level. A large level that requires uniqueness may then fail to generate, with a clear error. Add repair only if large unique boards turn out to matter.

## Player Aids

- **Lock:** "I'm sure." Prevents rotation until unlocked.
- **Tentative mark:** "I think so." The piece can still be rotated.
- **Bulk actions:** promote all tentative marks to locks, clear all tentative marks, or clear every annotation. This supports hypothesis testing: mark a chain, then commit or abandon it.
- **Wrap hint:** on wrapping boards, pointing at an edge cell highlights its counterpart on the opposite edge. A corner cell has one on each axis.

## Headless Play

The game must be fully playable without any display. Every frontend, whether graphical, terminal, browser, script, or test, uses the same interface.

- **In:** actions and game management, such as starting a game from a level or puzzle code, suspending, and quitting.
- **Out:** the visible state of the game, and events such as a change in liveness or a win.
- **One rulebook.** The core decides whether an action is legal, what it costs, and when the game is won. Frontends only display state and send actions.
- **Nothing hidden leaks.** The interface never directly reveals the generated solution, and it withholds the board while the game is paused.
- **Time is supplied, not assumed.** The program hosting the core tells it how much time has passed, so that tests and replays can run instantly and still give exact results. Remote frontends cannot supply time during ordinary play.
- **Automated runs are isolated.** Tests and replay playback never touch the player's suspended game or high scores.

The interface should be expressible as plain messages, so that it can also be served to programs written in any language. Build the in-process interface first, then add the [transports](#transports) as thin layers over it.

### Clients

A **session** is one running instance of the game core. It may play many games in a row, such as during a long test. Clients connect to a session in one of two roles:

- **Interactive:** sends actions and controls the session. There is at most one at a time, whether it is a frontend or a script.
- **Observer:** watches passively, like a network tap. Any number may attach or leave at any time, up to a generous limit that protects the host from runaway programs. Attaching past the limit is refused.

Observers are mainly a development aid. Examples include watching a headless test graphically while it runs, or comparing how different frontends display the same game.

#### Interactive Clients

- **Control is explicit.** A client must ask for control. If another client already has it, the request is refused.
- **Losing the interactive client pauses the game.** Another client may then ask for control. An observer does so by connecting again as an interactive client.

#### Observers

The session publishes what happens and is otherwise unconcerned with observers. Delivery is best effort, in the spirit of UDP: no acknowledgments, no retries, and no waiting. An observer does its best to represent what it receives.

- **No interference.** Nothing an observer does, including attaching, falling behind, or crashing, can change the outcome or pace of a session.
- **One-way.** Observers only receive. They cannot send actions or request missed messages.
- **Every update stands alone.** Each one carries the complete visible state, so a lost update never corrupts later ones.
- **Updates repeat when idle.** The session publishes on every change, and also at a regular interval. An observer that has just joined or missed an update soon catches up.
- **Updates are numbered.** Observers can tell when they have missed some.
- **Gaps are expected.** An observer of a full-speed script sees scattered moments, not smooth play. Scripts have a configurable pace for when someone wants to follow along. For a complete history, use a [recording](#replays).
- **Paused boards stay hidden.** While the game is paused, updates say so and omit the board.

### Transports

The messages are the same however they travel:

- **Local (default):** an inter-process channel provided by the operating system, such as a Unix domain socket or a named pipe. Only the user running the session can connect.
- **Network (opt-in):** for clients on other machines, and for those that cannot use a local channel, such as browsers. It accepts connections only from the same machine unless configured otherwise. Every connection must be authenticated, even from the same machine, because any website open in a browser can attempt one.

The local channel is opened by default, so an observer can attach to any running session without planning ahead. If it cannot be opened, the session warns and continues without it, and that session cannot be attached to. When the channel was explicitly requested, the session stops with an error instead. Each session has its own channel, and running sessions can be listed.

## Snapshots and Replays

Both are plain text that a person can read, write, and edit. They share one board notation, and each records the version of its format.

Positions are written as `column,row`, counting from zero at the top left. Bad input, including an unsupported format version, is rejected with its line number before anything changes.

The examples below show the intent. The exact syntax is up to the implementation.

### Snapshots

A snapshot shows the board as a picture, using line-drawing characters for pieces. It also records the wrap setting, server position, annotations, moves, and time. Par and the puzzle code are included when known. It lists the pieces that are not live for the reader's benefit, but liveness is always recomputed on load.

```text
snapshot 1
wrap no
server 1,1
moves 0
time 0:00.000
par 2
board
  ╷┘╷
  ┌┼┘
  ╵└╴
locked 2,1
tentative 0,2
not live 0,0 1,0
```

- A snapshot can be saved at any point during play, except while paused.
- Loading one recreates the position, so it can serve as a bug report, a test case, or the start of a replay. Undo history is not included.
- Loading a snapshot into play replaces the current game, so it needs the same confirmation as starting a new one.
- Because snapshots can be edited, a game loaded from one never enters the high scores. It has no score at all if par is missing.
- The open sides on the board must total exactly `2 × (pieces − 1)`. The [structural invariant](#structural-invariant) depends on this, so any other board is rejected. A valid total does not guarantee that the board can be solved.
- A board that is already solved loads as a finished game without a score.

### Replays

A replay has a starting position and a list of actions, one per line, each with an optional time. Recordings and handwritten scripts use the same format. This one solves the snapshot above:

```text
replay 1
start snapshot example.txt
expect live 2,0
0:01.5 rotate 0,0 left
expect not live 0,0
0:03.0 rotate 1,0 left
expect won
expect moves 2
```

- **Starting position:** a puzzle code or a snapshot. Recordings store both. The snapshot sets the position, so that old recordings still play after the generator changes; the code only identifies the puzzle.
- **Actions and expectations:** actions are `rotate`, `mark`, `lock tentative`, `clear tentative`, `clear marks`, `undo`, `pause`, and `resume`. Expectations are `expect live`, `expect not live`, `expect won`, `expect not won`, `expect moves`, and `expect refused`. The last one goes on the line after an action and states that the game must turn it down. An action that is turned down without it fails the script, and so does an accepted action that has it.
- **Rules version:** recordings and suspended games store the version of the game rules, because a rules change can alter the result. A script may omit it, meaning the current version. An unsupported version is rejected.
- **Times:** elapsed play time since the start of the game, excluding pauses. An action without a time happens immediately after the previous one.
- **Expectations:** a script can state what should be true at any point, such as whether a piece is live, how many moves have been made, or whether the game is won. A failed expectation reports the line and shows a snapshot.
- **Playback:** can run headless at full speed, or visibly at an adjustable pace. The same replay always gives the same result.
- **Recording:** a setting that writes every action that changes the game to a file as it happens, so that a program crash loses at most the action in progress. Refused attempts and actions that change nothing are not recorded, because replaying without them gives the same game. It is off by default. A recording always covers the game from its first action, even if recording is turned on partway through. Otherwise, a later undo could reach back past the start of the file.
- **Scores:** playback never enters the high scores.

Scripts run as data, with no need to rebuild the game.

### Notes for Implementers

- The game must always keep its list of actions, because recording can be turned on at any time.
- A puzzle, its timed actions, and the final elapsed time are enough to reconstruct an entire game, including undo history. A suspended game could therefore be stored as a replay plus its elapsed time, instead of in a separate format.
- The solver and headless play combine into a thorough self-test: generate many puzzles, play the solver's solution to each one, and confirm that every game is won.

## Game Lifecycle

### Undo

- Steps back through rotations and annotation changes, to the start of the game. A bulk action is one step.
- Undoing a rotation refunds its move. It does not refund time.
- Unavailable once the game is won.

### Pause

- Stops the clock and hides the board, so paused time cannot be used for thinking.
- Blocks all board actions until resumed.

### Suspend and Resume

- Suspending saves the game and exits. The next launch restores it automatically.
- Everything is restored: board, annotations, moves, elapsed time, undo history, puzzle identity, and whether the game began from a snapshot, so that suspending cannot make it eligible for the high scores.
- A resumed game starts paused.
- There is one suspended game, not a library of saves.
- If several sessions run at once, only the first can restore or suspend a game. The others can play, but warn at startup.
- Starting a new game discards an unfinished one, so the player must confirm first.
- An unreadable save is reported and set aside, and the player can start a new game.

## Feedback

- Live and dead cables, terminals, and the server are distinguishable at a glance, and not by color alone.
- Locked and tentative pieces are visually distinct from each other and from unmarked pieces.
- Elapsed time and move count are visible during play.
- On a win, pulses travel outward from the server through the network. Selecting a piece launches more.
- The results show time, moves, par, score, and puzzle code.

## Scoring

The score combines **efficiency** (moves relative to par) with **speed** (time relative to the size of the puzzle). Higher is better. The formula is a starting point, to be tuned through play:

```text
efficiency  = par / moves
target time = 3 seconds × number of pieces that are not four-way
speed       = 2 × target time / (target time + elapsed time)
score       = round(1000 × efficiency × speed)
```

- Finishing at par in exactly the target time scores 1000.
- Finishing under par raises efficiency above 1, with no special case.
- Speed approaches 2 for an instant solve and falls toward 0, but never reaches it. A slow solve always scores something.
- Efficiency and speed multiply, so neither can fully make up for neglecting the other.
- Moves are net of undo. They are at least 1 in any won game, because no puzzle starts solved.

**Example:** a puzzle has a par of 80 and 90 pieces that are not four-way, so its target time is 270 seconds. Solving it in 100 moves and 180 seconds gives an efficiency of 0.8, a speed of 1.2, and a score of 960.

The results screen shows efficiency and speed, so the player can see where the score came from.

### High Scores

- Each level has its own ranked table.
- A game started from a puzzle code is ranked under the level whose rules match. If none match, it is scored but not ranked.
- Each entry records player name, score, time, moves, par, and puzzle code.
- Ties are ranked by shorter time, then by earlier date.
- Playing a previously seen puzzle again qualifies like any other game.
- Changing a level's generation rules makes its old scores incomparable, so they must not be mixed with new ones.

## Non-goals

- Multiplayer. Observers are not players
- Campaign or progression system
- Lose conditions
- Hand-authored puzzles as game content. Snapshots can hold arbitrary positions for testing and debugging
- Difficulty ratings
