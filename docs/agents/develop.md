# The first integration on develop

The parents are `a515c4ea3` (upstream master, 1.121.1) and `be0af6930`
(fork main, 1.134.4). Both histories implement much of the same work since
`2ad413310`. The version numbers and server levels on the two lines were
assigned independently. Server level 79 is the first shared target here.

Keep the fork's Rust 2024 workspace, launcher, packaging, save readers,
Metal backends, exact three-way preflop table and web API together. The fork
uses `assets::shipped`, `preflop/lock.rs`, `preflop/reply.rs`, `resize.rs`
and `web/js/time_left.js` where upstream uses different modules. Its Solve
Closer interface and the upstream Subgame API are different. In particular,
clients cannot assume that `/api/subgame/*` is available.

Upstream changes integrated into that workspace include the compact nets,
player data and separate fold-to-4-bet policy, hand runouts, convergence
chart, UPI, the practice fallback for rare actions, handling partial GPU
copies, the website and page tests. The fork's loader distinguishes old
small and full saves using both the magic and the header. UPI must follow
the same rule. Test both `preflop_price` and `preflop_fold_to_4bet`: only a
profile without prices has the same answer to every raise.

## Upstream work still separate

Git already considers the upstream parent merged. To port these features,
compare the indicated commits against their first parents; merging the same
tip again will not bring them back.

- `acc6421e4`: Practice on a fresh flop each hand. Coordinate its background
  worker with the fork's session replacement, memory budget and solve names.
- `e36e92f41`: three-player player models. The fork has three-player locks;
  its saved games and Metal path need to support the model before exposing it.
- `67d275fd0`: omitting forced-check rows. The fork still allocates them.
  Its arena readers, GPU paging and saved tree layout must change together.
  Do not assume a new upstream save with these rows omitted will open here.
- `3e79f544b` and `646544108`: in-place subtree refinement, undo and a
  pre-solve accuracy estimate. Preserve the fork's size comparisons and locks.
- `e9b1bcefb`: upstream GPU side-pot path. The fork uses its own preflop
  kernels. Verify equivalence on hardware before combining them.
- `9cd3a102b`: upstream desktop release pipeline. The fork builds its own
  packages. Do not enable two release workflows for the same tag.
