# Postflop solving on an Apple silicon GPU

`start.sh` builds it on an Apple silicon Mac:
`cargo build --release -p server --features metal`. `SOLVER_GPU=0` keeps every
solve on the CPU.

## What it covers

- Two-player postflop: Solve Postflop, reports, size comparisons, My Hands.
  Node locks, player models, rake, ICM, bounties, suit symmetry, DCFR and CFR+.
- Three-player postflop: Solve Postflop, reports, My Hands. Unequal stacks and
  side pots, rake, ICM, bounties, a menu per seat, node locks, a flop solved on
  after a lock, suit symmetry, DCFR and CFR+.
- Not covered, and solved on the CPU: PCFR+, least-exploitable locks, "trust
  the read" below 100%, the Preflop Lab, shared solves, and trees that do not
  fit in memory (there is no small-number layout as for CUDA). With three
  players also: two opponents who both hold close to any two cards.
  My Hands' "GPU only" still asks for an NVIDIA card.
- The server picks the engine by the size of the tree, `WORTHWHILE` in
  `crates/solver/src/metal/mod.rs` (nodes times the hands of both ranges) and in
  `metal/three/mod.rs` (entries a round walks). Most rivers stay on the CPU.
- Needs an M1 or newer and macOS 13. Tested on one machine: M1 Max, 64 GB.

## How it works

`crates/solver/src/metal/` reuses the CUDA engine's plan (`gpu/plan.rs`), so
both visit the same nodes. The kernels (`kernels.metal`) are compiled when the
program starts to use them; Xcode is not needed. Arenas are 32-bit numbers in
memory shared by CPU and GPU, next to the CPU solver's own copy. A round is cut
into command buffers of bounded work, so that macOS neither stops them nor
freezes the screen. The server's side is `crates/server/src/metal.rs`.
Whether a tree fits, in both copies, is asked before each solve: a flop with
6 GB of GPU buffers takes about 8 GB in all. macOS counts the memory of the
solver before it as used for up to a second and a half after it is gone, so
`for_solve` waits for that memory before it gives the solve to the CPU.

## Three players

`crates/solver/src/metal/three/` has a plan of its own (`plan.rs`): lists of
work per level, over the cards the CPU engine walks. A round goes through them
once per player: the reaches of the player who learned last, all leaves of the
one who learns now, then the values from there up.

Folds and showdowns are nearly all the work. The CPU walks the hands from weak
to strong and keeps running sums. On the GPU no hand may wait for the one
before, so the kernels (`leaves.metal`) add up an opponent's hands by card,
weakest first, and tables per river (`showdowns.rs`) say where each hand of the
player finds what it beats and ties with. All sums stay in the 32 KB next to the
cores. The wider the ranges, the fewer leaves fit there at a time (4, 2 or 1),
and when not even one does the solve is refused before it starts.

