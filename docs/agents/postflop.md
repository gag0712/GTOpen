# Postflop API and player models

The two-, three- and four-player endpoints, player models after the flop and position names. See [AGENTS.md](../../AGENTS.md) for the rules that apply everywhere.

Only one postflop spot can be open. The build and load routes under `/api/`,
`/api/mw/` and `/api/mw4/` validate first, then use `replace_postflop` to stop
the previous worker and install the new session. Keep the replacement under
the same gate even across player counts. GET `/api/saves` lists all formats
as `{name, players, bytes, saved}`, the newest first. Two files with the same
name can have different counts. The page also reads older servers' separate
lists. WHY's private copy and other bet sizes of the solve that goes are
forgotten in the same step.

## Two players

`/api/spot` (build; refuses over-budget trees), `/api/solve`, `/api/status`,
`/api/node` (per-hand strategy/EV/EQ; `valid` = blocker-adjusted opponent mass —
weight range aggregates by reach×valid or EV_OOP+EV_IP≠pot), `/api/exploit`
(best response), `/api/lock` (node locking; `lock_path_own: true` also keeps the
locked player's own earlier decisions on the line as solved, `lock_path: true`
keeps both players'), GET `/api/locks/list` (every lock with its path, player,
actions and reach-weighted frequencies, and `print`, another text for any other
locked play, a player model's included; the Browse tab's list of locks) and
POST `/api/locks/clear` (one undoable edit), `/api/save`|`load`, `/api/runouts`,
`/api/reports/*` (batch flop reports; `/api/reports/lines {name, line}` reads a
finished report at any node — `a<i>` per action, `c` per any-card step). The
web UI at :3737 drives all of it. `/api/stop` returns when the solve has ended;
a stopped solve measures its exploitability once more, so `exploit_pct` and the
last `history` point belong to the iteration it stopped at. `/api/node` answers
while a solve runs, and `shown_pct` in the status says how accurate what it
reads is ([Browse while a solve runs](browse-and-page.md#browse-while-a-solve-runs)).

In the tree "no chips left" grows with the amounts (`eps` in `tree.rs`): what
rounding leaves over in a spot in millions of chips is more than a fixed limit,
and an all-in could be raised by it once more (up to 1.115.4). A save from then
belongs to the tree with that raise. `Spot::of_save` builds it when the file
does not fit today's tree, and other bet sizes in such a solve stay on it.

## Seven-deuce

`seven_deuce: {gain, pay, suited?}` in `/api/spot` and `TreeConfig` (two
players only, not with `icm`; server level 70). The prize goes with the
winner's cards, so it is not a payoff table: call `Spot::fold_values` and
`Spot::showdown_values` (`crates/solver/src/seven_deuce.rs`), never
`fold_cfv`/`showdown_cfv` directly, wherever a terminal's value for a hand is
wanted, or the prize is lost there. The walk that takes a river's endings side
by side (`river.rs`) adds it to each of them. On a card `GpuSolver::add_prize`
runs after the terminal kernels of a sweep; on a Mac's GPU these add it
themselves (`SEVEN_DEUCE` in `metal/kernels.metal`). WHY adds it pair by pair
(`HandPrize::pair`). `prize: true` in a node's reply says that the EVs count it.
A fold gives the other player's 7-2 its prize, hand by hand
(`Spot::prize_given_up`), and EVs count from there
([below](#evs-and-what-they-are-counted-in)).
Every page path that fills Setup from a spot calls `postflopSide.set(spot)`. My
Hands and Practice solve such flops with the prize too. Tests:
`crates/solver/tests/seven_deuce.rs`, `tests/reasons.rs`, `river.rs`,
`gpu_seven_deuce_matches_cpu`, `seven_deuce` in `tests/metal.rs` and
`node tools/test_preflop_side_game.mjs`.

## Three players

Three-player postflop (`crates/server/src/multiway_api.rs`, solver in
`crates/solver/src/multiway/`): `/api/mw/spot` takes `{board, ranges[3],
starting_pot, stacks[3], sizes[3 streets]{bet, raise} or seat_sizes[3 seats][3
streets]{bet, raise}, rake_pct, rake_cap, max_raises, allin_threshold (a
percent), add_allin, seats[3]?, icm?, side_gains?}`;
`/api/mw/solve` (adds `engine`: `auto|gpu|cpu`, `algorithm`), `stop`, `status`
(echoes `spot_request`), `node {path}`, `runouts {path}` and `exploit {path, exploiter}` in the
heads-up reply shapes with three `players` (plus `put`, `live`, `ev_skipped`),
`save|load {name}`, `saves`, `practice/deal|act|why`
([practice.md](practice.md#three-players)), `why`
([why.md](why.md#three-players)) and the locks below. A save is
refused while a solve runs, its name is cleaned like a two-player save's
(`sanitize_name`; the page asks before one is replaced and compares the names
as the disk does, `web/js/file_name.js`; `named_file` in `main.rs` then makes
the path of everything a user names: no name Windows keeps for itself, 100
characters at most for a new one), and a load is held against the memory
and seen to be whole before the open spot goes.
Flop reports: [reports.md](reports.md#flop-reports-of-three-players).
`/api/resize` (closer
from here, other bet sizes) has no `mw` form: it takes the spot that is loaded
([browse-and-page.md](browse-and-page.md#the-box-that-solves-on-from-a-decision)),
and so does `/api/kept`
([what changed between two solves](browse-and-page.md#what-changed-between-two-solves)).
Per-hand `eq` is showdown equity against both other ranges; a fold is 0 and the three range EVs sum to the pot without
rake ([with payouts or a side game](#evs-and-what-they-are-counted-in) they do
not). On big trees EVs at root-street nodes are cut back (`ev_skipped`:
`others` = actor only, `all` = none).

Side games, two and three players: `side_gains` in `/api/spot` and `/api/mw/spot`,
`gains[winner][player]` in bb and in the order they act, as a Lab export carries
it. It pays money with the pot, on top of the chips. A table of another size,
with an entry that is no number, or beside `icm` is refused, in reports too
(`side_game::check_gains`). It is part of the spot, so whatever solves on from a
spot has it (locks, SOLVE CLOSER, OTHER BET SIZES, WHY's hidden solve). What
copies a spot by hand has to take it along with `icm`. Saves, EVs and tests:
[Side games](../technical_reference.md#side-games).

The rules of a three-player tree (`MwRules` in `multiway/tree.rs`) have changed,
and a save holds numbers for the decisions of the tree it was solved on: read
into another they stand at the wrong ones, and nothing says so.
- `growing_limit`: "no chips left" grows with the amounts, as with two players.
  Stacks of millions leave more of a rounding error than the fixed limit of
  1.72.4 and before, and such a player would act for ever.
- `threshold_of_stake`: the all-in threshold is a share of the most the player
  can win or lose, as with two players and in the Preflop Lab. It used to be one
  of their own stack: with 100, 20 and 20 behind the big stack's bet of 19.5 was
  no all-in.
- `full_raise_reopens`: after an all-in for less than a raise, a player who has
  acted may only call or fold, unless the raises since then add up to a full
  one. As in the Lab the tree keeps the bet each player last acted on
  (`St::acted`), which also gets a full raise with a short all-in behind it
  right. Two short all-ins in a row can add up too, but with three players
  nobody is left to raise then. The tree does not know the big blind: an all-in
  for less than one is a full bet to it.
- A tree keeps its rules, a save names them (`rules` in the header), and
  `MwStart` takes them along to what is solved on from a decision (closer from
  here, other bet sizes). Never build a part of a tree or a save's by
  `MwRules::NOW`. A header without `rules` is from before the two about all-ins
  and gets the old ones, even where today's tree has as many nodes and numbers;
  the fixed limit only where the file does not fit (`MwSpot::of_save`). The
  original GTOpen says it with `old_unequal_stacks` in the config, `false` from
  its 1.74.2 on, and with `old_chip_limit` from its 1.83.1 on:
  `save::read_head` makes rules of that.
- With the same stacks for all, the two all-in rules change nothing. With
  others a full save starts with `GTOMWF`: a GTOpen that reads the lines before
  it would build the old tree, so it must refuse the file. It then says "not a
  three-player save" and leaves it out of its list.
- The next change needs a field of its own, `false` where a save does not name
  it (`serde(default)`; a GTOpen that does not know the field refuses the
  header), and a [first line](../technical_reference.md#save-lines) of its own.
- Tests: `cargo test --release -p solver --lib rules_tests` (two saves of
  1.118.1 are in `crates/solver/tests/fixtures/`),
  `cargo test --release -p server --test three_player_saves`.

STOP with three players (`Ending` in `multiway_api.rs`): a round of a big flop
can take a minute, so it is given up in the middle (`iterate_until`). It does
not count; decisions that were done keep what they learned, and none learns from
a branch that was left out (`a_round_given_up_teaches_nothing_wrong`). When the
card and a Mac's GPU ask, and who waits for a solve that is being stopped, is in
[solving.md](solving.md#stop-on-the-card-and-the-solve-after-it). A last accuracy
check, or the first round after a first pass, gets at most `LAST_WORDS` (10 s)
and is left out when the rounds say it takes longer. Then the last `history`
point is older than `iteration`, and the page says which round it belongs to
(`accuracyText` in `app.js`). A solve that goes on starts its `history` with that
point, so one stopped again before its first check still tells its accuracy;
moving a lock drops it (`forget_accuracy`).

On a Mac its GPU solves three players too (`on_metal`; the engine, what it
refuses and its speed are in [metal.md](../metal.md#three-players)). `auto` sends
every spot there that is big enough, covered and has room, `gpu` means that GPU
or an error, and what it gives up goes on on the processor from the last copy,
with a `gpu_note` (`leave_the_gpu`; so does a solve on a graphics card,
`on_card`). Whoever needs both locks the solver first and then the status, as
`answer_id` does for Browse; the other way round both can wait for ever
(`browse_never_blocks_a_change_of_engine`). In the status `gpu` and `cpu` say
which one solves, with two players too; while a solve is on its way to the GPU
neither is true.

The page (`web/js/api.js`) routes the same calls by which kind is loaded; the
Players switch on Setup/Solve Postflop picks the kind to build
(`node tools/test_three_players.mjs`).

Runouts with three players: `/api/mw/runouts {path}` is `/api/runouts` with
three players' numbers: a row per card (`freqs`, `eq[3]`, `ev[3]`, null for a
player who folded), made from the node after that card, so it is what Browse
shows there (reach x valid throughout; the two-player `freqs` weigh by reach
alone). The page reads nodes instead, for the hands
([reports.md](reports.md#turn-and-river-reports)).
- The solver is let go after each card, so a running solve waits for one card.
  A read in turn waits for one of its rounds, which on the processor can take a
  minute on a big flop; the page says so.
- Below the first street no EV is skipped. A 5.5 GB flop (1.3 billion entries)
  took about 0.6 s a turn card on a busy M1 Max (a few threads).
- `node` with `strategy_only: true` leaves out equities and EVs (3 ms there):
  use it wherever only the strategy is read. `next` says what each action leads
  to (`action`, `chance`, `terminal_fold`, `terminal_showdown`).
- Suit twins: every card's branch is filled by `ensure_symmetric`, locks
  included, so a card that mirrors a locked one reads as locked.
- Tests: `cargo test --release -p solver --lib multiway::runout_tests`,
  `cargo test --release -p server --test three_player_runouts`.

Bet sizes with three players: one menu for all (`sizes`), or one per seat in
the order they act (`seat_sizes`); a request with both or neither is refused.
- The tree always kept a menu per player (`MwTreeConfig.sizing`), so nothing
  that reads the tree (the card's planner, the first pass, locks, warm starts)
  knows the difference. `shared_sizing()` says whether the three are the same.
  Max raises, the all-in threshold and "add all-in" stay one for all.
- `status` echoes the form that was sent. A loaded save comes back as `sizes`
  when the menus are equal, else as `seat_sizes`. The page does the same: equal
  menus go out as `sizes`, which every server takes (`web/js/seat_sizes.js`).
- A full save with different menus starts with `GTOMWF`: an older GTOpen would
  show and rebuild the spot with the first seat's menu for all three, so it must
  refuse it.
- On Setup, SIZES FOR switches between ALL THREE (the default) and EACH SEAT.
  The seats' rows start as a copy of the shared ones and keep what is typed.
  Under server level 42 EACH SEAT is off, with a note to restart.
- Tests: `cargo test --release -p solver --lib multiway::seat_size_tests`,
  `cargo test --release -p server size_tests`,
  `cargo test --release -p server --test three_player_sizes`,
  `node tools/test_seat_sizes.mjs`; on a card `gpu_matches_cpu_menu_per_seat`.

Locks, two players or three:
- `locks_moved` in the history (GET `/api/locks/history`, and in the reply to
  every change) is true until a round has played the last change. The page's
  OLD SOLVE note goes by it (`setLockHistory` in `web/js/browse.js`): after a
  LOAD, in a second window and after a solve that was stopped at once, too.
  Without it, from an older server, the page counts solves.
- The lock box locks the decision on screen, `solvePath`, whose name stands on
  it. `path` is already the next one while that is read (seconds on a big flop),
  and a lock clicked then went there. DRILL HERE and the street report go by it
  too, and the arrows of the actions and the card picker by `viewPath`. That one
  is null right after BUILD, LOAD and on the way to or from a decision solved
  with other sizes; `solvePath` is null at such a decision as well.
- A SOLVE or a change of the locks can wait for the solver, which SAVE has until
  its file is written. When another spot is open by then the reply is 409
  (`OTHER_SPOT`, `locks_changed` in `main.rs`, `still_open` in
  `multiway_api.rs`), and that spot and its status are left alone.
- Tests: `node tools/test_lock_box.mjs`, `cargo test --release -p server
  a_spot_is`. What STOP does right after a lock: [solving.md](solving.md).

Locks with three players (`multiway/locks.rs`): `/api/mw/lock`, `unlock`,
`locks` and `locks/list|clear|history|undo|redo` take the bodies and give the
replies of the two-player calls, and mean the same: a locked decision plays its
fixed strategy, learns nothing, and a best response may not leave it.
- A lock sits on the branch the solver visits and covers the suit twins of its
  turn and river cards. Hands that mirror each other must be locked alike; the
  refusal names the missing one in the suits of the card on screen. What a card
  or "Least EV loss" leaves a rounding apart is averaged, also in a save
  (`play_alike`): refusing it would refuse saves people have.
- A change is refused with 409 while a solve runs (a two-player solve takes
  it in as it goes).
- The next solve goes on from the last answer (`restart_after_locks`, see
  [solving.md](solving.md)), so its iteration count restarts: `solves` in the
  status counts the solves.
- A graphics card solves them too, in numbers of every size (`Locks` in
  `multiway/gpu.rs`). The 16-bit kernels read the lock table only in a build of
  their own (`LOCKS` in `kernels.cu`), which is made when a solve has locks, so
  one without them costs nothing more. Such a solve has to visit the cards the
  CPU visits: neither the smaller game of a first pass nor `no_isomorphism` on a
  board with like suits takes a lock.
- At server level 80, `POST /api/mw/profile_locks` takes a player index,
  stats and optional aggressor, pot type and name. `DELETE` with `?player=2`
  removes only the third player's model. Without a player it removes all
  models. Manual decisions take precedence and survive either operation.
  `locks/list` counts models by seat and lists manual locks separately.
  A small save with models (`GTOMWK`) also keeps traces of rare actions for
  reapplying a model. Test `--test multiway_profile` and, on a Mac,
  `--features metal --test metal_three models_resume_on_metal`.
- Not there: the least exploitable fit (`/api/fit`) and the
  trust dial. "Least EV loss" (`kind: "fit"`) is refused where the EVs are too
  much work (`ev_budget`).
- A full save with locks starts with `GTOMW4` and has the original's header, so
  each program opens the other's (`original_locks_three.bin` in the fixtures is
  one of theirs). `validate_locks` refuses a file whose locks do not fit its
  tree: a wrong size, shares that do not add up, a card that another stands for.
- Tests: `cargo test --release -p solver --lib multiway::lock_tests`,
  `cargo test --release -p server --test three_player_locks` (a real server on
  a free port, in a folder of its own). On a GPU `-p server gpu_tests`, and for
  a graphics card also `gpu_solves_stay_with_the_cpu` (`--lib multiway --
  --ignored`) and the [random games](solving.md#random-games-for-the-graphics-cards).

My Hands solves flops of three players with the same engine and its own lean
menus: "Flops three players take" in [my-hands.md](my-hands.md).

## Bet sizes and PioSOLVER trees

A size list (`parse_sizes`, `crates/solver/src/tree.rs`) takes `33` (% of the
pot; a raise is measured after the call), `2.5x` (raises only), `a` (all-in),
`a300` (`BetSize::AllInUpTo`: all-in where it is at most 300% of the pot,
counted like a percentage) and the geometric `e`, `2e`, `3e150`
(`BetSize::Geometric`: the same share of the pot on this many streets, by
default all that are left, the last one all-in; the number behind is the most,
in % of the pot). A geometric size is worked out at each decision from the pot
and the stack there, with one caller counted on every street, with three
players too. After a street without a bet or with another size the shares that
are left are simply new ones. The data pool knows neither `a300` nor `e`, so a
solve with one is never shared (`OwnTree::check` in
`crates/solver/src/share.rs`). Tests: `cargo test --release -p solver --test
geometric_sizes`.

Setup reads PioSOLVER's `#Key#Value` lines (`web/js/pio_tree.js`, no DOM; the
window is `web/js/pio_import.js`). The two build the same tree from the same
numbers, checked bet by bet against the 408 lines PioSOLVER wrote for one of
its own trees: a raise is a share of the pot after the call in both, and an
all-in is added only up to `AddAllinOnlyIfLessThanThisTimesThePot`. `e` was not
in that tree; its manual describes the same size. Three things differ:
PioSOLVER counts the all-in threshold from the whole stack (GTOpen from the
stack a street starts with), it counts a re-raise of `3x` from what is left to
call (its manual: a bet of 50, then raises of 2x and 3x in turn are 100, 200,
300 and 500; GTOpen takes the whole bet times three: 100, 300, 600, 1800), and
it rounds every bet to whole chips. The first two are said under the ranges
with everything else GTOpen has no place for (`notes`). There is no way back
into PioSOLVER: nobody could check it here.
Tests: `node tools/test_pio_tree.mjs`, `cargo test -p solver --test
build_validation`.

## Saves

SAVE writes a small file for both kinds of spot (`Solver::save_small`,
`multiway::save::save_small`; the packing is `crates/solver/src/pack.rs`, the
numbers are in the [technical reference](../technical_reference.md#small-saves)).
There is no setting, and the full kind stays for the CLI and for tests that go
on to the last bit.

- It holds the play, not the regrets. Anything else that has to live through a
  save goes in the JSON header, or it is gone.
- Writing and reading are one walk (`Street::decision`, `Coder`). A change to
  what is packed, to the order of the walk or to the odds makes every older
  file unreadable: give it a new magic and keep the old walk for old files.
- With two players the walk also packs how rare an action is that comes to no
  step (`trace`). A player model needs it: it multiplies the shares it finds, so
  a 0 stays a 0. Three-player saves with models (`GTOMWK`) also keep traces.
  Upstream `GTOMWT` and `GTOMWM` include them even without models. Older
  two-player files from before 1.129.0 omit them (`has_traces`).
  Run `cargo test --release -p solver --test pack_parity` to compare the
  packed bytes and both decoded formats against the previous writers.
- It also packs how large each hand's regrets are (`Street::sizes`; the header
  says `regret_sizes`). With one size for all hands that play alike, as in files
  from before 1.133.0, a solve gets worse before it gets better: up to 3.7 times
  from 0.3% of the pot, up to 5 times from 0.05%. Check a change here from both,
  and look at the way there, not only at the rounds.
- With the trust dial below 100% there are two villains (`rnr.rs`), and both are
  in the file, small (`GTOSOLVEV`) or full (`GTOSOLVE5`): the play or the numbers
  of the one who learns come last, the level is in the header (`SavedDial`), and
  in a small one the last readout. A level that changes nothing (100%, or no
  model) rides along as a number, so ask `rnr_active` whether the dial is on and
  not `trust()`.
  The readout goes in only while it is about what is saved: not after STOP, whose
  line is that of the solve before.
- What only this program writes has a letter in its
  [first line](../technical_reference.md#save-lines), never the next number: the
  original GTOpen goes on counting, and a save of one program must not pass for
  another kind in the other. It did twice (`GTOSOLVE4` and `GTOSOLVE5`). What the
  original writes too gets the original's line and header, so that each opens
  the other's.
- `peek_save` and `multiway::save::check` read the whole file before the loaded
  spot is dropped: every block has a checksum, and nothing may follow the last
  one (`pack::at_end`).
- On the page BUILD TREE and SOLVE wait for LOAD, and LOAD for BUILD TREE
  (`state.loading`, `state.building`). The server's gate alone does not do it:
  a big file is checked for seconds before the gate, and a tree built meanwhile
  would be dropped.
- Saving a loaded solve again must give the same bytes, or a solve would wear
  out by being opened and saved.
- The lists and DELETE are in `crates/server/src/saves.rs`, for solves and for
  Preflop Lab games: POST `/api/saves/delete {name, players}` (server level 76).
  Code that writes or reads a save holds its file (`saves::writing`,
  `saves::reading`, before `still_there`), and a delete is refused (409) as long
  as somebody does: a load reads the file twice, and the open solve is gone by
  the second time. What a save that was cut off left behind goes with the save:
  `leftovers` knows the temporary names, so a new kind of save needs its own
  there. Tests: `cargo test --release -p server --bin gto-server saves`,
  `--test delete_saves` and `node tools/test_delete_saves.mjs`.
- Tests: `cargo test --release -p solver --test save_small --test save_trust
  --test save_compat --test original_saves` (the last one opens full saves of the
  original; its small ones are in `save_small`), `cargo test --release -p solver --lib pack::`, the same
  with `multiway::tests::small_saves`, and `cargo test --release -p server save_`.

## EVs and what they are counted in

Every EV after the flop counts from giving up the pot at that decision, so a
fold reads 0.00 in every kind of spot (issue 346). What the numbers mean:
[technical reference](../technical_reference.md#postflop-icm).
- Two players: an EV leaves the solver only through `Solver::display_ev`. It
  takes off what the player has put in, with payouts or a side game the value of
  losing it (`Spot::given_up`), and hand by hand the
  [seven-deuce](#seven-deuce) prize a fold gives the other player
  (`Spot::prize_given_up`). It takes the counterfactual values as they are, not
  yet divided, so a fold comes out as 0 to the last bit. EXPLOIT, runouts,
  reports, other bet sizes, WHY and the trust readout count from the same.
- Three players: `query::zeros`. Who takes the pot after a fold is open, so where
  the player can fold, the fold's own value is the 0, for each hand. Elsewhere
  each of the others who can still win it counts alike (`MwIcm::stakes`).
- Four players: the same rules in `multiway4/query.rs` (`prices`, `fold_row`) and
  `payoff.rs` (`given_up`, `pot_worth`).
- What winning the pot is worth, in the units of the EVs, is `worth` in a node's
  reply (`Spot::pot_worth`): with payouts, with a side game (`side_game: true`
  beside it) and with the prize for 7-2 (`prize: true`), where it is an average
  over the range and so differs from card to card. EQR and every share of the pot
  go by it. Without it they go by the pot.
- What the EVs are counted in: on the page `evMode(spot)` for a solve or a report
  and `viewMode(view)` for a decision (`web/js/postflop_ev.js`), in the solver
  `TreeConfig::chip_ev`. The two must know the same settings. Only prize money
  (`prizeMode`) can not be held against chips: no EV change between two such
  reports, and [ODDS](my-hands-replay.md#odds) works its sums out in prize money.
- What the chips of an action cost in prize money, and what the pot they are in
  is worth: `Solver::prices` and `multiway::query::prices`, by `Spot::price`. A
  call and a bluff break even at the one over the other.
- Reports, checks and rounds of Practice keep the EVs they were made with. From
  before 1.125.1 a fold of a spot with the prize for 7-2 can be below 0 there.
- Tests: `cargo test --release -p solver --lib browse_`, the same with
  `--test seven_deuce` and `--test rnr`, `node tools/test_range_compare.mjs`.

## Four players

`crates/server/src/multiway4_api.rs` connects [the exact solver](../../crates/solver/src/multiway4/README.md)
to Setup and Browse. The page offers 4 when GET `/api/mw4/status` answers
(`detectSpot` in `web/js/api.js`). The loaded spot and the form can differ
until a build or load succeeds.

- POST `/api/mw4/estimate` and `spot` take four ranges, four stacks behind
  and optional seat names in acting order. Use the same board, pot, sizing
  rows, raise cap, percentages and optional ICM/bounties as for three players.
  Pass `sizes` as one array of three street rows or four such arrays in
  acting order (three players have `seat_sizes` for that; `web/js/seat_sizes.js`
  reads both). Preserve the latter when loading a save.
  Optional `dead` is a string of cards. There are no side games and no prize for
  7-2. The algorithm is `dcfr` or `pcfr+`. The latter needs a third arena.
- Estimate builds the betting tree and showdown tables without the arenas.
  Count ordered runouts against the node limit. Budget exact arena bytes
  plus an allowance for retained tree data, in decimal MB. Thread scratch
  is separate. Build chooses F32, then compressed if needed. Try turns,
  rivers or short stacks first. A deep flop can exceed RAM even compressed.
- With an NVIDIA or AMD card four players are solved there too
  (`crates/solver/src/multiway4/gpu.rs`, the choice in
  `crates/server/src/multiway4_api/engine.rs`). `engine` in POST `/api/mw4/solve`
  is `auto` (as when it is left out), `gpu` or `cpu`. Auto goes by the memory, the
  street, the ranges, the size of the tree, the rounds and the solver's threads
  (`worth_upload`, for an AMD card `worth_upload_amd`). A river for chips stays on
  the CPU, and beside an AMD card every river. `gpu` on a spot that
  cannot start there is a 400 before background work is stopped and before the
  algorithm, the rounds, the locks or the last measurement change. A running solve
  keeps its engine.
- Setup shows "Solve on" under Advanced only when the status says
  `gpu_available` (`enableFourEngine` in `web/js/four_players.js`). A server from
  before does not say it, and one without such a card says no: the page then sends
  no `engine` and speaks of no GPU.
- `gpu_available`, `gpu_mb` (decimal MB of the solve's buffers), `gpu_fits`, `gpu`
  and `gpu_note` are in the replies to `estimate`, `spot` and `status`. In the
  status they are those of the solve that runs or ran last, in its `tree` those of
  the memory it would take now: a lock can need more boards. Free memory is asked
  for again after compiling, before anything is allocated, with the limits
  `SOLVER_GPU_MEM_GB` and `SOLVER_GPU_MEM_MB`. How it works, timings and checks:
  [four-way-gpu.md](../four-way-gpu.md).
- `solve`, `stop`, `status`, `node`, `exploit` and the lock routes follow the
  three-player shapes. Player indices are 0 through 3. Use the actual card
  on a path: a lock holds for that card alone, not for its suit twins, which is
  not so with two and three players. Freeze, Range and Hands are available.
  A Range lock weights hands by reach times the three opponents' compatible
  mass (`valid`). Keep combo counts in units of hands.
- Status reports net cash EV (root pot share less a quarter of the starting
  pot) or ICM EV in chip equivalents. The four gaps are unilateral best
  response gains. Divide their arithmetic mean by the starting pot and
  multiply by 100 for `exploit_pct`. Editing locks clears that measurement.
  A failed copy from the card can change the numbers of a solve and not its
  round. So the solver counts as changed from before the copy on, an error of the
  worker sets `partial_round`, and the last measurement is then not saved as that
  of the solve, although its round is the same.
- `save` and `load` use `saves/<name>.gto4` (`GTO4PF01`, as in the original).
  Optional UI labels live inside the config; files of the solver alone can lack
  them. Load rechecks tree, memory and the full checkpoint before replacing the
  open solve.
- On a flop one round, one accuracy check or one look in Browse can take
  minutes, so all three can be left at any dealt card (`iterate_until`,
  `progress_until`, `node_view_until`, `exploit_view_until`). STOP leaves the
  round and skips a last check that cannot be done within `LAST_WORDS`. A
  first round that is left leaves the spot as built. Browse lets go of the
  game when the page hangs up (`fourNode` in `web/js/api.js` does so when the
  user goes on to another decision) or another spot replaces it.
- On the card STOP is asked for between batches of a round and between levels.
  What the round had done comes back to the processor's solver, as after every
  round, so Browse, locks and saves are the same with both. After STOP the last
  check gets 100 ms on the card, and is left out when the one before took longer
  or Browse has the game just then. `partial_round` says that the play changed
  after the last check although the round is the same: its point stays in the
  chart, and it is not saved as the solve's accuracy.
- Not there: WHY, best size, `/api/resize` and `/api/kept` (they answer that it
  works with two and three players only, `resize::NOT_FOUR`), runouts, reports
  and Practice. A page part that reads `players` has to say what it does with four.
- The page speaks of memory only ("Needs about 43 MB of memory", "Too big for
  this computer"), not of arenas or precision. The choice of algorithm is
  under Advanced.

Run `cargo test -p server --bin gto-server --release -- multiway4_tests::`,
`cargo test -p solver --lib --release -- multiway4::`,
`cargo test -p solver --release --test mw4_eval_oracle` (every deal counted by
hand), the same with `--test mw4_cpu_solver_parity` (the same bits with any
number of threads) and
`node tools/test_four_players.mjs`. With a card run the first two with
`--features gpu` (NVIDIA) or `rocm` (AMD) and `--test-threads=1` as well. Also run the three-player tests and
the full server suite after changing session replacement. A test that builds or
loads through the routes takes `multiway_api::MW_TEST_LOCK`: the spots of three
and four players are one for the whole program.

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

`fold_to_bet` is for a bet of the usual size of today, `USUAL_BET` (40, 55 and
50% of the pot; the flop's was 60% until 1.131.0, the bet of 2009). Every other
size moves the folds, for all profiles, old ones too (`fold_at`): more to a
bigger bet, fewer to a smaller one. An all-in counts as half its size and a
raise of the player's own bet as 27% of it (`counts_as`), and the raises follow
the hands that stay (`raise_at`). The numbers are counted, not judged:
[bet_sizes.md](../bet_sizes.md). Change them there, in `query.rs` and in
`postflop_context.js` together (the page's test compares the two), and the
measured types with them (`to_todays_bet` in `tools/derive_archetypes.py`).
`fold_to_pot` (optional) is one player's own fold to a pot-size bet, the
average of the streets. The same number as `fold_to_bet` gives a player who
does not look at the size at all. A solve or a save keeps the locks a model
gave it; only putting a model on uses these rules. Spots for three and four
players have no models.

A model, like the Scale way of locking a node, only moves hands the solve
mixes (`rake_to_target`). A hand the solve plays one way every time keeps doing
so: in the 16-bit numbers Browse solves in, that is any share under 1 in 65,535.
Where those hands leave no room, the model misses its percentage and
`ProfileLockSummary` says by how much. Until 1.73.3 such a hand was given the
target mix instead: on K72 rainbow a model folding 70% folded such hands in one
river spot out of four.

## Setup and the held spot

Setup shows the spot that is open, whoever built it (`spot_request` of the
status), and compares it with its own form to say "SETUP changed"
(`spotFingerprint` in `web/js/app.js`). RE-SOLVE goes on only while the two are
the same; else it builds anew, and the solution, the locks and the trust level
are gone. A spot from a save, `solve-cli` or the API can write the same thing
another way:
- Ranges are compared in the words of the range editor. `putRange` keeps what it
  made of a spot's text (`editorWords`), so whatever fills Setup goes through it.
- Setup has no field for the raise cap of a two-player spot. The spot's own goes
  back to the server while nothing else was edited (`held` in
  `currentSpotRequest`).
- Tests: `node tools/test_open_in_browse.mjs`, `node tools/test_range_editor.mjs`.

## Position names

Position names of a two-player spot (BB, BTN; `web/js/positions.js`,
`node tools/test_positions.mjs`): `/api/spot` takes an optional
`positions: [first to act, last to act]`. They are labels only, never part of
the tree or the page's spot fingerprint. The server keeps them on the
session's `spot_request` (echoed by `/api/status`), `POST /api/spot/positions
{positions}` renames the loaded spot without a rebuild, and `/api/save` writes
them to the save header (`Solver::positions`; older saves load without). WHY,
Practice and the sizes tried in Browse read them from the open solver, so
whatever changes them changes both. The
page fills them from a Preflop Lab export or the two SETUP boxes, and Browse
(`posLabel`) falls back to OOP / IP for a player with no name.
