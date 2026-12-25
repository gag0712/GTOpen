# Postflop solving on an Apple silicon GPU

Experimental, and only in builds made with it:
`cargo build --release -p server --features metal`. `start.sh` builds for the
CPU until the speed below has been measured on a quiet Mac.

## What it covers

- Two-player postflop: Solve Postflop, reports, size comparisons, My Hands and
  the hidden solve of WHY.
  Node locks, player models, rake, ICM, bounties, side games, suit symmetry,
  DCFR and CFR+.
- Not covered, and solved on the CPU: the seven-deuce prize where somebody can
  win it, PCFR+, least-exploitable locks, "trust the read" below 100%, the
  Preflop Lab, three and four players, SIZES in My Hands, shared solves, and
  trees that do not fit in memory (there is no small-number layout as for CUDA).
  My Hands' "GPU only" still asks for an NVIDIA card.
- The server picks the engine by the size of the tree, `WORTHWHILE` in
  `crates/solver/src/metal/mod.rs` (nodes times the hands of both ranges).
  `SOLVER_GPU=0` keeps everything on the CPU.
- Needs an M1 or newer and macOS 13. Tested on one machine: M1 Max, 64 GB.

## How it works

`crates/solver/src/metal/` reuses the CUDA engine's plan (`gpu/plan.rs`), so
both visit the same nodes. The kernels (`kernels.metal`) are compiled when the
program starts to use them; Xcode is not needed. They are compiled as Metal 3.0,
what macOS 13 understands, so that a newer function fails on every Mac and not
only on an older one. Arenas are 32-bit numbers in memory shared by CPU and GPU,
next to the CPU solver's own copy. A round is cut into command buffers of
bounded work, so that macOS neither stops them nor freezes the screen. The
server's side is `crates/server/src/metal.rs`.
Whether a tree fits is asked before each solve. macOS counts the memory of the
solver before it as used for up to a second and a half after it is gone, so
`for_solve` waits for that memory before it gives the solve to the CPU.

## Accuracy

`tests/metal.rs` runs both engines for the same rounds and uses the tolerances
of the CUDA tests. The regrets of the first round agree to one part in a
million. Later rounds part a little: a hand with nothing to choose between has
regrets of exactly zero in the CPU's 64-bit sums and up to 0.00003 chips in the
GPU's 32-bit ones. It does not cost rounds. Over 16 turns and flops, checked
every 10 rounds until 0.3% of the pot, the totals were 1530 rounds (CPU, f32),
1520 (CPU, 16-bit) and 1520 (Metal). That count is of 2026-12-25, before the
schedule of 1.86.1, which both engines follow, and with fast math on; the
kernels now have it off.

## Speed (provisional)

M1 Max, 2026-12-25, on a Mac busy with other work (load 30 to 47), 3 CPU
threads, two pairs in alternating order. Times on the clock mean nothing for
the CPU there. "CPU at best" is the processor time a round took divided by 10,
as if ten cores shared the work perfectly; no real run is that good, but part
of that processor time may have been spent on the slower cores. The CPU's rounds
are those before 1.73.11 and 1.83.2, which made them about a tenth and about a
fifth faster.

| Spot | Nodes | Work | CPU at best, 16-bit | CPU at best, f32 | Metal |
| --- | ---: | ---: | ---: | ---: | ---: |
| river | 33 | 17,688 | 0.012 ms | 0.011 ms | 0.30 to 0.36 ms |
| river, all hands | 33 | 71,346 | 0.058 to 0.059 | 0.053 to 0.054 | 0.74 to 0.76 |
| river, many sizes | 393 | 210,648 | 0.136 | 0.115 to 0.117 | 0.38 |
| small turn, few hands | 1,551 | 136,488 | 0.15 to 0.16 | 0.14 | 0.41 to 0.43 |
| small turn | 1,551 | 848,397 | 0.82 to 1.02 | 0.82 to 0.85 | 0.56 |
| turn | 5,889 | 3,221,283 | 2.8 to 2.9 | 2.6 | 1.1 to 1.2 |
| flop, 150 chips | 291,234 | 167,750,784 | 135 to 136 | 125 to 126 | 25 to 33 |
| bench flop | 1,346,813 | 775,764,288 | not measured | not measured | 127 to 142 |

The bench flop holds 5.9 GB of GPU buffers, beside the CPU solver's copy.

To settle it, on a quiet Mac:

```sh
tools/metal_bench.sh 4 | tee metal-bench.log
```

Metal should win `turn`, `flop-small` and `bench` in every pair before
`start.sh` builds it. `turn-mid` and `river-big` lie on either side of the
threshold and say whether it should move.

## Tests

```sh
cargo test --release -p solver --features metal --test metal -- --test-threads=1
cargo test --release -p server --features metal -- metal_tests card_lock_tests --test-threads=1
```
