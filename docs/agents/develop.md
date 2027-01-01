# The first integration on develop

The parents are `a515c4ea3` (upstream master, 1.121.1) and `be0af6930`
(fork main, 1.134.4). Both histories implement much of the same work since
`2ad413310`. The version numbers and server levels on the two lines were
assigned independently. Server level 79 is the first shared target here.

Keep the fork's Rust 2024 workspace, launcher, packaging, save readers,
Metal backends, exact three-way preflop table and web API together. The fork
uses `assets::shipped`, `preflop/lock.rs`, `preflop/reply.rs`, `resize.rs`
and `web/js/time_left.js` where upstream uses different modules. Its Solve
Closer interface and the upstream Subgame API are different. Server level 80 adds `/api/subgame/*`, three-player models and fresh-flop Practice.

Upstream changes integrated into that workspace include the compact nets,
player data and separate fold-to-4-bet policy, hand runouts, convergence
chart, UPI, the practice fallback for rare actions, handling partial GPU
copies, the website and page tests. The fork's loader distinguishes old
small and full saves using both the magic and the header. UPI must follow
the same rule. Test both `preflop_price` and `preflop_fold_to_4bet`: only a
profile without prices has the same answer to every raise.

## Ports following the merge

- `67d275fd0`: fresh heads-up solves omit forced-action rows. Old files keep
  their original tree and layout, including when saved again.
- `3e79f544b` and `646544108`: in-place subtree refinement, accuracy preview
  and undo. Keep the size comparison controls and lock history alongside it.
- `e9b1bcefb`: the packed side-pot kernels require complete sample batches,
  at most nine seats and no exact three-way table. The ordinary reader handles
  the other cases. Measure GPU performance on the target hardware.
- `e36e92f41`: three-player models use the fork's lock journal. Small saves
  with models (`GTOMWK`) pack them separately; manual locks remain exact.
- `acc6421e4`: Practice uses the fork's solve names and Lab game identifier.
  A new round can solve its next flop while the current hand is in play.
  User solves take priority. Replacing Browse drops the round unless the
  player is opening one of its flops.

## 1.137.0 (upstream reviewed through `39c0233bd`)

- #590 and #596: switch host arenas to F32 at solve time where memory
  permits, including Metal readback. Old compressed solves cannot recover
  shares already rounded to zero. Rebuild before reapplying a model.
- #594: three-player UPI uses `MwRules`, the fork's bounded save reader
  and its lock journal. Test `upi` and `upi_multiway` together.
- #589, #604, #606, #608 and #609: two-player card kernels, WHY, hand
  ranking and warm starts, four-player evaluation and small save packing.
  Use the fork's ICM integrator for off-table groups.
- The three-player GPU download still replaces the session only after a
  successful copy. Budget both copies; this differs from upstream #585.

## 1.138.0 (upstream reviewed through `8e094affd`, 1.127.0)

- #612 and #626: ROCm discovery. `sdk_folders` and `start.sh` look in the same
  places.
- #624: single bets of a script (`tree/lines.rs`). A tree with such lines keeps
  upstream's fixed limit of a millionth of a chip (`TreeBuilder::eps`), so saves
  of both programs build the same tree. Their magic lines are upstream's too.
- #625: EXPLOIT with three players in one walk.
- #619: `Solver::values` for Browse. It reads strategies through
  `strategy_from`, so decisions without rows of their own are covered.
- #614 needs no port: the fork never goes back to 16 bits for a second try.
  Its test, a solve in two goes against one in one go, is kept.
- #613 and #621 (turn net research notes) are taken over as they are.

## 1.139.0 (upstream reviewed through `37d9cfcdc`, 1.132.3)

All 22 merges since 1.127.0, each in a commit of its own that says what differs
here. Older ones that the fork had as history only came along where those build
on them. Server level 87.

- #647: the walk over several cores for two players. Rivers keep `river.rs`, which
  is faster than upstream's walk node by node, so its table of bounds for
  showdowns (`sweeps`, `price_showdown`) stays out.
