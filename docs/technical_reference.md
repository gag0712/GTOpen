# Technical reference

Engine details, runtime settings, historical benchmarks, and scripting interfaces.
For installation and the app workflow, start with the [README](../README.md).

## Runtime settings

Optional environment:

| var | default | meaning |
|---|---|---|
| `PORT` | 3737 | HTTP port |
| `GTOPEN_HOST` | `127.0.0.1` | HTTP bind address: an IPv4/IPv6 literal, not a hostname. A non-loopback value exposes the unauthenticated API (solves, locks, saves, the served `docs/`/`research/` files) to the network. The Windows launcher probes and opens the selected address. Wildcards use a loopback URL in the same family: `0.0.0.0` opens `127.0.0.1`, and `::` opens `[::1]`. `::1` remains IPv6-local-only; `0.0.0.0` and `::` expose the listener to the network |
| `SOLVER_THREADS` | physical cores | rayon worker threads (SMT hurts this workload; 12–16 is the sweet spot on a 5950X) |
| `SOLVER_COMPRESS` | `1` (interactive), auto (reports / My Hands) | `0` = full-precision f32 arenas; `1` = 16-bit compressed; unset keeps reports, size comparisons and My Hands in full precision when an NVIDIA or AMD card solves the flop and RAM allows, 16-bit compressed otherwise, with a Mac's GPU too (on the CPU f32 is slightly slower) |
| `SOLVER_GPU` | 1 (if built with `gpu`, `rocm` or `metal`) | `0` forces the CPU engine even when there is a GPU |
| `SOLVER_GPU_MEM_MB` | live free VRAM − 512 MB | manual VRAM cap for a graphics card (a Mac's GPU goes by the free memory of the Mac); spots over budget are solved in smaller numbers or a part at a time, and on the CPU when even that does not fit |
| `SOLVER_MEM_MB` | 80% of free RAM (with two players 48 GB at most) | solver-arena + tree RAM budget; bigger builds are refused |
| `PREFLOP_EQ_SAMPLES` | unset | Research: price with a Monte-Carlo equity table of this many deals per hand-class pair instead of the exact one |
| `PREFLOP_MAX_NODES` | RAM-derived | Preflop Lab tree-size limit; the lab shows a live estimate + this machine's caps before BUILD |
| `PREFLOP_MAX_ARENA_MB` | ~40% of free RAM | Preflop Lab regret/strategy memory limit (MB) |

## Postflop all-in threshold units

`POST /api/spot` and the nested `spot` in `POST /api/reports/run` use
**percent of effective stack** for `allin_threshold`. Omission defaults to
`67` (67%), the value a new setup shows on the page. Numeric values must be in
`[1, 100]`; invalid values return HTTP 422 before building a tree or replacing the
current session. `/api/mw/spot` (three players) has the same default, but takes any
number above 0 and up to 100 as a percent (a bare `0.85` is 0.85% there), answers 400
to others, and does not know the form with `percent` below.

A report takes a three-player spot as `three` in place of `spot`, with the body
of `/api/mw/spot`.

| HTTP value | Meaning | Solver/CLI fraction |
| --- | --- | --- |
| omitted or `67` | 67% | `0.67` |
| `85` | 85% | `0.85` |
| `1` | 1%, preserving the existing HTTP convention | `0.01` |
| `100` | 100%; keep sizes until they reach the stack | `1.0` |
| `{"percent": 0.85}` | intentional 0.85% | `0.0085` |
| bare `0.85` | HTTP 422: likely copied CLI units | — |

For intentional thresholds below 1%, use the explicit object form
`"allin_threshold": {"percent": 0.85}`. Its `percent` must be finite, greater
than zero, and at most 100. Extra object keys are rejected. Status and report
readbacks use this form for sub-1% values so they can be submitted again;
ordinary thresholds continue to serialize as numbers. The setup UI performs
this encoding automatically and displays percent values.

CLI `SpotConfig.tree.allin_threshold`, including `bench_spot.json`, continues
to use a **fraction**. Convert a CLI fraction to an HTTP percent by multiplying
by 100: CLI `1` becomes HTTP `100`, not HTTP `1`. Units are never auto-detected.
Clients that deliberately sent numeric values below 1 must migrate to the
explicit percent object. Values above 100 are now rejected; use 100 to retain
configured sizes until they reach the stack. Existing solver save formats and
their tree configuration are unchanged: a CLI spot file or save without the
field still gets the fraction `0.85`, so it builds the tree it always did.

What the threshold is measured against: the stack the player had when the
street began, or the largest of the others still in where that is less. A bet
or raise whose total for the street reaches that share of it is offered as
all-in instead. With 76 behind on the flop and a threshold of 67, any bet of
50.92 or more is all-in. With three players and 100, 20 and 20 behind the first
can win or lose 20 at most, so any bet of 13.4 or more is all-in. (A
three-player tree used to go by the player's own stack alone, and a save from
then still does.)

## Engine

- **Algorithm**: Discounted CFR (α from 1.1 to 1.6 over the first 80 rounds,
  β=0, γ=4; α=1.5 and γ=2 for solves that start on the river; α=1.5 with four
  players) with alternating updates, vectorized over hands. The data
  generator solves the flops it reads turn ranges off with α=1.5 throughout:
  the pool's check solves them again and compares the ranges after as many
  rounds, and uploads come from many versions. CFR+ and
  Predictive CFR+ (PCFR+) are selectable per solve (`POST /api/solve {"algorithm": "pcfr+"}` or `SOLVER_ALGO` in the CLI).
- **Compressed arenas (16-bit)**: regrets stored as i16 and strategy
  sums as u16, quantized per node against the node's max magnitude — half the
  memory of f32, and faster on big trees because CFR is memory-bandwidth
  bound. Accuracy regressions compare it with f32; this is not a universal
  error bound for every game. CPU updates use reproducible stochastic rounding
  to retain small changes. A full save (`--save` of the CLI) is full-precision
  f32, the app's SAVE writes [small saves](#small-saves), and both load into
  either mode. [CPU convergence details](postflop_convergence.md).
- **Zero-allocation traversal**: all per-node-visit scratch vectors come from
  a thread-local buffer pool instead of malloc.
- **CUDA GPU solver**: level-synchronous CFR with f32 working arenas in VRAM
  (`--features gpu`). On the current RTX 3090 benchmarks, the 1.35M-node
  rainbow/two-tone flop cases take **51.8 / 31.4 ms per iteration**.
  Exploitability also runs on the GPU, with reusable evaluation graphs and
  batched root downloads. Node locks, DCFR/CFR+, and both CPU storage modes
  are supported; PCFR+ uses the CPU (with three players a card runs it too). Compressed CPU arenas decode on upload
  and re-encode on sync. Visited action blocks are packed where worthwhile,
  value scratch is reused between tree levels, and inactive state is preserved
  for exact save/resume and CPU browsing. The server uses CUDA when available;
  `SOLVER_GPU=0` opts out. The default VRAM budget is **live free VRAM minus
  512 MB headroom**, with `SOLVER_GPU_MEM_MB` as a manual override. On Windows
  "free" is what no program holds, the desktop and browser included
  (`gpu/wddm.rs`), and a three-player solve also leaves 12% of the card alone.
  The final GPU plan is checked at solve time; allocation or CUDA failures fall back to
  CPU. The UI's conservative full-tree estimate can exceed that final plan.
  A spot over the budget is tried in less memory before the CPU takes it, with
  nothing to configure (`GpuSolver::new_auto`; three players: `choose` in
  `multiway/gpu.rs`): 16-bit regrets, sums and reaches (`kernels_q.cu`,
  `gpu/small.rs`), whole or in groups of first-layer cards, then 8-bit numbers
  on the river. Three players go in groups in f32 first, and in smaller numbers
  only when that is not enough. With two players locks, fits and "trust the read"
  run whole only; with three a spot with locks goes in groups too. A spot that
  fits uses the f32 kernels of `kernels.cu`, unchanged. Small
  numbers take as many iterations as f32 to 0.3% of the pot. Closer than that
  some spots need more (about 1.5 times as many to 0.1% on Td9d6h), and 8-bit
  numbers can stay further off, so they come last. Timings:
  `crates/solver/tests/small_numbers_bench.rs`.
  See [current performance and validation](../research/autoresearch/gpu-pass.md).
  An AMD card runs the same kernels through HIP (`--features rocm`), after the
  flop and in the Preflop Lab; only the showdowns and folds of three players are
  written anew for it. On Windows it plans with the memory other programs leave
  of the card: [GTOpen on an AMD card](amd-cards.md).
- **Metal GPU solver** (`--features metal`, what `start.sh` builds on Apple silicon):
  two-player postflop on the same plan as CUDA; three players and the Preflop
  Lab have engines of their own (`metal/three/`, `metal/preflop/`). See
  [metal.md](metal.md).
- **Terminal evaluation**: O(n) sorted showdown sweep with exact card-removal
  (blocker) accounting via per-card prefix sums; precomputed 7-card strengths
  for every river runout. On the CPU a round and an accuracy check that
  come to a river first take the opponent through all of it and then price the
  endings four at a time, one sweep for four (`river.rs`): the same values to
  the last bit. A river of more than 500 nodes goes decision by decision until
  what is left is smaller, because all of it is in memory at once.
- **Exploitability**: true best-response traversal both ways, reported as % of
  pot — a best-response measure for the configured game; locks change the game being evaluated.
- **Parallelism**: rayon across chance branches; arenas use disjoint unsafe
  slices (each tree node's data is touched by exactly one branch).
- **Suit isomorphism**: chance branches that are suit-symmetric (given the
  board and ranges) are solved once and mirrored exactly — ~1.4x on two-tone
  flops, ~2.2x on monotone, no effect on rainbow. Exact (verified against the
  non-isomorphic solver). Read-only CFV traversals can skip zero-opponent-reach
  subtrees; learning traversals still update their own strategy averages there.
  The three-player engine does the same on the processor, on the card
  (`multiway/gpu.rs`) and on a Mac's GPU: about 1.6 times fewer runouts on two-tone and paired
  flops and 3.5 times fewer on one-suit flops, and the arenas on the card hold
  only the branches that are swept.
- **Trees**: per-street/per-player bet, raise and (OOP) donk sizes, all-in
  threshold conversion, raise caps, NL min-raise rules, rake (% + cap),
  flop/turn/river root. EVs use the pot-share convention (EV OOP + EV IP =
  pot): they are counted from giving up at the decision, so a fold is 0. With
  [payouts or a side game](#postflop-icm) too, but there they are not chips of
  the pot and do not add up to it, and EQR divides by what winning the pot
  brings (`Spot::given_up`, `Spot::pot_worth`).
- **Accuracy tests** (`cargo test -p solver --release`): hand evaluator vs an
  independent reference on 20k random deals; range parser round-trips; the
  clairvoyance game converges to its known closed-form solution (bet-ratio
  1/3 bluffs, MDF 50% calls, EVs exact); equity matches brute-force
  enumeration; full flop trees reach <1% pot exploitability; node-lock
  semantics; save/load roundtrip (both storage modes); compressed-vs-f32
  exploitability equivalence; PCFR+ convergence; exploit-view best response
  vs a locked station (bets the nuts, never bluffs, BR EV dominates);
  per-hand locks land on the right combos across suit-isomorphic runouts;
  preflop CFR vs an independent fictitious-play Nash oracle on HU jam/fold,
  plus multiway limp-tree chip conservation and rake-drain direction.

## Trust the read (postflop)

A postflop profile lock fixes the villain's whole tree, and the hero's
re-adapted strategy is a full best response to that read. `Solver::set_trust`
adds Restricted Nash Response (Johanson, Zinkevich & Bowling 2007): with
probability p the villain plays the profile locks, otherwise he plays freely
and learns against the hero. The hero does not know which villain he faces,
so his strategy keeps updating that belief along the hand; a line the profile
never takes tells him he faces the free villain.

- **Semantics**: profile locks are the read. Manual point locks and running
  fits bind both villains. The read villain is today's locked villain: he
  re-adapts wherever the profile leaves a node open (deep raise lines below
  its mass cutoff, for example) in the main arenas. The free villain has his
  own regret and strategy arenas while the dial is on, copied from the main
  ones when it turns on. The two must not share open nodes: a shared node
  learns only from the free villain's values while the read plays it too,
  and on the deep bench flop trust 0.9 then stalled at 0.12% pot instead of
  reaching 0.001%.
- **p = 1** (or unset) is today's lock-and-re-adapt solve; **p = 0** is the
  unlocked solve, bit for bit on the CPU (`tests/rnr.rs`).
- **Engine**: each iteration runs the hero's pass and two villain passes: the
  read villain's (an ordinary locked pass) and the free villain's (profile
  locks off, his own arenas). The hero's pass carries the villain's reach as
  two stacked blocks (read, free) and evaluates terminals against
  p × read + (1 − p) × free, which is exact because terminal values are
  linear in the opponent reach. The GPU keeps the free villain's arenas and
  one extra copy of the villain's reach, filled by a second down sweep and
  mixed before the hero's up sweep (`tests/gpu_rnr.rs`). The villain's two
  sweeps share the reaches the hero's sweep computed. On the 5090 bench flop
  (1.35M nodes) an iteration with the dial on costs 33 ms against 19 ms for
  the locked solve, the same at every trust level (`tests/rnr_bench.rs`).
- **Readout** (`Solver::trust_readout`, `GpuSolver::trust_readout`): the
  hero's EV against the read and against the mixture, and the EV of a villain
  who best-responds to the hero (profile locks off). With unraked chip EV,
  including winner-take-all without cash bounties, it also gives the hero's
  worst-case EV, which is the pot minus that number.
  While the dial is on, `exploitability` measures the trust game: the hero's
  best-response gain against the mixture plus p times the read villain's
  gain and (1 − p) times the free villain's gain, halved.
- **A new trust level** restarts the average strategy (`restart_averages`):
  otherwise DCFR's weighting keeps iterates of the old game and a
  warm-started sweep stalls. Locked nodes keep their pre-lock average, so
  re-applying a profile still rakes from the solve. The restart does not
  depend on the solver's own iteration count, which is stale while a GPU
  drives the solve. A warm sweep from trust 1 down to 0 on the bench flop
  converges to 0.3% pot in 80 to 200 iterations per level.

**Server and UI.**

- **Setting the dial.** `POST /api/trust {"trust": p}` sets the dial; `null` unsets it, which means full trust. A running solve picks the change up at once: a new level restarts the average strategy, and the iteration budget and the convergence chart start again. `/api/solve` also takes `trust` to set the dial before the run.
- **Readout.** When a solve ends with a villain profile locked, `status.trust_readout` gives the level's `TrustReadout`, computed on the GPU when the solve ran there. Any lock edit clears it.
- **Sweep.** `/api/solve` with `"sweep": [levels]` solves the levels in order, each warm-started from the last. An empty list means 1, 0.9, 0.8, 0.7, 0.5, 0.25, 0. `max_iterations` and the target apply to each level.
  - A sweep needs a profile lock.
  - `status.trust_sweep` lists the levels, the one being solved, and one point per finished level: the readout plus its iterations and seconds.
  - STOP ends the sweep with the levels it finished.
  - The curve stays through later plain solves, so you can pick a level and RE-SOLVE. A lock edit clears it.
  - While a sweep runs, `/api/trust` is refused.
- **Browse.** With a villain locked, the model's chip in the LOCKS list shows the trust level (also when this browser does not know the model by name, as with a save made elsewhere). A click on it drops the TRUST THE READ box down over the grid: the slider (5% steps), the last readout and SWEEP. The sweep curve plots the hero's EV against the read (solid) and his worst case (dashed) over trust, and clicking a point sets that level.
- **After a refresh.** The preflop line and the models of a spot are page memory (`browser.preflop`). When the page has none for the spot the server holds, `restoreLabContext` (app.js) finds the export it was built from among the ones SEND TO POSTFLOP kept in this browser (`gtopen-pfl-spots`), comparing pot, stack and both ranges as SETUP writes them (`web/js/lab_context.js`). Which seat's model is on comes from the lock history's `profile_players` on every Browse refresh.
- **Saves.** A save keeps the level and the free villain, so LOAD brings back the same game: the level, the play, the last readout, and SOLVE goes on from there. (A full one has no readout: the next solve measures it.) A sweep's curve is not in it. Programs that do not know the dial refuse the file, because they would go on at full trust. See [saves](#trust-saves).
- **Reports.** A vs-villain report takes `villain.trust`. The hero then re-adapts at that level, and each flop's `villain_lock.trust` holds the readout. The REPORTS form adds the level to the villain's name, so the library and Compare show it.

## Trust the read (preflop hero mode)

In Preflop Lab hero mode every other seat is frozen, and a seat with a profile plays it (its "read"). `PreflopSolver::set_trust(Some(p))` turns on the same dial as postflop (`preflop/rnr.rs`). Each profiled seat other than the hero is, independently of the others, its read with probability p and otherwise a **free type** that ignores its profile and keeps learning against the hero. Point locks bind the free type too. Solver and frozen seats without a profile are not affected. The hero solves against the mixture without knowing which types he faces.

- **Engine (CPU).**
  - Each free type has its own arenas, seeded from its seat's table regrets.
  - The traversal carries one extra reach per free type.
  - Terminals see each ruled seat at t · read + (1 − t) · free, and the one that traverses at the range of its own type (only a seven-deuce prize looks at it).
  - Each iteration runs the hero's pass, then one pass per free type, then discounts both arena sets.
  - The mix is exact wherever the terminal value is multilinear in the opponents' ranges: fold wins, heads-up pots, the coupled-deck and legacy multiway models, and side pots in chip EV. `tests/preflop_rnr.rs` checks it against the expectation over the four type pairs of two seats.
  - The exact 3-way table and ICM normalize the ranges they combine, so there the mixture is priced as one range. This is an approximation, and it matters only where two ruled seats meet in one pot.
- **Engine (GPU).**
  - Where a ruled seat does not traverse, it plays the behavioral mixture of its two types. `pf_rnr_mix` (`gpu/rnr.cu`) writes that mixture into the forced-policy table before each pass. The seat's reach is then exactly the mixed reach, so the down sweep and every terminal kernel (ICM and side pots included) run unchanged.
  - The free arenas sit after the main ones.
  - Each pass swaps in its own seat modes, forced offsets and arena offsets: all mixed for the hero, one seat free, or one seat read for evaluation.
  - The normal plan does this, in one piece or, when the game is too big for the card, in parts (large-game mode); shared evaluation declines the dial.
  - `tests/preflop_gpu_rnr.rs` matches the CPU in chip-EV, side-pot and ICM games.
- **Anchors.**
  - An unset dial is plain hero mode.
  - At 100% the hero plays the max exploit, while the free types learn a response that carries no weight for the hero. That response is what the readout's "if they adapt" number measures.
  - A new level restarts the hero's average (iteration 0).
- **Readout** (`trust_readout`, bb/hand): the hero's EV against the reads, against the mix, and against seats that adapt.
  - With three or more players an adapting seat maximizes its own EV, not the hero's loss. So "if they adapt" is not a strict worst case.
  - Under ICM, adapting seats can even help the hero.
  - While the dial is on, a ruled seat's gap is its free type's gap, and its EV is the trust-weighted EV of its two types.
- **Server.**
  - `POST /api/preflop/trust {"trust": p|null}` sets the dial; it is refused while a solve runs.
  - `/api/preflop/status` mirrors `trust` and `trust_seats` (the seats it acts on), and `trust_readout` is measured at each accuracy check.
  - Table, hero or lock changes clear the readout.
- **Saves** of a game with the dial on use `GTOPREFLOPG` (version 16, a superset of 15, the same in the original GTOpen), so older programs refuse them rather than go on with the hero's numbers against the reads alone. The level is in the header (`trust`), the readout with the last accuracy check (`measured`), and the free types' regrets and sums end the file (`free_seats` names their seats). SOLVE goes on from there, on the CPU to the last bit. Where the dial does nothing (no hero, or nobody to read) the file has the format it always had, and the level for later. 1.118.4 to 1.122.1 wrote `GTOPREFLOPT`, or `GTOPREFLOPU` with a side game; those open too.
- **UI.**
  - Below HERO, the TRUST THE READ row appears in hero mode when another seat has a profile.
  - It has a 5% slider, OFF, the seats it applies to, and the last readout.
  - RE-SOLVE adapts the hero at the new level.

## Preflop continuation model

At leaves with **three live players**, including all-in showdowns, new preflop games deal all three hands from one deck since 1.122.0 ("Exact 3-way table" below). At leaves with **four or more**, and with three in games built before, they use `coupled_deck_v1`. A deterministic table of 1,024 samples (seed 90210) assigns coupled latent hand strengths. Each sample awards the pot to its winning hand(s), so the players' shares sum to the pot after the configured rake. This replaces the old product of separate heads-up equities, which could substantially undervalue multiway calls.

These latent strengths are an approximation, **not jointly dealt physical hole cards and boards**. Opponent card removal remains approximate: heavily overlapping premium ranges can still produce large errors. Pot conservation and a small best-response gap establish consistency within the configured model; they do not establish accurate real-game equity or a unique multiway Nash strategy.

**On the CPU** nearly all of a multiway solve goes into these shares, so `CoupledDeck::equities` takes eight samples at a time in 32-bit floats, and each group of classes that tie in a sample once (57 groups on average, of 169 classes). It stays within 1e-6 of the plain 64-bit pass its tests keep, and gives the same bits on every processor, which is why it names no fused multiply-add. A seat that has folded is not followed to the end of the hand either: it has lost what it put in, times the chance of being there (`PreflopSolver::settled`; with payouts a folded seat still gains when another one busts, so there the hand is played out). Rounds of three games on four threads of an M1 Max that was busy with other work, before and after (2026-12-25): six-handed 100 bb with limps, 105,536 nodes, 20 to 22 s and 2.6 to 3.0 s; four-handed, 3,414 nodes, 0.8 s and 0.18 s; heads-up, 40 nodes, 16 ms and 1.1 ms (one thread takes a game that small, `first_depth`). What an ending asks of a range (its weight, each class's part of it, and what is left of it for someone who holds two cards) is worked out once and kept with the range (`preflop/reach.rs`): all endings behind an action ask the same.

**Learning on a share of the samples** (`preflop/sample_share.rs`, on all three engines since 1.119.0, on cards since 1.45.0). Pricing every pot of three or more players on all 1,024 samples was three quarters of a round and more, and far from the end of a solve it buys nothing. (Since 1.122.0 pots of three read no samples in a new game, so this is about pots of four and more. The times below are from before that.) So each seat's update reads a run of the samples only, another run for every update: windows start at every 32nd sample, and which one is taken goes by a fixed seed, the round and the seat (`window`). Every sample is used equally often, so nothing is added on average, and which ones a round reads does not go by what was before it: rounds that were stopped and picked up again give the same digits as in one go. (How many it reads goes by the checks, and a solve that was stopped had one more.) What is left out comes back as noise in the strategies, which the averages thin out. A check on a card or a Mac's GPU reads all 1,024, one on the processor all of them wherever it counts (below), so the gap a solve ends at means what it always did.

`SharePlan` says how many: on cards and a Mac's GPU 64 down to a gap of 0.003 bb, 256 down to 0.001 bb, then all of them, the same for every pot. Up to 1.118.6 cards took 64 down to 0.01 bb and then all, and since the page asks for 0.005 bb, that last stretch was two thirds of the time; the processor and a Mac's GPU never took a share. Measured (2026-12-27, eleven games of three to eight seats, 20 to 250 bb, with and without learned flop values and payouts): down to 0.003 bb the gap on 64 samples falls round for round as on 1,024. After that it depends on the game where the noise stops it: at 0.0005 bb in a six-handed game without learned flop values, near 0.002 in an eight-handed one of 25 bb, at 0.003 in a four-handed toy game of 5 bb. A gap that has all but stopped falling (less than the 0.7th power of the rounds since half as many) therefore ends the share at once, whatever its size.

Seconds to a gap of 0.005 bb, by the rule up to 1.118.6 and by this one, 2026-12-27, on a computer with nothing else to do:

| Game | Nodes | Radeon RX 9070 XT | Ryzen 7 9800X3D |
| --- | --- | --- | --- |
| six-handed, 100 bb | 20,735 | 22.0 and 7.1 | 221 and 31 |
| six-handed, 100 bb, no learned flop values | 20,735 | 2.4 and 0.96 | not measured |
| eight-handed, 25 bb | 30,833 | 13.5 and 5.2 | 222 and 30 |
| the same on a bubble (payouts) | 30,833 | 24.5 and 9.3 | not measured |
| the same with limps | 211,894 | 132 and 57 | not measured |
| four-handed, 40 bb | 1,018 | 1.6 and 0.8 | 7.3 and 1.2 |
| three-handed, 20 bb | 136 | 0.66 and 0.40 | 0.41 and 0.10 |

The accuracy checks, which are the same by both rules, are not in these times.

**By weight on the processor** (since 1.121.2). Most pots of three or more players come up less than once in a million hands, and each of them took as long as the big ones. After 100 rounds of a six-handed 100 bb game the pots with nine tenths of all weight (how often the others' play leads to a pot, times its size in bb; with payouts or a side game, times what winning it is worth) took 4% of that time, and 57% of it went to pots with 0.002% of the weight between them. So on the processor a pot reads as many samples as its weight asks for. From 0.02 bb on (`FULL`) that is the whole share, below it 8, 16, 32 and so on, the first run with (run / share)³ ≥ (weight / 0.02)² (`run_of`). For a given number of samples in all, that is where the noise is least. Runs begin at every eighth sample here, so that the short ones come by all of them. The few pots that do read the whole share can then have more of them sooner, and it is their noise that holds a solve up: 64 down to a gap of 0.02 bb and not to 0.003, then 256 down to 0.001 bb as elsewhere (`STEPS_BY_WEIGHT`). When the gap has all but stopped falling, the big pots get every sample at once, and only if that does not help either all the others do too.

The original works out the pots of a part of the tree eight at a time instead, each on all 1,024 samples (`pots.rs`, its 1.132.2). On top of the short runs here, eight pots that read the same run at once, that gives the same bits and saves nothing, so it is not in. Tried on 1 January 2027 on three threads of an M1 Max that was busy with other work, two runs each with it and without: twelve rounds of a nine-handed 30 bb game (75,669 nodes) took 4.7 and 5.7 s, and 5.5 and 5.6 s; sixty of a four-handed 100 bb one (11,710 nodes) 4.3 and 4.6 s, and 4.0 and 4.3 s; six of a six-handed 100 bb one with limps and four raises (1,078,582 nodes) 17.6 and 22.3 s, and 16.4 and 24.5 s. The original, which prices pots of three with the samples too, takes 58 to 91 s for those six.

A solve's accuracy checks go by weight as well (`check_accuracy`), with every sample from a weight of 0.0001 bb on (`FULL_IN_CHECKS`) and another run for every pot. In ten games of three to eight players, 20 to 250 bb, with four to six checks each, they found the gap of a check on every sample to 0.000006 bb (to 0.0000015 in all but an eight-handed one of 150 bb) and each seat's EV to 0.0000002. With six and eight players they took a twentieth to a third of the time. The gap and each seat's EV that the page shows come from these checks. What it shows of a hand, the EV of each action, is priced on every sample of every pot. `GTOPEN_FULL_SAMPLES=1` does that in every round and check too.

Seconds in the app to a gap of 0.005 bb, checks included, on a Ryzen 7 9800X3D that solves without its card and has nothing else to do (2026-12-28):

| Game | Nodes | 1.119.4 | By weight | and pots of three exact (1.122.0) |
| --- | --- | --- | --- | --- |
| three-handed, 20 bb | 136 | 0.1 | 0.1 | 0.1 |
| four-handed, 40 bb | 1,018 | 0.6 | 0.4 | 0.3 |
| six-handed, 100 bb | 20,735 | 26.2 | 12.0 | 9.4 |
| the same with stacks of 40 to 150 bb | 22,902 | 51.4 | 22.0 | 22.8 |
| eight-handed, 25 bb | 30,833 | 20.2 | 4.0 | 3.9 |
| the same on a bubble (payouts) | 30,833 | 40.5 | 11.5 | 12.3 |

Tests: `preflop/sample_share.rs` (the rules, the runs, a solve picked up again, a check by weight), `tests/preflop_metal.rs` and `preflop/gpu/sample_rotation.rs` (a Mac's GPU and a card learn on the very samples the processor does when it treats all pots alike, `learn_on`).

**Two-player equities.** All-ins between two players, the balanced model's flop shares and two-player side pots read a 169 x 169 table of class against class, `cache/preflop_eq169_exact.bin`: win plus half a tie over every deal the two classes can have. `EquityTable::build_exact` counts it from the 134,459 boards that differ by more than a renaming of the suits (about 5 s on four cloud cores) and rebuilds the file when it is missing. Before 1.65.1 the table was a Monte-Carlo estimate of 20,000 deals per pair, 0.0026 off on average and 0.0122 at worst. That file, `cache/preflop_eq169.bin`, stays for finished research, which checks its hash, and for programs built before the change.

**Exact 3-way table (`three_way_table_v1`, every new game since 1.122.0).** Pots that exactly three players can win, side pots too, are priced with all three hands dealt from one deck. For every three classes `cache/preflop_eq169x3_exact.bin` holds what each of the hands wins at showdown, over every deal of the classes and every board (ties split), times the fraction of the combo triples that can be dealt together at all: 16-bit numbers, in 65535ths of the pot. Against opponent class distributions A and B the hero's share is `sum_ab A[a] B[b] w[h,a,b] e[h,a,b] / sum_ab A[a] B[b] w[h,a,b]`, so card removal among the three hands is exact at the class level. Pots of four and more players keep the coupled-deck model. A saved game keeps the model it was solved with; `?multiway_model=coupled_deck_v1` on `/api/preflop/spot` builds a new one the old way, and `three_way_model_compare` solves 3-handed spots under both. (Up to 1.121.2 this was a box in the Lab's form, "exact 3-way equity", with a table of 20,000 random deals a triple that the first such game took minutes to work out.)

The table is counted (`three_way/count.rs`, `cargo run --release -p solver --example build_three_way_table -- --count`) from the 134,459 boards that differ by more than a renaming of the suits. On one board, give every other hand a number against the hero's: 2 for a weaker hand, 1 for one as strong, 0 for a stronger one. The hero's part of the pot against the hands A and B is then x_A x_B / 4, and a pot that splits three ways gets the rest of its thirds one by one. So what the hero wins against two classes is a product of two sums, less the pairs of hands that share a card, which come off card by card. That takes a quarter of an hour of one M1 core. The three parts of every pot have to add up to the whole of it, for all 818,805 triples; `three_way/tests.rs` also deals out four triples on every board and compares every triple with random deals.

A pot is a sum over the 14,365 pairs of classes two opponents can hold, which is too slow for every pot of a solve. So GTOpen prices with a short form of the table (`three_way.rs`, 290 KB in the program): an opponent's range becomes 48 numbers, the 1,176 products of the two opponents' numbers become 48 numbers of the hero's, and those what each hero class wins of the pot. The 48 directions are the largest of the table's rows along each side (a truncated higher-order singular value decomposition, `three_way/squeeze.rs`), where a class counts by how often the ranges in pots of three hold it: measured in six solved games, with something for every hand, so that three tight ranges come out as right as wide ones. How likely the three hands can be dealt together, by which that part is divided, has a closed form (`three_way/chances.rs`), sums over one and two cards of each hand as products of 13 x 13 matrices by rank. In the pots of three of eight solved games (3 to 8 players, 20 to 200 bb) a hand's part of the pot is off by 0.03 to 0.12% of the pot on average and by 4% at worst; the 1,024 sample deals are off by 1.4 to 3.3% on average. The processor needs 6 µs of an M1 Max core for a pot and seat, against 7 for 64 of the sample deals and 110 for all of them. Cards do the same sums (`gpu/three_way.cu`, one block of 192 threads for a pot, in every plan), and so does a Mac's GPU. In a round on the processor rare pots go by the first 16 or 32 of the directions (`Share::directions`, below 0.0001 and 0.02 bb of the weight above); they are off by 0.4 to 0.9% and 0.1 to 0.2% then. After a change of `squeeze.rs` or of the order of the numbers run `build_three_way_table`, which writes `three_way/short.bin` again; a test compares the two.

**Hands that are hardly possible** (since 1.122.3). The short form is a little off on every deal, on those that cannot happen too, and a hand's part is divided by how likely its deals are. Where both opponents hold almost nothing but one pair, a hand with a card of its rank is hardly possible, and what was off became most of its share. So a pair that is much of the opponents' ranges, from 0.5 on for its shares of both together, is told apart from the rest of them (`three_way/blocked.rs`). For the 25 classes with a card of its rank the deals in which an opponent has it come from the exact table, what they win and how likely they are. Only the others come from the short form, and they cannot win more than they are likely. For all other classes the deal in which both opponents have the pair comes from the exact table. These deals are a hundredth of it, 110 KB in the program (`three_way/blocked.bin`, which `build_three_way_table` writes too), and all three engines read them. Such a pot takes the processor 1 to 2 µs longer. Against two opponents who hold 60 to 99.999% of one pair, with other hands or another pair beside it, no hand is off by more than 2% of the pot (4 and 9% by 32 and 16 directions). Before, a hand could be off by nearly all of it, and in deep games without learned flop values that changed what is played.

**Blockers (`card_removal`).** The 169-class model otherwise treats every seat's class as independent of the others, so every hand gets the same chance that the table folds. With `"card_removal": true` in the game config, every terminal conditions each opponent's reach on the traverser's own two cards: an opponent class keeps only the combos that share no card with the hero's, rescaled to the 1,225 holdings of a 50-card deck (`preflop/removal.rs`). By suit symmetry this takes 13 per-rank sums per range, O(169) per opponent. Folds, folded traversers, side pots and pots of three or more take each class's own conditioned deal probability. Heads-up showdowns and flop leaves (every realization) also condition the opponent's range per hero class, which is exact at the class level: the tests match a count over all 1,326 combos, and a 20 bb heads-up solve's best-response gap is the same whether it is measured on classes or on real cards. How often they are all there is the product of what each of them has left beside the hero's cards; what their own cards do to each other is `folded_cards`, below. What a hand wins of a pot of three does count the cards of all three (the exact 3-way table); in pots of four and more, and with three in games built before 1.122.0, the shares are unconditioned. Learned flop leaves are the one exception to the conditioned share. The leaf net was trained on the plain pot share and its correction is what an exact flop solve, which already deals around the hero's cards, pays above that plain share. So the net's input is the plain share (`leaf_balanced`), and at every refresh the host adds plain share minus conditioned share to the corrections (`leaf_blocker_shift`, `preflop/leaf_model.rs`): the terminal then pays plain share plus correction, times the class's own conditioned deal probability, and the terminal pricing itself is the same on the CPU and the GPU as for the balanced model. Up to 1.6.1 the input carried the class's blocker weight and the correction sat on the conditioned share, which counted the hero's cards twice and made the solve call too little. In the game config the option is off unless named, so older saves and API callers are unchanged; it is kept in saves. The Preflop Lab sets it for every new game; it has no switch, and the model strip shows whether the built or loaded game has blockers. On the GPU `pf_removal_rank_mass` computes the per-rank masses, `pf_removal_heads_up` reprices heads-up single-pot showdowns after `pf_terminal`, and `pf_removal_scale` rescales every terminal from the plain reach product to each class's own after the other terminal kernels (`gpu/removal.cu`). The kernels wrap the terminal pass of every plan: the shared-evaluation variants change only how multiway CDFs are built and read, so they solve these games too, and `queue_cohort_evaluation` applies the rescale per seat before its upward passes. **With ICM payouts** (since 1.66.0; an older program refuses the pair) the same two pieces carry over: the share of the pot, conditioned heads-up as above, is what the ICM code turns into prize money, and every terminal is scaled by the class's own chance. Who else wins the pots a seat loses stays range against range. `leaf_blocker_shift` works in chips there too, before the payouts are applied. On the GPU `pf_icm_prepare` swaps the money before the terminal kernels and the removal kernels read the same buffers, so they need no ICM version. The tests match a count over real cards heads-up with a third player at another table, and winner-take-all payouts still reproduce the chip game with blockers on. In 10 bb jam-or-fold games (8 seats at a final table and on the bubble, 6 uneven stacks) blockers change the first-in play of 3 to 11% of hands and each seat's total by under 4 points: offsuit aces and kings go in, small suited connectors and small pairs come out.

**Folded cards (`folded_cards`).** Players who fold mostly fold low cards, so the seats still to act hold high cards more often than a full deck gives them. With `"folded_cards": true` (it needs `card_removal`) the chance of every line is multiplied by how well the hands of the traverser's opponents go together, folded seats included (`CardsOut` in `preflop/removal.rs`). Going through the opponents in seat order, let `u_q[b]` be the chance that seat `q` holds one given card of rank `b` (its per-rank mass over its whole mass), `U` the sum of `u` over the `k` opponents before it. The seat then counts for `1 + 2 (k - 52 u_q · U) / (25 - k)`, never below 0: how much of each rank is left in a deck without those hands and the hero's, over what is left when they hold any two cards, taken to first order over the hand's two cards. A seat that may hold anything counts for exactly 1, and the chances of all a seat's actions add up to the chance of getting to it, up to seats that act again. The factor is one number for a terminal and a traverser, the same for all 169 hands, so it costs 13 products per opponent. It takes effect in `reach_chances`, which chips, payouts and the 7-2 prize all go through; on a card `pf_removal_scale` works it out per terminal before it rescales, and on a Mac's GPU the kernel `fits` does so once for each terminal of a seat, and for each decision where the seat can fold. A seat that has folded goes by the hands there were when it did, on every engine: the processor and the Mac write its result down there, and a card, which goes through the terminals behind, takes the factor from there (`fit_nodes` in `gpu/removal.rs`), since their own would add up to about 0.1% more or less. Where the seat can still win or lose something (payouts, most side games), all three play the hand out and take each terminal's own. It leaves two things as they were: the share of a pot is still counted against the opponents' ranges without the folded cards, and so are the learned flop values, the board, and a spot sent to the postflop solver.

How close it comes, on really dealt cards (31 December 2026, jam or fold, 8 seats, 10 bb, 0.125 bb ante each): the chance that a first-in jam gets through was 1.0 (first seat) to 4.0 points (button) too high and is now within 0.5. Playing the best answer on dealt cards won 0.017 to 0.025 bb a hand more than the solution over all seats, and wins 0.003 to 0.011 now. Small blind against big blind behind six real folds, solved on dealt cards: with final table payouts the small blind jams 70%, against 80% without folded cards and 73% with; what it gives up falls from 0.037 to 0.005 bb a time. For chips it is 66%, 72% and 67%, and 0.032 against 0.010 bb. The result also fits together better: in that game for chips the eight players' EVs added up to 0.11 bb too much, and to 0.01 now. Counting every pair of seats hand by hand (169 products per opponent) came out no closer. On a T4 a round of the original takes 1.5% longer with them in a big game (205,000 nodes, eight seats: 173 to 176 ms) and up to 17% longer in small ones, where a round is 3 to 8 ms. How many rounds a gap of 0.005 bb needs goes either way from game to game. Over 19 games the time to it grew by 5% on average, from 18% less to 34% more. Reweighting the ranges of the seats still in as well took what is left down by half for chips, but made a game with payouts take twice as long. In a six-max 100 bb cash game folded cards are worth under 0.1 bb per 100 hands to a player. The option is off unless named, so older saves and API callers keep their game; the Preflop Lab sets it for every new game of three or more players. Such a game saves as `GTOPREFLOPJ` (v19), which an older program refuses.

Multiway leaves use showdown expectation with the requested rake and cap, without a positional realization multiplier or future betting; in new games the three-player net below then corrects the flops that three players see. New UI scenarios select `leafnet` (below) for heads-up leaves, which is `balanced` plus a learned correction (games with ICM payouts too since 1.44.0; before that they used `balanced` alone). The UI has no switch for it since 1.5.3; a game built through the API can still name `balanced`. `balanced`: relative hand-class priors divide one pot, then the configured rake is deducted explicitly. This is an accounting correction and a new approximation, not a retrained rake-free postflop solver. Legacy `calibrated`, `static`, and `raw` modes remain available; `calibrated` embeds its training rake. [Balanced model, units, and limitations](preflop_balanced_model.md). Neither continuation model solves a full postflop tree during a Preflop Lab solve.

`leafnet` (the Preflop Lab's "learned flop values", every new game since 2026-11, games with ICM payouts since 1.44.0) prices heads-up flop leaves with chips behind as `balanced` plus a learned correction. A net trained on exact flop solves from the [community dataset](contribute-compute.md) predicts how far each hand class's solved value is from the balanced value, given both players' ranges at that leaf, the pot, the stack behind, the rake and the pot type. The ranges move while the solve runs, so every 5 iterations the solver walks the average strategies to every such leaf, runs the net, and replaces the correction with the result (`PREFLOP_LEAF_BLEND` blends it in with a fixed weight instead, or `lin` for the 2/(k+1) average used before 2026-11). How often that happens decides how many iterations a solve takes: a six-handed game was within 0.005 bb after 1,500 at 50 between two runs of the net, 1,100 at 25, 700 at 5 and 750 at 2, an eight-handed one after 550, 400, 250 and 250. A run costs a card or a Mac's GPU about half an iteration of such a game and a processor less, so it is every 5 (`REFRESH_EVERY` in `leaf_model.rs`), or every 25 where a GPU solves and the processor has to run the nets (`REFRESH_EVERY_APART`). `PREFLOP_LEAF_REFRESH` overrules both. A leaf that one of the two players no longer reaches is priced as plain balanced. A correction is held to what a hand can win or lose there. The BR gap is always measured against the net's output at the strategies being measured: when a measurement does not fall on a refresh the net is run again and its output prices the measurement, and a solve that finishes or is stopped is left priced that way. The correction is not saved: loading a game recomputes it from the saved averages, which gives the values the solve ended with, so a loaded game shows the same EVs and the same gap. (Before 2026-11 the gap was measured against the 2/(k+1) average, which lagged the strategies: the gap shown was about a third of the gap against the net's values at the final ranges, and a reload changed the EVs.) Regret-based pruning (`PREFLOP_PRUNE=1`, on the CPU only) would hurt here: a pruned line keeps the average strategies it had when it died, the corrections there are priced from those stale ranges, and a best response then finds a gain in that line that the solve never sees. Since 1.122.4 it is off in games without learned values as well, where deep ones stopped short of their target for the same reason: a 3-handed 200 bb game stayed at a gap of 0.0046 bb, a 4-handed one at 0.015, and both get under 0.0005 without it. The gap of a learned-values solve falls more slowly than a balanced one's: when the ranges move the values move with them, and hands that are close to indifferent then move again. `cargo run --release -p solver --example leaf_settle` compares refresh schedules on small games. A net file can also hold several nets, an ensemble, whose outputs are averaged (`tools/leafnet/harness.py ensemble` builds one from seed copies of the best run; a game names it in `leaf_net` through the API, the Preflop Lab itself always uses the shipped default). A net does not cover multiway pots or all-in leaves. In a game with ICM payouts the corrected share of the pot is priced as any other share there (see [ICM payoffs](#icm-payoffs-tournaments)). On the GPU a small kernel adds the correction after the ordinary terminal pass, in every evaluation plan. On the processor a refresh walks only the lines that lead to such a leaf (`average_reaches` in `leaf_model.rs`) and runs the nets on 12 leaves at a time: `preflop/layer.rs`, one layer for all three nets, adds the weights of four inputs in one pass over the outputs and leaves out inputs of 0, with the numbers of the plain way to the last bit. A refresh runs on the card too (`preflop/gpu/leafnet.rs`, `net.rs`): one pass over the average strategies, then the net on 2,048 leaves at a time. On a Mac's GPU it does as well, 256 at a time (`metal/preflop/nets.rs`), and the corrections stay with the CPU's solver. Large-game mode, which holds the ranges of one part of the tree at a time, runs the net on each part's leaves while that part is in place (`run_average` in `preflop/gpu/large_game.rs`), with the normal plan's numbers to the last bit. Where the card has no room for the net, and with the trust dial, the host refreshes the correction from a downloaded snapshot and uploads it. `cargo run --release --example leafnet_preflop -- GAME.json ITERATIONS` solves a game both ways and prints what moved.

**Dead weight in a net file.** Training with weight decay shrinks the units a net does not use toward zero without reaching it. In the three shipped ensembles nine weights in ten are around 1e-40, and of the 1,218 (v4) or 1,334 (v3, v2) units of a hidden layer only 180 to 390 do any work. Numbers that small are subnormal, which a processor multiplies on a slow path, so a refresh spent nearly all its time on weights that cannot change an output. The loader (`LeafNet::from_bytes`, `Member::tidy` in `preflop/leafnet.rs`) therefore sets every weight and bias below the smallest normal 32-bit float (1.2e-38) to zero and takes out each hidden unit that nothing reads or that is always zero. What is left of v4 is three nets of about 240 and 190 hidden units, an eighth to a ninth of the multiplications, and none of them slow. The outputs are the same to the last bit on the shipped nets (a test compares them with the file as written), and the files themselves are unchanged, so the Python tools read what they always read. `LeafNet::working_sizes` gives the sizes a loaded net runs with.

**Shipped nets.** Four nets ship in `cache/`, and a game names its net in `leaf_net`, which a save keeps. `v4` (`leaf_net_v4.bin`, 2026-11-24) is the net a new Preflop Lab game uses: the mean of three nets of two hidden layers of 1,218 units with the "near zero" inputs (1,024 inputs in all: one more per hand class and player, 1 for a hand the range does not hold and close to 0 from a tenth of its most played hand up), trained on 283,938 examples. Those are 249,551 random-range examples of the community pool and 34,387 exact flop solves at ranges taken from GTOpen's own preflop solutions. The newest 20,278 of these (the pool's situation list `outside-hands-1`, solved by the pool since game mix 2) give every hand a range does not hold a token weight, so the solve has a value for it, and the net's loss counts those hands (`play_floor` 0.2 in the net's own loss, not in its teachers'). Earlier nets were never trained on such hands and priced them too low, and a preflop solve reads the net exactly there: the value of a hand it does not play yet decides whether the hand enters the range (the leaf-net harness's run `snap-v5/ens3-fix`, byte for byte). `v3` (`leaf_net_v3.bin`, 2026-11-17) is the net before it, which games saved with it keep: the mean of three nets of two hidden layers of 1,334 units, trained on 159,809 examples. Those are the community pool's random-range examples, now including generator v3's and v4's spots (rake up to 10% with caps of 0.5 to 12 bb, larger pots, and from v4 straddled tables and stacks to 400 bb), plus 14,109 exact flop solves at ranges taken from GTOpen's own preflop solutions, live 7 to 9 handed games among them (the leaf-net harness's run `snap-v4-live/ens3-live-quick`, byte for byte). `v2` (`leaf_net_v2.bin`, 2026-11-12) is the one before that: the mean of three nets of two hidden layers of 1,334 units, trained on the community pool's random-range examples plus 7,825 exact flop solves at ranges taken from GTOpen's own preflop solutions of 76 games (the leaf-net harness's run `snap-73k-real2/ens3-real2`, byte for byte). `v1` (`leaf_net_v1.bin`, 2026-11-09) is the first net, one net of two layers of 512 units trained on random ranges only. A game with no `leaf_net`, which is every learned-values game saved before v2 shipped, means v1 (or the file named by `LEAF_NET`), so those saves reload as they were solved. Other names are `SNAPSHOT/RUN` nets from the harness's work folder (`tools/leafnet/README.md`).

What v4 was checked against (2026-11-24 and 25, details in the pull request that made it the default): six games held out of training were solved with v3 and with v4, and exact flop solves were run at the ranges of each net's own solution (29 lines a net, two flops a line, token weights on the hands outside each range). The caller's hands outside the range were priced 1.0% of the pot too low by v4 where v3 priced them 1.8% too low, and v4 was closer in every game and pot type. A hand class's value on the hands the ranges do play was off by 2.14% of the pot on average with v4 and 2.18% with v3 (the caller's side a little worse, the raiser's a little better). In a six-max test game the opener calls a 3-bet 14.4% of the time with v4 and 12.3% with v3. Known costs, both seen before it shipped and both belonging to the recipe (six variants of it and a full retrain kept them): against a small 3-bet from the big blind (to 12 bb over a 4 bb open) the opener in that game calls 28.6% with v4 and 23.6% with v3, where exact flop solves at those ranges support about 23% to 26%; and in a no-rake game the small blind limps 56% first in with v4 where v3 limps 50%, which is where an outside reference solution has it. Both come from one shift: against exact solves v4 prices the caller just under 1% of the pot higher than v3 does, which is also what brings the hands outside the range in. A v4 solve needed 17% to 38% more iterations than v3 to reach the same gap in five of the six held-out games, and twice as many in the six-max test game. Cold calls behind an opener are as rare as with v3: they are lost to raises behind, not to the net's price.

What v2 was checked against (2026-11, details in the pull request that made it the default): on six games held out of training, the two players' values at the leaves of v2's own solutions added up to within 0.2% to 0.7% of the pot of exact flop solves, depending on the pot type; on one six-max game (100 bb, 5% rake capped at 3 bb) solved with both models, a hand class's value at the leaves of v2's solution was off by 0.5% of the pot on average against exact solves of 64 flops per leaf, where `balanced` was off by 6.4% at the same ranges. Most of `balanced`'s error in the totals is rake: it charges the rake once on the pot at the flop (5% of it), while the exact solves take it from the final pot, about 12% of the flop pot in a single-raised pot under that cap. Known limits: retraining a net of this kind on the same data moves a hand class's frequency in that game by 0.8 points on average and some borderline hands by more than 10; the small blind's split between limping and raising is not determined (v2 limps 0.2% there, nets retrained with more of that game's solves 4% to 18%); a learned-values solve of that game takes about 6 to 8 minutes for 4,000 iterations on an RTX 5090 where `balanced` takes 4.

**Flops three players see (the three-player leaf net).** A pot that three players take to the flop is priced, like every multiway pot, as each class's showdown share against the other ranges (the exact 3-way table above, in games built before 1.122.0 the coupled deck): a check-down. Solved three-player flops show what that leaves out. The seat that acts first on the flop gets less than its showdown share and the last seat more, and single hands are off by far more than the seats' averages. A big blind that faces an open and a call is the plainest case: priced as a check-down it calls two hands in three in a button, small blind and big blind game, where solvers of the whole hand have it calling about one in five. A second net (`crates/solver/src/preflop/leaf3.rs`, training tools in `tools/leafnet3`) predicts, per hand class and seat, how far the solved value is from the check-down value, as a share of the pot, from the three ranges in flop action order, the pot, the stack behind, the rake and the pot type; the solve adds the pot times that correction to the check-down value. Like the heads-up net, and as often, it is refreshed from the average strategies, the gap is measured against its output, and it is not saved: a loaded game recomputes it. A correction is held within the whole pot either way. A three-player flop with a side pot, or with nobody's chips behind, keeps the check-down, and so do flops four or more players see. On the GPU the correction is held on the card and added by one kernel after the ordinary terminal pass, in every plan including large-game mode, and the net runs there as the heads-up net does (`preflop/gpu/leaf3.rs`, on a Mac `metal/preflop/nets.rs`).

A game names its three-player net in `leaf_net_3p` (realization `leafnet` only), which a save keeps; a game that names none, every game built before 1.56.0 among them, keeps the check-down, so those saves reload and RE-SOLVE as they were solved. The Preflop Lab names the shipped net in every new game, and only to a server that knows the field (`SERVER_LEVEL` 29; an older program would ignore it and build the old game). Games with tournament payouts have it since 1.106.0 (`SERVER_LEVEL` 60; servers before that refuse the pair): the net's share of the pot becomes prize money the way the check-down's does ([ICM payoffs](#icm-payoffs-tournaments)). `v1` (`cache/leaf_net_3p_v1.bin`, 2026-12-21) is the mean of three nets of two hidden layers of 512 units that do not see the flop. A flop-aware teacher model, fitted on 2,579 three-player flops solved by the community pool (`three/` in the dataset), gave a value to 129,194 practice flops: random ranges as the pool has them, and the three-way ranges of about 90 solved Preflop Lab cash games of 3 to 8 seats. The nets learned that value averaged over flops, with the flop's own luck taken out of the target. The research switch `LEAF_NET_3P=path` still prices a game that names no net with a net file. `cargo run --release -p solver --example multiway_shape -- GAME ROUNDS v1` solves a game with and without it and prints how play changes.

What v1 was checked against (2026-12-21, details in the pull request that made it the default): eight test games were scored against the teacher's flop average, each with a net of the same recipe that had not seen that kind of game. Per hand class the check-down was 8 to 13% of the pot off and the nets 4% or less; on a range's value the check-down was 4 to 6% off and the nets 1.4 to 2.3% in six of the eight, 3.5% against 5.2% in a live game, and 5.3% against 5.6% in a six-seat live-style game whose three-player flops are rare. Against exact solves of real three-player flops on an RTX 5090 (the solved value averaged over a spot's flops, an unbiased split-half estimate): in a seven-handed 100 bb game with 3.5 bb opens, 3-bet and 4-bet pots, the check-down was 10.5% of the pot off per hand class and 3.3% on a range's value, v1 under 5% and 1.7%; in the six-seat live-style game the check-down was 15.9% off per hand class and v1 5.7%, but on a range's value both were about 7%. The teacher itself was within about 3% of the exact flop average in both. Known limits: flops four or more players see are still a check-down, and in games with many limps they are most multiway flops, so pricing three-way flops better than four-way ones tilts those games toward four-way pots; limped three-way pots 100 bb deep were too big to solve exactly on a 32 GB card and are untested.

**The total of a learned leaf (research settings, off by default).** Whatever is played after the flop, the two players' values at a heads-up flop leaf add up to the pot minus the rake taken: the whole pot without rake, the pot minus the cap when the rake on the pot as it stands is already at its cap, and something in between when the rake is below its cap. That holds when classes are weighted as hands that can be dealt together (a class counts by its share of its range times the share of the other range it does not block; the "dealt" sum). The net predicts each class on its own and nothing ties its outputs to that total; measured on exact solves of real preflop ranges (six held-out games, 2026-11), the nets' totals were between 0.1% and 1.8% of the pot too high, depending on the net and the pot type, and highest in 4-bet pots. A preflop solve also books a different sum: it multiplies a class's value at a leaf by the other seat's whole reach mass, blocked or not (the "plain" sum), under which even exact values add up to about 4% more than the pot in 4-bet pots, because the classes that are blocked most are worth most. `balanced` has no such surplus. Three environment settings, read when a game with learned leaves is built or loaded, let a solve be run differently (`crates/solver/src/preflop/leaf_total.rs`); a value that is not one of those listed is an error.

- `PREFLOP_LEAF_PIN=exact` shifts every class of both players at a leaf by the same amount so that the dealt sum is the known total, at leaves where it is known exactly (no rake, or the cap is reached). `PREFLOP_LEAF_PIN=rule` also pins raked leaves below the cap, using a fitted rule the net file carries in its header (`total_rule`, layout in `tools/datagen/leafnet_io.py`), only inside the range of inputs the rule was fitted on and held to the bounds above; without a rule in the file it is refused. Leaves with uncapped rake are never pinned.
- `PREFLOP_LEAF_PIN_SUM=plain` pins the plain sum instead. The solve's books then add up, but every class sits below its true value where the ranges block each other.
- `PREFLOP_LEAF_BLOCKING=on` books a class at a learned leaf by the share of the other range it does not block, relative to its own range's average, so the leaf is reached as often as before, hands that block the other range count less there, and the books show the dealt sum. With the pin, the books add up and the values stay at their true level. Other terminals keep the plain weighting.

None of them changes how a total is split between the two players, and none has been compared on solves yet. They are not stored in a save: a game solved with them shows the same EVs and gap again only when it is loaded under the same settings. A refresh reports how many leaves were pinned and what the books pay above the known totals; `PreflopSolver::leaf_sums` and the table at the end of the `leafnet_preflop` example give the sums by pot type.

**Corrections from a file (research setting, off by default).** `PREFLOP_LEAF_FIX=<file>` adds numbers from a JSON file to the net's output at learned leaves, read when a game with learned leaves is built or loaded (`crates/solver/src/preflop/leaf_fix.rs` has the layout). An entry is for one leaf, named by its line (the action labels from the root, folds included, joined with ` | ` as in a leaf export), for every learned leaf of a pot type, or for every learned leaf; the entries that fit a leaf add up. Each entry gives the out-of-position and the in-position player one number for every hand class or 169 numbers, as fractions of the pot. The sum is held to what a hand can win or lose at the leaf, and the pin and the blocking above apply after it. It has two uses: solving one game with what exact flop solves of its own leaves say the net is off by there, and solving a game under a change of known size to see how far the ranges move for a given error in the values. A line that is not a learned leaf of the game, an unknown key, or a number above 0.5 is an error, so a mistyped file cannot run a long solve with the correction silently missing. The game's status note names the file, and a refresh reports how many leaves were priced with a correction. The corrections are part of the values the gap is measured against. They are not stored in a save. `tools/leafnet/leaf_fix.py` writes and checks such files.

The API identifies the active model as `multiway_equity_model` in build/load responses and session/status readbacks. Existing saves without this field load as `legacy_product`, preserving their payoffs, regrets, and strategy sums. **RE-SOLVE does not migrate a saved game**: save it first, then build and solve a fresh game to use the new model. New coupled-deck files use `GTOPREFLOP2`, so older binaries reject them instead of silently using the wrong payoff model; legacy games continue to save as `GTOPREFLOP1`.

Games with `balanced` or `leafnet` realization or separate 4-bet+ menus use `GTOPREFLOP4`, retaining both continuation models and all sizing overrides. UTG-straddle games without those features use `GTOPREFLOP3`. A game with a `straddle` set-up (several straddles, the button or another seat: [straddles.md](straddles.md)) uses `GTOPREFLOP9`, a game with a splash pot `GTOPREFLOPA`, a game with the 3-bet rake rule `GTOPREFLOPB`, and a game that names a three-player leaf net (`leaf_net_3p`) `GTOPREFLOPC`, each superseding the earlier formats, as does a game with a [side game](#side-games), `GTOPREFLOPF`, and one where some seats [may not cold call](#cold-calls-by-seat), `GTOPREFLOPH`, or [may not limp](#limps-by-seat), `GTOPREFLOPI`. One that counts [folded cards](#preflop-continuation-model) is a `GTOPREFLOPJ`. Older binaries refuse unsupported versions.

## Per-seat stacks and side pots

`PreflopConfig.stacks` (optional, one bb amount per seat, before antes) gives each seat its own stack; `stack` stays as the all-equal default and should hold the deepest stack. Absent or all-equal `stacks` builds exactly the equal-stack tree, with bit-identical solves.

- **Tree.** A seat that cannot cover the bet may call all-in for less (even with limping off). A raise is capped at the deepest stack still able to call it, so a big stack's "all-in" against shorter seats is labelled with the amount that can be called. No raise is offered when no one behind can put in more chips. An all-in for less than a full raise does not reopen raising for a seat that already acted, unless the raises since add up to a full one (standard no-limit rule); seats that have not acted keep their raise.
- **Pots.** At a flop or showdown terminal the top contributor's uncalled chips are returned first. If live seats are all-in for different amounts, the pot is split into a main pot and side pots by all-in level (antes go to the main pot; folded chips go to every pot their contribution reaches). The node view lists them under `side_pots`.
- **Payoffs.** Expected value is linear in the pots, so each pot pays its amount times the seat's chance of holding the best hand among the seats eligible for it. Two-way pots use the symmetrized pairwise equity table, so they pay out exactly what is in them; three or more use the game's multiway model. Rake is charged once on the whole pot and shared in proportion to pot size. Every side-pot terminal has a live all-in seat, so it is priced as showdown equity under every realization model.
- **Exports.** SEND TO POSTFLOP uses the effective stack (the smaller of the two remaining stacks). A three-player flop carries each seat's remaining stack to the same page, with Players on 3. Neither is offered at a terminal with side pots or, for 3-way, when a live seat has no chips behind.
- **GPU.** Side-pot terminals have their own kernels. `pf_side_pot_terminal` runs after `pf_terminal` and prices heads-up pots with the symmetrized table (and 3+ way pots with the legacy product). Under the coupled model, `pf_side_pot_multiway` adds each 3+ way pot after every particle batch, reading the same CDF slots as `pf_multiway_terminal`, which skips these terminals; in games since 1.122.0 `pf_three_way` adds the pots of three instead. Pot amounts are uploaded already scaled by the terminal's rake. Shared evaluation (retained cohorts) declines side-pot trees, so `new_throughput` picks the normal GPU plan for them, or large-game mode when that does not fit or is the faster way. Both keep the sample tables packed (`static_cdf/ordinary.rs`, the normal plan since 1.119.1): a sample then has a place for each group of classes that tie and no more, which `pf_side_pot_multiway` finds by `offsets`. Equal-stack trees upload no side-pot data and launch the same kernels as before.
- **Saves.** Games with unequal stacks save as `GTOPREFLOP5` so older binaries refuse them rather than rebuild an equal-stack tree.

## Antes and the big blind ante

`PreflopConfig.ante` is a dead ante every seat pays. `PreflopConfig.bb_ante` (default 0) is a big blind ante: a dead ante only the big blind, the last seat, pays, also with a UTG straddle. The Preflop Lab form has one Ante box and a "Paid by" choice (each seat, or big blind) and sends one or the other.

- **Stacks.** Both are paid on top of the stack: every seat has `stack` (or its entry in `stacks`) to play with after the antes. A real table where everyone starts level leaves the big blind shorter by its ante; give it its own stack for that. A stack must still exceed the seat's blind, so a big blind too short to post its blind after the ante cannot be built.
- **Dead money.** A node's `invested` holds each seat's ante, and the ante never counts toward matching a bet (`ante_of(seat)`). Uncalled chips, fold-win rake and side-pot levels compare what the seats bet, so the big blind's ante is never returned as an uncalled bet; it sits in the main pot.
- **Same game, different payer.** A big blind ante of `A` and a per-seat ante of `A / n` build the same tree, pots and stacks. Every terminal pays a seat the same up to the constant it paid in, and regrets are differences between actions, so the two solves match step for step to float noise (`same_game_as_each_seat_paying_a_share`); each seat's EV differs by that constant (the big blind's is lower by what it paid for the table). One exception: with ICM payouts who holds the chips matters. (Up to 1.6.1 learned flop values with blockers were a second one, because the leaf net's input carried a term in what the seat had put in; see "Blockers" above.)
- **Saves.** Games with a big blind ante save as `GTOPREFLOP8`, so older binaries refuse them rather than drop the ante. Without one, the config and the save are unchanged.

## Preflop rake

`rake_pct`/`rake_cap` apply once to every pot that reaches the flop. `no_flop_no_drop` (default true) exempts a preflop fold-out from rake; `false` (the Lab's "Full") rakes every pot. `PreflopConfig.rake_threebet` (default false, the Lab's "GG Network") rakes a preflop fold-out once the line had a 3-bet or more: `PNode.raises >= 2`, with the open as raise 1, and the rake on the matched pot only. Any raise counts, including an all-in too small to reopen the betting — the same raise depth is what labels a pot a 3-bet elsewhere in the app. A game with `rake_threebet` saves as `GTOPREFLOPB` (preflop v11, a superset of the splash v10), which older binaries refuse; with no rake, or under ICM's forced zero rake, the type has no effect and the game saves as the plain no-rake one.

## Splash pots

`PreflopConfig.splash` (default 0) is a splash pot: money the card room puts in the pot before the cards are dealt, in bb. The Preflop Lab form has one Splash box.

- **Nobody pays it.** It is in every node's `pot` and in no seat's `invested` (`pot_of`), so the tree, the menus and the stacks are those of the game without it; `invested` no longer sums to `pot`. Everything that prices a terminal reads the node's `pot` and the seat's own `invested`, on the CPU and on the GPU (the host hands both to the kernels), so nothing else changed.
- **Who wins it.** Whoever wins the hand, a preflop fold-out included (a walk gives it to the big blind). With side pots it sits in the main pot. A flop sent to the postflop solver starts from the pot with the splash in it.
- **Rake.** It is raked like the rest of the pot, under the game's own rake settings.
- **Same game as an ante nobody paid.** A splash of `S` and a big blind ante of `S` build the same tree, pots and stacks; every terminal pays the big blind `S` more and the others the same, so the two solves match step for step to float noise and the big blind's EV is higher by `S` (`same_game_as_a_big_blind_ante_nobody_had_to_pay`). The seats' EVs sum to the splash less the rake.
- **Not with tournament payouts.** Chips from outside the table would change every prize share; such a config is refused and the form greys the box while payouts are on.
- **Learned flop values.** The leaf net sees the pot, the stacks and the ranges, never where the money came from, so it prices a splash pot as any pot of that size. It was trained on pots as big as betting makes them (limped to about 14 bb, single-raised to about 30), so a large splash goes past that.
- **Saves.** Games with a splash save as `GTOPREFLOPA` (version 10; the magic stays twelve bytes), so older binaries refuse them rather than drop the splash. Without one, the config and the save are unchanged.

Tests: `crates/solver/src/preflop/splash_tests.rs`, `gpu_matches_cpu_splash_pot` (needs a card), `node tools/test_preflop_splash.mjs`.

## Side games

`PreflopConfig.side_game` adds a side game of the table: money that changes hands because of who wins a pot. Three kinds (`crates/solver/src/side_game.rs`), one entry per seat in table order, and [seven-deuce](#seven-deuce), which also depends on the winner's cards:

- `{"kind": "stand_up", "amount": 1, "standing": [true, true, false, ...]}`: a player who wins a pot sits down, and the last one standing pays every other player `amount` bb.
- `{"kind": "squid", "amount": 1, "held": [0, 2, 0, ...], "raised_from": 3, "raised_amount": 2, "pots_left": 5}`: every pot wins a squid. When the round ends, each player without one pays every other player `amount` for each squid that player holds. The last three keys are optional: from `raised_from` squids on, all of a player's squids are worth `raised_amount` each (a price that would make one more squid worth less is refused: every engine of the Lab takes winning a pot to be worth something), and the round ends after `pots_left` more pots, this one included, in place of when only one player is without a squid.
- `{"kind": "seat_prize", "amount": 10, "seat": 4}`: money only that seat can win, by winning the pot. Otherwise it stays up for later hands.

How it is priced:

- **One small table.** None of these depends on the cards, only on who wins the pot. So for one hand the side game is `gains[w][p]`: what seat p gains when seat w wins the pot alone, in bb. It is the change of what the rest of the round is worth to each seat, worked out exactly under one assumption: every player is equally likely to win each later pot. A split pot changes nothing. With side pots, the main pot's winner counts. Every row adds up to zero. In a stand-up game with s of n players standing, a standing winner gains n x / s and every other standing player loses n x / (s (s - 1)).
- **Terminals.** The table goes through the ICM machinery: an outcome is worth each seat's chips, net of rake, plus `gains[w]` (`IcmTables::build_side`). The winner of the pot is weighted as there, so every hand's own chance of winning is that of the plain game. For the seat that lost or folded, who won is range against range, which ignores its own cards. In pots with three or more players the seats' values therefore add up to minus the rake only to within a few percent of the prize. All-ins between two players take split pots apart with the exact chance of a split; with three or more players a tie still counts as part of a win.
- **Flops with chips behind.** The continuation model's share of the pot is also the chance of winning the side game. On exact solves of three flops that was within 0.15 bb of the solved value. Hand by hand it is less good. In a stand-up game for 3 bb, button raise and big blind call (pot 5.5 bb, winning worth 3.6 bb more), 11 solved flops put the button's whole range within 0.1 bb of the Lab, but the weakest 40% of the hands it raises 0.2 to 0.35 bb lower. The same flops with the prize as chips in the pot say the same, so it is the learned flop values and not the side game: in the normal game the hands at the edge of the button's range are about 0.2 bb too high as well (5 flops), which is the same 3% or so of the money to be won. With a big side game many hands are close to break-even, so ranges come out somewhat too loose at the bottom.
- **Learned flop values.** The leaf nets see a pot larger by what winning is worth to the players in it (`felt_pot`), because players fight for that as they do for chips. Rake is on the real pot. The three-player net works in these games, as it does with rake.
- **Same game as a splash.** With everyone in the hand standing and no rake, a stand-up game is the game with a splash of n x / (s - 1) bb, up to a constant per seat (`with_everyone_standing_it_is_a_splash_pot`).
- **GPU.** `pf_icm_prepare` and `pf_icm_split` price it like an ICM game; a `gross` factor per terminal undoes the rake for the learned corrections, which are shares of the pot before rake. Side games take the plan of an ICM game: the normal one with the packed tables, or large-game mode when that does not fit or is the faster way; never the shared-CDF ones. A Mac's GPU prices them in `prizes` and `split`, with `gross` for the same reason ([metal.md](metal.md#the-preflop-lab)).
- **After the flop.** A flop sent to the postflop solver carries `side_gains`, the rows and columns of its players in the order they act (`TreeConfig.side_gains`, `MwTreeConfig.side_gains`, and `side_gains` in `/api/spot` and `/api/mw/spot`). What the folded seats gain or lose is left out: it does not depend on the play. Two players use the per-player payoffs of a postflop ICM spot, three the 3x3 tables of `multiway::icm`. Rake works as in any cash spot. Every engine that plays such payoffs plays side games, the Mac's too.
- **EVs after the flop.** They count from giving up, [as in every spot](#postflop-icm): a fold is 0, and a call on the river is worth what the cards win of the pot, the call and the side game, less the call. So what a player loses in the side game when somebody else takes the pot is in no EV. A node's reply says so with `side_game`, beside `worth`, what winning the pot is worth to each player; EQR goes by that. The players' EVs do not add up to the pot.
- **Limits.** Not with `icm`. The game is no longer zero-sum between the two players of a pot (a third seat can gain or lose), so a gap is each player's own best response, as with rake. Sharing a solve with the pool is off for these spots.
- **Preflop Lab.** The "Side game" list in the scenario form (`web/js/preflop_side_game.js`); a scenario keeps it by seat name under `sideGame`. `/api/preflop/estimate` answers with the whole table as `side_gains`, and the form says what winning is worth over not winning (`sideWorth`). The Setup/Solve Postflop page shows the side game of a flop that has one, with a box to leave it out (`web/js/postflop_side_game.js`).
- **Saves.** Every save with a side game starts with a line that only programs with side games open, because an older one would drop the side game and go on for the chips alone. The Preflop Lab: `GTOPREFLOPF` (version 15, as in the original GTOpen), or `GTOPREFLOPG` with the trust dial on. After the flop see [the table](#save-lines): the lines there hold whatever else a spot has (dial, locks, different menus or stacks), and the header says what. Games without a side game save as before. Saves of the original GTOpen open too.

Tests (seven-deuce has its own below): `side_game`, `preflop::side_game_tests` and `multiway::tests::side_game_terminals_match_brute_force` in the solver library; in `crates/solver/tests/` `side_game`, `side_game_rounds` (plays every way a round can go on and counts who pays whom, without the program's formulas), `river_games` and `river_three` (river games counted hand against hand by a referee of their own, with side games too) and `side_game_saves` (what the original wrote, every combination, and what must be refused); the side game cases of the GPU suites (a Mac's: `metal`, `metal_three` and `preflop_metal`; a card's: `gpu` for two players, `multiway::gpu` for three and `preflop::gpu` for the Lab, the last two in the library, and `solve-cli hip-check`) and of the [random games](agents/solving.md#random-games-for-the-graphics-cards); `crates/server/tests/side_games.rs`, over HTTP from the Lab to the river, in every part of the app that solves a flop; `node tools/test_preflop_side_game.mjs`, and the side game cases in the page tests of ODDS, Practice, My Hands and reports.

### Seven-deuce

`{"kind": "seven_deuce", "amount": 5, "suited": true, "everyone": true}`: a player who wins the pot alone holding 7-2 gets `amount` bb from each of the others. `suited` (default true) says whether suited 7-2 counts, `everyone` (default true) whether every player dealt in pays or only those who did not fold before the flop; under the second rule a pot won before the flop pays nothing. A split pot pays nobody, with side pots the main pot counts, and nothing of it is raked.

The prize depends on the winner's cards, so there is no `gains` table and the ICM machinery is not used. Terminals price chips exactly as in the game without the prize, and the prize is added hand by hand afterwards (`preflop/seven_deuce.rs`):

- **Everyone else folded.** The winner is paid if it holds 7-2. Each payer loses `amount` times the chance that it does, given the payer's own cards.
- **All in.** 7-2 is paid as often as it wins alone: its equity against each hand less half the split pots, exact between two players. With more, the chances against each range are put together as odds, `1 / (1 + sum (1 - b) / b)`. Against two or three ranges that is within 0.02 of the coupled deck for 7-2; the plain product is far too low.
- **A flop with chips behind.** With a prize to win, 7-2 bluffs its way to many more pots than its cards deserve and pays for that with chips. How far it gets is measured (`FlopPlay`):
  - *Fit.* Flops were solved with the prize paid after the flop: six pots of a six-seat table (raised, 3-bet and 4-bet, 7-2 in both ranges), random flops, 1 to 15 pots behind, a prize of 0.05 to 15 pots, one to eight payers. 42 flops, each without the prize and with two prizes, give 176 values. Flops with and without a 7 or a 2 were fitted apart and put together by how often they come (32%).
  - *Result.* 7-2 gains `best + (0.14 + 0.03 ln g) / (players - 1) + 1.6 c` of the prize, with `best` its chance to win a showdown alone, `g` the prize in pots (0.2 to 10) and `c` the learned values' correction to 7-2's share of the pot. That correction is what tells the spots apart: 7-2 bluffs well from the range that is the strong one and badly from the one that called. It wins the prize a little more often than that, `x + 0.09 (1 - x)`; the difference is the chips the extra bluffs cost.

    | 7-2 is in | the cards alone | solved | rule |
    |---|---|---|---|
    | the weaker range (`c < 0`) | 0.25 | 0.33 | 0.31 |
    | the stronger range (`c > 0`) | 0.29 | 0.60 | 0.61 |

    By prize (below 0.5 pots, to 2, above) solved and rule are 0.42/0.41, 0.48/0.47 and 0.54/0.54; by stack (to 1.5 pots, to 4, above) 0.42/0.41, 0.48/0.48 and 0.62/0.60. These are averages over flops: on one flop 7-2 gains 0.2 more or less than the rule, nearly all of it by whether it hits. Standard errors: 0.018 on the constant, 0.15 on the factor of `c`, 0.006 on that of `ln g`.
  - *Who pays it.* The player 7-2 meets pays the rest, so that the money adds up, and pays by hand: less by `slope` for each share of the pot the hand is worth over its range (2, or 1 when nobody else pays), because strong hands take the bluffs' chips. On average a player who meets 7-2 loses 0.44 of its payment when it pays alone and 0.19 when several others pay too, solved and rule within 0.01.
  - *Not measured.* Flops of three and more players: the constant is divided by the number of opponents, by assumption. With less than one pot behind everything goes in a straight line to the showdown chance. Without learned values (`leafnet` off, or a pot they do not cover) `c` is 0. The chip values of the other hands come from the net, which was trained without the prize; how the prize moves them is only in the terms above.
- **GPU.** `pf_seven_deuce` (`gpu/seven_deuce.cu`) runs after every kernel that prices chips and before the blockers rescale, one block per terminal with a prize. Like the other side games these take the normal plan, on packed sample tables where those fit, or large-game mode when it does not fit or is the slower way. A Mac's GPU adds the prize the same way, in `seven_deuce` once the chips are priced ([metal.md](metal.md#the-preflop-lab)).
- **After the flop, two players.** A flop export carries `seven_deuce: {gain, pay}` (and `suited: false` when suited 7-2 does not count): `gain` is what winning the pot alone with 7-2 brings, the folded players' share included when everyone pays, `pay` what the other player pays of it. `TreeConfig.seven_deuce` and `/api/spot` take the same object; the box on Setup/Solve Postflop leaves it out.
  - *Payoffs.* Folds and showdowns price the chips as in any cash spot, and `seven_deuce.rs` then adds the prize hand by hand: a 7-2 gains `gain` for every hand it wins the pot from, any hand loses `pay` to every 7-2 that wins the pot from it. A split pot pays nobody. Every place that prices a hand goes through it: CFR, best response, the values in Browse, exploit play, the reports and WHY.
  - *EVs.* A fold is 0 as [in every spot](#postflop-icm). Giving up the pot gives the other player's 7-2 its prize too, so the EVs of a hand count from the chips it has put in plus `pay` times how often the other player holds 7-2 beside it (`Spot::prize_given_up`). What winning the pot is worth, for EQR, is the pot, what the player's own 7-2s gain by it and what the other player's then do not get, on average over the hands that meet (`Spot::prize_worth`): it is a little different at each decision and on each card.
  - *Accuracy.* The two values no longer add up to the pot, so the gap is each player's own best response against what it gets now, as with rake.
  - *GPU.* `seven_deuce_terminals` (`gpu/seven_deuce.cu`) runs after the kernels that price folds and showdowns. It is compiled only for a spot where a range holds 7-2. It adds up in a fixed order, so a solve repeats to the last digit. On a Mac's GPU the kernels of folds and showdowns add the prize themselves ([metal.md](metal.md#how-it-works)), in a fixed order and only for such a spot too.
  - *Limits.* Not with `icm`. A 7-2 spot is not shared with the pool, and a re-solve does not start from a solve with another prize.
- **After the flop, three players.** The three-player solver does not have the prize: such a flop is solved without it. The export says so (`side_note`) and the Setup/Solve Postflop page shows it. The same goes for flops of three players in My Hands. Its flops of two, and Practice's, have the prize.
- **Saves.** `GTOPREFLOPF`, as the other side games. A program that does not know the kind refuses the file; the page asks for server level 69 before it builds such a game. After the flop a spot with the prize has lines of its own ([all lines](#save-lines)).

Tests: `crates/solver/tests/seven_deuce.rs`, `gpu_seven_deuce_matches_cpu`, `preflop::side_game_tests::seven_deuce_*`, `preflop::seven_deuce::tests`, the seven-deuce cases of the GPU suites (`icm_tests`, `removal_tests`, `leaf_tests`, `leaf3_tests`; a Mac's: `seven_deuce_tests` and `preflop_metal`) and `node tools/test_preflop_side_game.mjs`.

## The raise cap

`PreflopConfig.max_raises` caps the raises of a hand, the all-in included: `legal_actions_of` offers no raise of any kind once `raises == max_raises`. The last raise the cap allows is therefore a raise nobody can answer with a raise. When called it always sees a flop, so it costs its owner less than the same raise in a game without the cap, and a solve uses it for hands it would otherwise call with.

Measured on an 8-max 150 bb game with max raises 3 (learned flop values, blockers on, RTX 5090, 19 Nov 2026): the opener called a 3-bet 4.1% of the time averaged over seven lines against 18.2% in the canonical charts, and 4-bet 23-32% against 13-23%. The same game with one more raise that could only be an all-in (max raises 4, `allin_threshold` lowered until the 5-bet was one): the opener's calls rose to 10.9% and the 3-bettor shoved over a 4-bet 28-32% of the time (charts 18-29%). Cold calls behind an open did not come back; that is a separate matter of the learned flop values. The tree grew from 0.81M to 5.77M nodes.

So the cap belongs one raise above the last raise a study cares about. The form's jam rule ("Jam if a raise commits over N % of stack", `allin_threshold`, 30 for new games) keeps that extra level cheap: a raise that deep is one all-in action with only folds and calls behind it, in place of a sized raise and everything under it. What the extra level costs depends on how many raises of the level below stay sized. In the built-in 8-max 150 bb $2/5 scenario with the rule at 30, most 4-bets are already all-in: max raises 3 is 3.82M nodes and max raises 4 is 4.05M (at 85, max raises 3 is over 5.5M). In the measured game above, where the 4-bet to 36 bb stays a raise, the rule at 30 gives 0.61M nodes at max raises 3 and 3.09M at max raises 4 (at 85: 0.81M and 8.25M).

## Limps by seat

`PreflopConfig.limp` allows limps: calls of the biggest blind or straddle with no raise in. `no_limp_seats` (seat indices, empty by default) lists the seats that may not in such a game; they raise or fold there. The Preflop Lab's "Limps" line sets both (`web/js/preflop_limps.js`; a scenario keeps `limp`, `limpSeats` and, for picked seats, their names in `noLimp`).

- **What stays.** A call of any raise, the all-in call of a stack no bigger than the blind, and the check of a seat that owes nothing.
- **The tree.** With limps from the small blind only it is 3 to 5 times smaller than with limps for everyone (6 to 9 players, 15 to 100 bb, big blind ante), and fewer than 20 nodes bigger than without limps.
- **What it does to play.** 6-max, 30 bb, big blind ante, no rake, solved to a gap of 0.02 bb (measured in the original GTOpen): the small blind limps 65% of hands, against 67% with limps for everyone. UTG to the button limped 6 to 9% where they could, and lost nothing measurable without.
- **Player models.** A model that would limp folds those hands, as in a game without limps.
- **Saves.** `GTOPREFLOPI` (version 18, the same in the original GTOpen), so older programs refuse the game rather than rebuild the whole tree. An empty list changes neither the config nor the save. The page asks for a program that knows the setting before it builds such a game, and it is not offered to the community pool.

Tests: `crates/solver/src/preflop/limp_tests.rs`, `gpu_matches_cpu_with_calls_off_by_seat` (needs an NVIDIA or AMD card), `calls_off_by_seat` in `preflop_metal.rs` (a Mac), `node tools/test_preflop_limps.mjs`.

## Cold calls by seat

`PreflopConfig.no_cold_call_seats` (seat indices, empty by default) lists the seats that may not cold call: facing a raise before they have acted, they raise or fold. The Preflop Lab's "Cold calls" line sets it (`web/js/preflop_cold_calls.js`; a scenario keeps `coldCalls` and, for picked seats, their names in `noColdCall`).

- **What counts as cold.** A posted blind or straddle is not an action, so a blind that calls a raise calls cold. A seat that limped or raised has acted and may call whatever comes later.
- **Where the call stays.** Against an all-in, and wherever the seat has no raise to make (the [raise cap](#the-raise-cap), or a stack too short to raise). Without that a seat would have to fold aces.
- **The tree.** `legal_actions_of` leaves the action out, so the builder, the size estimate and the graphics card all see an ordinary raise-or-fold decision, like the first seat's in a game without limps. A 6-max 100 bb game without limps has 15,887 nodes; with HJ, CO and SB unable to cold call it has 3,105.
- **Player models.** A model that would call there folds those hands, as it does with its limps in a game without them.
- **Saves.** `GTOPREFLOPH` (version 17, the same in the original GTOpen). The rest is as for limps by seat.

Tests: `crates/solver/src/preflop/cold_call_tests.rs`, the two card tests above, `node tools/test_preflop_cold_calls.mjs`.

## ICM payoffs (tournaments)

`PreflopConfig.icm` turns a Preflop Lab game into a tournament spot: `{"payouts": [50, 30, 20], "field": [22.5, 40], "field_groups": [{"stack": 25, "count": 140}]}`. `payouts` is the prize for each finishing place among the players still in (first place first, any currency; only ratios matter). `field` lists the stacks in bb of players at other tables, who share the remaining places but take no part in the hand; `field_groups` adds many of them at once as counts of equal stacks. `bounties` makes it a knockout tournament (see [Bounties](#bounties)). Every terminal then pays each seat the change in its Malmuth–Harville prize equity instead of its chip delta.

- **Units.** Values are big-blind equivalents: prize-equity change times total chips (table plus field, antes included) over total prizes. Winner-take-all payouts make prizes linear in chips, so they reproduce chip EV exactly; the build and session responses carry `icm` with `bb_per_prize`, each seat's and field player's prize equity before the hand, and the number of priced outcomes.
- **Exact ICM.** Malmuth–Harville, counted as a race (`icm::Race`). Give every player a clock that rings once at a random moment, exponential at a rate equal to the stack: the clocks ring in the order of finish, because the first to ring is each player with the chance of their share of the chips, and the rest go on as if they had just been started. At any one moment the clocks are independent, so a player's prize is an integral over the moment at which their own clock rings, of what the next place pays on average over how many others have rung by then. With t = e^(x - e^-x) the integrand falls off at both ends faster than any power, and a plain sum at even steps of x is right to 1e-13 of the first prize. Three players take some 40 moments and a bubble with 150 paid some 200: their number grows with the square root of the paid places. The players at other tables are the same after every way a hand can end, so their part, by how many of the table have rung, is counted once for a game; each ending then costs only the seats at the table. The work grows with the number of players elsewhere, not with how many different stacks they have: 200 players with 200 stacks and 190 paid take well under a tenth of a second. The older count over who has been placed so far (mixed radix over groups of equal stacks) doubled with every further stack; it stays in the tests, `place_by_place`, which the race has to meet. A field that would take more than about 2e10 additions is refused (`icm::fits`). Players who bust in the same hand finish below every survivor, a larger starting stack higher; equal starting stacks split the places they cover.
- **Outcomes.** Stacks after a hand depend only on who wins each pot, so every terminal's outcomes (a winner per pot; the winner of a pot also wins each later pot it is eligible for) and every seat's prize change in each are computed once at build, with identical final-stack vectors priced once.
- **Pricing.** A seat eligible for pots 1..j wins exactly pots t..j when it holds the best hand among pot t's seats but not pot t−1's, so its own result comes from the same side-pot shares the chip game uses and is exact under the game's showdown model. Who wins the pots it loses is weighted by the other seats' range-against-range chances, which ignore the seat's own hand (an approximation that only matters with three or more live seats): each seat's chance of the best hand among a set is the product of its heads-up chances against the others, normalized. Ties count as fractional wins, but for the all-ins under Split pots. The value is linear in the seat's per-pot win chances b[t]: V[j] + Σ b[t] (V[t] − V[t+1]), where V[t] is its average prize change when it first wins pot t.
- **Split pots.** A tie counts as half a win. That is right for chips and wrong for prizes: nobody goes out in a split, so nobody moves up a place and no bounty is paid. All-ins between two players therefore add `P(split) * (V_split - (V_win + V_lose) / 2)`, for the two per hand and for every seat that folded, with the exact chance of a split for every pair of hand classes (`cache/preflop_tie169_exact.bin`, counted over every board by `TieTable::build_exact`; a test counts it again). For a seat that folded, the chance is range against range. With three players of 10 bb left and two equal prizes, aces against aces cost each of the two 0.11 bb and are worth 0.22 bb to the third; as half a win and half a loss it was 2.5 and 5. Ranges move little: on four eight-handed tables (bubble and final table, 10 and 20 bb, solved to 0.001 bb with and without it) the big blind calls a small blind's shove with 0.2 to 0.6% more of all hands, the small blind shoves 0.7 to 3.5% fewer (75.4% to 71.9% on the bubble with 10 bb), and the ranges solved without the correction lose 0.002 to 0.004 bb a hand between all seats. Where prizes go by chips (one prize, or two players left in the tournament) the correction is nothing and left out (`IcmTables::has_splits`). With three or more players all in, and in flop pots that go all in later, ties still count as fractional wins. Until 27 December 2026 only games with bounties had the correction: another game from before opens with the strategies it was saved with, but without its accuracy (its save has no `split_pots`), and solving on moves it.
- **Flop leaves.** Terminals with chips behind are a pot lottery: the continuation model's share b of the pot is the chance of winning the whole pot, otherwise the seat loses what it put in. On its own that prices the risk on the preflop pot but not on the chips still behind, so ICM would push hands from jams into cheap-looking flats. `icm.stack_off` (k, default 0.4; 0 turns it off) adds the stacks behind: the pot ends all-in with chance k / (k + SPR), SPR being the second largest stack behind over the pot. In that branch every live seat adds up to that stack, and a seat wins every pot it is eligible for with chance (b · pot + its added chips) / (the pots it is eligible for), which keeps its chip EV exactly b · pot − invested. The stack-off therefore changes prize equity only, never chip EV (winner-take-all payouts still reproduce chip EV), and the value stays linear in b, so the GPU blends it in `pf_icm_prepare` the same way. The Preflop Lab panel's Stack-off rate sets k. The default came from a sweep of k against the canonical Range Lab final table and bubble charts at 20bb: 0 left the BB folding almost never to a button open under ICM; 0.3 to 0.5 matched the charts' extra BB folds (0.5 at the final table, 0.3 on the bubble); 1 and above over-penalized flats (BB folds 55 to 63%, jams 25 to 39%) and converged slower. Low-SPR pots stack off more often, so non-all-in 3-bets from the blinds mostly turn into jams.
- **Flops three or more players see.** `icm.stack_off_3p` is k where three or more of them have chips behind. The formula's all-in is one that every player on the flop joins, and all three putting their stacks in is rarer than two of them doing it. (Where a short stack is all in and only two can play on, k stays the rate of two. Before 1.129.0 it was the other one there too, so a game saved with such flops opens with its strategies but without its accuracy, and solving on moves it: `short_all_ins` in its header.) At the two-player rate these flops came out too low, most of all for the player who calls last, so the big blind folded too much behind an open and a call. Measured with `MENU=lean LEAST=0.05 GAP=0.8 cargo run --release -p solver --example leafnet_icm_check3 -- GAME.json LEAVES FLOPS` on 15 pots from seven tournament games (final tables at 20 and 30 bb and one with bounties at 25 bb, 10% of the field left at 20 and 40 bb, 15% left at 15 bb, the start at 30 bb; 19 flops, each solved for chips and with the payouts; `tools/stack_off/fit3.py` reads the rows), root mean square of a range's average value: with the chip share of the same solved flops 2.1% of the pot at 0.4 and 1.1% at 0.2. The share has to come from somewhere, though: with the check-down's it is 5.4% at 0.2, with the three-player net's (`leaf_net_3p`) 2.7%, although that net learned from flops played for chips, so tournament games name it too (servers before level 60 refuse the pair). Without the field k is `stack_off`, so a game saved before it plays on as it was; a program that does not know the field refuses such a game. The Preflop Lab sends it for new games: 0.2, or half of the rate typed for two players, and only together with the net: with the check-down's share a rate of 0.2 values the two players who act first about 3% of the pot too high. Four and more players use the same rate, which nobody has measured.
- **Learned flop values.** `leafnet` corrects b itself, the share of the pot in chips, and the pot lottery and the stack-off then price that share like any other; the GPU adds the correction scaled by V[t] − V[t+1] in place of the pot. The net was trained on chip solves, so it knows nothing of how payouts change the play after the flop; k stands in for that. `cargo run --release --features gpu -p solver --example leafnet_icm_check -- GAME.gtop LEAVES FLOPS` measures the result: it solves flops of a game's most reached heads-up pots for chips and with the payouts. On 24 pots from four games (8-handed final table at 30bb, 6-handed final table with 11 to 40bb stacks, bubble at 25bb, 10% left at 40bb; 8 flops each, the pool's bet menu) the range-average value was off by 1.5% of the pot (root mean square) with `leafnet` and 2.7% with `balanced`, and single classes by 5.2% against 6.1% (mean absolute, flop sampling noise included). With the chip share of the same solved flops in place of either model the error was 1.2% and 2.4%, so k = 0.4 is close to what those solves need. Two rules that made k depend on the SPR, or on the SPR and the cost of busting, fitted three of the games better and then did not beat the plain one on the fourth, so it stayed.
- **The payout net.** k says how often the stacks go in, not how prizes and bounties change the way the flop is played. `leaf_net_icm` names a second small net that corrects that at two-player flops (realization `leafnet` with `icm`, at the default stack-off rate; `v1` is `cache/leaf_net_icm_v1.bin`). For each player it reads both ranges, each hand's share of the pot from the leaf net, the stack behind, the seat and pot type, and three numbers that say how the money differs from chips: what winning the stack is worth, what losing it costs, and what a bounty adds. Its output is multiplied by those three numbers and by what the formula leaves open, so it is exactly zero in a game for chips and with winner-take-all payouts. The value it gives is held between the worst and the best outcome of the flop. The formula is linear in the share, so the net's money is divided by the slope and added to the leaf net's correction (`preflop/leaf_icm.rs`; `gpu/leaf_icm.cu` on the card, `payouts` in `metal/preflop/nets.metal` on a Mac) at every refresh, and the pricing does not change. It was trained on 8,160 flops from 136 tournament games (`tools/leafnet/money_games.mjs`: tables of 4 to 8 seats, average stacks of 8 to 56 bb with single seats from 3.5 to 100 bb, all stages, with no, full, progressive and mystery bounties; 16 of them bounty games from the start of a tournament), each solved for chips and for the money; it learns the money value minus the formula's value for the same solved flop. On eight games it never saw (768 flops), the formula on the flops' own chip shares is off by 1.40% of the pot for a range and 2.18% for a hand (root mean square, flop luck taken out), and with the net by 0.42% and 0.69%. Every one of the eight is closer, most of all mystery bounties with 100 players left (2.66% to 0.59%), least of all a progressive tournament at its start with 30 bb (1.88% to 0.97%). Training games scored by a net that did not see them: 13 bounty games from the start of a tournament go from 2.09% to 0.48%, the other 120 games from 1.27% to 0.29%, and those of them without bounties from 0.80% to 0.26%. (Three more games from the start are left out of the 13: with a full bounty worth a starting stack or more, almost every hand there ends all-in with four or more players, with and without the net, so their two-player flops are lines nobody plays.) Hands that are hardly ever played count in its training as if a fifth of them were, because their value decides whether they enter a range: in the 120 games they go from 1.92% to 0.65%. More games of the same mix add little (0.60% with 60 games, 0.52% with 120); the 16 early ones helped more. Pots with three or more players keep the plain rule. The page names the net in every new tournament game, only to a server of level 38 or more; a game that names none keeps its values. `tools/leafnet/money.py` trains, scores and exports it.
- **GPU.** Because the value is linear in the per-pot win chances, the chip-EV terminal kernels price ICM unchanged once the money is swapped: before each traverser's terminal pass, `pf_icm_prepare` (`gpu/icm.cu`) computes V[t] for every terminal from the other seats' reach and overwrites that traverser's pot amounts with V[t] − V[t+1] and its investment with −V[j] (fold wins pay −investment). The chances of the other seats' ranges against each other come from `pf_icm_rows`, which first works out what each range the seat looks at does against all 169 hands, once a range and pass: the same ranges meet in many pots. A seat whose prize does not depend on who wins the pots it loses (`Term::needs_odds`, worked out once at build) skips these chances and looks at no range for them. In an 8-handed bubble game of 30,833 spots that leaves 36,000 products of a range with the table a round of the 519,000 that every pair of ranges at every pot would take. Every multiway model, the 3-way table and side pots carry over. `pf_icm_split` adds the split pots of two-player all-ins after the showdown kernels and before the blockers rescale; a game where they are nothing never runs it. Where another seat has no hand left the value is zero, so `pf_icm_prepare` leaves such a terminal at once. ICM games take the normal GPU plan, since 1.119.1 with the packed tables of the sample deals (not under the trust dial), or large-game mode when that does not fit or is the slower way; shared evaluation declines them, as every seat has money of its own at the same pot. In large-game mode every part has its own lists of the ranges that `pf_icm_rows` works out (`Part` in `gpu/icm.rs`), because the parts take turns with the reach blocks; the room for the rows is that of the part with the most.
- **CPU cost.** The range-against-range chances cost a 169×169 product per pair of other live seats at the multiway terminals that need them. An iteration of an 8-handed 12bb tree (217,493 nodes) takes about as long as for chips: 83 billion processor cycles against 93 on an Apple M1 Max (27 December 2026; 86 before `needs_odds`). Use the GPU for full tables.
- **Preflop Lab.** The "tournament payouts (ICM)" tick box in the scenario form turns it on and shows the stage choice; "Advanced tournament settings" under it takes payouts (first place first), the number of players at other tables and their stacks, the average or each of them ("35, 22, 3x18" is five players). A stage preset (final table, two tables, 10% left, bubble, half the field, the start) fills these in from an approximate standard 1,000-player structure (15% paid, prizes falling as 1/place, min cash 1.5 buy-ins). After a build the advanced settings show what 1 bb is worth as a share of the prize pool and each seat's prize equity.
- **Limits.** ICM games need `rake_pct = 0`. ICM makes the game general-sum even heads-up (other players gain from a bust), so there is no Nash guarantee; best-response gaps still measure how far a solve is from one. Saves use `GTOPREFLOP6`, so older binaries refuse them rather than continue the arenas as a chip-EV game.

### Bounties

`icm.bounties` is `{"seats": [0.3, 0.75, ...], "elsewhere": 29, "paid": 0.5}`: the bounty on each seat's head and the total on everyone at other tables, in the payouts' unit, and the share of a bounty the winner is paid at once. `paid` is 1 in a knockout tournament, 0.5 in a progressive one (the rest goes on the winner's own head) and 0 in a mystery bounty tournament before the money. `start`, the bounty everyone started with, is only kept for the form (`icm/bounty.rs`).

- **What an outcome is worth.** A seat's prize equity after the hand, plus the cash for the heads it took, plus its share by chips of every bounty still to be paid: `chips / all chips * (pool - cash paid)`. The last part is the usual rule for the value of bounties yet to be won (GTO Wizard and HRC use it too); it ignores that a big bounty on your own head makes others call you wider later. The bounties always add up to the pool, so nothing is created or lost at a final table. A big blind is then all chips over prizes plus bounties left, and `knockout_bb` in the build and session responses says what each knockout pays in bb.
- **Who takes a bounty.** The winner of the last pot the busted seat was in, which holds its last chips. When several seats split that pot they split the bounty.
- **Split pots.** Nobody busts in a split, so it pays no bounty. The correction for [two-player all-ins](#icm-payoffs-tournaments) counts that too: V holds the bounties.
- **GPU.** `pf_icm_prepare` and `pf_icm_split` price bounties with no change, because they are part of each outcome's value.
- **After the flop.** The stack-off rate k (above) was set on games without bounties and stays at 0.4 with them. Measured with `leafnet_icm_check` on eight 8-handed games (14 to 50 bb; progressive, full and mystery bounties; 1,000 players left to a final table; 6 heads-up pots each, 8 flops per pot, every flop solved for chips, with payouts, and with payouts and bounties): at 0.4 the model's value of a range is off by 1.28% of the pot (root mean square) with bounties and 0.74% with the payouts alone. The best k is 0.40 on the four games set aside for fitting, 0.50 on the other four and 0.45 on all. By game the error runs from 0.7% to 1.3%, and 2.4% with mystery bounties at 100 players left, where the bounty pays most. `tools/stack_off/games.mjs` writes the games and `fit.py` reads the rows. The ranges for opens and calls that see a flop still move with k, so read them as rougher than shoves and calls of a shove. New games add the payout net on top (see [ICM payoffs](#icm-payoffs-tournaments)), which learned from flops solved with bounties. A flop sent to the postflop solver takes the bounties along: the players on the flop keep their own, and everyone else's are added up in `elsewhere`.
- **Preflop Lab.** The Bounties choice under Stage fills in the usual average: the starting bounty in a knockout, `sqrt(entrants / players left)` times it in a progressive tournament (half of every bounty won stays in play), and in a mystery one all the bounty money spread over the players in the money. The presets put half of each buy-in in bounties, so the starting bounty is 0.1 with payouts in percent and 1,000 entrants. Seats take their own bounty next to their stack, in starting bounties (`web/js/preflop_bounties.js`, `node tools/test_preflop_bounties.mjs`).
- **Saves** of these games use `GTOPREFLOPD` (version 13, a superset of 12), so older programs refuse them rather than drop the bounties. A tournament game that names a payout net uses `GTOPREFLOPE` (version 14, a superset of 13).

### Postflop ICM

Postflop spots of two, three and four players take the same payouts: `TreeConfig.icm` / `MwTreeConfig.icm` / `Mw4TreeConfig.icm` (and `icm` in `/api/spot`, `/api/mw/spot` and `/api/mw4/spot`) is `{"payouts": [50, 30, 20], "behind": [8, 21], "others": [15, 12, 30], "field_groups": [{"stack": 20, "count": 5}]}`. `others` and `field_groups` are every player still in who is not in the hand (folded players at the table and players at other tables). `behind` is heads-up only: each player's chips behind at the root (default: the effective stack for both). The shorter one must be the effective stack, because a player who is all in has nothing left, and a spot where both are deeper is refused; a difference in the sixth decimal counts as rounding. The deeper player's extra chips are never at risk but count for ICM. A saved solve from before this rule still opens. Spots of three and four take each stack from `stacks`. A Preflop Lab flop export from an ICM game fills all of it in, and the Setup/Solve Postflop page has the same tick box for both kinds of spot, with the payout fields under it.

- **Payoffs.** Every terminal pays each player the change in its Malmuth–Harville prize equity in bb equivalents, measured from the root with the pot split evenly between the players in the hand (a constant per player, so strategies do not depend on the split). Final stacks are exact: a fold or showdown settles the pot (side pots in 3-way) and adds it to what each player had behind. Winner-take-all payouts without cash bounties reproduce chip EV. The game is general-sum, so exploitability compares each player's best response with its actual value, as with rake.
- **EVs with prizes or [side games](#side-games).** They count from giving up the pot, so a fold reads 0.00. Heads-up that is the value of losing what the player has put in so far, the starting share of the pot included, also where the player can only check or bet (`Spot::given_up`). Browse, WHY, EXPLOIT, runouts, reports, other bet sizes and the trust readout all count from it.
- **EVs of three or four players.** What a fold is worth depends on who takes the pot then. Where the player can fold, that fold's own value is the 0, hand by hand: the cards of a hand change how often each of the others wins after it. Elsewhere each of the others who can still win the pot counts alike (`multiway::query::zeros`, `MwIcm::stakes`; with four `Payoffs::given_up`); once all but one have folded, the last one to do so is the other who could have won it.
- **What EVs are counted in.** With prizes in prize money, turned into bb. With a side game in bb, with the money of the side game in them. Equity stays showdown equity. EQR and shares of the pot go by what winning the pot is worth to the player in the same units (`Spot::pot_worth`: winning it less giving it up), never by its chips. With payouts a call or a bluff breaks even when it wins as often as what its chips cost when they are lost is of what the pot they are in is worth (`Spot::price`, `Solver::prices`); in chips those two are the call and the pot. Payouts to the winner alone, without cash bounties, are chip EV (`TreeConfig::chip_ev`). The `realization` command and `Solver::realization_observations` ask for chip EV, so that a training file holds no ratios of another kind.
- **Heads-up.** Each player gets its own win, lose and tie value per terminal (`icm::postflop::HuIcmPayoffs`); the CPU evaluators and the GPU kernels read the traverser's values instead of the shared chip amounts.
- **3-way.** The evaluator writes each terminal as a 3×3 table over how each opponent's hand compares with the traverser's, which fixes every player's chips but, under ICM, not every player's prize: when both opponents beat the traverser (or both lose to it while contesting a side pot it is not in), and when the traverser has folded and the other two show down, the prize also depends on which opponent wins. `multiway::icm` stores the table for one order and corrections for the other order and for a tie; the evaluators weight these with the exact reach of opponent hand pairs in each order (pairs above the traverser's hand, below it, or anywhere when it has folded). On the CPU `eval::side_in_order` and `eval::Order` count them in one more walk over the hands in strength order: the hands of the opponent who has to be ahead wait, and each hand of the other is paired with those that wait when it comes (`multiway/pairs.rs`). On the GPU `mw_quick_order` (multiway/ends.cu) runs after each showdown level and works them out in one pass over the hands in strength order, by inclusion-exclusion over the four cards of the hands involved. A Mac's GPU has kernels of its own for it ([metal.md](metal.md#three-players)). Tests check the CPU and the CUDA kernel against brute-force three-hand ICM, and the Metal ones against the CPU.
- **Bounties.** `icm.bounties` works as in the Preflop Lab ([Bounties](#bounties)), with `seats` for the players in the hand, first to act first. A two-player terminal gains the bounty in its win value (a split pays nothing, so ties are exact here). In a three-player one the taker is whoever wins the last pot the busted player was in, and because that depends on the order of the hands alone, the same tables hold it and the evaluators and kernels are unchanged. Who is out is all or nothing, for a bounty and for the order of two players who bust in the same hand (the one who started it with more chips finishes higher). Three-player pots add up in single precision, so there a player left with under a millionth of their own stack is out, with bounties or without. A fold never pays a bounty.
- **Saves** in full of ICM spots use `GTOSOLVE3` and `GTOMW2`, so older binaries refuse them rather than continue them as chip-EV games. A small save has one line with and without payouts ([all lines](#save-lines)).
- **Limits.** Postflop ICM needs rake 0. The 3-way order kernel runs after every showdown level and does more work per hand than the showdown itself, so 3-way ICM iterations run slower than chip EV on the GPU. On the CPU they take about 1.3 times as long.

## Performance

The coupled-deck seven-seat validation game (1,003,570 nodes, 200 bb, RTX
3090) used approximately **13.1 GB VRAM**. A 500-iteration continuation
averaged **4.68 seconds per iteration** (39 minutes in iteration work, plus
accuracy checks and saves). This is substantially more computation than the
legacy product model. GPU scratch batches shrink to fit memory, which slows
the solve, the bigger the game the more; where large-game mode is the faster
way, a game that would still fit in one piece is solved in parts instead, with
the same answer (`slower_than_parts` in `preflop/gpu.rs`). CPU uses the
same model but large multiway trees are much slower. See the
[validation evidence](../research/multiway-equity-audit/README.md).

Historical performance baseline: **7 September 2026**, Windows, RTX 3090 24 GB,
Ryzen 5950X, 64 GB RAM, 16 solver threads. These are fixed workloads, not a
promise for every tree or machine. These preflop timings predate the coupled-deck model and should not be used as its performance estimate. The comparison below is the GPU
research pass versus fresh controls of the code at the start of that pass.

| Workload | Before | Current | Improvement |
|---|---:|---:|---:|
| Six-seat preflop, same accuracy target | 3.549 s | 2.317 s | 34.7% less time |
| Eight-seat preflop, same accuracy target | 8.926 s | 5.323 s | 40.4% less time |
| Rainbow flop, 0.3%-pot target | 12.067 s | 11.107 s | 8.0% less time |
| Two-tone flop, 0.3%-pot target | 7.219 s | 6.667 s | 7.6% less time |
| Six-seat preflop GPU allocation | 671 MB | 503 MB | 25.0% less |
| Eight-seat preflop GPU allocation | 1,711 MB | 1,309 MB | 23.5% less |
| Two-tone compressed postflop GPU allocation | 4,933 MB | 3,624 MB | 26.5% less |
| Rainbow compressed postflop GPU allocation | 6,241 MB | 5,906 MB | 5.4% less |
| Warm compressed two-tone full readback | 1,531 ms | 297 ms | 80.6% less time |

Target timings exclude tree construction and initial GPU upload. Preflop
still stops at 175/125 iterations, and the two flop cases at 200/200, with
identical checked states and final values. No precision, model, bet menu,
or accuracy target changed. MB are decimal; device allocations are measured,
while the UI shows estimates and a live memory budget.

The [current GPU report](../research/autoresearch/gpu-pass.md) contains all
comparisons, limitations, and 696 source/numerical audit checks. The
[progress image](../research/autoresearch/gpu-pass-progress.png) renders on GitHub;
the [interactive tracker](../research/autoresearch/index.html) can be opened
locally and includes 130 metric graphs, controls, and rejected trials.

The [first research pass](../research/autoresearch/report.md) additionally covers
CPU solving, profiles, reports, and loading: the measured six-seat CPU
iteration fell from 197.02 to 72.92 ms, report-line summaries from 199.18 to
77.63 ms, and warm f32 save loading from 47.49 to 37.20 ms. These earlier
comparisons have their own baselines; percentages across passes must not be added.
[Preflop](preflop_performance.md) and [postflop](postflop_performance.md)
notes summarize the latest results and preserve the earlier measurements.

RAM budgets cover solver arenas plus tree storage; actual process memory also
includes caches, staging, driver allocations, and other overhead. Compressed
CPU arenas use half the per-entry storage of f32, but do not halve total RAM
or GPU VRAM. The server refuses over-budget CPU trees. GPU packing and scratch
reuse reduce device allocation by different amounts on different trees.

## CLI

```bash
./target/release/solve-cli spot.json [max_iterations] [target_exploit_pct] [--save out.gto]
./target/release/solve-cli resume base.gto [iteration_delta] [target_exploit_pct] [--save next.gto]
./target/release/solve-cli batch spot.json boards.txt [max_iterations] [target]
```

`spot.json` matches the `SpotConfig` JSON schema (see `bench_spot.json`).
Env: `SOLVER_STORAGE=f32|i16` (default i16), `SOLVER_ALGO=dcfr|cfr+|pcfr+`
(default dcfr), `SOLVER_ISO=0`, `SOLVER_THREADS=N`, `SOLVER_GPU=1`
(builds with `gpu` or `rocm`, on a Mac with `metal`), `SOLVER_GPU_BUDGET_MB=N` (the most card memory a solve may
take). Every solve on a card takes its turn there (`gpu_turn.rs`;
`GTOPEN_GPU_TURN=0` switches that off). Storage and threads apply to every mode; the algorithm
and isomorphism switch apply to a fresh solve and to batch, realization and
datagen, while `resume` keeps the values the save recorded. Batch rows report
range-average root EVs weighted by reach × valid (the app's convention, so
`ev_oop + ev_ip = pot`).

**GPU memory layouts (command line only, off unless set).** The app picks its
layout by itself and reads none of these. An invalid value, or a combination
that cannot run, exits with status 2.

| var | meaning |
|---|---|
| `SOLVER_GPU_MAX_CARDS_PER_GROUP=k\|auto` | sweep the turn cards (rivers from a turn) in groups of at most `k`; `auto`: only if the whole layout does not fit |
| `SOLVER_GPU_BUDGET_MB=N` | VRAM budget of the two layouts here (default: free VRAM less 1024 MB, at most 88% of the card) |
| `SOLVER_GPU_HOST_PAGING=auto\|all` | keep the regrets and strategy sums of the turn groups that do not fit the budget in page-locked host memory, and copy them in and out around their sweeps. `auto` pages only what does not fit, `all` every group (to measure what the copies cost) |
| `SOLVER_GPU_HOST_BUDGET_MB=N` | page-locked host memory paging may take (default: 80% of the RAM available when the solve starts). Checked before anything is allocated; a solve that needs more is refused with the MB it needs |

Host paging (`gpu/paging.rs`) is for a tree whose arenas are larger than the
card. The arithmetic is f32 and the same bit for bit; the price is PCIe traffic,
20 bytes per paged strategy entry and iteration. The solver is built without
host arenas (`Solver::without_arenas`) and gets only the average strategy, at
the end (`finish_compact`, `compact.rs`). So it is for one fresh solve with
`SOLVER_GPU=1`: `resume`, `--save`, `batch`, `realization` and `datagen` refuse
it, and small numbers, the first pass, locks, fits and warm starts do not go with it.

**Saves and resume.** `--save` writes a `GTOSOLVE2` save after the run (an ICM
tree writes `GTOSOLVE3`, which older binaries refuse rather than continue as a
chip-EV game, a tree with a side game `GTOSOLVE4`, a solve with the trust dial
below 100% `GTOSOLVE5`, whatever the tree, and one with the seven-deuce prize
`GTOSOLVE6`, whatever else it has; [all first lines](#save-lines)).
The header records the spot config, the iteration count, any locks and labels,
the trust level, and the algorithm and isomorphism switch; the four arenas are
full-precision f32 on disk whatever the in-RAM storage. `save`
materializes the isomorphic sibling branches first, so the file is
self-contained and reads correctly with isomorphism either on or off. With the
trust dial below 100% the free villain's two arenas follow the four, and the
header names him (`free_villain`), so it too goes on to the last bit.
`resume` reloads a save and continues it: its iteration positional is a
**delta added to** the save's own count (default 300; zero is rejected). This
extends a saved solve, or a locked variant the app saved, without re-solving it
from iteration 0. Saves written before the header carried
`algo`/`use_isomorphism` resume as dcfr with isomorphism on;
`SOLVER_ALGO`/`SOLVER_ISO` override the recorded values only when explicitly
set, and warn when they do. A save whose locks changed after its last round is
restarted from its last answer first, as the app does it (`restart_after_locks`),
and says so; with 20 rounds or fewer it just goes on. PCFR+ prediction arenas are not part of a save,
so resuming PCFR+ is a **warm start**, not an exact continuation. The CLI warns
about this: restarting predictions can change the trajectory beyond the first
resumed iteration. DCFR and CFR+ retain their continuation state; keep the same
storage and engine settings when comparing an uninterrupted run. The server
checks the PCFR+ prediction-arena RAM budget even when the solve request keeps
the algorithm inherited from a save.

<a id="small-saves"></a>
**Small saves.** The app's SAVE writes another kind, 20 to 40 times smaller, and
`resume` and LOAD open both kinds. It holds how often each hand takes each
action, in steps of 1/960 (coarser for hands that hardly get to the decision),
packed with an arithmetic coder, and only for the branches the solver walks
(`crates/solver/src/pack.rs`). Strategy sums are worked out again from the play
and the number of rounds; regrets start as the shares times what each hand's
regrets add up to, which is in the file to half an octave. A loaded solve plays
what was saved to within 0.05 points on average, and its exploitability is the
same to within 0.01% of the pot. Going on from it takes 15 to 25% more rounds
than going on from a full save (twelve turns, from 0.5, 0.2 and 0.07% of the pot
down to 0.4 times that), and it does not get worse on the way. With three
players it is as much (225 rounds against 190 on two turns, from 0.09%). EVs are
the same to a few thousandths of the pot on lines that are played; where a
player gets less than about once in 10,000 times they can be further off, as
they follow from a range of rarest actions. Saving a loaded solve again gives
the same file. Locks are kept to the last digit, as text in the header. A player
model locks most decisions of its player, so with one the file is only 3 to 5
times smaller. The header also has the accuracy the solve was measured at
(`exploit_pct`) and the size of its tree (`shape`), and every block of the file
has a checksum, so a damaged or cut file is refused before the loaded spot is
dropped. So is one with anything behind the last block. The full kind is there
for a run that must go on exactly: `--save` of the CLI and `Solver::save`.

Before 1.133.0 a small save had one size of regrets for all hands that play
alike, and solving on from one first made it worse. On three turns that was up
to 3.7 times from 0.3% of the pot (410 rounds to a third of that, against 240
now) and up to 4.4 times from 0.07% (735 rounds against 555, and 480 from full
saves), on other turns five times, with three players three times. A size for
each hand makes a file 10 to 25% larger, with three players 6 to 14%, with a
player model 2%. The header says which kind it is: `regret_sizes` is true in the
new one and missing in the old, and the first line is the same. That is how the
original GTOpen has it (from its 1.87.0 on), so a small save of either program
opens in the other: with two players both write the same bytes, with three the
same play and a header that says the rules of the tree in another way (`rules`
here, `old_unequal_stacks` and `old_chip_limit` there; each reads both). The old
ones open as before and are saved again in the new kind. A version from before
refuses the new ones. One that knows the first line (from 1.129.0 on, with three
players from 1.122.2 on) does so only after it has closed the open solve ("the
save does not fit its tree"): its look at a file checks the blocks, not the play
in them.

A player model multiplies the shares it finds (`rake_to_target`), so it can raise
an action a hand takes once in 50,000 times and not one it never takes. In steps
of 1/960 both are 0. With two players the file therefore also says how rare such
an action is: which of five octaves below half a step its share lies in, or that
the hand never takes it. That is kept for hands that get to the decision at least
a sixteenth as often as the most frequent one, and takes up to 5% more bytes.
Three models put on either player of four turns and a river (30 cases) then play
an opened save as they play the solve itself: in 28 cases their percentages are
the same to within 0.3 points, and what the other player can win against them to
within 0.6% of the pot. The other two are off by up to 1.4 points and 1.9%.
Without it half of the cases were off by more than 4 points, one by 13, and by
up to 5.5% of the pot. A solve in 16-bit storage has a limit of its own: under 1
in 65,535 is never. A model that was on when the solve was saved is kept exactly.

Saves from before 1.129.0 do not say it, and solving on from one does not bring
such actions back. Files for three players do not say it either, because there
are no models for three. A Scale lock put on an opened one of those cannot raise
an action a hand takes less than about once in 2,000 times.

<a id="trust-saves"></a>
A small save of a solve with the trust dial below 100% starts with `GTOSOLVEV`.
The play of the free villain is packed behind that of the two players, which
makes the file 5% larger, and the header has the level and the last readout. It
is the same game that goes on: from 0.2 to 0.3% of the pot to a third of that it
takes 360 rounds against 290 from full saves, on three turns with either player
as the villain (545 before 1.133.0). On one of them it still gets worse first,
up to 1.3 times for 20 rounds. Without him in the file he would have to begin as
the model again and the averages at nothing. With the dial at 100%, or no model
to trust, a small save is the one without the dial, but for the level in the
header (`"trust":1.0`): it rides along for a model that is put on later. (Before
1.133.0 small saves left such a level out.)

<a id="save-lines"></a>
**First lines of saves.** A program refuses a save whose first line it does not
know. So whatever an older one would drop, and then go on with another game, has
a line of its own. The original GTOpen counts its lines up (2, 3, 4 ...). What
only this program writes has a letter there, so that no line means one thing
here and another there. What both write has the original's line and header, and
each program opens the other's lines that it knows. Two kinds of spots are
refused there all the same: those with a bet size that only this program has
(`e`, `a300`), and some with two players and millions of chips, where the
original's tree has a raise more that is a rounding error (`TreeBuilder::eps`).

| Two players | Three players | What it is |
| --- | --- | --- |
| `GTOSOLVE2` | `GTOMW1` | full |
| `GTOSOLVE3` | `GTOMW2` | full, tournament payouts |
| `GTOSOLVE4` | `GTOMWG` (the original: `GTOMW3`) | full, side game |
| `GTOSOLVE5` | | full, trust dial below 100%, with or without the two above |
| `GTOSOLVE6` | | full, seven-deuce prize, with or without the dial |
| | `GTOMW4` | full, with locks, or with every suit solved on its own; payouts or not |
| | `GTOMWF` | full, menus that differ by seat, or a tree that older programs build another way (different stacks) |
| `GTOSOLVER` | `GTOMWP` | small |
| | `GTOMWS` | small, side game |
| `GTOSOLVEV` | | small, trust dial below 100% |
| `GTOSOLVEW` | | small, trust dial below 100% and a side game |
| `GTOSOLVEX` | | small, seven-deuce prize, with or without the dial |

Four players have one line, `GTO4PF01`, in files of their own kind (`.gto4`):
full, with whatever the spot has, as the original writes them.

With three players a side game, menus by seat and such a tree keep their letter
when there are locks too: some programs that open `GTOMW4` would drop the first
two or build another tree.

Before 1.129.0 the small saves of two players did not say how rare a rare action
is, and had `GTOSOLVEP`, `GTOSOLVET` (dial), `GTOSOLVES` (side game, and the dial
or not) and `GTOSOLVED` (seven-deuce prize). They are opened and never written.

Up to 1.122.1 this program wrote others, and it still opens them: `GTOSOLVE4`
and, in 1.122.1, `GTOSOLVE5` for small saves, `GTOSOLVEU` (dial) and `GTOSOLVEG`
(side game) for full ones, and with three players `GTOMW3`, `4` and `7` for full
and `5`, `6` and `8` for small ones. Two of them are the original's lines for
something else (its `GTOMW3` is a side game, not locks, and its `GTOMW4` locks,
not menus by seat). From 1.122.2 on locks were under `GTOMWF` for a while. The
header says which it is: only a small save has a `shape` (`save::Kind::of`, and
`read_head` for three players). The Preflop Lab's lines are one list for both
programs: `GTOPREFLOP1` to `9`, then letters
([side games](#side-games), [trust the read](#trust-the-read-preflop-hero-mode)).

**Batch mode** solves the same ranges/tree across many boards (file with one
board per line, or an inline `b1,b2,..` list), prints one row per board
(iterations, exploitability, reach-weighted root EVs) and writes
`batch_results.json` — the raw material for multi-flop aggregate analysis.
Batch duration depends on each board, ranges, bet menu, target, and any
CPU fallback; the current single-board measurements above are not a full-set ETA. `SOLVER_BATCH_SAVE=1` also
writes `saves/batch_<board>.gto` per board (small saves).

When other programs hold the card memory a board needs, `batch` and
`realization` wait for it and say so on stderr. A board that is too big for the
card even when it is free is solved on the CPU, and `SOLVER_GPU=0` solves every
board there. On Windows the free memory is read from NVIDIA's management library
(NVML), because CUDA's own figure leaves out what other programs hold
(`gpu/wddm.rs`).

**Datagen mode** (`solve-cli datagen run|job|inputs|spot|verify|block`)
produces the pooled value-net training data: seeded random heads-up flop
spots on the lean `lean-v2` menu, sized to the GPU (`--max-vram`), solved to
0.5% pot, written as JSONL job files with per-class values.
Datagen solves on an NVIDIA or AMD card by default (builds with `gpu` or `rocm`;
`SOLVER_GPU=0` forces the CPU), never on a Mac's GPU. A game mix can also ask for three-player flops
(`datagen3.rs`) or for turn spots with a value per hand (`datagen_turn.rs`).
See [Contribute compute](contribute-compute.md); the sampling and file
format live in `crates/solver/src/datagen.rs`.

## API

Everything the UI does is plain JSON over HTTP — scriptable:

`POST /api/spot`, `POST /api/solve`, `POST /api/stop`, `GET /api/status`,
`POST /api/node {path}`, `POST /api/exploit {path, exploiter}` (per-hand best
response + EV gain vs the current strategy), `POST /api/lock {path, mode}`,
`POST /api/unlock`, `GET /api/locks`, `GET /api/locks/history`,
`POST /api/locks/undo`, `POST /api/locks/redo`, `POST /api/runouts {path}`,
`POST /api/range/parse`, `POST /api/save|load {name}`, `GET /api/saves` (the
saves for two, three and four players, the newest first, with their size in
`bytes` and the time they were written, `saved`, in unix seconds),
`POST /api/saves/delete {name, players}` (`freed` in the reply: bytes; refused
with 409 while that save is written or read),
`GET /api/presets`, `GET /api/version` (`version` and `date` from the newest
`CHANGELOG.md` entry, the checkout's `commit`, `changelog_url`).

Three-player postflop spots use the same shapes under `/api/mw/`: `spot`
(bet and raise sizes either as `sizes`, one `{bet, raise}` per street shared by
the three seats, or as `seat_sizes`, those rows for each seat in the order they
act; `status` echoes what was sent),
`solve` (also takes `engine` = `auto|gpu|cpu`), `stop`, `status`,
`node {path}`, `exploit {path, exploiter}`, `save|load {name}`, `saves`,
`practice/deal {seat, street, close}` (or `{path, solve, close}` for a hand at one
decision, where the node reply says `drill`) and `practice/act {solve, path, hero,
cards, chosen}`. The
node reply has three `players` and `put`/`live` per seat; its per-hand `eq` is
showdown equity against both other ranges, `next` says what each action leads
to, and `strategy_only: true` leaves out equities and EVs. `runouts {path}`
gives a row per next card with three players' numbers. Its locks
are `lock`, `unlock`, `locks` and `locks/list|clear|history|undo|redo`, with
the bodies and replies of the two-player calls; a change is refused (409) while
a solve runs. With two players and with three, `locks_moved` in the history says
that the solve is from before the last change of its locks, and a lock or a
SOLVE is refused (409) when another spot was opened before it could be done.
Four players: the same under `/api/mw4/` (`engine`: an NVIDIA or AMD card or the CPU,
[timings](four-way-gpu.md)), plus `estimate` (the memory a spot needs) and without
`runouts`, `why` and `practice` ([details](agents/postflop.md#four-players)).
The server holds one postflop spot at a time, so building or loading one
drops the other.

Preflop lab: `POST /api/preflop/spot {config}`, `POST /api/preflop/solve`,
`POST /api/preflop/stop`, `GET /api/preflop/status`,
`POST /api/preflop/node {path}` (path = action indices),
`POST /api/preflop/lock {path, mode | policy | strategy}` (one decision plays
what it is told: `mode` as in `/api/lock`, with a hand by its class, `AKs`;
`policy` holds call, raise and jam shares per hand class, `strategy` a share per
action and hand class, action-major like the node's own; none of the three locks
it as solved), `POST /api/preflop/unlock {path}`, `GET /api/preflop/locks`
(every lock with the line to it; also in the answers of lock, unlock, load and
session), `POST /api/preflop/locks/clear`,
`POST /api/preflop/export {path}` (heads-up flop node → postflop spot inputs),
`POST /api/preflop/save|load {name}` + `GET /api/preflop/saves` (whole-session
snapshots: config, seat models, point locks, the trust dial, full solver state —
loading resumes mid-convergence; the list and `POST /api/preflop/saves/delete
{name}` as for the solves above).
`GET /api/preflop/session` is the game on the server; `saved` in it names the save that
holds this very game, or is null once it was solved on or changed. `opened` in the status
is true for a game that came from a save and was not solved on since.

**Lock history.** `/api/lock` (with optional `"lock_path": true`), `/api/unlock`
and `/api/profile_locks` (POST and DELETE) each record one undoable edit and
return the updated history as `history: {undo, redo, profile_players,
locked_nodes}`, labels most recent first. `lock_path` also freezes (locks as
solved) every unlocked earlier decision on the path in the same edit and
reports how many as `frozen`. Undo restores the exact earlier lock strategies
rather than rebuilding them from the current solve. History is per session,
is not saved, and keeps at most 100 edits or 256 MB of lock data; an edit that
fails is rolled back.

Path steps: `{"type":"action","index":0}` / `{"type":"card","card":"Ah"}`.
Browse deep links: `/#line=a1,a1,cQh` opens BROWSE at that node (`a<i>` =
action index, `c<card>` = dealt card).