A leaf has one of four kernels: `mass` (nothing depends on the player's hand),
`heads_up` (one opponent left), `one_pot`, and `payoff_table` for everything
else a showdown of three can pay. The last costs more than twice the one before.

Prizes also depend on which of the two opponents has the better hand, and a
player who has folded walks the rest of the hand too. That is added in one or
two more kernels, `side_in_order` and `all_in_order` (`orders.metal`, with
tables of their own in `orders.rs`): over the pairs of the opponents' hands that
both beat the player's hand, over those that both lose to it, or over all once
the player has folded. All such pairs are worked out once, then what shares a
card with the hand is taken off. A round takes not quite twice as long as for
chips.

- The work goes out in command buffers of about 7 ms, eight at a time, and STOP
  is asked between them. A round that is given up leaves every decision as it
  was or as the whole round leaves it.
- Memory: 18 to 19 bytes an entry, 8 of them for what the solve learns and the
  rest for a round's reaches and values. The one-suit flop below takes 2.9 GB,
  the rainbow one 9.7 GB, beside the CPU solver's copy. `estimate` tells it
  before anything is made, within 5%.
- A new way to pay a leaf goes into `Pay::of`, or into `Pay::by_order` when it
  depends on the opponents' order. `leaves_are_worth_what_the_cpu_says` and
  `prizes_are_worth_what_the_cpu_says` hold every leaf of a tree, at random
  reaches, against the CPU's 64-bit sums.

## Accuracy

`tests/metal.rs` runs both engines for the same rounds and uses the tolerances
of the CUDA tests. The regrets of the first round agree to one part in a
million. Later rounds part a little: a hand with nothing to choose between has
regrets of exactly zero in the CPU's 64-bit sums and up to 0.00003 chips in the
GPU's 32-bit ones. It does not cost rounds. Over 16 turns and flops, checked
every 10 rounds until 0.3% of the pot, the totals were 1530 rounds (CPU, f32),
1520 (CPU, 16-bit) and 1520 (Metal). That count was made with fast math on;
the kernels now have it off.

Three players (`tests/metal_three.rs`): every leaf is within 0.0000004 of the
weight times the chips in play, and the first round of a solve within one part
in 100,000. After as many rounds both engines are as close to equilibrium: a
river after 300 rounds 0.037% of the pot on either, a turn with side pots and
rake after 200 rounds 0.029% (CPU) and 0.031%, a paired turn after 240 rounds
0.046 to 0.049% and 0.047%.

## Speed

M1 Max (8 fast and 2 slow cores, 32 GPU cores), 2026-12-26, macOS 27, nothing
else running, `tools/metal_bench.sh 4`: four pairs in alternating order, every
CPU core, milliseconds a round, the least and the most of the four.

| Spot | Nodes | Work | CPU, 16-bit | CPU, f32 | Metal | Metal against the faster CPU |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| river | 33 | 17,688 | 0.06 to 0.07 | 0.05 | 0.34 | 0.15 times |
| river, all hands | 33 | 71,346 | 0.31 | 0.28 to 0.29 | 0.76 to 0.84 | 0.34 to 0.38 |
| river, many sizes | 393 | 210,648 | 0.71 | 0.62 | 0.43 to 0.44 | 1.4 |
| small turn, few hands | 1,551 | 136,488 | 0.47 to 0.48 | 0.46 to 0.48 | 0.45 to 0.46 | 1.0 to 1.1 |
| small turn | 1,551 | 848,397 | 1.5 to 1.7 | 1.4 to 1.5 | 0.64 | 2.3 |
| turn | 5,889 | 3,221,283 | 3.4 | 3.2 | 1.2 | 2.7 |
| flop, 150 chips | 291,234 | 167,750,784 | 133 to 138 | 127 to 128 | 25 | 5.1 |
| bench flop | 1,346,813 | 775,764,288 | 434 to 465 | 410 to 435 | 112 to 113 | 3.6 to 3.9 |

A solve on the GPU takes 0.02 s more to start on a turn, 0.2 s on the flop of
150 chips and 0.7 s on the bench flop, which holds 5.9 GB of GPU buffers beside
the CPU solver's copy. The CPU's rounds are those of the fastest build there
is; they were a third slower when the engine was written.

An M1 with 8 GPU cores has a quarter of these and a little more than half of
the processor, so it should still gain on turns and flops, but less. That has
not been measured. `SOLVER_GPU=0` is there for comparing.

Three players, PROVISIONAL: the same Mac on 2026-12-26 with other work on it
(load 14 to 44), so the CPU engine is given by the processor time a round takes,
all cores added up. Two pairs of runs, milliseconds a round, `metal_three_bench`.

| Spot | Nodes | Entries a round | CPU, 16-bit | CPU, f32 | Metal |
| --- | ---: | ---: | ---: | ---: | ---: |
| river | 187 | 0.06 M | 1.2 | 1.1 | 0.38 |
| `turn-tiny`: few hands, short stacks | 1,657 | 0.14 M | 17 | 15 | 0.79 |
| `turn-small`: few hands | 7,417 | 0.85 M | 43 to 52 | 39 to 42 | 1.3 |
| `turn-side`: side pots | 45,979 | 12.8 M | 450 | 430 to 440 | 11 to 12 |
| `turn` | 64,603 | 18.5 M | 510 to 690 | 460 to 660 | 13 to 14 |
| `turn-big`: two bet sizes | 269,698 | 79.6 M | 1,810 to 1,960 | 1,760 to 1,810 | 53 |
| `flop-small`: one suit, one bet size | 1,837,427 | 153 M | 3,390 to 3,490 | 3,400 to 3,500 | 98 |
| `flop`: rainbow, one bet size | 1,837,427 | 532 M | 11,000 to 11,100 | 10,700 to 10,800 | 330 |

So the GPU does what some 33 cores would do on a turn or a flop. The M1 Max has
10, which do not all run at full speed: a flop of 617 M entries once took ten
quiet threads 1.84 s a round, five times as long as it would take here.
A solve takes 0.1 s more to start on a turn, 0.8 s on the smaller flop and 1.8 s
on the bigger one. `tools/metal_bench.sh 4 3` is the run for a quiet Mac.

## Tests

```sh
cargo test --release -p solver --features metal --test metal -- --test-threads=1
cargo test --release -p solver --features metal --test metal_three -- --test-threads=1
cargo test --release -p solver --features metal --lib metal::three
cargo test --release -p server --features metal metal_tests -- --test-threads=1
```
