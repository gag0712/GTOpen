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
aside. The solve is only read, and a hand carries the name of the solve it
was dealt from: `/act` and `/why` refuse it once another spot is open. `/act`
and `/why` are asked while the user reads, so CONTINUE is ready. The first
answer counts, TRY IT AGAIN does not. Rounds are kept in
`saves/practice.json` (the last 200), saved after every answer.
