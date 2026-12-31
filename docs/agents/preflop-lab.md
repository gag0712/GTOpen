# Preflop Lab

The game settings, the HTTP API, the ready-made charts and how to run a study. Part of the notes for agents; the rules for every change are in [AGENTS.md](../../AGENTS.md).

## Game settings and HTTP API

All POST bodies/responses are JSON. Request bodies reject unknown keys with
a 422 (a misspelled field used to be silently defaulted into a different
game). Config shape (see `PreflopConfig` in
`crates/solver/src/preflop/mod.rs`):

```json
{"positions":["UTG","HJ","CO","BTN","SB","BB"],"stack":100.0,
 "posts":[0,0,0,0,0.5,1.0],"ante":0.0,"limp":true,
 "open_raises":[2.5],"raise_mults":[3.0],"max_raises":4,"add_allin":false,
 "rake_pct":5.0,"rake_cap":10.0,"no_flop_no_drop":true,
 "realization":"calibrated","call_only_seats":[],
 "open_raises_by_seat":null,"raise_mults_by_seat":null}
```

- The Preflop Lab form takes every amount in bb, the blinds too (small blind
  0.4 and big blind 1 for $2/$5). Saved scenarios from before 2026-11-16 hold
  the stakes in `smallBlind` / `bigBlind` (2 and 5); only their ratio is used,
  so both convert to the same `posts`. API config remains normalized. Old saves retain their
  original posts. Call action `to` remains the total, while UI labels show
  the incremental call/completion, excluding antes. Every UI size is in bb:
  a raise shows its total ("3-bet 11 bb") with the multiple of the raise
  it faces as a note in brackets ("2.75x", or "3x + callers" when
  `caller_extra` added the callers' money); `web/js/preflop_actions.js`,
  `node tools/test_preflop_actions.mjs`.
- Built-in scenarios for poker sites (`web/js/preflop_sites.js`,
  `node tools/test_preflop_sites.mjs`): one scenario per stake for CoinPoker,
  GGPoker, PokerStars, WPT Global, iPoker and Winamax, made from one row per
  stake (`SITES`: blinds, rake percent, and the cap in the site's money as
  its own rake page lists it for five or more players; the scenario's cap is
  that in bb). The comment over each site says where its numbers come from
  and what is a choice of ours (the raise sizes everywhere; WPT Global's 100
  bb and no limps). A scenario with a `site` is listed under that site's name in the
  Scenario box (`renderScenarios`), the others under "built-in". Sites change
  their rake: when one does, change its rows and say so in the change log.
  A table's own rules (an ante, a forced straddle) are best read off a
  screenshot of the lobby or table, not an old hand history.
- Rake type (the form's "Rake type", `web/js/preflop_rake.js`,
  `node tools/test_preflop_rake.mjs`): No Flop, No Drop is the default
  (`no_flop_no_drop: true`); Full is `no_flop_no_drop: false` and rakes every
  pot; GG Network is `no_flop_no_drop: true` plus `rake_threebet: true`, which
  rakes a preflop fold-out once the line had a 3-bet or more (`PNode.raises
  >= 2`, open = raise 1), on the matched pot only. Any raise counts, including
  an all-in too small to reopen the betting. Postflop pots are raked the same
  way under all three. GG games save as `GTOPREFLOPB` (preflop v11, a superset
  of the splash v10), which older binaries refuse; the page asks for a restart
  before building one (`unsupportedPreflopFeatures` in `web/js/version.js`:
  GG Network rake alone needs server level 21, the new raise sizes and a big
  blind ante need 8, a splash pot 12, a side game 66 and seven-deuce 69, limps
  and cold calls by seat the level they came with), never sends `rake_threebet` with
  `no_flop_no_drop: false`, and with rake 0 (including ICM's forced zero)
  sends the plain No Flop, No Drop game, which needs neither the restart nor
  the `GTOPREFLOPB` format.
- Seat names come from the page (`positionsFor` in `web/js/seat_names.js`,
  `node tools/test_seat_names.mjs`); the engine treats them as plain labels.
  The seat before HJ is `LJ` (UTG when it is the first seat). Up to 1.14.3 it
  was `MP` at 7 and 8 players, and older saves, sessions and scenarios still
  say so: the page reads them as LJ on arrival (`readSeatView`,
  `readSeatGame`, `readSeatScenario`, hooked in `web/js/api.js`), nothing on
  disk changes. Nine players keep MP (the seat before LJ). The straddling
  seat shows as "UTG (str)" in the Preflop Lab's results and in Browse's
  preflop boxes (`straddleLabel`); that is display only, because the page
  tells seats apart by name.
- `max_raises` counts ALL raises (open=1 … 5-bet=4). Re-raise TO = to_call ×
  mult, min-raise clamped; sizes ≥ `allin_threshold` of the stack become
  jams (API default 0.85). The form sets it with "Jam if a raise commits
  over [30] % of stack": 30 for new games and the built-in scenarios, sent a
  hair above (0.300000001) so a raise to exactly 30% stays a raise; empty
  sends 1 (off); a scenario saved before the box existed keeps 85
  (`web/js/preflop_jam.js`, `node tools/test_preflop_jam.mjs`).
- The last raise `max_raises` allows can never be re-raised, the all-in
  included, so it always sees a flop when called and a solve raises hands it
  would otherwise call with. To study a raise, allow one more than it; with
  the jam rule that extra raise is usually just an all-in. See "The raise
  cap" in `docs/technical_reference.md`.
- Per-seat overrides: `open_raises_by_seat`/`raise_mults_by_seat` (len-6 lists
  of lists; empty inner list = use global). Lets one seat explore a size menu
  while others stay pinned. `call_only_seats` bans raising for listed seats.
- Limps: `limp` allows them, and `no_limp_seats` (the form's Limps line) takes
  them from the listed seats, which then raise or fold with no raise in. A
  stack no bigger than the blind keeps its all-in call. The page offers only
  seats that owe something, sends `limp: false` when all of those are off, and
  finds the small blind by its seat name (heads-up it is the button). Saves as
  `GTOPREFLOPI` (v18), never offered to the pool. See "Limps by seat" in
  `docs/technical_reference.md`; tests in
  `crates/solver/src/preflop/limp_tests.rs` and
  `node tools/test_preflop_limps.mjs`. Limps and cold calls share one control
  (`web/js/preflop_seat_list.js`): a tick box for everyone or nobody and every
  seat in view, a dash where a seat has no such choice. The original's owner
  picked it on 2026-12-30 over two drop-down lists. Keep the two alike. "Only
  the small blind" and "only the big blind" are kept as such (`sb`, `bb`), so
  they still hold when the number of players changes.
- Cold calls: `no_cold_call_seats` (the form's Cold calls line) takes the call
  from the listed seats where they face a raise before they have acted, the
  blinds included. The rule is one line at the end of `legal_actions_of`
  (`cold_call_barred`), which the builder and the size estimate share. A seat
  keeps the call against an all-in, or without a raise of its own to make: do
  not drop that, or aces fold to a shove. The page never offers it to the first
  seat to act. Saves as `GTOPREFLOPH` (v17), never offered to the pool. See
  "Cold calls by seat" in `docs/technical_reference.md`; tests in
  `crates/solver/src/preflop/cold_call_tests.rs` and
  `node tools/test_preflop_cold_calls.mjs`.
- A program from before these two ignores them and builds the game with every
  call in it, without a word: the page has to ask for a newer one first
  (`usedBy` in `web/js/preflop_lab.js`, `unsupportedPreflopFeatures`). The list
  of scenarios knows them too (`sameLimps`, `sameColdCalls`,
  `node tools/test_lab_scenarios.mjs`).
- `realization`: new UI scenarios use "leafnet" with `leaf_net: "v4"`
  ("learned flop values", on by default since 2026-11): the balanced model
  plus a net's correction at heads-up flop leaves, trained on exact flop
  solves. Since 1.56.0 a new game (one with tournament payouts since 1.106.0,
  server level 60) also names
  `leaf_net_3p: "v1"`, the three-player leaf net (`preflop/leaf3.rs`,
  `tools/leafnet3`), which corrects the check-down value of flops three
  players see; such a game saves as `GTOPREFLOPC` (v12). The page sends it
  only to a server of level 29 or more (`createLeafNet` in
  `web/js/preflop_leafnet.js`, `node tools/test_preflop_leafnet.mjs`), and a
  loaded game keeps what it names, so older saves stay check-down games.
  Four or more players on a flop are still a check-down. Since 1.70.0 a new
  game WITH tournament payouts names `leaf_net_icm: "v1"`, the payout net
  (`preflop/leaf_icm.rs`, `gpu/leaf_icm.cu`, trained by
  `tools/leafnet/money.py`), which corrects two-player flops for what prizes
  and bounties change and is exactly zero for chips; such a game saves as
  `GTOPREFLOPE` (v14) and needs a server of level 38.
  Through the API a game can also use "balanced"
  (relative class priors, pot-conserving HU shares, explicit configured
  rake, charged once on the pot at the flop). Neither is a newly trained
  rake-free model. "calibrated" retains embedded training rake;
  "static" (the API omission default) and "raw" retain legacy behavior.
  See `docs/preflop_balanced_model.md`. Optional `fourbet_mults` and
  `fourbet_mults_by_seat` split later raises from the 3-bet menu; omission
  retains the original all-round multiplier inheritance. These features
  save as v4, which older binaries refuse.
- Three engines run these nets: the CPU's (`leaf_model.rs`, `leaf3.rs`,
  `leaf_icm.rs`), the card's (`gpu/leafnet.cu`, `net.cu`, `leaf3.cu`,
  `leaf_icm.cu`) and the Mac's (`metal/preflop/nets.metal`). Change what a net
  is told, or what is made of its answer, in all three together. The tests are
  `leaf_tests` and `leaf3_tests` for a card, `nets_tests` for a Mac.
- Sizes that follow the action (all off unless set; the UI's built-in
  scenarios turn them on): `limper_extra` (bb added to every open per limper
  already in), `caller_extra` (1 = a re-raise adds what the callers of the
  raise it faces put in: 3x an open of 3 over two callers is 9 + 3 + 3),
  `raise_mults_oop` / `fourbet_mults_oop` (multipliers for a seat that acts
  before the raiser on the flop; a seat's own by-seat list still wins). The
  number of sizes per spot is unchanged. Such games save as v7. See "Sizes
  that follow the action" in `docs/preflop_balanced_model.md`; tests in
  `crates/solver/tests/preflop_situational_sizing.rs` and
  `node tools/test_preflop_sizing.mjs`.
- Antes: `ante` is dead money from every seat, `bb_ante` (default 0) dead
  money from the big blind alone (the form's "Paid by" choice). Both are paid
  on top of the stack. Compare what seats BET with `ante_of(seat)` taken off,
  never raw `invested`. A big blind ante saves as v8. See "Antes and the big
  blind ante" in `docs/technical_reference.md`; tests in
  `crates/solver/src/preflop/bb_ante_tests.rs` and
  `node tools/test_preflop_ante.mjs`.
- No blinds (both blind boxes at 0, the user's choice over a list of its own,
  2026-12-30; `smallBlind` and `bigBlind` 0 in a scenario): everyone antes and
  all `posts` are 0. The engine needs no field for it. The big blind box is 0
  or 1, nothing else: every amount is in big blinds. The page names
  the seats `positionsFor(n, false)`, button last, and sends `limp: false`:
  with nothing to call a seat checks. Without posts the seats act in the same
  order before and after the flop. Not for two players: `postflop_order` puts
  the first of them last after the flop, as for a small blind on the button.
  Tests in `crates/solver/src/preflop/no_blinds_tests.rs`,
  `node tools/test_preflop_no_blinds.mjs` and, for the form,
  `node tools/test_lab_scenarios.mjs`.
- Splash pots: `splash` (default 0, the form's Splash box) is money the card
  room adds to the pot before the deal. No seat pays it: it is in every
  node's `pot` and in no seat's `invested`, so never rebuild a pot by summing
  `invested` (use the node's `pot`, or `pot_of`). The winner of the hand
  takes it, a preflop fold-out included; it is raked with the pot; not with
  ICM. Saves as `GTOPREFLOPA` (v10). See "Splash pots" in
  `docs/technical_reference.md`; tests in
  `crates/solver/src/preflop/splash_tests.rs` and
  `node tools/test_preflop_splash.mjs`.
- Tournament payouts: `icm.stack_off` (0.4) is how often a flop is played for
  the stacks, `icm.stack_off_3p` the same for a flop three or more players
  see with chips behind. A game without the second one uses the first for both,
  as every game before it did, so keep it absent in a loaded game, and never
  send it without `leaf_net_3p` (`createIcmControls` in
  `web/js/preflop_icm.js`, `node tools/test_lab_prizes.mjs`). Only a game from
  before the learned flop values (`realization` other than `leafnet`) is built
  again as a new one, with both (`icmFromConfig`).
  Only `IcmTables::build` reads them; the card gets the finished weights.
  Measure a change with the examples `leafnet_icm_check` and
  `leafnet_icm_check3` and the scripts in `tools/stack_off/`.
- Split pots with prizes: `EquityTable` counts a tie as half a win, but nobody
  goes out in a split and no bounty is paid. Two-player all-ins of every game
  with prizes take the split apart with `TieTable`: on the CPU in
  `icm_add_split`, on cards in `pf_icm_split`, on a Mac's GPU as
  `Price::Split`. Any new kernel that prices an all-in must do the same. Ask
  `IcmTables::has_splits` whether a game has any (none where prizes go by
  chips), or `IcmConfig::by_chips` before it is built, never `has_bounties`.
  Games without bounties have it since 27 December 2026: a save from before
  has no `split_pots` in its header and opens without its accuracy
  (`load_measured`).
- Side games: `side_game` (the form's Side game list: stand-up, squid, a prize
  for one seat) is money that depends on who wins the pot and never on the
  cards. `SideGame::gains` turns it into `gains[winner][seat]`, and every
  terminal goes through the ICM tables (`IcmTables::build_side`), so
  `s.icm` is set in a cash game too: ask `cfg.icm` when you mean tournament
  prizes. Rake and the three-player leaf net work with it, ICM does not. The
  leaf nets see `felt_pot`, the pot plus what winning it is worth. Never on
  the shared-CDF or large-game GPU plans. A flop export carries `side_gains`,
  and every page path that copies an export's `icm` to a spot copies that too.
  Never hand a flop of such a game on as an ordinary one: the pool
  (`share_situation`) and `datagen leaves` / `leaves3` refuse the game.
  Saves as `GTOPREFLOPF` (v15), with the trust dial on as `GTOPREFLOPG`
  (v16). See "Side games" in
  `docs/technical_reference.md`; tests in `crates/solver/src/side_game.rs`,
  `crates/solver/src/preflop/side_game_tests.rs`,
  `crates/solver/tests/side_game.rs`, `side_game_rounds.rs` and
  `side_game_saves.rs`, `crates/server/tests/side_games.rs` and
  `node tools/test_preflop_side_game.mjs`.
- Folded cards: `folded_cards` (the page sends it with `card_removal` for every
  new game of three or more players, no switch) counts what the cards of the
  other seats do to each other, folded seats included. It is one factor per
  terminal and traverser in `reach_chances` (`CardsOut` in
  `preflop/removal.rs`; on a card `pf_removal_scale`; on a Mac's GPU `fits` in
  `metal/preflop/kernels.metal`): a change of one is a change of all three. So
  is where a folded seat's result is known (`settled`, `fit_nodes` in
  `gpu/removal.rs`, `chips` in `metal/preflop/plan.rs`): the factors of the
  terminals behind a fold add up to the fold's own only within about 0.1%.
  Matt's rule for it (2026-12-31): it must not make solves slower. So the ranges
  of the seats still in are not reweighted: that doubled the time of a game with
  payouts. Read chances through `PreflopSolver::reach_chances`, never by
  multiplying `conditioned_mass` yourself. Saves as `GTOPREFLOPJ` (v19), as in
  the original GTOpen. The tag under 4 · MODEL says what a game counts
  (`blockersTag` in `web/js/preflop_blockers.js`). See "Folded cards" in
  `docs/technical_reference.md`; tests in `preflop/removal.rs`,
  `preflop/removal_tests.rs`, `gpu::removal_tests`, `tests/preflop_metal.rs`,
  `tests/preflop_rnr.rs` (saves with the dial) and
  `node tools/test_preflop_blockers.mjs`.
- Seven-deuce (`side_game` kind `seven_deuce`) is the one side game that goes
  with the winner's cards. It has no `gains` (`SideGame::gains` is `None`,
  `s.side` and `s.icm` stay `None`): terminals price chips as in the plain
  game, then `add_seven_deuce` (`preflop/seven_deuce.rs`; on the card
  `gpu/seven_deuce.cu`, after every chip kernel and before the blockers
  rescale; on a Mac's GPU `metal/preflop/seven_deuce.metal`, after `leaves`)
  adds the prize hand by hand: a change of one is a change of all three. Under
  the trust dial it goes by the range of the type that plays, never by the
  mixture. A flop with chips behind uses the numbers of `FlopPlay`, fitted on
  solved flops. Ask `pays_beyond_chips()` for "not chips alone",
  `has_side_game()` for "money moves to seats that folded". A two-player export
  carries `seven_deuce` (see [postflop.md](postflop.md#seven-deuce)), a
  three-player one a `side_note` that the postflop page shows, because that
  solver has no such prize. Tests: `seven_deuce_*` in `side_game_tests.rs` and
  the seven-deuce cases of the GPU suites.
- Bounties: `icm.bounties` (`{seats, elsewhere, paid, start?}`, the payouts'
  unit; the form counts in starting bounties) adds the bounties taken and a
  chip share of the ones left to every ICM outcome (`icm/bounty.rs`,
  `Endings` in `preflop/icm.rs`). Saves as `GTOPREFLOPD` (v13). After the
  flop `PostflopIcm.bounties` does the same in `IcmPricer` for two and three
  players (`takers` says who won the busted player's last chips), and My
  Hands checks knockout hands with them ([my-hands.md](my-hands.md)).
  See "Bounties" in `docs/technical_reference.md`; tests in
  `crates/solver/src/preflop/icm/tests.rs` and
  `node tools/test_preflop_bounties.mjs`.
- New games price a pot that three players can win with all three hands dealt
  from one deck (`three_way_table_v1`, `preflop/three_way.rs`, since 1.122.0),
  and pots of four and more by `coupled_deck_v1`: 1,024 deterministic
  latent-strength samples (seed 90210), whole-pot shares net configured rake,
  no positional realization multiplier. The samples are not a shared physical
  deal; overlapping premium ranges still expose large card-removal errors there.
  Do not claim full multiway postflop solving, or exact equity for four and
  more. A save keeps the model it was solved with (`legacy_product`,
  `coupled_deck_v1`), and so does RE-SOLVE. Build a fresh game to change models.
  V2 saves require model metadata and are refused by old binaries.
- The exact table itself (`cache/preflop_eq169x3_exact.bin`) is read by tests and
  by `build_three_way_table`, which makes what a solve prices with from it, two
  files compiled into the program: the short form (`preflop/three_way/short.bin`)
  and the deals with a pair that both opponents hold most of the time
  (`blocked.bin`: without them aces against two such ranges of aces were off by
  more than half of the pot, up to 1.122.2). Run it from the repository's root
  after a change of `three_way/squeeze.rs` or `three_way/blocked.rs`. All three
  engines read both, so change their layout and the sums in all of them
  (`gpu/three_way.cu`, `metal/preflop/kernels.metal`). Tests: `cargo test
  --release -p solver --lib three_way`, on a card `--lib three_way_tests`, on a
  Mac's GPU `--features metal --test preflop_metal three_players`.
- A round learns on a share of the samples, 64 at first, another run of them
  for every seat's update (`preflop/sample_share.rs`). The rule for how many is
  `SharePlan`, and both loops of the server ask it at each check. Cards and a
  Mac's GPU: 64 down to a gap of 0.003 bb, 256 down to 0.001, then all, the
  same for every pot, and all in every check. The processor (`learn_by`): 64
  down to 0.02, 256 down to 0.001, then all, but pots that hardly ever come up
  read fewer, in a solve's checks too (`check_accuracy`). All as soon as the gap
  stops falling; on the processor first for the pots that count, then for every
  one. Whatever else is asked for, a hand's EVs for one, is priced on all.
  `learn_on` lets the processor learn as the cards do: that is for the tests
  that compare the engines. `GTOPEN_FULL_SAMPLES=1` learns on all of them from
  the start, to compare. Measurements and tests in "Learning on a share of the
  samples" in `docs/technical_reference.md`.
- Three engines play the same rounds (but for the samples): the CPU's (`preflop/mod.rs`), CUDA's
  (`preflop/kernels.cu`, which AMD cards run too) and the Mac's
  (`metal/preflop/kernels.metal`, laid out by `plan.rs` beside it;
  [metal.md](../metal.md#the-preflop-lab)). Change what a
  round, an ending or the accuracy check does in all three, and run
  `tests/preflop_gpu.rs`, `tests/preflop_metal.rs` and some hundred
  [random games](solving.md#random-games-for-the-graphics-cards).
- Nearly all of a preflop solve on the processor goes into pots of three
  (`ThreeWay::shares_by`) and of four and more (`CoupledDeck::equities_on`). The
  second goes through eight particles at a time and works
  out each group of equal hands once, without branches. In the plain loops the
  original still has, groups with branches for ties and zeros gave the same
  strategies and were slower: a round of a six-max game 0.72 to 1.13 s,
  2026-12-27 (its #360). Time a six-max game before and after any change to it.

## Endpoints

Endpoints (prefix `/api/preflop/`): `estimate` (tree size preflight), `spot`
(build), `solve` `{"iterations":N}` (stops early when `gap_total` — the BR
gaps summed over the seats still LEARNING; a frozen/ruled seat's gap is its
bleed and never converges — drops below `target_gap`), `status`
(state/iteration/per-seat `gaps`+`evs` in bb/hand/`hero`/`frozen`;
`realization_note` is non-empty when "calibrated" could not load its fit and
the HU game was priced with the static model; `multiway_equity_model` identifies
the active continuation version), `session` (GET: the live game —
config, seats, iteration, hero/frozen, state), `stop` (returns at once; the
solve then ends with one last accuracy check, so `gaps` and
`accuracy_iteration` belong to the strategies it leaves; until `state` leaves
"running", `status` has `stopping: true` and, during that check, `phase:
"final_check"`; a build or load over a running solve skips the check; `phase:
"waiting"` is a solve that waits for a stopped postflop solve to free the card,
`"starting"` one whose card loads its programs and, an AMD card, is checked),
`node` `{"path":[i,j,...]}` (action indices; returns actor, actions+freqs,
`strategy` as na×169 action-major flat array, per-class reach), `action-evs`
(what each action is worth to each class, see "EV on the chart"), `generate`
`{"seat":i,"stats":{...},"name":"..."}` (stat-driven profile from the CURRENT
solved equilibrium — solve a baseline first; returns `profile` + `implied`
readback), `table` `{"seats":[{"frozen":bool,"profile":obj|null}...]}` (rule
seats; a table where all non-hero seats are ruled makes a plain solve = hero
max-exploit; 409 while running), `hero`, `lock`/`unlock`/`locks/clear`/
`locks/undo`/`locks/redo` (see "Locks on one spot"), `trust`
`{"trust":p|null}` (HERO's "trust the read"
dial, see the [technical reference](../technical_reference.md#trust-the-read-preflop-hero-mode)),
`save`/`load`/`saves` (named baselines — save solved baselines, reloading beats
re-solving; with the dial on a game saves as `GTOPREFLOPG`, the original's line
too, with what the free types learned, and LOAD goes on from there; `saves`
lists `{name, bytes, saved}`, the newest first, and `saves/delete` `{"name":"..."}`
deletes one, see [Saves](postflop.md#saves)),
`export` (send a HU flop node to the postflop solver).

One game is open at a time, for every window of the page, and a restart closes
it. So each game that is built or loaded gets a name: `game` in the replies of
`spot`, `load`, `session` and `status` ("" while none is open). A request that
says `?game=NAME` is refused with 410 while another game is open, and
`?game=none` while any is (`crates/server/src/preflop_game.rs`); without it a
request means the game that is open, which is right for a script. The Lab sends
the name with everything. On a 410, and when a poll sees another name, it says in
the chart's place what happened (`gameGone` in `preflop_lab.js`) and keeps the
form and the seats' players: SOLVE builds the game again, or the player opens the
other window's game or their save. It asks before it closes another window's
game. My Hands and Practice send no name. Test: `node tools/test_lab_gone.mjs`.
`table_frozen` in `session` and `load` is what the table froze; `frozen` has the
seats HERO holds, too.

`HudStats` for `generate`: `vpip, pfr, threebet, fold_to_3bet, fold_to_4bet?, squeeze,
fourbet?, flatten` (naiveté 0..1), `raise_size` ("min"/"max"), and measured
overrides `cont_vs_raise?` / `cont_squeeze?` (use these — the VPIP-derived
blend can't express sticky pools). Class order for 169-vectors: index
`= hi*13+lo` for suited, `lo*13+hi` for offsuit, and `rank*14` for pairs; see
`class_parts()` in `crates/solver/src/preflop/equity.rs`.

Archetypes (GET `/api/preflop/archetypes`) include the built-in generated
ones and the measured "Data · <type>" entries from `cache/archetypes.json`
(seven preflop types × optional `· station` / `· folder` postflop
modifiers; see `docs/player_types.md`). `HudStats` also takes the first-in
rates `open_raise?` / `open_limp?` and the vs-limpers rates `iso_raise?` /
`limp_behind?` (percent); blank falls back to PFR and VPIP − PFR, which
over-limps regs. Range ORDER comes from `preflop/reference.rs` (a clean
9-max reference solve: open / call / 3-bet propensity per class, regenerate
with `cargo run --release -p solver --example reference_order`), blended
toward raw card appeal by naiveté — never from the current solve.

The player-model editor paints these ranges by hand ("The ranges this player
plays"). Its brush is a mix: a percent each for call, raise and jam, the rest
folds (checks where checking is free), and a click or drag gives every hand
exactly that mix. A name (FOLD / CALL / RAISE / JAM) sets a brush that only
does that; right-click copies a hand's mix into the brush. A `BucketPolicy`
already stores `call` / `raise` / `jam` per class, so this is page-only
(`web/js/preflop_brush.js`, `node tools/test_preflop_brush.mjs`).
What the editor has to say goes to the dialog's own line (`managerStatus`), not
to the first `role="status"`: the editor above it has hidden ones
(`node tools/test_model_editor.mjs`).

A model's answer to a raise moves with what the call costs
(`crates/solver/src/preflop/price.rs`, counted in
[raise_sizes.md](../raise_sizes.md)). The policies in a profile are for an
ordinary raise. `ProfileResponse.usual_prices` says what that costs, by
situation, and `generate_profile` writes it. A situation that is not listed
answers every size alike: that is every profile saved before 2026-12-25, so a
saved game keeps the answers it was solved with. A band by size
(`cont_vs_raise_bands`) has a price of its own there (`raise_3.5`) and moves
around it. Measured `raise_tilts` and `contextual_reraise` go first. The seats
move the folds too (`PreflopSolver::seats`), not heads-up. `fold_to_3bet` is the
raiser's own rate; who came in otherwise has `REBET`, `CALLED` or `LIMPED`.
The share is one of the hands the seat has left there: `range_at` plays the
model through the line, every earlier decision at the price it had. Answers are
kept by `PNode::past`, one number for all the model looked at on the way, so a
new input of `profile_sigma` goes into `past` too (a test asks every node alone
and after all others: `--lib preflop::price`).
A lock on one of the seat's earlier decisions goes before the model there, and
its key holds it too (`locks_above`).
Hands painted in the editor are listed in `ProfileResponse.painted_hands` and
stay as painted. Tests: `--test preflop_price`.

`fold_to_4bet` is an optional percentage (0–100) of the player's 3-bets,
including squeezes. Blank, missing or null keeps the entire old VS 3-BET+
policy. A number creates `response.vs_4bet` alongside the five buckets. Only a
prior raiser facing a 4-bet or later raise uses it. Cold and called-only seats
keep their responses. The hands that stay are ranked by equity against the hands
that 4-bet (`hands_that_4bet`), not against any two cards, or AK folds. Point
locks, adaptive play and supported contextual predictions still take priority.
CUDA uploads the same `forced_sigma` as CPU. In the editor choose **VS 3-BET+ →
Vs 4-bet+ after raising**. Server level 79 understands this range and `vs_4bet:
true` on `model-evidence`. The field stays editable with measured 3-bets and
squeezes enabled. Older engines silently discard the new range on `table`, so
the page gates it. Run `preflop_fold_to_4bet` with and without the `gpu` feature
and `node tools/test_model_editor.mjs`.

## The row above the chart

One row, as wide as the grid (asked for on 2026-12-30 about the bars that stood
there: "the stuff in between looks sloppily arranged"). `pixel_grid.js` writes
the grid's width into `--grid-width` on the panel (`data-grid-width`), and the
row, the study steps and the list of locks end there. Tests:
`node tools/test_lab_row.mjs`, `node tools/test_widths.mjs`.

- Left, what the grid shows and how far to trust it: STRAT / EV, a state tag, the
  "not solved" warning with its steps, Evidence. Right, what can be done with it:
  node locking, copy range. A new control goes into one of the two groups.
- A state is one word (`.pfl-state`), its tip the rest: PREVIEW (`previewTip`), or
  after a change of the locks OLD SOLVE with RE-SOLVE beside it, and RE-SOLVING
  while that runs (`staleTag`). One of them at a time, and no bar over the grid: it
  would move the grid each time a solve starts or ends. The tag must not be made
  anew at every poll, or its tip closes under the mouse.
- The locks have a line of their own, only while there are locks or a step to undo.
- Over the row stands who acts on what and what each seat has in the pot
  (`.pfl-who`). The original took that line away in its 1.115.3, because the strip
  says it too; ours kept it.
- While the lock box is open beside the grid, the grid can be narrower. The row and
  the locks keep the width they had, or the button that opened the box would slip
  from under the mouse.

## EV on the chart

STRAT / EV above the chart colors it by what each hand makes at the decision on
screen, with the number in the cell. A hand's tip has every action's EV beside
how often it is taken, in both views, and how close the best two are. Words,
colors and the kept values: `web/js/preflop_ev.js`; drawing: `drawChart` in
`preflop_lab.js`; engine: `PreflopSolver::action_values` over
`crates/solver/src/preflop/reply.rs`. Tests: `cargo test --release -p solver
--lib checkpoint_tests`, `cargo test --release -p server action_values`,
`node tools/test_preflop_ev.mjs`.

- `action-evs {"path":[...],"give_way"?}` answers `evs` (na×169, action-major,
  over the whole hand: a fold is minus what the seat has in), `zero` (169: what
  giving the hand up here leaves) and `iteration`; 409 while a solve runs. The
  page shows `evs - zero`, so a fold is 0 as on Browse. Where the seat can check
  instead of folding, `zero` is losing what it has in the pot, with payouts in
  prize money, and in a seven-deuce game the prize too, as often as whoever takes
  the pot holds 7-2 (`give_up_values`). The legend says "0 = giving the hand up".
  Everything is in bb; with payouts that is bb of prize money, and the legend
  says so.
- A cell is the hand as it plays here: its mix times the actions' EV. After the
  action the seat is taken to play its best and the others as solved. So for a
  seat with a player model the tip shows what its habits give up, and the EV of
  an action the range takes less than 1 in 1,000 (`RARE_STEP`) is rough: the tip
  marks it "~" and leaves it out of "Raise 2 bb is best, 0.07 better than Limp
  1 bb".
- Speed: about 95% of the time goes into pots three or more seats see (three: the
  exact table; four and more: 1,024 sample deals each, `multiway.rs`). `reply_values` leaves out the lines the others
  take less than once in a million hands from the decision on, and lets their
  other actions stand for them. Before the exact table, six players at 100 bb (223,096 nodes, 40 rounds)
  on 3 threads of a busy Mac:

  | Decision | Every line | Without the rare ones |
  | --- | --- | --- |
  | UTG, first to act | 25.6 s | 1.35 s |
  | HJ after a fold | 4.2 s | 0.7 s |
  | HJ facing a raise | 2.4 s | 0.7 s |
  | CO facing a raise and a 3-bet | 0.9 s | 0.3 s |
  | BTN after three folds | 0.05 s | 0.05 s |

  The first decision took 4 s after 8 rounds and 2 s after 20: fewer lines are
  rare before the play has settled. The largest error was 0.003 bb (aces), and
  0.0008 bb for a hand as it plays. The largest scenario (eight players, 150 bb,
  706,537 nodes) after only 8 rounds: 90 s before and 10 s now for the first
  decision, 26 s and 5.5 s after a fold, 4 s and 2 s facing a raise. Aces, whose
  EV still read 31 bb then, were up to 0.044 bb off, and a hand as it plays 0.002
  bb. My Hands and the least EV loss lock use the same walk; the accuracy check
  does not.
- The page draws the chart, then asks, in both views, and keeps the last 12
  decisions until the game changes: every `refresh()` that is not a plain move
  drops them, and a decision that comes back from another solve or with other
  locks does (another window's, `evGame`; `node tools/test_lab_ev.mjs`).
  `give_way` makes the server break off and answer null as soon as
  another request wants the game, so a click never waits: under 0.1 s while the
  first decision of that game is worked out, 1.3 s without it. A solve that
  starts counts as one (it takes the game through `pf_solver_lock`). The page asks
  again if it is still there. Two that give way do not stop each other
  (`PF_ASIDE`), or two windows of the app would never get an answer.
- There is no switch at a flop, after the hand, on the ready-made charts and on
  a server under level 58 (`EV_LEVEL`). While a solve runs and on a line that is
  not solved (`lineStatus`) the chart keeps showing the play and a word beside
  the switch says why.
- With TRUST THE READ under 100% the values are against the reads as if they
  were fully right (`action_values` knows no free types). The legend and the tip
  say so, and the tip names no best action.
- HERO off brings the table's play back, and `hero` runs the flop nets on it
  again: with what the hero's solve left, an EV was up to 0.4 bb off. That takes
  as long as one refresh of a solve.

## Locks on one spot

A lock fixes how the seat to act plays ONE decision: that exact line, and none
of the seat's other decisions (asked for in issue 312). Engine:
`crates/solver/src/preflop/lock.rs` around `PreflopSolver::point_locks`; page:
"node locking" above the chart (`web/js/preflop_lock.js`). Tests: `cargo test
--release -p solver --test preflop_locks`, `cargo test --release -p server
preflop_lock`, `node tools/test_preflop_lock.mjs`,
`node tools/test_preflop_lock_box.mjs` (what is typed in the box goes with the
game: `show(null)` before another one is shown),
`node tools/test_preflop_form.mjs` (the whole page while a box of the form is
half filled in: `config()` throws then, so nothing that draws may call it bare).

- `lock {"path":[1,0],"mode":{...}}` takes the modes of the postflop lock
  (`LockMode`): `{"kind":"freeze"}` as solved, `{"kind":"range","freqs":[70,20,7,3]}`
  every hand's mix scaled, `{"kind":"fit","freqs":[...]}` the hands that lose the
  least moved, `{"kind":"hands","edits":[{"combo":"AKs","freqs":[...]}]}` single
  hands. `policy` (hand by hand, the first way) still works; with neither, the
  decision is locked as solved. `unlock {"path"}` takes one off, `locks/clear`
  all of them. All answer 409 while a solve runs.
- `locks/undo` takes the last change back and `locks/redo` makes it again, a
  `locks/clear` as one change. `can_undo` and `can_redo` say whether there is one
  (in the replies of the lock calls, `node` and `session`). The last 100 changes
  are kept, not in a save. Undone to the locks the game was solved with, it is
  solved: its accuracy comes back (`locks_edited` in the server).
- The original has had this box since its 1.75.0, made another way (its pull
  request 377). Undo, redo and what the page says after a restart came from
  there; the rest stayed ours. Its API has forms that ours does not know:
  `target` in `lock`, and `expected` (`<session>.<revision>`), for which we have
  `?game=`. A saved game of either opens in the other, with its locks.
- A lock on the whole range starts from the solved play, never from the lock
  before it; single hands go on top of the play there is, so they add up. Where
  scaling does not get within half a point of the numbers, the lock is made by
  least EV loss and its `kind` says `fit`: never give other numbers than asked
  for without saying so. For the same reason the page compares `asked` with
  what the range plays after each solve, because the seat may get there with
  other hands by then.
- Which hands take an action the solve (almost) never takes is a guess: what
  the action is worth rests on answers nobody learned. One lock, 10% all-in for
  the button at 40 bb, set three times with a solve in between, took QTs/KTo/22,
  then AA-66/AK-A9, then K2s-K5s/Q2s-Q6s, and the small blind called 30%, 5%
  and 40%. The lock lists such actions in `guessed` and the box says so. To
  study such an action, set its hands (that is what the study steps say).
- The three calls, `node` and `session` list every lock (`locks`: `{path, seat,
  kind, asked?, hands?, guessed?, history}`, where the last step of `history` is
  the locked decision with its frequencies now) and say whether they changed since
  the last solve (`locks_moved`: nobody has adjusted yet). `node` also has
  `was` beside each `freq`: how often the action was taken before the first
  lock (only where that was solved, by the limits of `preflop_reach.js`; gone
  once the last lock is off and the game solved again, and when `table`
  changes; not in saves).
- After a change the next `solve` starts over from a short memory
  (`restart_after_locks`): the round count goes back to 20 and the averages
  count for that many rounds. That was as fast as solving from nothing or
  faster (heads-up 25 bb: 250 rounds against 350, and over 1,500 when every old
  round was kept), and the chart never goes blank. With a hero only the hero
  starts again, from round 0. Unlocking before a solve costs nothing.
- Unless the old answer still meets the target with the locks as they are: then
  it goes on as it was (`pf_take_up_locks` in the server, `accept_locks`), so a
  spot locked as solved or a small change of a few hands does not cost a whole
  solve. That check is one more accuracy check, on the processor also where a
  card or the Mac's GPU solves, and only after a change of the locks.
- `gaps` leaves out what a locked seat could gain by leaving its lock
  (`constrained_br`), which no solving can win back. A frozen seat's bleed
  still counts it.
- A lock wins over a player model and a frozen seat, and binds the free type of
  the trust dial. What a held seat has learned at that spot stays as it was, for
  when the lock goes (`frozen_mask` in `preflop/gpu.rs`). Saves hold the locks and how
  they were made; a program from before that plays the locks and ignores the
  rest.
- A lock that widens a range brings hands to later decisions that hardly ever
  came there in the solve. Their average is the play of the first rounds, which
  was still random. A seat that learns finds their play, but a held one (HERO on
  another seat, frozen as solved) and a decision locked as solved play the
  average as it is. So such hands get the play the solve would make now, from
  their regrets (`settle_averages` when a seat becomes held, `settled_average`
  for a lock). "Hardly ever" is under 5% of the weight of the hand that came most
  (`NEWCOMER`). It was measured with three seats, 100 bb and 500 rounds: the
  button is made to open to 14 bb, which the solve hardly does, and faces a 3-bet.
  Its answer lost 2.41 bb a hand without this, 1.84 at 0.1% (the limit until
  1.134.0), 0.51 at 1% and 0.14 at 5%. For its usual 2.5 bb open 0.1% was
  enough. The original's pull request 452 has the same rule.
- What a lock shaped is not a plain solve: such a game is not shared with the
  public pool (`share_situation`, also after unlocking until it is solved
  again), My Hands tags it "locked play", and Practice does not deal a
  decision that is locked.
- The number boxes and the chips of the list are Browse's (`freqEditor`,
  `readFreqs`, `lockChip` in `web/js/browse.js`): a change there shows on both
  tabs, and so do the undo buttons and their keys. The box needs `locks` in the
  reply, so the ready-made charts and an older server have none.
- The button `#pfl-lock-open` in the row above the chart opens the box and closes
  it, as the box's own heading does. Open it is a column beside the chart, on a
  phone it is under the chart and the button scrolls to it. It is closed until the
  player opens it, on both tabs together (`gtopen.lockOpen`). A pick in the chart
  never opens it: the button names the pick.

## Pre-solved GTO charts (Range Lab data)

The Preflop Lab's "Ranges from" choice can walk ready-made charts instead of
solving. The app calls them "Pre-solved GTO charts" everywhere a user reads
(never "Range Lab", which nobody outside the project knows, and no longer
"Canonical GTO charts"); the solver choice reads "GTOpen's solver (Leafnet
model)". The charts come from
Pan's Range Lab trainer and code names keep `rangelab`
(`web/js/rangelab_ref.js`, `crates/server/src/rangelab.rs`). The data
is private and is NEVER committed (this repo is public): the
server reads `data.js` / `cash-data.js` / crawl JSON from `cache/rangelab/`
(gitignored) and `../Range Lab/` (`X:\Dev\Range Lab`), or the `;`-separated
folders in `GTOPEN_RANGELAB_DIR`, and reloads when those files change.
Endpoints: GET `/api/preflop/rangelab` (files, games, open sizes/stages with
their depths), `rangelab/node {tag, variant, depth, path, extend?}` (the charts
walked as a preflop tree, shaped like `/api/preflop/node`; seats without a
chart fold when later charts assume it, `extend` follows those folds and
returns the longer `path`) and `rangelab/export {…, rake_pct, rake_cap}` (a
heads-up flop in the `/api/preflop/export` shape). A seat folded that way has
`forced: true` in the history; the ribbon shows it as "no chart" / "Auto-fold"
with a tooltip saying why. The app no longer shows a chart under a solved grid;
the endpoints that served it remain for scripts: POST `rangelab/situations
{tag, variant, depth}`, `rangelab/spot {id}` (actions, `strategy` na×169 in
GTOpen class order, `ev_loss` in bb, `reach`) and `rangelab/match {tag,
players, line:["F","R",…], stack, open_to?}` (same kind-only action history,
then nearest open size and depth). Charts are
8-max cash (10% live rake; straddle game), 9-max chip-EV and 8-max ICM
tournaments, so they are a shape reference, not the same game as a GTOpen solve.

## PioSOLVER range folders

The third "Ranges from" choice opens one folder in the tab. Players [name
their own folders](https://piosolver.com/docs/). See the examples in
[Using GTOpen](../using_gtopen.md#open-a-piosolver-range-folder).
`web/js/pio_folder.js` previews a pick or drop. `pio_ranges.js` reads the
line from each path, keeps games apart by parent folder and sends only the
range text to Setup's `/api/range/parse`. Limit the selection to 5,000 files,
128 KiB each and 8 MiB of ranges in all. A folder that names a seat or an action we
cannot read means no answer (`gameOf`): left out, a 3-bet passed for an open. This
goes for the picked folder too: the browser gives its name and nothing above it, so
"vs_3bet" with `BTN_raise.txt` inside is no open. Some names look the same at the top of a
library and inside one ("BTN"), so the window asks for the bigger folder (`midHand`). When
you change the names it reads, try every folder of a library as the picked one. The names
were checked on the four libraries in `ranges/` of the public TexasSolver GPU repository
(read its names, never copy its ranges here).

A [PioSOLVER range](https://piosolver.com/docs/faq/gto_concept/) already
includes the earlier actions of that seat. Check duplicates and overlapping
weights on the 1,326 combos before averaging suits. The grid uses the Lab's
usual reach and action-major strategy in 169 classes. Copy range uses the
combos. Copying a complete decision into a player uses the model editor's
existing paste, undo and save.

In `preflop_lab.js` `canon.source` says which source is on, `canon.on` that it
is charts of either kind, `canon.pio` that it is the folder. Each source keeps
its own line. A build, a load, a solve or a game that is gone changes the
solver's line only (`resetSolverLine`) and leaves an open chart as it is. A
folder supplies no stacks, pot, EVs or locks, so the seat strip, STRAT / EV,
"node locking" and SEND are not there. The title line has the words of the
chart itself (`label`), because a folder can hold a chart and none of those
before it. Tests: `node tools/test_pio_ranges.mjs` and
`cargo test -p solver --lib range::`.

## The standard study recipe (used for everything in gtopen-studies)

Recent study outputs and a findings summary live in
`C:\Storage\dev\coinpoker\gtopen-studies\` (Windows) — read `FINDINGS.md` there
before redoing analysis that already exists.

1. Build the villain-realistic tree; solve a baseline (~400-500 iters); SAVE it.
2. `generate` per-seat profiles from the baseline (use per-seat measured stats —
   position-blind averages produce identical villains, a known trap).
3. `table` to rule all non-hero seats → `solve` (≈best response, fast) →
   read `status.evs[hero]` and walk `node` for ranges.
4. Iterate hero seats; reload the saved baseline before regenerating profiles.

Do not read strategy off a rare line. `node` returns `branch_probability` (how
often the line comes up) and each `history` step's action frequencies. Behind a
step taken under 0.1% of the time, or below a `branch_probability` of 1e-6, the
ranges are not solved (two solves of one game differ by tens of points there);
below 1e-4 they are rough. The UI marks these spots (`web/js/preflop_reach.js`,
`node tools/test_preflop_reach.mjs`). To study such a line, rule the seat with
a profile or lock that takes the action and solve again. The UI's "How to study
this line" steps (above the chart of a spot that is not solved;
`web/js/preflop_study.js`, `node tools/test_preflop_study.mjs`) name both: the
quick way locks the hands that should take the action at that one decision (a
button goes there and opens the lock box), the long way is a player model, with
the editor tab, brush and stat for the step. The user does them.

Caveats to carry into any writeup: EVs vs frozen profiles are ceilings;
calibrated HU realization is pessimistic on no-initiative flatting (call ranges
are the soft numbers; folds and value-raises are robust); a villain's folds to a raise move
with what the call costs, but in profiles saved before 2026-12-25 they are fixed. New app-generated
profiles learn responses from 25% of stack, so keep HERO off for joint solves.
Adaptive-seat gaps respect their fixed actions, and the gap of a seat with a
point lock its lock (`constrained_br`: what the lock costs it is no gap, or the
solve would never reach its target); fully fixed/frozen gaps remain bleed. Historical fully fixed results and old saves keep their original model.
See `docs/preflop_modeling_fix.md`; the Data sample is online, not live casino.