- #658: `gpu/plan.rs` is upstream's builder with the fork's rows that stay in the
  computer's memory put into it. `gpu_plan_parity.rs` only counts what a pot pays in
  prizes: the fork integrates prizes its own way. #588 and #610 for two players:
  `kernels_q.cu` whole.
- #664 with #577, #588 and #603: `multiway/ends.cu`, one text for NVIDIA and AMD. The
  fork's `hip/three.cu` is gone. Its locks, side games, prizes and branches after a
  fold go through the new kernels. A lock still restarts on the processor. On the
  RX 9070 XT a turn with prizes takes 2.1 ms a round instead of 6.5, a river with any
  two cards 1.6 instead of 6.9, a small river 0.5 as before (`hip-check`; beside a
  game every one of them takes 2 to 3 ms longer).
- #650, #644 and #581: three players on the processor. A stop before any decision has
  learned from a round keeps the accuracy measured before it (`MwSolver::part_learned`).
- #642, #646 and #652: four players. The card for them is this fork's for AMD too
  (`hip/check/four.rs`, `worth_upload_amd`). A stop from before a round leaves every
  decision alone here (`fade` asks as well). In #646 one could be learned.
- #655 with #586: folded cards (`GTOPREFLOPJ`, as upstream). On a card a seat that
  has folded takes the factor from where it folded, as on the processor and on a Mac
  (`removal::fit_nodes`). Upstream takes it from the terminals behind.
- #659: only `Arena::part`. Pots priced eight at a time (`pots.rs`) gain nothing here,
  because the fork reads few sample deals for most pots.
- #633 and #641 with #584: the Lab on a card. Each part of a big game has its own list
  of the ranges that prizes hang on (`icm::Rows`), and pots of three go by the exact
  table there too. On AMD the packed readers take one sample at a time since #641, two
  before. That may be why the accuracy check of a six-handed game takes 8% longer there
  (RX 9070 XT, 241 ms against 222). Two was not timed again.
- #630 with #561 and #582: limps and cold calls by seat (`GTOPREFLOPI`,
  `GTOPREFLOPH`), with upstream's names and formats. #629, #632, #643 and #622: the
  Lab's page. The fork keeps its line that says who acts, and its lock box.
- #631 and #645 with #460: the reports' files. #592, #595 and #593: WHY in Browse.
- #576: an accuracy that cannot be is a failure of the card (`left_to_gain_by_card`).
  #579: the zero of the EV view in a seven-deuce game.
- #649, #657 and #663: notes on the Mac and the turn net, and the skill for AI agents.

## 1.139.1

- #676, this fork's own pull request, taken in before upstream has it: `metal::plan`
  and `plan_in` in place of `plan_mb`, and `MetalSolver::need`. Here `room_three_mb`
  waits for the memory of a solver that has just gone too, which upstream has no use
  for. The page differs: the top bar says "starting GPU…" until an engine has the
  solve (`startsGpu`, by the status field `cpu`), upstream's `gpuStarting` leaves the
  engine out there.

## Still separate

- `9cd3a102b`: upstream desktop release pipeline. The fork builds its own
  packages. Do not enable two release workflows for the same tag.
- #620 (upstream 1.126.13): what a thread keeps of the ranges it has just priced
  in a tournament game, and the shorter terminal programs of `gpu/icm.cu`. Same
  answers, less time there. The fork prices prizes with `icm::Race`, keeps a
  range's sums in `preflop/reach.rs` and takes fewer samples for small pots, so
  most of it has no place to go. Measure on a card before porting the rest.
- PR 539 and #583: OTHER BET SIZES with a model or the trust dial on. The fork has
  its own SOLVE CLOSER, and models are plain locks there: a rewrite.
- #585: room for one copy of a big three-player card solve. The fork keeps the old
  solve until the new one is complete, so it needs room for two and takes 16-bit
  numbers or the processor sooner.
- #587 (writing down a report's flops) and #607 (the first card solve of a flop):
  speed only, a day's work each.
- #596: going back to 16 bits when the card has less room later. The fork goes on a
  part at a time or on the processor.
