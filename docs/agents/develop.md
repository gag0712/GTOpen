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
- #612 (ROCm discovery in the Linux launcher and runtime) and #613 (turn
  net research notes) remain separate.

## Still separate

- `9cd3a102b`: upstream desktop release pipeline. The fork builds its own
  packages. Do not enable two release workflows for the same tag.
