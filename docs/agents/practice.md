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
aside. In an open solve of two or three players a decision the user locked is
not dealt: its play is the user's own, not an answer to learn. The same goes for
a seat that plays a player model (two players only); the user plays the other
one, and a locked decision later in the hand is played as locked (`settled`,
`plays_a_model`). The solve is
only read, and a hand carries the name of the solve it
was dealt from: `/act` and `/why` refuse it once another spot is open, a round
takes no hand of another solve (`dealSolve`), and SHOW IN BROWSE opens one only
while its spot is open (`sameSpot`): its line means something else in another
(`node tools/test_page_solves.mjs`). `/act`
and `/why` are asked while the user reads, so CONTINUE is ready. The first
answer counts, TRY IT AGAIN does not. DRILL HERE under Browse's actions
(`renderDrill`, `practice.drill`, `drillTitle`) is a round from one decision:
`/deal` takes its `path` (server level 52, `deal_at`) and deals the two hands
by how often they get there. `/api/node` says where that works (`drill`,
`can_deal_at`): solved, no lock changed since, something to decide, and no
step on the way under `PLAYED`; and which solve it is (`solve`), so a click
after another spot was opened elsewhere says so. The page shows the button by
that alone. Rounds are kept in `saves/practice.json` (the last 200), saved
after every answer.

## Three players

The open solve can be a three-player one (server level 56, `THREE_LEVEL` in
`practice.js`): `/api/mw/practice/deal` and `/act` (`practice_three.rs`), dealt
by `solver/src/multiway/deal.rs`. Same bodies and replies, with three hands in
`cards`, `stacks` for `stack`, and `won` by player at the end of a hand, since
there can be side pots. The page asks `/deal` of the kind of solve that is open,
so a round first looks whether that is still its own kind (`MOVED` in
`practice.js`), and `/act` by the number of hands in `cards`. The solve's name
begins with `3-` (`name_of` in `practice.rs` does the rest). The user's seat is
its own pick (`seat3`), so the two-player pick stays; ANY draws one, and takes
another where that seat has no decision left to ask about (`deal_any`).
- Three hands are drawn by the ranges' weights and thrown back whole when two
  share a card: drawing them one after the other would make some hands too
  frequent (`draw_cards`).
- An answer is graded by what `/exploit` says each action is worth to the
  cards, as with two players, worked out for the player to act alone
  (`MwSolver::graded_decision`). The first street's prices are kept for the next
  deal (`PRICES`): on a big flop they take some seconds.
- Where Browse shows no EVs at all (`ev_skipped: "all"`, the first street of a
  tree over 1.2 billion entries) the decision is `unpriced`: no price, and the
  answer is judged by the solve's mix with those cards (5% and more is right).
  The page says so before the answer, under it and in the round's summary.
  "Close ones" are then hands the solve mixes, and a hand ends (`blind`) where
  the solve never brings the user's cards. Later streets have prices.
- `ends` marks a fold and an action nobody acts behind. A river call is not one
  of them while a player is still to act: `closes` in `practice_deck.js` goes by
  `ends`, not by the street.
- `folds` is how often BOTH others fold (`all_fold` in `played.rs`), nothing when
  one of them is all-in. ODDS is the one of My Hands. There, too, nobody can
  bluff a player who is all-in (`stuck` in `moneyAt`).
- The hand is over when the user folds, whoever is left (`out`).
- DRILL HERE works as with two players (server level 57): `path` and `solve` in
  the deal, `drill` and `solve` in the `/api/mw/node` reply, `can_deal_at` and
  `deal_at` in `multiway/deal.rs`. The three hands are drawn from the ranges at
  that decision, a folded player's too, since those cards are gone from the
  deck. Whether a line is too rare is read on the card the solver visits, so
  suit twins never disagree about the button. In an `unpriced` decision the user
  gets no cards the solve hardly ever brings there (`HELD`). The title names
  the last bet and what the player behind it did (`drillTitle`).
- No WHY: it splits a bet against one opponent (see [why.md](why.md)).
- Tests: `cargo test --release -p solver --lib multiway::deal_tests`,
  `cargo test --release -p server --test three_player_practice`,
  `node tools/test_practice.mjs`.
