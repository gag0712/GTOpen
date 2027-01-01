# Solving on an Apple silicon GPU

`start.sh` builds it on an Apple silicon Mac:
`cargo build --release -p server --features metal`. `SOLVER_GPU=0` keeps every
solve on the CPU.

## What it covers

- Two-player postflop: Solve Postflop, SOLVE CLOSER and OTHER BET SIZES in
  Browse, reports, size comparisons, My Hands.
  Node locks, player models, rake, ICM, bounties, side games, the seven-deuce
  prize, suit symmetry, DCFR and CFR+.
- Three-player postflop: Solve Postflop, SOLVE CLOSER and OTHER BET SIZES in
  Browse, reports, My Hands. Unequal stacks and side pots, rake, ICM, bounties,
  side games, a menu per seat, node locks, a flop solved on after a lock, suit
  symmetry, DCFR and CFR+.
- The Preflop Lab, which has an engine and [a section](#the-preflop-lab) of its
  own.
- Not covered, and solved on the CPU: PCFR+, least-exploitable locks and "trust
  the read" below 100% after the flop, shared solves, and trees that do not fit
  in memory (there is no small-number layout as for CUDA). With three players
  also: ranges too wide for the memory next to the GPU's cores. On a turn all
  three may hold any two cards when they play for chips; for prizes 65% of all
  hands each still fit and 80% do not. The solve then says so and runs on the
  CPU.
  My Hands' "GPU only" still asks for an NVIDIA or AMD card.
- The server picks the engine by the size of the tree, `WORTHWHILE` in
  `crates/solver/src/metal/mod.rs` (nodes times the hands of both ranges) and in
  `metal/three/mod.rs` (entries a round walks). Most rivers stay on the CPU.
- Needs an M1 or newer and macOS 13. Tested on one machine: M1 Max, 64 GB.
  Upstream collects reports from other Macs in
  [issue 648](https://github.com/MatthewPDingle/GTOpen/issues/648).

## How it works

`crates/solver/src/metal/` reuses the CUDA engine's plan (`gpu/plan.rs`), so
both visit the same nodes. The kernels (`kernels.metal`) are compiled when the
program starts to use them; Xcode is not needed. They are compiled as Metal 3.0,
what macOS 13 understands, so that a newer function fails on every Mac and not
only on an older one. Arenas are 32-bit numbers in memory shared by CPU and GPU,
next to the CPU solver's own copy. A round is cut into command buffers of
bounded work, so that macOS neither stops them nor freezes the screen. The
server's side is `crates/server/src/metal.rs`.

The seven-deuce prize goes with the winner's cards. The kernels of folds and
showdowns add it (`SEVEN_DEUCE` in `kernels.metal`), as they have what each hand
beats already, and only a spot where somebody can win it is compiled with that.
`PrizeTables` says which 7-2s of the other player beat a hand on each river.

Whether a tree fits, in both copies, is asked before each solve: a flop with
6 GB of GPU buffers takes about 8 GB in all. The CPU's copy counts only as far as
it is not in memory yet, which macOS is asked page by page (`copy_to_come`): a
solve that starts anew after a lock has all of it there, and so has a new solver
that got the memory of the one before. macOS counts the memory of the GPU's
solver before it as used for up to a second and a half after it is gone, so
`for_solve` waits for that memory before it gives the solve to the CPU.
BUILD TREE says on the page whether the tree will fit (`plan` in the server's
`metal.rs`, `room_three_mb` for three players). Before it calls a tree too big it
waits in the same way. With two players it also lays the solve out to count what
it needs, since the quick estimate counts every suit and a flop in one suit
needs a quarter of it.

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
card with the hand is taken off. A round takes about 1.7 times as long as for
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

The seven-deuce prize is held to the CPU's in the same way, and on 24 random
rivers to a count of every pair of hands: the gap the GPU measures is at most
0.000003 chips off, in pots of 60.

Three players (`tests/metal_three.rs`): every leaf is within 0.0000004 of the
weight times the chips in play, and the first round of a solve within one part
in 100,000. After as many rounds both engines are as close to equilibrium: a
river after 300 rounds 0.037% of the pot on either, a turn with side pots and
rake after 200 rounds 0.029% (CPU) and 0.031%, a paired turn after 240 rounds
0.046 to 0.049% and 0.047%.

## Speed

M1 Max (8 fast and 2 slow cores, 32 GPU cores), macOS 27, `tools/metal_bench.sh 4`:
four pairs in alternating order, every CPU core, milliseconds a round, the least
and the most of the four. The GPU's are of 2026-12-26 with nothing else running,
the CPU's of 2026-12-28, after its rounds had become faster in 1.121.1 (another
program had the GPU that day).

| Spot | Nodes | Work | CPU, 16-bit | CPU, f32 | Metal | Metal against the faster CPU |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| river | 33 | 17,688 | 0.04 | 0.03 | 0.34 | 0.1 times |
| river, all hands | 33 | 71,346 | 0.15 | 0.13 | 0.76 to 0.84 | 0.2 |
| river, many sizes | 393 | 210,648 | 0.43 | 0.34 | 0.43 to 0.44 | 0.8 |
| small turn, few hands | 1,551 | 136,488 | 0.42 to 0.43 | 0.40 to 0.48 | 0.45 to 0.46 | 0.9 |
| small turn | 1,551 | 848,397 | 1.1 to 1.2 | 1.1 to 1.2 | 0.64 | 1.7 |
| turn | 5,889 | 3,221,283 | 2.5 | 2.3 | 1.2 | 1.9 |
| flop, 150 chips | 291,234 | 167,750,784 | 92 to 109 | 91 to 101 | 25 | 3.6 |
| bench flop | 1,346,813 | 775,764,288 | 326 to 340 | 311 to 346 | 112 to 113 | 2.8 |

A solve on the GPU takes 0.02 s more to start on a turn, 0.2 s on the flop of
150 chips and 0.7 s on the bench flop, which holds 5.9 GB of GPU buffers beside
the CPU solver's copy.

Upstream's 1.126.12 was measured on the same Mac on 2026-12-30, each run once the
processor was at least 92% idle: the GPU's rounds were 3 to 9% shorter from the
small turn up (bench flop 102 to 103 ms). After the same rounds the GPU was as
close to equilibrium as the CPU, or a little closer, in all eight spots.

An M1 with 8 GPU cores has a quarter of these and a little more than half of
the processor. Flops should still gain there, but less, and small turns with two
players hardly at all. That has not been measured. `SOLVER_GPU=0` is there for
comparing.

Three players, the same Mac, 2026-12-26 with nothing else running, three pairs in
alternating order, milliseconds a round and for an accuracy check. The app's
solves on the CPU are the 16-bit ones.

| Spot | Nodes | Entries a round | CPU, 16-bit | CPU, f32 | Metal | Metal against 16-bit | Check, CPU | Check, Metal |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| river | 187 | 0.06 M | 0.94 to 1.1 | 0.88 to 0.92 | 0.42 to 0.50 | 2.2 times | 2.1 | 1.2 |
| `turn-tiny`: few hands, short stacks | 1,657 | 0.14 M | 2.6 | 2.5 to 2.8 | 0.78 to 0.85 | 3.3 | 2.9 | 1.4 |
| `turn-small`: few hands | 7,417 | 0.85 M | 4.9 to 5.4 | 4.7 to 4.8 | 1.3 to 1.4 | 3.9 | 6.6 | 1.9 |
| `turn-side`: side pots | 45,979 | 12.8 M | 53 to 61 | 52 | 11 | 4.7 | 105 | 12 |
| `turn` | 64,603 | 18.5 M | 61 to 64 | 60 to 72 | 13 | 4.8 | 137 to 240 | 13 |
| `turn-big`: two bet sizes | 269,698 | 79.6 M | 207 to 215 | 199 to 208 | 51 | 4.1 | 600 | 46 |
| `flop-small`: one suit, one bet size | 1,837,427 | 153 M | 370 to 460 | 380 to 440 | 97 | 3.8 | 1,030 | 88 |
| `flop`: rainbow, one bet size | 1,837,427 | 532 M | 1,130 to 1,230 | 1,170 to 1,220 | 323 | 3.5 | 3,500 | 296 |
| `turn-prizes`: `turn-side` for tournament prizes | 45,979 | 12.8 M | 70 to 96 | 69 to 89 | 19 | 3.7 | 139 | 19 |
| `flop-prizes`: `flop-small` for tournament prizes | 1,837,427 | 153 M | 523 to 527 | 505 to 513 | 175 to 183 | 3.0 | 1,480 | 165 |

A solve takes 0.05 s more to start on a turn, 0.6 s on the smaller flop and
1.2 s on the bigger one. `tools/metal_bench.sh 3 3` measures it again.

## The Preflop Lab

`crates/solver/src/metal/preflop/` plays the rounds of the CPU engine
(`preflop/mod.rs`): the same tree, the seats learning in turn, the same averages
and the same accuracy check. The server's side is
`crates/server/src/metal_preflop.rs`.

Covered is every game the page builds, with two to nine seats: side pots, antes,
straddles, splash pots, rake, blockers and folded cards, the learned flop values,
payouts and bounties, side games, and the older ways to value a flop or a pot of
three that saved games still name. So are frozen seats, player models, locks,
HERO and "trust the read" at any percentage. Seven-deuce has a kernel of its own
(`seven_deuce.metal`), which adds the prize to the chips at each ending.

The CPU solves, and the page says so before the solve:

- games too small to gain (`WORTHWHILE` in `size.rs`, nodes times pairs of
  seats: 1,000). At 600 to 780 the CPU is ahead by a tenth to a quarter, at
  1,320 the GPU by half, and all of them take about 1 ms a round;
- games that do not fit in the memory that is free. The GPU's buffers take about
  twice the game's tables, three times with payouts, beside the CPU's own copy.
  There is no large-game mode as for CUDA;
- games with more than 32 choices at a decision (`MOST_CHOICES` in `plan.rs`).

An all-in for payouts with more than eight pots, and a game of more than about
25 million nodes, are refused when the solve starts.

How it works:

- `plan.rs` lays the game out once. A range is a block of 169 weights for each
  action, a value a block for each spot, and every seat has lists of the pots,
  endings and spots it takes part in. `kernels.metal` does the sums.
- A seat's pass prices its pots, carries the values up the tree, updates the
  seat's strategy and sends its new ranges down. Nobody else's ranges have moved
  then, so a round goes down the tree once in all.
- A pot of three is priced with all three hands dealt from one deck, by the short
  form of the exact table (`preflop/three_way.rs`): a range becomes 48 numbers,
  those of both opponents 48 of the seat's, and these every class's part of the
  pot. `exact` does it, 16 pots at a time, because the GPU multiplies fastest in
  squares of 8 x 8 numbers. Where a pair is much of the opponents' ranges,
  `put_right` takes the deals with it from the exact table
  (`preflop/three_way/blocked.rs`). A round and a check do the same.
- Pots of four and more players, and pots of three in games saved with the older
  way to price them, take most of the time. In each of the coupled
  deck's 1,024 samples the classes that tie share one integral, worked out by a
  Gauss rule with as many points as the number of opponents needs. A round reads
  64 of the samples until the solve is nearly done, a check all of them
  (`preflop/sample_share.rs`; the CPU engine reads the very same ones after
  `learn_on`, by which the tests compare the two).
- How well the cards of the other seats go together, those that folded too
  (`folded_cards`), is one number for each ending of a seat, the same for all its
  hands. `fits` works it out before the pots are priced, and for each decision
  where the seat can fold. `chance` multiplies by it wherever a kernel asks how
  likely the others get here.
- With payouts a seat's value is linear in its chances of the pots. `prizes`
  works out what each pot is worth before the pots are priced. Where it changes
  nothing for a seat which of the others win, that is done once for the whole
  solve; for the rest `matchups` weighs the ranges asked for against each other
  every round. What a split pot of two all-in players is worth beyond that comes
  on top: `split` adds it for the two, `prizes` for those who folded. How often
  the two split is worked out with the other matchups, for the ranges of such
  all-ins only (`tie_rows`).
- A side game other than seven-deuce goes the same way: a pot is worth its chips
  net of rake and the side game's money. The nets' corrections are shares of the
  pot before rake, so for them `gross` puts the rake back (1 with payouts, which
  have none).
- The leaf nets run on the GPU as well (`nets.rs`, `nets.metal`), every 5 rounds
  (`REFRESH_EVERY`) and at a check. Everybody's ranges go down the tree under the
  average strategies, the flops go through a net 256 at a time, and the CPU's
  solver gets what it says of each. It keeps that as it keeps what its own nets
  say (`preflop/leaf_model.rs`, `leaf3.rs`): when they are due, what a check is
  priced with and what a finished solve is left with is decided there, for both
  engines. So the prices are right for whoever browses during a solve, after
  STOP, in a save, and for the CPU should the GPU fail.
- The CPU asks the nets itself with "trust the read" below 100%, where they hear
  about the player that was read and the GPU has the ranges of the mixture, with
  the settings of the research examples, and where a game only fits without them
  (they take 15 to 21 MB). That takes as long as some of the GPU's rounds, so it
  is every 25 then (`REFRESH_EVERY_APART`).
- A command buffer holds about 40 ms of an M1 Max. STOP is looked at between
  them.
- The CPU's solver gets the strategies about every second. Browse shows those,
  and the CPU goes on from them should the GPU fail.

Accuracy: `tests/preflop_metal.rs` lets both engines go on from the same
strategies. After one round regrets differ by 0.00001 bb at most. Later, hands
with nothing to choose between drift apart as they do between any two orders of
adding up; after 66 rounds gaps and values differ by 0.002 at most. The accuracy
check of the same strategies agrees to 0.0001. After 400 rounds of a cash game
with four players the gaps added up to 0.062 bb on the CPU and 0.045 on the GPU,
and to 0.056 on the CPU when only the first round was played on the GPU.
What the leaf nets say of a flop is within 0.00002 of the pot of what they say on
the CPU (`metal/preflop/nets_tests.rs`, and the random games). The three-player
net is told in thousandths how often a hand is played. Now and then such a number
falls on the other side of a step: in a game with 2,226 flops of three players
one correction was 0.00012 apart.

Speed: whole solves in the app to a gap of 0.005 bb, version 1.122.0 on an M1
Max, 2026-12-28, macOS 27, the least and the most of three in alternating order.
The processor had nothing else to do. Another program used the GPU for most of
that time, so with the GPU to itself the third column should be lower.

| Game | Nodes | CPU (`SOLVER_GPU=0`) | Metal | Metal against the CPU |
| --- | ---: | ---: | ---: | ---: |
| 4 players, 40 bb | 1,018 | 0.6 to 0.7 s, 300 rounds | 0.7 to 0.9 s, 300 rounds | 0.9 times |
| 6 players, 100 bb, no limps | 20,735 | 16.8 to 18.2 s, 800 | 7.3 to 8.2 s, 800 | 2.3 |
| the same with stacks of 40 to 150 bb | 22,902 | 41.3 to 44.0 s, 700 | 8.1 to 10.3 s, 650 | 5.1 |
| 8 players, 25 bb, no limps | 30,833 | 6.6 to 6.9 s, 200 | 3.6 to 4.0 s, 200 | 1.8 |
| the same on a bubble (payouts) | 30,833 | 21.2 to 21.4 s, 400 | 10.5 to 13.0 s, 450 | 2.0 |

Up to 1.121.1 the GPU was four to six times as fast. Since then the processor
reads few samples for pots that hardly come up (`preflop/sample_share.rs`), the
GPU as many for each.

The exact table costs the GPU 0.06 µs a pot of three, in a list of 500 about
twice that, against 2 µs for the coupled deck on all its samples. What that is in
whole games: the same M1 Max, 2026-12-28, with other programs on its processor
and its GPU, so only the two numbers of a pair compare. Milliseconds, pots of
three by the deck and by the table, the least of nine turns each in alternating
order.

| Game | Nodes | Round on 64 samples | Round on all 1,024 | Accuracy check |
| --- | ---: | ---: | ---: | ---: |
| 4 players, 40 bb | 1,018 | 1.2 and 1.1 | 3.3 and 2.1 | 3.1 and 2.2 |
| 4 players, 100 bb | 3,242 | 1.8 and 1.6 | 8.5 and 3.4 | 7.8 and 4.2 |
| 6 players, 20 bb, payouts | 12,832 | 6.3 and 6.0 | 34 and 16 | 63 and 36 |
| 6 players, 100 bb, no limps | 20,735 | 9.3 and 9.0 | 73 and 49 | 77 and 51 |

The GPU's buffers took 2 MB for a heads-up game, 11 for 4 players at 100 bb
(3,242 nodes), 48 for 6 at 20 bb with payouts (12,832), 273 for 6 at 100 bb with
limps and two sizes to open (97,588) and 1,113 for 8 at 150 bb (405,831). To
measure rounds again, with `--deck` for pots of three by the coupled deck:

```sh
cargo run --release -p solver --features metal --example preflop_metal_bench -- 2 4 6icm 6 8 --pairs 4 --samples 1024
```

What it brings that the GPU runs the leaf nets: the same M1 Max, 2026-12-27, with
other programs on most of its cores. Milliseconds of a round on 64 samples and of
a refresh with all that comes with it, the least of five runs, then whole solves
in the app to 0.005 bb, the least and the most of three to six.

| Game | Round | Refresh by the CPU | by the GPU | Solve, the CPU's nets every 25 rounds | the GPU's every 5 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4 players, 40 bb | 0.9 | 7 | 1.6 | 1.1 to 1.9 s, 700 rounds | 0.5 to 0.6 s, 350 rounds |
| 6 players, 100 bb, no limps | 6.6 | 31 | 4.8 | 12.1 to 13.3 s, 1,150 | 9.7 to 9.9 s, 1,000 |
| 8 players, 25 bb, no limps | 12.8 | 21 | 2.9 | 8.3 to 8.4 s, 400 | 4.8 to 4.9 s, 250 |
| the same on a bubble (payouts) | 15.9 | 43 | 6.8 | 10.5 to 11.0 s, 450 | 9.4 to 9.5 s, 400 |
| 6 players, 100 bb, limps and two sizes to open | 33 | 165 | 26 | 45 to 48 s, 1,050 | 35 to 36 s, 750 |

A round by itself takes as long as before. When you compare two engines, let the
GPU rest as long before each, as the bench does: for some seconds after a rest it
is up to half as fast again.

macOS compiles the kernels when a Mac sees them for the first time, in 0.7 s, or
0.85 with the nets and 0.95 with the payout net too. After that it has them in 3 ms.

## Tests

```sh
cargo test --release -p solver --features metal --test metal -- --test-threads=1
cargo test --release -p solver --features metal --test metal_three -- --test-threads=1
cargo test --release -p solver --features metal --lib metal::three
cargo test --release -p solver --features metal --test preflop_metal -- --test-threads=1
cargo test --release -p solver --features metal --lib metal::preflop
cargo test --release -p server --features metal --bin gto-server -- --test-threads=1 metal_ gpu_tests branch_gpu
```

And [random games](agents/solving.md#random-games-for-the-graphics-cards), which
all three engines have to play as the CPU does.
