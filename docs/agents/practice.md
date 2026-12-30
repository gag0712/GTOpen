# Practice

The fifth tab. Part of the notes for agents; the rules for every change are in [AGENTS.md](../../AGENTS.md).

## Read the player

The fourth choice of the start page (2026-12-25, the drill of
[player_types.md](../player_types.md) and of TODO.md section 9): a stranger's
hands, who is this, the answer. It has nothing to do with a solve and asks the
server only for the list of the player types (`/api/preflop/archetypes`, several
MB: `once` in `api.js` loads it once for the Preflop Lab and Practice). The
rules are `web/js/reads_deck.js`, without page code; the page is
`web/js/reads.js`, which `practice.js` calls for its box, its screens and its
clicks (`data-rd`). `node tools/test_reads.mjs` (about 15 s).

**The deal.** A table of eight, 200 bb deep, like the study's $2/$5 game. The
type is any of the seven `Data · <type>` entries, each as likely as the next,
and the seat is drawn anew every hand. `mix(type, spot)` is what a player does:
- first in and over limpers `open_raise` / `open_limp` and `iso_raise` /
  `limp_behind`, wider late than early by the profile generator's seat prior and
  scaled (`bySeat`) so that over the chances in all the seats they come to the
  type's own two numbers;
- facing a raise `cont_vs_raise` with its size bands, `threebet`, `squeeze` with
  callers in front; `cont_vs_raise_limped`; `fold_to_3bet` and `fourbet`;
- after the flop `cbet` for whoever raised or bet last, `donk` for everybody
  else, `fold_to_bet` by street and `raise_bet`.
- The other seats play the average of the pool, each type counted as often as it
  was met. Bet and raise sizes, limp-raises (3%) and going on after a call that
  is raised (60%) are the same for everybody. Walks are dealt again, nobody
  5-bets, and a hand that gets to the end is always shown.

**The evidence** (`evidence`) uses that same `mix`, so deal and answer cannot
drift apart. Rules that matter:
- Only what is on the page may count. A hand folded at once is only counted
  (first in, behind a limper, to a raise), so it counts by the average over the
  seats (`rates`); everything else is in the words of `handWords`. Something new
  the types differ in has to be shown there too.
- Every type starts as likely as the next, because they are dealt that way: "70%"
  then comes true 7 times in 10, which the test checks. At a real table fish are
  far more common than maniacs; the tip on the bars says so.
