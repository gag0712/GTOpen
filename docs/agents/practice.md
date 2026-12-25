# Practice

The fifth tab. Part of the notes for agents; the rules for every change are in [AGENTS.md](../../AGENTS.md).

## How it works

PRACTICE, the fifth tab (Matt, 2026-12-22, from the same pictures; page
`web/js/practice.js`, rules `web/js/practice_deck.js`, `node
tools/test_practice.mjs`; server `practice.rs`, server level 33,
`PRACTICE_LEVEL`). Whatever a hand comes from, it is a My Hands hand cut off
at a decision (`leadTo`, `solveHand`, `preflopHand`) plus that decision as the
check keeps one, so the table, ODDS and WHY are the replay's own
(`hand_table.js`, `hand_panel.js`). A hand of the open solve has two seats and
the spot's pot as antes; `hand.button` names the button's seat there. The
leaks need no server work and no newer server. The solver part is
`solver/src/deal.rs` (deals two hands that can be held together by their
weights, plays the other seat and the board to the user's next decision) and
`preflop/deal.rs`. Rules that matter: both only follow actions the range
takes at least `PLAYED` (5%); a user's answer under that is `off` in
`graded` (no price, a small miss, the hand ends) unless it ends the betting
(`ends`), is in the mix of those cards, or is what the check solved on
aside. A decision the user locked in the Preflop Lab is not dealt: its play
is the user's own, not an answer to learn. The solve is only read, and a hand
carries the name of the solve it was dealt from: `/act` and `/why` refuse it
once another spot is open, and a round takes no hand of another solve
(`startSolve`, `node tools/test_page_solves.mjs`). `/act` and `/why` are asked while the user reads,
so CONTINUE is ready. The first answer counts, TRY IT AGAIN does not. DRILL
HERE under Browse's actions (`renderDrill`, `practice.drill`, `drillTitle`) is a round
from one decision: `/deal` takes its `path` (server level 41, `deal_at`) and
deals the two hands by how often they get there. `/api/node` says where that
works (`drill`, `can_deal_at`): solved, something to decide, and no step on the
way under `PLAYED`. The page shows the button by that, but not while a solve
runs or while a decision solved with other sizes is on screen (`this.sizes`):
a drill deals from the loaded solve. Rounds are kept in
`saves/practice.json` (the last 200), saved after every answer.

A game or a solve that was stopped early gets the tag "rough solve" where it
is picked: `roughTag` for the Lab's game, as in My Hands, and `roughSolve` for
the open solve, over `ROUGH_PCT` (1% of the pot).

## Three players

The open solve can be a three-player one (server level 49, `THREE_LEVEL` in
`practice.js`): `/api/mw/practice/deal` and `/act` (`practice_three.rs`), dealt
by `solver/src/multiway/deal.rs`. Same bodies and replies, with three hands in
`cards`, `stacks` for `stack`, and `won` by player at the end of a hand, since
there can be side pots. The page picks the call by the number of hands, so a
hand goes on in the kind of solve it came from. The user's seat is its own pick
(`seat3`), so the two-player pick stays.
- Three hands are drawn by the ranges' weights and thrown back whole when two
  share a card: drawing them one after the other would make some hands too
  frequent (`draw_cards`).
- An answer is graded by what `/exploit` says each action is worth to the
  cards, as with two players, worked out for the player to act alone
  (`MwSolver::decision`). The first street's prices are kept for the next deal
  (`PRICES`): on a big flop they take some seconds.
- Where Browse shows no EVs at all (`ev_skipped: "all"`, the first street of a
  tree over 1.2 billion entries) the decision is `unpriced`: no price, and the
  answer is judged by the solve's mix with those cards (5% and more is right).
  The page says so before the answer, under it and in the round's summary.
  "Close ones" are then hands the solve mixes, and a hand ends (`blind`) where
  the solve never brings the user's cards. Later streets have prices.
- `ends` marks a fold and an action nobody acts behind. A river call is not one
  of them while a player is still to act: `closes` in `practice_deck.js` goes by
  `ends`, not by the street.
- `folds` is how often BOTH others fold (`all_fold`), nothing when one of them
  is all-in. ODDS leaves out EQR against two players and MDF for a bet made
  against two (`against` in `moneyAt`), which one player does not defend alone.
- The hand is over when the user folds, whoever is left (`out`).
- DRILL HERE works as with two players (server level 50): `path` and `solve` in
  the deal, `drill` in the `/api/mw/node` reply, `can_deal_at` and `deal_at` in
  `multiway/deal.rs`. The three hands are drawn from the ranges at that
  decision, a folded player's too, since those cards are gone from the deck.
  Whether a line is too rare is read on the card the solver visits, so suit
  twins never disagree about the button. In an `unpriced` decision the user
  gets no cards the solve hardly ever brings there (`HELD`). The title names
  the last bet and what the player behind it did (`drillTitle`).
- WHY (`/api/mw/practice/why`, server level `THREE_WHY_LEVEL`; `{solve, path,
  cards, chosen}`, the reply `{whys}` in My Hands' shape) comes after the answer
  as with two players, by what the two others do
  ([why.md](why.md#three-players)). It asks for Browse's splits of the whole
  range and shows the user's hand of each (`of_answer`): the hands of a round
  come back to the same few first decisions, whose splits are then remembered
  (14 to 25 s for one on a flop of 563 million entries with 3 threads of a busy
  Mac, nothing after that). The solver is let go of every tenth of a second, so
  the next deal does not wait: 0.2 to 0.3 s then, 0.5 s at most. An `unpriced`
  decision has no WHY, nor has an answer the solve hardly makes; the page says
  so.
- Tests: `cargo test --release -p solver --lib multiway::deal_tests`,
  `cargo test --release -p server --test three_player_practice`,
  `node tools/test_practice.mjs`.
