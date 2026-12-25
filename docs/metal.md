# Solving on an Apple silicon GPU

`start.sh` builds it on an Apple silicon Mac:
`cargo build --release -p server --features metal`. `SOLVER_GPU=0` keeps every
solve on the CPU.

## What it covers

- Two-player postflop: Solve Postflop, reports, size comparisons, My Hands.
  Node locks, player models, rake, ICM, bounties, suit symmetry, DCFR and CFR+.
- The Preflop Lab, which has an engine and [a section](#the-preflop-lab) of its
  own.
- Not covered, and solved on the CPU: PCFR+, least-exploitable locks and "trust
  the read" below 100% after the flop, three players, shared solves, and
  trees that do not fit in memory (there is no small-number layout as for CUDA).
  My Hands' "GPU only" still asks for an NVIDIA card.
- The server picks the engine by the size of the tree, `WORTHWHILE` in
  `crates/solver/src/metal/mod.rs` (nodes times the hands of both ranges).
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

## Accuracy

`tests/metal.rs` runs both engines for the same rounds and uses the tolerances
of the CUDA tests. The regrets of the first round agree to one part in a
million. Later rounds part a little: a hand with nothing to choose between has
regrets of exactly zero in the CPU's 64-bit sums and up to 0.00003 chips in the
GPU's 32-bit ones. It does not cost rounds. Over 16 turns and flops, checked
every 10 rounds until 0.3% of the pot, the totals were 1530 rounds (CPU, f32),
1520 (CPU, 16-bit) and 1520 (Metal). That count was made with fast math on;
the kernels now have it off.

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

## The Preflop Lab

`crates/solver/src/metal/preflop/` plays the rounds of the CPU engine
(`preflop/mod.rs`): the same tree, the seats learning in turn, the same averages
and the same accuracy check. The server's side is
`crates/server/src/metal_preflop.rs`.

Covered is every game the page builds, with two to nine seats: side pots, antes,
straddles, splash pots, rake, blockers, the learned flop values, payouts and
bounties, "3 players · exact equity", and the older ways to value a flop that
saved games still name. So are frozen seats, player models, locks, HERO and
"trust the read" at any percentage.

The CPU solves, and the page says so before the solve:

- games too small to gain (`WORTHWHILE` in `size.rs`, nodes times pairs of
  seats);
- games that do not fit in the memory that is free. The GPU's buffers take about
  twice the game's tables, beside the CPU's own copy. There is no large-game
  mode as for CUDA.

An all-in for payouts with more than eight pots, and a game of more than about
25 million nodes, are refused when the solve starts.

How it works:

- `plan.rs` lays the game out once. A range is a block of 169 weights for each
  action, a value a block for each spot, and every seat has lists of the pots,
  endings and spots it takes part in. `kernels.metal` does the sums.
- A seat's pass prices its pots, carries the values up the tree, updates the
  seat's strategy and sends its new ranges down. Nobody else's ranges have moved
  then, so a round goes down the tree once in all.
- Pots of three and more players take most of the time. In each of the coupled
  deck's 1,024 samples the classes that tie share one integral, worked out by a
  Gauss rule with as many points as the number of opponents needs.
- With payouts a seat's value is linear in its chances of the pots. `prizes`
  works out what each pot is worth before the pots are priced.
- The leaf nets run on the CPU, every 50 rounds as always. Their corrections are
  all that goes to the GPU.
- A command buffer holds about 40 ms of an M1 Max. STOP is looked at between
  them.
- The CPU's solver gets the strategies about every second. Browse shows those,
  and the CPU goes on from them should the GPU fail.

Accuracy: `tests/preflop_metal.rs` lets both engines go on from the same
strategies. After one round regrets differ by 0.00001 bb at most. Later, hands
with nothing to choose between drift apart as they do between any two orders of
adding up; after 66 rounds gaps and values differ by 0.002 at most. The accuracy
check of the same strategies agrees to 0.0001.

## Tests

```sh
cargo test --release -p solver --features metal --test metal -- --test-threads=1
cargo test --release -p solver --features metal --test preflop_metal -- --test-threads=1
cargo test --release -p server --features metal metal_ -- --test-threads=1
```
