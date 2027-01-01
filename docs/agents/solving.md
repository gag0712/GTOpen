# How solves start, stop and compare sizes

Size sweeps, warm starts, the quick first pass, accuracy checks, and re-solves after a change. Part of the notes for agents; the rules for every change are in [AGENTS.md](../../AGENTS.md).

## Size sweeps

Size sweeps ("dynamic sizing", `crates/server/src/sweep.rs`,
`crates/solver/src/size_sweep.rs`): `/api/reports/run` with
`"sweep": {"player": 0|1, "sizes": [25,33,50,75,125], "target": 0.15,
"refine": 3, "max_iterations": 1000, "keep_variants": true}` solves one
single-size tree per candidate size of that player's FIRST bet on the root
street (IP's = the bet after a check), everything else keeps the Setup menu.
Best = highest root EV for that player; up to `refine` golden-section solves
(log-size, 0.5% steps) between the best grid size's neighbours; sizes TIE when
the EV gap is within the two solves' summed exploitability. The sweep file has
`"kind": "sweep"`, per-board `points` + `verdict` (`best`, `ties`, `band`,
`edge` = best grid size is the smallest/largest, no refinement) and a
`summary` (EV lost by always using each grid size). `keep_variants` also writes
`<name> size <label>` ordinary reports (`sweep_parent` set); deleting the
sweep deletes them. `"boards": [...]` replaces the canonical flop subset (any
report; Browse uses it for one board). A villain lock works (`villain.player`
must not be the swept player): the hero re-adapts on every size.

## Warm starts

Warm starts (`crates/solver/src/warm.rs`, `Carry` in `sweep.rs`): a size's solve
does not start from nothing. `Carry` keeps the regrets of the latest solve and
of the best-EV solve so far on the board (at most two, counted against the
memory cap), and `Solver::warm_start` copies the nearest one's regrets into the
new solver: trees walked together BY ACTION (fold/check/call alike, all-in with
all-in, other bets in size order; where the trees part the new one is cold),
average strategy empty, discount clock at `WARM_CLOCK` (20). The regrets fade
as those of a solve 25 rounds older do (`WARM_AHEAD`, not on the river): at
round 20 a solve still forgets fast (`Discounts`). The solver then
runs as always to the same target, on the CPU or the GPU, so the result is a
solve of the new tree to the usual accuracy, in fewer rounds. Measured: clock
0 / 10 / 20 / 40 gave 1710 / 1330 / 1260 / 1270 rounds against 2240 cold;
scaling the carried regrets up or down is worse than cold; a source more than
twice or less than half the size (`WARM_REACH`) is about break-even, so it
starts cold. With a villain lock the copy is taken before the lock goes on.
Only the branches the new solve walks are filled (one card of each group its
suit symmetries make alike, the same choice as `cfr.rs` and `gpu/plan.rs`);
on the GPU a filled twin branch would count as held data and be snapshotted.
On the 5090 (eight flops, grid + refine, 0.15%): warm-started solves 11,020 to
6,280 rounds, 232 s to 170-177 s; whole run 289 s to 237-248 s; rounds repeat
exactly run to run. About 2 s of each GPU report solve are not rounds (set-up,
download, read-out), which is why seconds fall less than rounds. A solve that
saves no rounds costs about 0.5 s more than cold (1 solve in 41).
`"warm_from"` in a detail row says which size a solve started from (null =
cold). `SOLVER_WARM=0` solves every size cold: a test switch for
`tools/research/size_sweep_timing.py` (run it against a cold and a warm server,
then `compare`), not a setting. Tests: `tests/warm.rs`, the `Carry` tests in
`sweep.rs`, `tests/gpu.rs::gpu_warm_start_is_a_head_start`; manual bench
`tests/warm_bench.rs`.

## The quick first pass

The quick first pass (`crates/solver/src/first_pass.rs`, card only; the idea is
Thomas-MMJ's, #291): before a flop is solved from nothing, a much smaller game
is, in which similar turn cards and similar river cards are one card
(`clusters.rs`). Its regrets go to every card (each hand takes them from the
hands that play alike on the card that was solved: suit for suit where that is
the same hand, else the nearest equities), and the real game then starts as
every warm start does, with an empty average and the clock at `WARM_CLOCK`.
- The regrets keep the clock of the rounds they come from (`regrets_ahead`);
  only the average starts at `WARM_CLOCK`. With both at 20, 6 of 16 flops
  slipped back after 60 to 170 rounds, to as much as three times their gap: one
  flop decision starts to swing, a little more each round. A plain solve can do
  that too (Tc7c3d with rich sizes, after round 280, just past its target), so
  a rise late in a solve is no proof of a fault in the pass.
- `Plan::of` / `Plan::of_three` decide by themselves whether a solve gets one:
  never a setting. Not with locks, fits, a player model or a saved solve, and
  not in reports, My Hands or the pool generator. It goes by how many strategy
  entries a round walks, suit twins left out (`walked_entries`): a smaller
  solve is over before the pass pays. 5090, to 0.3%, 2026-12-23: two players
  22 flops 65.6 to 58.3 s and four with rich sizes 60.5 to 57.6 s; three
  players Ks9d4c 236 to 183 s, Td9d6h 129 to 92 s. Three players from 400
  million entries since 1.72.4 (800 before; #322): 5090, 2026-12-26, mean of
  two, Ks9s4c and Td9d6h with 20 bb in the pot and 90 behind (420 million) 24.3
  to 22.5 and 24.2 to 22.2 s, Ks9d4c 30:85 (630 million) 40.4 to 34.5 s.
  Smaller ones are not timed. A pass of 200 rounds or with 30:24 groups is no
  better.
- An RX 9070 XT, 2026-12-27, two runs each: three players Ks7h2d (851 million
  entries) 111 to 68 and 83 s, Td9d6h (825, half of them suit twins) 30 and 36
  to 22 s, Ts9s4c (832, half twins) 22 and 24 to 27 s; two players Ks7h2d 6.1 to
  3.9 s (231 million) and 7.9 to 6.5 s (341), but 3.8 to 4.0 s (182). Below the
  limit it went either way too, so an AMD card has the same limits.
- The small game's own accuracy means little (it called itself 0.3% where the
  real game stood at 2.2 and 2.9%): never show it. So the server shows no
  accuracy before the real game is measured, and STOP during the pass still
  plays and measures one round of the real game.
- With three players that round is given up 10 seconds after STOP, and the spot
  is back to unsolved (see STOP below).
- `iteration` in the status runs from 0 to 20 during the pass and goes on from
  there; the time includes the pass. If anything about the pass fails, the
  solve starts from nothing. When the pass is over and the card then does not
  take the real game, the processor goes on from the pass (`base` in
  `gpu_solve_loop`, `Begun` with three players). For want of memory that happens
  with three players only: with two, a card that has room for the pass has room
  for the leanest way to solve the real game too.
- `SOLVER_FIRST_PASS=0` leaves it out and `1` gives one to every flop, however
  small: a test switch, not a setting. Tests:
  `tests/first_pass.rs` (card), those in `clusters.rs`; manual bench
  `tests/first_pass_bench.rs`.

## STOP on the card, and the solve after it

- THREE PLAYERS ON A SMALL CARD. A big flop is solved a few turn cards at a
  time there, and one round can take ten seconds and more. STOP used to wait
  for the round, then for the last accuracy check (two rounds of work at least,
  much longer where the turn cards take turns) and the copy (#326): 116 s on a
  rented T4 with 7.4 GB free, where a round took 7 to 15 s. It takes 3 now, 15
  during the first pass. Now a round of half a second or more waits for the
  card between its parts and asks for STOP there
  (`MwGpuSolver::iterate_until`); a shorter one is played to its end, because
  the waiting would cost it time. The last check, and the one round a warm
  start needs before it has anything to show, have to be over 10 seconds after
  STOP (`Ending::too_late` in `multiway_api.rs`, the same for the processor and
  a Mac's GPU); a check that cannot be, going by the last one or the quickest
  round so far, is not even begun. What part of a round had changed stays
  changed and does not count as a round. Without a last check, `exploit_pct` is
  still the one of the last check in `history`.
- WHAT THE NUMBER AFTER STOP IS OF. A solve on a graphics card or a Mac's GPU
  shows copies of itself. A round that STOP ended partway does not count, but it
  has changed strategies, so with three players it is copied and measured too
  (`part` in `multiway_api.rs`; not for a part of the very first round, which
  leaves the spot unsolved). Browse and the accuracy were of the round before
  when that one had just been copied or checked.
- A LOCK, A PLAYER MODEL OR A TRUST LEVEL RIGHT BEFORE STOP starts nothing over.
  The loops read STOP before they look at the locks (`stopping`), leave the
  restart to the next SOLVE (`restart_for_locks`, with three players
  `settle_locks`; the mark `locks_moved` stays, in a save as well) and take back
  an accuracy measured without them. They used to restart first and end there,
  and every decision showed each action as often as the others. Averages that a
  new trust level has already emptied get one round first (`is_bare`). Tests:
  `card_lock_tests.rs` (a card or a Mac's GPU), `stop_tests.rs`,
  `trust_tests.rs`, `live_tests` in `multiway_api.rs`.
- A SOLVE THAT STARTS WHILE ANOTHER IS STOPPING waits until that one has given
  back its graphics memory (`crates/server/src/card.rs`; the Preflop Lab says
  so, `phase: "waiting"`). Before, it could find the card full and stay on the
  processor. It does not wait for a solve that simply runs: on a card with
  room for both, they share it. Whatever takes graphics memory for a solve the
  user starts takes a `CardUse` first, and drops it last. On a Mac too, whose
  GPU works in the same memory as everything else.

## When a solve checks its accuracy

When a solve checks its accuracy (`crates/solver/src/check_plan.rs`): a check
changes nothing in the solve but costs as much as a few rounds, so
`CheckPlan` leaves out those that cannot be the last one. Checks stay on the
old grid (every 10 rounds after the flop, two or three players; every 50 in the
Preflop Lab, where Leafnet has just refreshed). From the last checks it works out when
the gap will reach the target (a straight line in log round / log gap), goes 85%
of the way there, and never further than half the rounds done or four grid
steps. So a solve ends at the round where a check at every grid point would end
it. A preflop solve with a target under 0.003 bb has more marks, the gaps at
which its rounds learn on more samples (`SharePlan`, see
[preflop-lab.md](preflop-lab.md)): it should not miss them.
Rounds and gaps are all it looks at, never the clock, so a solve ends at the
same round on every machine; keep it that way. `check_every` in `/api/solve`,
`/api/preflop/solve` and `/api/mw/solve` is a test switch: a number brings back
fixed spacing. Reports, size comparisons and My Hands' flops of two
players still check every 20 rounds (the plan would save them 0.4%); its flops of
three go by the plan.

The same plan says about how long a running solve still takes (`ends`;
`left_secs` in all three status replies, `web/js/time_left.js` on the page):
the check at which the gap should meet the target, or the last round if that
comes first, times the pace since the last check. It takes it that the gap falls
as gaps usually do (`USUAL`, the round count to the power of 1.9): the rounds
left were right within half in four of five cases, by the slope between two
checks only within 1.8 to 2.5 times. Rounds get quicker as a solve goes on, by
how much depends on the spot; `QUICKER` counts in a little of it. It needs two
checks, and between checks it only counts down. It reads the clock, so nothing
in a solve may go by it. In a trust sweep only the last level says it, and of
several bet sizes that are compared only the last one. My Hands says it for the
flop on the solver.

## How often a running solve is copied off the card

`CopyPace` (same file) says when a running solve is copied off the card so that
Browse can show it: at least a second apart and at most about 5% of the time.
This one does go by the clock, because a copy changes nothing. On a 5090 a copy
of a big flop costs as much as 17 rounds, more than all the checks. After the
flop (`due_to_read`) the first copy waits until the solve is within 10% of the
pot or was checked three times; a later one comes after 8 instead of 20 times
the copy's length when the gap is a quarter of what the last copy had, or when
Browse may open now. With the first copy after the first round, as it was, a
three-player flop whose copy takes six seconds showed an even split for two
minutes. To
judge a change: `examples/check_trace.rs` records a solve's gap at every grid
point and replays a plan on it; `tools/research/check_timing.py app` runs
two builds of the server on ten spots and compares rounds, times and strategies.

## Three players on the processor

Nearly all of a three-player solve goes into folds and showdowns
(`multiway/eval.rs`). A showdown is one walk over all hands in strength order;
`multiway/pairs.rs` keeps the weight of the other two's pairs of hands while
hands are added, so each hand of the player is read in constant time. Do not go
back to sums over 52 cards per hand: that was ten times the work.

Those sums exist twice. `Pairs` is for every processor; `wide::Table` in
`eval.rs` is the same for processors with AVX2 and FMA (nearly all PCs, picked
while the program runs, so the plain build of the Windows setup has it too) and
reads four hands at a time. The walks are written once, for the trait `Sums`.
Whoever changes the arithmetic of one changes the other: both have to add the
same numbers in the same order, and `both_tables_give_the_same_bits` fails when
they do not. That test needs a processor with AVX2, and Macs use `Pairs`.
`cargo test --release -p solver --test mw3_eval_perf` counts every kind of end
by hand; with `--ignored` it times spots instead, for two versions in turn.

With tournament prizes, or a side game, it also matters which of the two
opponents is ahead. That takes one or two more walks (`side_in_order`, `Order`),
and a player who has folded walks the rest of the hand too, so a round with
prizes takes about 1.3 times as long as for chips. To check a change there,
`icm_terminals_count_the_opponents_order` counts every three hands by hand.

A Mac's GPU prices the same leaves with kernels of its own
([metal.md](../metal.md#three-players)). A change of what a leaf pays belongs
there too; `leaves_are_worth_what_the_cpu_says` and
`prizes_are_worth_what_the_cpu_says` compare every one.

- A solve adds up in f32, as the card does. The numbers shown (`node_values`,
  `compatible_mass`, `showdown_equity`) use f64. An f32 price is off by a
  rounding error of the pot. Where two actions win as much, that decides which
  one a hand plays, so a solve is not the same to the last digit when things are
  added up in another order (`use_isomorphism` off).
- Hands that turn into one another when suits swap get one price (`mirrors` in
  `game.rs`), so they play the same to the last bit, and so do cards that mirror
  each other. A lock has to mirror too, which `locks.rs` sees to.
- A player who folded is priced at the fold (`folded_cfv`), without walking what
  the others still do. Not with ICM, where it matters who wins the chips.
- The accuracy check prices the best response and the average strategy in one
  walk per player (`EvalMode::Both`).
- Threads share out the cards of a chance node and, near the top of a walk, the
  actions of a decision where two of them or more are work enough for a thread
  (`each_action`, at most two such splits below each other, three on a river).
  So a wide river and a turn use several cores. A walk of little work stays on
  four threads at most. Those are a pool of their own (`FEW`), also on a small
  processor: among the threads of a big flop that solved beside it, a river
  waited up to a second for its turn.
- However the work is shared out, the answers are the same to the last bit:
  `tests/mw3_reasons_solver_parity.rs` compares them with a walk through the
  tree branch by branch on one thread.
- With two players the cards and the bets of a turn are shared out, and a river
  runs on one thread. `Sweep` in `scratch.rs` limits the threads by the size of
  the spot: 4 for a small turn, 16 for the others, all of them for a flop. On a
  5950X with 16 threads (31 Dec 2026) turns took 11 to 26% less time than with a
  limit of 8; 32 threads were no faster than 16.

`multiway_bench` with 3 threads on an M1 Max, wide ranges, billions of cycles
before and after: a river spot, 60 rounds, 10.1 and 0.3; a turn spot, 24
rounds, 168 and 13; a flop of 467M entries, 1 round and its check, 1,319 and
110. `/usr/bin/time -l` counts cycles, which hold on a busy machine where
seconds do not.

## Three players on a graphics card

The same work is in `multiway/kernels.cu` (dealt cards and decisions) and
`multiway/ends.cu` (folds, showdowns and, with prizes, the order of the
opponents). `multiway/gpu.rs` lays the tree out for them (`Plan`): what a kernel
is told of a node lies in one record (`Act`, `End`, `Deal`), and the showdowns of
one board are worked out one after another by the same block.
`plan_leads_every_node_to_its_own` plays that plan without a card.

- A decision that is held fixed (a lock, a player model) has its strategy in a
  table of its own, whatever the arenas are stored in (`Act::lock`). A lock
  restarts the solve on the processor (`settle_locks`), which then makes a new
  one for the card.
- A check is one walk per player there too (`up_both`): the values of his average
  lie in his own reach buffer meanwhile, which nothing reads while he is priced,
  and his reaches are worked out again after it. `gpu_one_walk_checks_like_two`
  compares it with a walk for each.
- A block of ends.cu works out up to four ends of one board in a row
  (`ENDS_IN_A_ROW`) and keeps the board's tables meanwhile. A thread takes four
  of the opponents' hands, or eight where they have more than 512 together
  (`mw_quick_*_wide`).
- A solve that starts on from a decision after a fold has two players who decide
  (`who`), and who folded is worth nothing.
- After a change here time wide ranges too, a turn and a flop: a look-up that was
  fine on narrow ones made wide turns 15 to 20% slower once.

## Re-solves and edited spots

Re-solves and edited spots go on from the last answer (same file, `warm.rs`):

- AFTER A LOCK. `Solver::locks_moved` is set by every change of the locks (and
  by a fit) and cleared by the next round; saves keep it. The solve loops then
  call `restart_after_locks`: the averages are scaled so that the old answer
  counts as `WARM_CLOCK` (20) rounds and the clock goes back to 20
  (`Solver::restart` in `rnr.rs`, `Kept`; the card does the same in
  `GpuSolver::update_locks`). Going on with every old round, as before 1.62,
  took two to three times the rounds, often more than a solve from nothing. A
  solve that still meets its target with the lock goes on as it was (a restart
  would cost it rounds). Scaling the regrets down is worse. So the iteration
  count RESTARTS with a re-solve: use `solves` in `/api/status`, not
  `iteration`, to tell whether a solve ran since (`solvesEnded` in
  `web/js/browse.js`), and `locks_moved` in the lock history to tell whether
  what it shows is from before the last lock. Three players do the same
  (`multiway/locks.rs`, `settle_locks` in `multiway_api.rs`), and a card
  measures the old answer itself.
- AFTER A LOCK BEFORE THE FLOP the Preflop Lab does the same
  (`pf_take_up_locks` in the server, `preflop/lock.rs`; see "Locks on one spot"
  in [preflop-lab.md](preflop-lab.md)). Three seats, Leafnet, target 0.005 bb: a
  big lock 580 rounds in place of 2,550; a spot locked as solved 50 rounds, and
  about 500 if it restarted too, hence the check before. 50 rounds in place of
  20 do about as well, 100 and 200 worse.
- LEARNED FLOP VALUES belong to the play they were computed for. What changes
  that play without a round (a lock, hero mode, the trust dial, `keep_learned`)
  calls `leaf_mark_moved`, so the next accuracy check runs the nets again; a
  changed table starts them from nothing (`leaf_reset`), like a new game.
- AGAINST A PLAYER MODEL (`read_villain`) only the hero learns. His regrets
  start from nothing at clock 0 and the averages keep a thousandth, so a line
  nobody plays still shows how it was played. On flops that takes 15 to 20
  rounds in place of 500 to 800, and ends nearer to a long solve than a start
  from his equilibrium regrets. `board_play` (reports) and WHY's private copy
  (`play_sometimes`) restart through the same call. Putting the model on the
  tree is a read-only walk over all cores (`ProfileWalk` in `query.rs`): on
  one thread it took longer than the solve (16 s on a flop of 1.1M nodes).
- AFTER AN EDIT of the spot. `build_spot` hands the regrets of the session it
  replaces to the new solver (`last_answer`) when `Solver::is_near` says so:
  same board, two thirds of both ranges in common, stack-to-pot ratio between
  two thirds and twice the old one, DCFR, no locks, no prizes, and room in
  memory for both. `carry_regrets` leaves the new solver at iteration 0
  ("ready"); `begin_carried` in `start_solve` puts the clock at 20. Hands are matched by their cards (new
  ones start cold), regrets scale with the pot, and when the number of sizes
  differs each new size starts from the nearest old one, sharing its positive
  regret. Very different ranges are WORSE than a cold start, hence the gate.
- NOT for a tree with many sizes: starting it from a few rounds of the same
  spot with fewer sizes gained nothing at 1.1M nodes, lost 15 to 30% on one of
  two flops at 3.4M and won 4 to 16% at 5.6M (RTX 5090).
- Tests: `tests/restart.rs`, `tests/warm.rs`, `resolve_tests.rs` in the server,
  `tests/gpu.rs::gpu_lock_change_restarts_the_averages_in_place`; before the
  flop `preflop_lock_tests.rs` in the server, `tests/preflop_locks.rs` and the
  tests with `lock` in their name in `tests/preflop.rs` and `preflop_gpu.rs`. Manual bench,
  old against new with a long solve as the judge: `tests/resolve_bench.rs`.

## Trees larger than the card (solve-cli only)

`SOLVER_GPU_HOST_PAGING` (soray42's, #255; variables in the technical
reference) keeps turn groups in page-locked host memory. The maintainer asked
for it to stay opt-in and out of the app.

- `Solver::without_arenas` has EMPTY stores. New code that reads, writes or
  copies `regrets` / `strat` must refuse it: `require_arenas()?` where the
  function returns a `Result`, an assert on `has_arenas()` elsewhere, and
  `GpuSolver::require_host_arenas()?` in anything that copies back from the
  card. An empty store does not fail by itself where a loop runs over it.
- `GpuPlan::page` changes only `node_data_off` and `arena_elements`. A kernel
  or a copy that takes the whole arena in one go (`update_locks`' restart, a
  whole-buffer download) sees the windows, not the solve.
- It is f32 only: paging small numbers would need a window for each of their
  three parts (scales, 16-bit numbers, the river's own).
- Tests without a card (`--features gpu`): `plan_page_layout`,
  `paged_offsets_fit_the_compact_store` (decisions with one action),
  `estimate_compact_host_layout_pages`, `paged_layout_moves`,
  `compact_host_refuses`, and those in `compact.rs`. With one:
  `gpu_paged_groups_match_resident`, `gpu_paged_abandoned_sweep_recovers`,
  `compact_host_matches_full_store`.

## Random games for the graphics cards

`tests/random_preflop.rs`, `random_postflop.rs` (two players) and
`random_three.rs` make up games by number and give each to the CPU and to the
card. From the same strategies one round has to do the same sums on both, and
both have to measure the same accuracy; on a Mac's GPU the leaf nets have to say
the same too. The games mix what the other tests try one by one: locks, player
models, held seats, the trust dial, prizes, side games, side pots, rake, like
suits, both storages and every way a card has to save memory.

```sh
SOLVER_RANDOM=1000 cargo test --release -p solver --features metal --test random_three -- --ignored --nocapture
```

- `gpu` or `rocm` for the other cards. Run some hundred games of the engine you
  changed: a kernel, a plan, a table the host sends to the card. A new option of
  a game belongs into its `spot` or `settings`, or nobody throws it.
- A game that goes wrong is printed with its number and its settings, and
  `SOLVER_RANDOM_FROM=number SOLVER_RANDOM=1` plays it alone.
- Side games are thrown with dice of their own (`dice::side_game`), so a number is
  still the game it was before there were any. `SOLVER_RANDOM_SIDE_GAMES=1` gives
  one to every game without prizes. In the Lab about one in four of them is
  seven-deuce (`lab_side_game`). After the flop with two players the prize for 7-2
  has dice of its own too, and `SOLVER_RANDOM_PRIZES=1` gives it to every game
  without payouts.
- Two numbers may differ without a fault. A hand with nothing to choose between
  has regrets of exactly zero in one engine and of next to nothing in the other,
  and so plays another way; whoever learns after it is not compared
  (`same_round`). And a hand that holds a card of the board has numbers that
  nothing reads.
- Where a card keeps its numbers in steps, the CPU starts from what the card has
  of them: what is too little for a step is gone, and such a hand plays evenly.

## AMD cards

- The card engines (`gpu/` for two players after the flop, `multiway/gpu.rs`
  for three, `multiway4/gpu.rs` for four, `preflop/gpu.rs` for the Preflop Lab)
  speak to `crate::device`, not to cudarc. With feature `gpu` alone that IS
  cudarc; `rocm` puts AMD's HIP behind the same names (`hip/`); with both, the
  card that is there decides at run time (`device_either.rs`). What the two share
  is behind feature `card`.
  The kernels are one text for both, with `hip/prelude.h` in front on AMD.
- On Linux `start.sh` chooses the build and `sdk_folders` in `hip/library.rs`
  loads the libraries. Both have to look in the same places. ROCm 10 installs to
  `/opt/rocm/core-10.2` and leaves nothing in `/opt/rocm/lib`, as its users say.
- One card has run them, a Radeon RX 9070 XT on Windows (December 2026): every
  check and test, at the speeds in [amd-cards.md](../amd-cards.md).
  `hip::check::passed` makes a card prove itself before its first solve, once for
  every set of kernels; one that computes something else is not used and the CPU
  solves, with the reason. Do not take that out: the other cards are untried. A
  card that gets the two-player check wrong is used for nothing, one that gets
  another wrong only not for that. The checks solve boards with like suits too:
  a kernel of its own copies what those branches learn.
- AMD's libraries can end the program that calls them, and what a user has not
  saved with it. So the server first has a second run of itself
  (`--try-amd-card`, `hip/apart.rs`) do whatever is new to this driver and this
  build: load the libraries, compile, check. What that one does not live through
  within five minutes is not used. `cache/amd_card_tried.txt` notes what went
  well. `solve-cli` and the tests go without it, but for `tests/hip_apart.rs`.
- The kernels need waves of 32 threads. A card or a build with 64 is refused in
  words, for every engine.
- An AMD card gives a block 64 KB of shared memory, NVIDIA's newer ones more and
  its GTX 900 and 1000 series 48 KB. Three players with any two cards each need
  47 KB for a showdown and 56 KB with tournament prizes
  (`plan_blocks_fit_the_shared_memory`). A spot that needs more than the card has
  is solved on the CPU and the note says why. The Preflop Lab needs at most
  10 KB.
- The ends of a three-player hand are in `multiway/ends.cu`, which comes after
  `multiway/kernels.cu` in the text the compiler gets. Until January 2027 AMD
  cards had kernels of their own in the same place. What makes such kernels slow
  on the RX 9070 XT:
  - Reads of an address that can lie in shared memory or not. A kernel that
    chooses its layout while it runs has nearly all of its reads of that kind.
  - Searches, where every number is waited for before the next one is asked for.
  - Much shared memory for a block: fewer blocks run at the same time.
- Four players (`multiway4/kernels.cu`, set `Four` of the check) run the text
  NVIDIA gets. Two things are AMD's own, both in `prelude.h`: the functions the text
  keeps apart (`__noinline__`) become part of their kernels, so that the compiler
  sees which addresses lie in shared memory, and `__fadd_rn`, `__fsub_rn` and
  `__fmul_rn` are never joined to one operation, which the sums with a carry in the
  text count on. When a spot goes on the card by itself was measured on the RX 9070
  XT (`worth_upload_amd`, [timings](../four-way-gpu.md#on-an-amd-card)). A slower
  card beside a fast processor can lose where that one wins.
- Tried there and left out: 128 threads instead of 256 for a showdown (slower),
  `-mcumode` (two players 2 to 5% faster, three no difference) and stores past
  the caches (`__builtin_nontemporal_store`: up to three times as fast in a
  kernel that only writes, slower in a solve).
- For RX 5000 and 6000 cards AMD's compiler (ROCm 7.2) fails on
  `gpu/kernels_q.cu` with its usual optimization, so `hip/nvrtc.rs` asks once
  more with `-O1`.
- The kernels are compiled on the player's computer by the compiler that comes
  with AMD's driver (comgr, `amd_comgr_3.dll`), asked in the two steps AMD's own
  hipRTC takes (`hip/nvrtc.rs`). hipRTC and HIP's headers come with AMD's SDK
  only, so `prelude.h` has the names the kernels use. A kernel that needs one
  more of CUDA's names needs it there too.
- Two pairs of AMD's libraries work: runtime 7 with compiler 3, and 6 with 2.
  The second is all that drivers from before May 2026 have, and the ones AMD
  still makes for RX 5000 and 6000 cards. That compiler has other numbers for
  what it is asked and does not know every word 3 knows, so after a change of
  the kernels both have to take them. The one in the driver of December 2026
  calls itself 2.9 and goes by the numbers of 3: asked with the old ones it ends
  the program. `Compiler::new_numbers` finds out which it is, not the version. A
  new driver on Windows has both pairs, and the RX 9070 XT passes with either:
  `SOLVER_HIP=6` takes the older one, for tests. On Linux the compilers run
  without a card, in a container with the packages `comgr`, `hip-runtime-amd`
  and `rocm-device-libs` of ROCm 6.2.4 and 7.2:
  `--lib amds_compiler_takes_every_kernel -- --ignored`.
- When Windows restarts the driver, AMD's runtime says nothing: every call goes
  on to succeed and does nothing (its waits report it since November 2026, in
  HIP's source). So after every copy to the host the card has to write a number
  and give it back (`Pulse` in `hip/driver.rs`).
- After a change of the kernels or of `prelude.h`: `tools/hip/compile_kernels.sh`
  (any clang with the amdgcn target, no card). After a change of the host code:
  `tools/hip/standin/README.md` runs it on a Mac without a card, for either make.
  A new cudarc call in one of the engines needs its twin in `hip/driver.rs` and
  `device_either.rs`.
- Tests: `tests/hip.rs` and, on the card, `tests/gpu.rs`, `gpu_fit.rs`,
  `gpu_kernel_parity.rs` (the first to run after a change of `gpu/kernels.cu`),
  `gpu_kernels_q_parity.rs` (the same for `gpu/kernels_q.cu`, small numbers),
  `gpu_rnr.rs`, `first_pass.rs`, `river_games.rs`, `river_oracle.rs`,
  `preflop_gpu.rs`, `preflop_gpu_rnr.rs`, `--lib gpu::` and
  `--lib multiway -- --ignored`, with `--features rocm` and `--test-threads=1`;
  `--lib multiway4::gpu`, which needs no `--ignored`; and the server's with
  `-p server --features rocm`. All of them pass on the RX 9070 XT, in about half an
  hour, but for one of four players, which [rounding](../four-way-gpu.md#on-an-amd-card)
  puts just over its limit. `solve-cli hip-check` is what a user runs, and
  `node tools/app-check.mjs` uses the whole app.

### The Preflop Lab on AMD

- **Sets of kernels.** `allowed` in `preflop/gpu.rs` lists the ones a game can
  use: `Lab` for every game, and one each for blockers, prizes, seven-deuce, the
  trust dial, the two-player net, the three-player net and the payout net. A new kernel file
  needs a set, a small game that uses it (`hip/check/lab.rs`) and a line in
  `kernel_texts`, which the check compiles. Every text has to be the same for
  all games, so that they can be compiled before anybody plays one.
- **Games of the check.** A small game always gets the fastest plan. The plans
  for a card with little room are asked for by name (`new_packed`, `new_bare`,
  `new_unpacked`, `new_large_pinned`). Together the games run every kernel the
  app can start.
- **What stays on NVIDIA**: the research engines (`preflop-research` does not
  build together with `rocm`) and the tests that measure time or memory with
  CUDA's events, pools and error names.
- How the work is cut up was measured on NVIDIA cards. On the RX 9070 XT the
  plans come out in the same order of speed.

### The time limit of Windows

- Windows restarts a graphics driver whose card does not answer for about two
  seconds, and what the card was doing is lost. AMD's runtime collects up to 256
  launches and hands them over as one piece. In a big Preflop Lab game that can
  be more than ten seconds of work (an estimate).
- So `hip/driver.rs` waits for the card after a number of blocks of threads
  (`Piece`), for all engines and on every system. How long a block takes
  depends on the card and the kernel, so it begins with 250,000 blocks, takes
  half as many after a piece of more than 0.25 seconds, and twice as many, up to
  2 million, after one of less than a quarter of that. The wait costs less than
  a hundredth of a piece.
- The longest piece on an RX 9070 XT was 0.08 seconds on a three-player flop of
  8.3 GB and 0.05 in the Lab (the two speed lines of `hip-check` say it), and 0.5
  and 0.15 while another program kept the card busy. No launch is cut in two, so
  a card many times slower can still get near the limit. The limit itself has not
  been tried: that PC allows its driver 20 seconds (`TdrDelay` in the registry).
- AMD's runtime asks Windows not to watch the time, and Windows can interrupt a
  launch when hardware scheduling is on. Nobody has seen either hold here, so
  do not count on them.

### Memory other programs use

- On Windows AMD's driver calls everything free that this program has not taken
  itself, a game's memory too. Windows gives a solve what it asks for all the
  same and moves what does not fit to the computer's own memory, which slows the
  card many times: with 13 of 17 GB taken by another program a two-player flop
  took 373 ms a round instead of 49.
- So `hip/windows.rs` asks Windows how much others use, and every engine first
  plans with the rest (`left_by_others` in `gpu/mod.rs`): in more card groups or
  in smaller numbers, which cost much less. Only a spot that does not fit into
  the rest gets the old budget. DXGI's answer to the same question is no use: it
  promises nearly the whole card.
- One two-player solve of many (a report's board, a hand of My Hands) goes
  through `GpuSolver::in_batch`, on every card: smaller numbers where the usual
  ones do not fit into what is free, but never card groups, because WHY and the
  reports lock decisions afterwards and groups take no locks. Only a 16-bit store
  can be solved in smaller numbers, so a board that does not fit beside other
  programs gets one (`beside_others` in the server).
- When a lock comes into a solve that runs in groups, the server goes on with it
  in one piece (`in_one_piece`), with the rounds it has.
- What is free need not be in one stretch, and `hipMalloc` on Windows wants each
  block in one: with 14.5 GB free there was room for 16 blocks of 512 MB, or for
  three of 2 GB. A block without a stretch lies in the computer's memory, and no
  call says so. The only sign is Windows' "Shared Usage" of this program, which
  grows by it. `hip/pieces.rs` looks there before and after each block of 16 MB
  or more, and makes one that went astray again: memory by the 16 MB
  (`hipMemCreate`), put behind one range of addresses (`hipMemMap`). Of those
  12.6 GB went into the same 14.5, and a solve of 12.1 GB takes 99 ms a round
  there instead of 434. Every piece is written and read once before it is used.
- `SOLVER_PIECES=<KB>` makes every buffer of pieces of that size and
  `SOLVER_PIECES=0` none, for tests. Run the engines' tests with 2048 after a
  change of it: a copy, a fill or a kernel that takes a buffer for one block of
  the driver shows then.
- AMD's runtime gets two settings before it loads (`settle_runtime` in
  `hip/library.rs`), unless the computer has them already.
  `GPU_NUM_MEM_DEPENDENCY=0`: it lets a kernel start before the last one is done
  when the two name different blocks, and two pieces of one buffer are different
  blocks to it. `GPU_RESOURCE_CACHE_SIZE=64`: it keeps freed blocks for later, up
  to an eighth of the card.
- NVIDIA's driver has the same blind spot on Windows. There `gpu/wddm.rs` asks
  NVIDIA's own library (NVML) what is really free, and that is what
  `device::memory` gives; three players leave 12% of the card alone as well,
  because the others may want more while a long solve runs.
- `SOLVER_GPU_LEFT_GB` says how much is left, for tests, on any card.
  `-p server card_lock` with `SOLVER_GPU_LEFT_GB=1.2` runs the lock tests in
  groups.

## Refining a heads-up line in Browse

Server level 80 adds `/api/subgame/{look,solve,status,stop,undo}`. `look`
belongs to a specific solve, lock revision and path. A worker solves a copy
of the selected subtree, starting over behind rare actions. Applying the
result also updates suit twins. Keep the last undo until another refinement
is applied or the parent changes. Refuse conflicting edits and saves during
refinement. Tests: `cargo test --release -p solver --lib subgame`,
`cargo test --release -p server --bin gto-server subgame` and
`node tools/test_subgame.mjs`.

## Decisions with one action

A player who can only check has nothing to learn, so with two players such a
decision has no entries in the arenas: its `data_offset` is `NO_DATA`
(`tree.rs`). It is still a decision with one child, which Browse shows and which
can be locked. Everything that reads or writes arenas by node, on the processor
or on any card, asks `Node::has_data()` first and passes reach and value straight
through. In a kernel that is `node_na[n] == 1`; the plan's `node_data_off` holds
`u64::MAX` there. A new engine that forgets it writes over another decision.
A fit there (LEAST EXPLOITABLE) has nothing to do, so the card gets none
(`GpuSolver::update_fits`): until 1.139.0 it refused the whole solve.

After a street that ends where nobody can bet any more, the rest of the board is
dealt as after an all-in call (`any_bet_possible_from`), so Browse goes on to the
next card without showing Check, Check. Saves from before 1.136.0 keep the shape
they were made with (`TreeConfig::single_action_rows`), and so does the data
pool's memory estimate, which decides what a job draws. Programs before 1.136.0
refuse newer saves ("does not fit its tree"). With 16-bit numbers on the card the
two shapes round differently, because the rounding is drawn by node number.

Tests: `tests/single_action_nodes.rs`, `tests/metal.rs` on a Mac, and
`a_fit_where_there_is_one_action_changes_nothing` on a card.
