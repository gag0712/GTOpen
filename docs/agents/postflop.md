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
`save|load {name}`, `saves`. No locks, runouts or reports. A save is refused
while a solve runs, its name is cleaned like a two-player save's
(`sanitize_name`; the page asks before one is replaced and compares the names
as the disk does, `web/js/file_name.js`), and a load is held against the memory
before the open spot goes. In the tree "no chips left" grows with the amounts
(`eps` in `tree.rs`): stacks of millions leave more of a rounding error than a
fixed limit, and such a player would act for ever. ONE postflop spot is
loaded at a time: `/api/spot`, `/api/load`, `/api/mw/spot` and `/api/mw/load`
each drop the other kind's session. Per-hand `eq` is showdown equity against
both other ranges; EVs are pot-share, so the three range EVs sum to the pot
without rake. On big trees EVs at root-street nodes are cut back (`ev_skipped`:
`others` = actor only, `all` = none).

STOP with three players (`Ending` in `multiway_api.rs`): a round of a big flop
can take a minute, so it is given up in the middle (`iterate_unless`). It does
not count; decisions that were done keep what they learned, and none learns from
a branch that was left out (`a_round_given_up_teaches_nothing_wrong`). On the
card the question comes between launches, and only in solves whose rounds take
over a second (`SLOW_ROUND`). A last accuracy check, or the first round after a
first pass, gets at most `LAST_WORDS` (10 s) and is left out when the rounds say
it takes longer. Then the last `history` point is older than `iteration`, and
the page says which round it belongs to (`accuracyText` in `app.js`). The
Preflop Lab waits for a postflop solve that is being stopped before it looks at
the card's memory (`wait_for_stopped_solves`).

The page (`web/js/api.js`) routes the same calls by which kind is loaded; the
Players switch on Setup/Solve Postflop picks the kind to build
(`node tools/test_three_players.mjs`).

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