- Cards at a showdown are drawn after the betting: the part of the deck the type
  plays that way before the flop (`holds`, the generator's order of hands) times
  how well they go with the play after it (`sense`, the same for every type,
  so it is no evidence by itself). None of that is measured, so it is kept soft: a
  strange hand is a hint, never a proof.

**The guess** (`judge`) is judged by the hands, not by luck. A type they fit at
least two thirds as well as the true one, and at least 10%, is `fair`: said, not
counted. So the likeliest type is never a mistake. Otherwise it costs what the
plan for the named type gives up against the true one, `COST[said][is]`, the
$2/$5 table of player_types.md section 4.2 (its opens, 3x and 4x, are the ones
dealt here). From 25 bb/100 on it is a costly one: every mix-up with a nit or a
maniac, and a whale taken for a TAG, or a TAG or a tight-passive player for a
whale. The rest of the middle stays below that.

**The cues** (`cuesFor`): two or three things the player did, each with how often
the two types do it, picked by how much they move the odds between the two, the
strongest first. One is all there is when nothing else tells them apart. After a
wrong guess the two are the true and the named type; after a right one each cue
names the type it ruled out most. What to do about it (`against`) is taken from
sections 3 and 4 of player_types.md with the file's numbers; do not add advice
the study does not have.

**How much can be known**: how often the likeliest type is the right one (1,400
to 2,800 players each). FEW, SOME and MANY are 12, 25 and 60 hands, and the tip
on the start page promises these shares.

| hands | all | nit | tight-passive | TAG | fish | LAG | whale | maniac |
|---|---|---|---|---|---|---|---|---|
| 12 | 57% | 63 | 40 | 39 | 49 | 44 | 82 | 83 |
| 25 | 71% | 72 | 59 | 52 | 68 | 60 | 91 | 95 |
| 60 | 87% | 82 | 77 | 77 | 90 | 84 | 100 | 100 |
| 150 | 98% | 92 | 98 | 97 | 99 | 99 | 100 | 100 |

**The maniac's first-in numbers.** A file from before 2026-12-25 has 33% raises
and 55% limps: heads-up hands had been read with the blinds the wrong way round.
At a full table that is a whale. `FIRST_IN` puts 60 and 13% in their place while
the file has more limps than raises, and does nothing with a corrected file.

**The words.** Nobody has a gender in this app: write "they", the type's name, or
"this player" where "they" could be the limpers or the table. In the list of hands
every verb is the watched player's ("limps first in, then folds to CO's raise to
6"). The test reads every text of a few hundred players for gendered words, and
for "they" with the wrong verb form.

**The round** is ten players and is kept like the others: `kind: 'reads'`, players
for `hands`, and `lost` in bb a hand (bb/100 over 100), so a page that does not
know the kind shows it right; `watch` is the hands watched, `fair` the guesses
that were as good as right.

Without the file, or with a number missing in it, the box says what is wrong and
there is nothing to press (`typesOf`).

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
aside. A decision the user locked is not dealt, in the Preflop Lab and in an open
solve of two or three players: its play is the user's own, not an answer to
learn. The same goes for a seat that plays a player model (two players); the user
plays the other one, and a locked decision later in the hand is played as locked
(`settled`, `plays_a_model`). The solve is only read, and a hand
carries the name of the solve it was dealt from: `/act` and `/why` refuse it
once another spot is open, and a round takes no hand of another solve
(`startSolve`, `node tools/test_page_solves.mjs`) nor of another game in the
Lab (`startGame`). DEAL reads what is open again before a round begins
(`nowOpen`): the picks can be older, when a phone opened something else
meanwhile. SHOW IN BROWSE opens a hand
only while its spot is open (`stillOpen`): its line means something else in
another one. `/act` and `/why` are asked while the user reads, so CONTINUE is
ready. The first answer counts, TRY IT AGAIN does not. DRILL
HERE under Browse's actions (`renderDrill`, `practice.drill`, `drillTitle`) is a round
from one decision: `/deal` takes its `path` (server level 41, `deal_at`) and
deals the two hands by how often they get there. `/api/node` says where that
works (`drill`, `can_deal_at`): solved, no lock changed since, something to
decide, not locked, and no step on the way under `PLAYED`. It also says which
solve it is (`solve`), so a click after another spot was opened elsewhere deals
nothing and says so (`MOVED`). The page shows the button by that, but not while
a solve runs or while a decision solved with other sizes is on screen
(`this.sizes`): a drill deals from the loaded solve. PLAY THE SOLVE stays open
when a lock changed since: it plays what was solved. Rounds are kept in
`saves/practice.json` (the last 200), saved after every answer.

In a side game the odds under a question count it as a part of the pot, as ODDS
does ([my-hands-replay.md](my-hands-replay.md#odds)): the spot's `side_gains`
come with the open solve, the Lab's with each hand (`side_gains` in the reply of
`/api/practice/preflop`, the whole table of the game). A prize for 7-2 counts when
the user holds it, and before the flop only where everyone dealt in pays: else it
takes who will stay in to know how much it is. At the end of a hand the text says
what the winner's 7-2 brings (`endingOf`). The start page names the
side game beside the spot and beside the game. Grades need nothing: they come
from the solve's values.

With tournament payouts the odds under a question are counted in prize money, as
in ODDS: the `prices` of the decision, in the reply of a deal and in a checked
hand. Where they were not kept the sentence says "in chips".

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

## Fresh flops (server level 80)

`practice_flops.rs` keeps one heads-up round. The user can start from a
flop spot in Browse or pick a line returned by `/api/practice/lines`. Check
the Lab game and published iteration again when exporting that line.
`practice_flops.js` restores the preflop seats and actions for replay.
Three-player practice still uses the open board.

`share::make_way` interrupts work on the next flop before a user solve.
An ordinary session replacement ends the round. Opening a practice hand
uses `replace_postflop_beside`, which keeps the round and installs its solver
as an unsaved spot. An expired round answers with HTTP 410.

Run `cargo test --release -p server --bin gto-server practice_flops`,
`node tools/test_practice.mjs` and `node tools/test_page_solves.mjs`.
