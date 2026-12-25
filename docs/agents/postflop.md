# Postflop API and player models

The two-player and three-player endpoints, player models after the flop and position names. Part of the notes for agents; the rules for every change are in [AGENTS.md](../../AGENTS.md).

## Two players

`/api/spot` (build; refuses over-budget trees), `/api/solve`, `/api/status`,
`/api/node` (per-hand strategy/EV/EQ; `valid` = blocker-adjusted opponent mass —
weight range aggregates by reach×valid or EV_OOP+EV_IP≠pot), `/api/exploit`
(best response), `/api/lock` (node locking; `lock_path_own: true` also keeps the
locked player's own earlier decisions on the line as solved, `lock_path: true`
keeps both players'), GET `/api/locks/list` (every lock with its path, player,
actions and reach-weighted frequencies; the Browse tab's list of locks) and
POST `/api/locks/clear` (one undoable edit), `/api/save`|`load`, `/api/runouts`,
`/api/reports/*` (batch flop reports; `/api/reports/lines {name, line}` reads a
finished report at any node — `a<i>` per action, `c` per any-card step). The
web UI at :3737 drives all of it. `/api/stop` returns when the solve has ended;
a stopped solve measures its exploitability once more, so `exploit_pct` and the
last `history` point belong to the iteration it stopped at.

## Three players

Three-player postflop (`crates/server/src/multiway_api.rs`, solver in
`crates/solver/src/multiway/`): `/api/mw/spot` takes `{board, ranges[3],
starting_pot, stacks[3], sizes[3 streets]{bet, raise}, rake_pct, rake_cap,
max_raises, allin_threshold (a percent), add_allin, seats[3]?, icm?}`;
`/api/mw/solve` (adds `engine`: `auto|gpu|cpu`, `algorithm`), `stop`, `status`
(echoes `spot_request`), `node {path}` and `exploit {path, exploiter}` in the
heads-up reply shapes with three `players` (plus `put`, `live`, `ev_skipped`),
`save|load {name}`, `saves`. No locks, runouts or reports. ONE postflop spot is
loaded at a time: `/api/spot`, `/api/load`, `/api/mw/spot` and `/api/mw/load`
each drop the other kind's session. Per-hand `eq` is showdown equity against
both other ranges; EVs are pot-share, so the three range EVs sum to the pot
without rake. On big trees EVs at root-street nodes are cut back (`ev_skipped`:
`others` = actor only, `all` = none). The page (`web/js/api.js`) routes the
same calls by which kind is loaded; the Players switch on Setup/Solve Postflop picks
the kind to build (`node tools/test_three_players.mjs`).

## Bet sizes and PioSOLVER trees

A size list (`parse_sizes`, `crates/solver/src/tree.rs`) takes `33` (% of the
pot; a raise is measured after the call), `2.5x` (raises only), `a` (all-in)
and `a300` (`BetSize::AllInUpTo`: all-in where it is at most 300% of the pot,
counted like a percentage). The data pool does not know `a300`, so a solve
with one is never shared (`OwnTree::check` in `crates/solver/src/share.rs`).

Setup reads PioSOLVER's `#Key#Value` lines (`web/js/pio_tree.js`, no DOM; the
window is `web/js/pio_import.js`). The two build the same tree from the same
numbers, checked bet by bet against the 408 lines PioSOLVER wrote for one of
its own trees: a raise is a share of the pot after the call in both, and an
all-in is added only up to `AddAllinOnlyIfLessThanThisTimesThePot`. Two things
differ: PioSOLVER counts the all-in threshold from the whole stack (GTOpen from
the stack a street starts with), and it rounds every bet to whole chips. The
first is said under the ranges with everything else GTOpen has no place for
(`notes`). There is no way back into PioSOLVER: nobody could check it here.
Tests: `node tools/test_pio_tree.mjs`, `cargo test -p solver --test
build_validation`.

## Player models after the flop

Player models after the flop (`PostflopStats`, `crates/solver/src/query.rs`;
used only by Play as model, `/api/profile_locks`, and vs-villain reports):
`cbet[3]`, `fold_to_bet[3]`, `raise_bet`, then `lead` (bets first into the
player who made the last bet or raise and has not checked since) and `stab`
(bets without the initiative once that player checked, this street or by
checking the last one through, or when nobody raised), and `bet_pct`, the
usual bet in percent of the pot: all bet and raise mass goes to the size on
the menu nearest to it (a raise is measured against the pot after the call;
a tie goes to the smaller size), and each hand first moves all its solved
betting onto that size, so who bets follows the solve at any size. All three
are optional: without them `donk` serves both rates and `bet_size`
("min" / "max") picks the smallest or largest size, which is how every
profile saved before 2026-11-29 keeps playing until it is edited. The
built-in types carry all three (judgment, not measured); the "Data ·" types
do not. Page logic: `web/js/postflop_context.js`,
`node tools/test_postflop_context.mjs`; solver tests in
`crates/solver/tests/postflop_profile.rs`.

## Position names

Position names of a two-player spot (BB, BTN; `web/js/positions.js`,
`node tools/test_positions.mjs`): `/api/spot` takes an optional
`positions: [first to act, last to act]`. They are labels only, never part of
the tree or the page's spot fingerprint. The server keeps them on the
session's `spot_request` (echoed by `/api/status`), `POST /api/spot/positions
{positions}` renames the loaded spot without a rebuild, and `/api/save` writes
them to the save header (`Solver::positions`; older saves load without). The
page fills them from a Preflop Lab export or the two SETUP boxes, and Browse
(`posLabel`) falls back to OOP / IP for a player with no name.
