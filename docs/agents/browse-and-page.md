# Browse and the page as a whole

The Compare tab, undo in Setup's range grid, the keys that walk a line, the best size box, the box that solves on from a decision (closer from here, other bet sizes), what changed since a kept solve, hover tips, the two sets of colors, text on the hand grids, screen sizes and the tab the page opens on. WHY has [its own page](why.md). Part of the notes for agents; the rules for every change are in [AGENTS.md](../../AGENTS.md).

After a change that takes something from another page file run
`node tools/test_page_names.mjs`: a name nobody imported stops the page only
where it is used, and the other tests may not get there.

## Compare tab

Browse's COMPARE tab (`web/js/range_compare.js`, `renderComparePanel` in
`browse.js`, `node tools/test_range_compare.mjs`): the ranges side by side at
the node on screen, in the panel under the actions. Four rows (combos, EV,
equity, EQR) come from `rangeStats`, which the cards beside the equity graph
use too, so the two cannot disagree; seven rows are the equity buckets of
`EQA_LABELS` (`eqaKey` in `classify.js`, the FILTERS tab's rule), the share of
each range by reach. Two players face each other across the row's name with
bars growing out from the middle. With three or four, each player gets a
column. A folded player's column is empty. A bucket row is a filter row (`.cmp-row[data-key]`:
point to preview, click to keep), and the numbers stay the whole ranges'
whatever filters are on. Page only. With payouts, a side game or the prize for
7-2 the EV bars and EQR go by what winning the pot is worth (`potWorth`), and the
tips say what the EVs are counted in
([EVs and what they are counted in](postflop.md#evs-and-what-they-are-counted-in)).

## Runouts tab

Browse's RUNOUTS tab (`web/js/hand_runouts.js`; POST `/api/hand_runouts`,
worked out in `crates/solver/src/hand_runouts.rs`): one combo on every turn
(rows) and river (columns) that can still come, or on every river once the turn
is out. A cell has the colour of the hand's most common line there, its tip the
numbers. (The user's choice, 2026-12-29: a second view that painted the chips the
hand puts in was left out, because the tip has them.) The tab is there for a
pinned hand of a two-player spot until the river is out, on a server of level 79 (`runoutsShow` in `browse.js`), and asks
for nothing until it is opened. It is not there while other bet sizes are on
screen: the map is of the loaded solve. A press on a combo's tile in HANDS opens
it too; a finger has to press the hand's name, a tap on a coloured block gives
its numbers.

- The line goes action by action: what the hand does most often, then the other
  player's most common answer, with the range that player can have on that
  runout. It is NOT the most common of all complete lines. On the bench flop,
  at the second player's bet after a check, that is "bet, fold" on every runout
  for four of the five hands tried: a map of one colour. So a fold of the other
  player does not count while a card is still to come either: the line goes on
  with the most common way to stay in (the fold is taken when there is none),
  and the key says so above the lines. The hand's own fold ends the line.
  `line_prob` is the exact chance of that one line, so it can be small.
- `put_in` is Browse's `put` at the end of the hand, averaged over everything
  that can happen on that runout, folds included. A last bet nobody calls
  counts, as in "in" above the grid. `added_put_in` is the part that comes after
  the spot.
- The lines are written once, in `legend`; the cells hold their places there
  (about 70 KB for 47 x 47). `steps` is a line as a path, null for a card. A
  click follows it to the last thing the hand decides after its last card.
- Suit twins are filled in first (`ensure_symmetric`), locks are followed and a
  decision nobody has solved is played evenly, as everywhere in Browse.
- A line has the colour of what the hand does last, the next line that ends so
  the next shade (`SHADES`), and the lines past eight share a hatched grey. A
  call is yellow: Browse has one green for check and call, which never meet at
  one decision but do here. Check new shades for readers who mix up red and
  green.
- While another map is on its way the old one stays, faded and out of reach:
  without it the page got shorter for a moment and jumped. A finger's first tap
  tells, on a card in the panel, the second one goes. After a tap a browser may
  put its mouse back where it was, so leaving the map counts for a mouse only.
- Tests: `cargo test --release -p solver --lib hand_runouts`, `cargo test
  --release -p server hand_runouts`, `node tools/test_hand_runouts.mjs`. The
  ignored test `speed` in `hand_runouts.rs` measures a map on the bench flop.
  Most of the time goes into river decisions (`take`): keep that loop one the
  compiler does eight hands at a time, and its buffers the row's own (`Spare`
  says why).

## Copy range

"copy range" above the grids of Browse and the Preflop Lab
(`web/js/range_copy.js`, `node tools/test_range_copy.mjs`) puts a range on the
clipboard as Setup's range box writes it: every hand that gets here, its part
that takes one action, or that action's strategy: how often a hand takes it once
it is here (issue 413; `copyRanges` in `browse.js` and `preflop_lab.js` say what
is offered). A hand that does not get here has no strategy to copy. In EXPLOIT
it copies the best reply, as the grid shows it. An open menu follows the grid
(what `initRangeCopy` returns is called on every paint). `navigator.clipboard`
is only there on https and on the computer itself, so a phone that opens GTOpen
over the network copies the old way (`execCommand`). Page only.

## Undo in Setup's range grid

`web/js/range_editor.js` (`node tools/test_range_editor.mjs`). Each range tab
has a hundred steps of its own, kept in the page only, and the tabs of two,
three and four players are different ones. Undo works on the range on show and
not on the others: they may have changed since, and nobody would see it.

- A new way to change a range calls `put(slot, weights, { what })` with a new
  array, because the old array is the step. `what` is the name undo gives it.
- A spot that is opened also passes `from`, its name in words (`putRanges` in
  `app.js`, `node tools/test_open_in_browse.mjs`). Undo can take its range back,
  because a painted range may exist nowhere else, and a line under the grid says
  that the range is older than the rest of Setup. A tree that is built with it
  takes the line away (`settle`, called by `buildTree`).
- Without `what` it is the range a tab starts with (a page load, and the spot the
  server holds then), and no step leads behind it.
- The keys count only while the grid is on the page and no box is typed in.
  Browse and the Preflop Lab have the same keys for their locks.

## The keys that walk a line

`web/js/line_keys.js` (`node tools/test_line_keys.mjs`): one set of keys for
every line of play. `actionKeys` gives them to a decision's actions, the same
as `buttonsOf` in `practice_deck.js`, and `walkByKeys` listens, in Browse
(`pressKey`) and in the Preflop Lab. Any new key goes through `pressed`, not
`e.key`: with Korean or Russian letters on, the key marked F does not give an
"f". ← and → belong to the hand grid only while it shows its ring (class
`keys`): a click on a hand focuses the grid too, and then they still go along
the line. A key pressed while a decision is still being read waits for it: it
means the next one.

Another card (`dealCard`, for + and − and for a click in the deck) keeps what
the line has after it, because every card has the same actions behind it.

## Hover tips on the hand grids

Hover tips on the hand grids (the Browse combo popup `#hand-pop` and the
Preflop Lab cell tip) are placed by `web/js/tip_place.js`
(`node tools/test_tip_place.mjs`): inside the grid's own panel, so never over
the panel beside it; never on the hovered hand; on a side that covers no hand
of the range when there is one (`.cell.empty` is free space), else on the
usual side (Browse right, Lab below) unless another covers two hands less.

A finger has no hover, so a tap opens a tip as well (`web/js/tooltip.js`):
that of a `.info-dot` or a `data-tip-click` control, and that of anything
that is not a control itself (`TAP_DOES` lists what a tap is for already:
buttons, fields, rows that open, the range editors). The next touch closes it.
A control that should do both, such as a hand in the Preflop Lab's chart, gets
`data-tip-tap`. A number or a word with a tip and `tabindex="0"` is no control:
the keyboard stops there for the tip alone.
The mouse events a browser sends after a tap are not taken for a hover.
`node tools/test_tap_tips.mjs`.

## Two sets of colors

The page has the usual colors and a set for people who tell red from green
badly (the user's wish, 2026-12-26); the switch is in the "display" menus of
Browse and the Preflop Lab, `localStorage` keeps it (`gtopen.colors`), and a
line in `<head>` sets `data-colors="2"` on `<html>` before the first paint.
Every color that means something is a variable in the two blocks at the top of
`app.css`: actions `--c-*`, the same as text `--t-*`, players `--p-*`, how good
a play was `--ok` / `--small` / `--big`, suits `--suit-*` and `--tile-*`, WHY
`--why-*`, the player models of the Lab `--m-*`. The usual colors must not move;
docs and comments that say green or red mean them.

- A color that only goes into a style is written `var(--c-check)`, in CSS and
  in JS, and changes by itself. Never write an action's color by its value.
- `web/js/palette.js` is for the rest: `real(color)` for a canvas,
  `heat(t)` for a scale from worst to best, `either(usual, other)` for a shade
  or a word ("green" / "blue") that differs. What uses `heat` or `either`, or
  draws on a canvas, has to draw again: `onColors(draw)`.
- A new color goes into both blocks, and into the list of what it can stand
  beside in `node tools/test_palette.mjs`. The test looks at the second set as
  eyes without the cones for green or red do and says which two are too close,
  and which one white text reads worse on than in the usual set. A shade used in
  one place has its second color at the end of `app.css`.
- In the second set blue stands for green and orange for red, everywhere, and
  colors side by side differ in brightness too. No glued alpha (`${color}55`).

## Text on the hand grids

Text on the hand grids (`.cell .tag` the name, `.cell .sub` the number) is
plain black or plain white, no outline and no shadow (the user's choice,
2026-11-29): `web/js/cell_text.js` (`node tools/test_cell_text.mjs`) picks the
one that reads better on what the cell shows behind that piece of text, and
splits the letters only where no single colour reads (half on a bright bar,
half on the dark cell). It reads the `.bars` / `.fill` inline styles the grid
code wrote (also `var(--c-check)`), so a grid only calls `paintGridText(grid)`
after painting (or `paintCellText(cell)`); a new way of filling a cell must stay
readable from those inline sizes and colours. The EV / EQ combo tiles use `textOn(colour)`.

## Tablets and unfolded phones

Tablets and unfolded foldable phones get the desktop page, not the
narrow-window one (the user's wish, 2026-12-01): `web/js/viewport.js`
(`node tools/test_viewport.mjs`), a plain script in `<head>`, sets the
viewport tag to `width=1640` when the screen's short side is 600 CSS pixels
or more and the screen is narrower than that, so the browser lays the desktop
page out and shrinks it to fit. 1640 sits above the widest narrow-window rule
in `app.css` (1600px); a wider rule needs that number raised, and the test
says so. Normal phones keep `width=device-width`; desktop browsers ignore the
tag. When the screen changes under an open page (the phone is unfolded), the
tag names the fitting scale once so the browser zooms out to the whole page.

A normal phone gets the page at its own width, so nothing may be wider than
the screen: one row that does not wrap makes the whole page wide and small.
At 760px and less (`app.css`) the text of the hand grids is sized by the grid
(`cqw`), since a cell is under 30 px there. Check new rows at 390 and 320 px,
and at 844 and 960 px too: a phone on its side and a window on half a screen are
past the phone rules, and Browse's row of buttons lost WHY there once
(`node tools/test_widths.mjs`).

A tapped hand opens the combo popup and fills the tiles under the grid. At
480px and less those tiles stand two in a row and take the compact names of
the actions (`tileAction` in `browse.js`, for the columns of BLOCKERS too), and
the popup's go from three to two in a row when their numbers would be cut
(`fitTiles` in `tip_place.js`).
A new column on a tile needs a look at a hand of 12 combos at 390 and 360 px:
the last column, the EV, is what goes first. Under the grid three tiles in a
row also take the compact names in a window of 1,280 px, where the panel is
under 570 px wide.

## Windows of a laptop

Between a phone's layout and about 1,400 px nothing may stick out of the
window either. The right end of the top bar holds the most: the solve button
(longest: REBUILD & SOLVE) or STOP, the state (longest: a My Hands check), the
share switch, the note to restart and the version. Up to 1,270 px it takes two
lines of 326 px inside the bar's 46 px, wider windows only while the note to
restart shows; a new button there has to fit those two lines. The list of My
Hands needs 965 px, so up to 1,260 px the sessions stand in a row above it.
When you change either, look at 981, 1,100, 1,270, 1,280 and 1,440 px in every
state, the height too: a third line cuts STOP off without making the page wider.

## The page opens on the Preflop Lab

The page opens on the Preflop Lab (the user's wish, 2026-12-03), whatever the
server holds: `web/js/start_tab.js` (`node tools/test_start_tab.mjs`). Only a
refresh of the page keeps the tab it was on (kept in `sessionStorage`, read
with the navigation type `reload`), and a `/#line=...` link opens Browse.
Do not send a fresh open to another tab because a solve is finished.

## Where Browse's numbers come from

With two players a decision, the list of next cards and the best answer to a
player are worked out by `Solver::values` (`crates/solver/src/values.rs`): both
players and every action in one walk, eight pots at a time. It has its own copy
of the solver's showdown and fold sums (`game.rs`), so a change to those goes
into both. `cargo test --release -p solver --lib values::` compares it to the
last bit with the plain walks of `best_response.rs`.

## Browse while a solve runs

Browse opens by itself once per solve, when the solve is within 1.5% of the
pot (`OPEN_AT`; at the solve's own target when that is coarser), and the solve
goes on underneath. The rules are in `web/js/live_solve.js`
(`node tools/test_live_solve.mjs`), `app.js` and `browse.js` only act on them.

- Only from the Setup/Solve Postflop tab and only for a solve started there on
  this page (`browseOpener`). On another tab when it gets close, or in Browse
  already: never for that solve. Typing, a changed setup, or a click, key or
  scroll in the last five seconds: it waits, and gives up when the solve ends.
- `shown_pct` in the status of two and three players is the accuracy of the
  strategies Browse READS: on the card that is the last check before the last
  copy (`CopyPace`), so it can lag `exploit_pct`. It is null until a new solve
  has something to show, and again once a lock or the trust level changes.
  SOLVE once more starts with the figure of the answer it goes on from.
  `exploit_pct` keeps the last solve's figure until the first check, so do not
  go by it. For the opening one copy may come somewhat sooner
  (`CopyPace::due_to_read` in [solving.md](solving.md)).
- Four players have no `shown_pct`, nor has an older server. The page is then as
  it was: nothing opens, nothing is read meanwhile, no line, and the end of a
  solve is read with the grid dimmed.
- The line over the grid (`liveNote`) names the accuracy of the numbers ON
  SCREEN: `shown_pct` of the last status before they were read
  (`live.shown`). Where the solve is by now stands beside it when that is far
  ahead. After a lock change the line about the locks stands there instead,
  except in EXPLOIT, which needs no solve.
- `Browser.reread()` reads the decision on screen again after each new accuracy
  check, at most a twentieth of the time (a ninth while what is on screen is
  from the start or was four times as far off; on a graphics card, which plays
  on meanwhile, a third from twice as far off), and once when the solve ends.
  Never while a read is under way (`live.reading`): a node of a big flop takes
  seconds, and asked for again at every status the reads piled up. Each made
  the one before it worthless, so nothing new was shown until the end, and a
  flop of 50 seconds took 90, because a read holds the solver.
  To look at it: a flop with wide ranges, Browse opened right after SOLVE.
- `refresh({ still: true })` keeps whose hands, the picked hand, filters, sort,
  typed lock numbers and scroll, and waits while a button is held, or a box is
  typed in or the keyboard is on a control in one of the parts that are drawn
  anew (`handsFull`, with the boxes under the chart; the trust slider is not in
  one). `_refreshGen` moves only
  when the new numbers are drawn: the lock box goes by it, and raised at the
  start it would make LOCK do nothing while a decision is read. `reset()` moves
  it too: an answer about the solve before is never drawn on the new one. A
  plain `refresh()` is for a new node.
- Other sizes at a decision (`this.sizes`) are a solve of their own that has
  ended: with one on screen nothing is read again, and no line shows.
- A best reply that is refused (a big flop of three) does not keep the new
  numbers of the solve from the page.
- `pollStatus` reads the decision again wherever it stops following a solve,
  also one that ended before its first round or with an error, and it follows a
  solve that another window started from the first status that shows it.
- Locks, EXPLOIT and the trust level work while a two-player solve runs. What
  needs a finished one says so: WHY, the turn and river reports, Practice, SAVE
  and a lock with three or four players. DRILL HERE is not there meanwhile
  (`syncDrill`).
- A CPU solve holds the solver for a whole round and takes it again at once,
  so handlers of the two-player session lock through `browse_lock` and the
  solve gives way between rounds (`yield_to_browse`; three players and the
  Preflop Lab have the same). A new handler must use it too: with a plain lock
  a flop node was still not answered after five minutes. A lock can so arrive
  during the last accuracy check. `cpu_solve_loop`, `gpu_solve_inner` and
  `metal.rs` give way once more after it and look for one before they say
  `done`, else the answer would be the one without it. One that comes while a
  finished solve is copied back from a card is left to RE-SOLVE.
- Looking changes nothing in the solve, to the last bit, with locks too:
  `browse_live_tests.rs` and `live_tests` in `multiway_api.rs`.

## The "find best size" box

Browse's "find best size" box (`initBrowseBestSize` in `web/js/best_size.js`)
shows a thin progress bar while its one-board sweep runs. `/api/reports/status`
only says which solve is running (`step`: "size 50% (3/5)", then "refine 62%
(1/3)") and its `seconds` moves only when a solve starts, so the page works the
bar and the minutes out itself (`sweepProgress`,
`node tools/test_best_size_progress.mjs`): finished solves out of sizes +
`refine`, plus the clock inside the running solve. No refinement runs when the
best size is at an edge, so the result can show with the bar near 60%. With a
report waiting behind the sweep the status is soon that one's, so the box goes
by the name in it (`node tools/test_best_size_box.mjs`). Its answer stands at
the decision, and in the tree, it was asked for (`asked`), and is there again
on the way back. The box
and the sweep's Reports view name the players by seat (BB, BTN) when the
sweep's saved `spot.positions` has them, else OOP / IP; the saved name ends in
the bettor's name ("Find best size JsTh6d BB").

## The box that solves on from a decision

The box under "find best size" (`web/js/resize.js`) solves on from the
decision on screen. "Closer from here" keeps the solve's sizes: one solve.
"Other bet sizes" gives the player to act others: one solve per word typed, a
plus puts sizes in one menu. Two players or three. Engine:
`solver/src/resize.rs` and `solver/src/multiway/resize.rs`; server:
`server/src/resize.rs` (`GET`/`POST /api/resize`, `/loaded`, `/stop`, `/node`),
which works on the spot that is loaded, whichever kind it is (`Of`).

Both:

- `branch_at` reads the decision out of the loaded solve and only reads.
  `Branch::spot` builds the tree from the middle of the street (`start_at`,
  `build_from`) with amounts counted from the whole tree's root, so stacks,
  rake, prizes, the raise limit and the donk rule carry over and its EVs can be
  put next to `/api/node`'s.
- The ranges stay as they get there. Never call a number of this box the
  exploitability of the game.
- Refused, with a sentence: an unfinished "Least exploitable" lock, the trust
  dial, a running solve and too little memory.
- Locks above the decision are in the ranges. Those at it and after it come
  along, on every card of their suit group and on no other. Ranges that get to
  the turn untouched can be alike in two suits which the solve tells apart (a
  9d after 9c5s2s), so a branch with locks counts suits as alike only where the
  solve does (`Locks::swaps`, `a_lock_stays_on_its_own_card`).
- How far the loaded play is from perfect is measured at the decision, not
  taken from its whole-game accuracy, and the same way as a branch's own
  (`Branch::worth`: what a player could still gain from here on against the
  other's play).
- Only the newest request runs. A solve that starts, a lock change or another
  spot ends it and its answers go (`ResizeState::forget`, `From::holds`). The
  page also ends a running one on a step to another decision, and shows
  finished answers again when the user comes back.
- SHOW sets `browser.sizes`: `refresh` then reads `/api/resize/node`, with the
  same paths. Everything that reads the loaded solve (locks, WHY, EXPLOIT,
  best size, street report) is off until BACK TO THE SOLVE. A step above the
  decision goes back by itself.
- A graphics card solves it (`crates/server/src/branch_gpu.rs`) from about a
  million entries on, a Mac's GPU from the size at which it takes any solve
  ([metal.md](../metal.md)); what is smaller, and what the GPU does not
  take, is the processor's. The tests `a_decision_of_two_players_is_solved_on`
  and `a_decision_of_three_players_is_solved_on` hold that it gets there as the
  CPU does. They need the GPU they are built for.
- On an RX 9070 XT beside a Ryzen 7 9800X3D (`how_long_a_decision_takes`, to
  0.15%, millions of entries): two players 1.4 in 0.20 s against 0.63 s, 45 in
  0.66 against 3.75; three players 10 in 2.3 against 7.7, 67 in 12.8 against 51.
- It holds the card as a solve does (`card::take`). What ends the work also
  sets `Job::stop`, so a solve that starts waits only until it has left.

Closer from here:

- A solve works on a line as often as it is played. On a flop solved to 0.27%
  the play was at most 0.4% of the pot off where every step on the way is
  taken 5% or more. Behind a step under 1% half the decisions were more than
  1.1% off, the worst 38%.
- After a short rest the row says how far off the play here is (`/loaded`,
  which solves nothing). That is about as much work as Browse's own request
  for the decision, so `measure` does it in four parts, with three players one
  for each who is still in, and lets go of the solver in between: Browse must
  not wait for it. The solve itself starts only with the button, however small
  it is.
- It goes to 0.05% of the pot (`CLOSER`), or to half of what the loaded play
  is off when that is less. There is no setting. At 0.05% the range's shares
  are within 2 points of where they settle, at 0.15% within 6.
- The tree below the decision is the solve's, action for action
  (`the_branch_is_the_same_game_from_every_decision`, one per engine).
- It makes the play right for the hands that get there, not the hands. Behind
  a step taken under 1% (`LEFTOVERS`) those are leftovers: in a closer solve 3
  of 32 such steps were still taken about as often, from 2 to 5% it was 22 of
  26. The row says so and points to NODE LOCKING, as WHY does. A step the user
  locked is their choice and does not count.

Other bet sizes:

- Only the first decision gets the typed sizes, exactly as typed (no added
  all-in). The box must keep saying that it compares sizes at this decision.
- What follows an action that is still there is the solve's own tree, so a
  lock behind it means what it meant and comes along. Refused, before anything
  starts, are a lock on the decision itself and one behind a bet that a menu
  leaves out (`Locks::check`): without it that row would be about another
  opponent than the rest. Say so, never drop a lock. So is a size that is no
  bet there (`some_bet`: `3x` with nothing to raise, `a300` where all-in is
  more): the sizes after it would not be solved.
- Refused too: a line behind a step that is taken under 5% (`rare_step`).
- Accuracy is 0.15% of the pot at the decision. Two rows, or a row and the
  loaded solve, are level when their EVs are closer than the two gaps
  together.
- On the turn and river an open box starts by itself after a short rest, when
  the first size is small enough (`BY_ITSELF`) and no report, WHY or My Hands
  check runs. On the flop it always waits for the button. The server holds the
  newest answers only, and a request that comes by itself takes their place
  only when it starts: a closer solve can have taken minutes.

Three players:

- One who folded on the way keeps the hands they folded with, and those cards
  are gone, as in the solve. So with two left it stays on the three-player
  engine, at about twice the work of the two-player one per round. That one
  knows nothing of the folded cards: on two turns of a rough flop solve its EVs
  were 0.2 and 2.6 chips off in a pot of 139, and on the second it bet 40%
  instead of 28%.
- How far off the play is, is the average of those still in. With all three in
  the page says what "a player could still gain", never "from perfect play",
  and that there is more than one equilibrium. With two left it has the
  two-player words (`threeIn` in `resize.js`).
- Work of a closer solve, in seconds of ONE core of an M1 Max (K72 rainbow,
  200 to 300 hands each, one bet size a street, raises all-in): river 0.1;
  turn 1 with two left, 8 facing a bet, 50 after a check; flop 20 with two
  left, 80 to 130 facing a bet, and after a check 770 to get to 0.15% (760 MB).
  That is 35 to 60 ns per hand, action and round, and 70 to 390 rounds.
- From the click to the answer on an M1 Max, its 10 cores against its GPU (K72
  rainbow, 169 hands each, 460 million entries a round, 60 rounds solved
  before): facing a bet 72 and 82 s against 16 and 19 s, after a bet and a call
  6.5 s against 1.6 s. The flop's first decision takes the GPU 79 s, and two
  other bet sizes there 98 s.
- So the limit for what starts by itself is a twelfth of the two-player one
  (`BY_ITSELF_THREE`), and `/loaded` stays empty where Browse leaves EVs out
  (`MwBranch::quick`): the row then has only its button.
- Every size starts from nothing: `warm.rs` is for two players.
- Under server level 59 the page has no box for three (`canSolveOn`).

Tests: `cargo test --release -p solver --test resize`,
`cargo test --release -p solver --lib multiway::resize_tests`,
`cargo test --release -p server resize::`,
`cargo test --release -p server --test three_player_resize`,
`node tools/test_resize.mjs`.

## What changed between two solves

KEEP TO COMPARE puts the open solve aside; from then on every decision says
what is different from it. Page: `web/js/kept.js` (arithmetic and words) and
"the kept solve" in `browse.js`; server: `server/src/kept.rs`; the same
decision in the other tree: `solver/src/alike.rs`. Two players or three.

- `GET /api/kept`: what is kept, or null. `POST /api/kept` keeps the open solve
  (`{}`) or a save (`{save, players}`), `/api/kept/drop` lets go of it.
  `/api/kept/node {path}` takes a path of the OPEN solve and answers `{id,
  unchanged, differences, why, note, view, same}`: `view` is the kept solve's
  decision in the shape of `/api/node` (or `/api/mw/node`), `same` the place of
  each open action in it. Without a `view`, `why` names the reason in one word
  and `note` in a sentence for the page. Only "missing" is about this one
  decision. Like `/api/resize` it has no `mw` form.
- It is held as the bytes of a small save, in memory and never in `saves/`, so
  its numbers are rounded a little: a decision that read 68.8% can say "was
  68.9%". A build, a load and a solve leave it alone.
- To be read it becomes a solver, which takes the memory of a second solve
  (`room_mb`). That one goes when a solve of any kind starts, while a spot is
  built or loaded (`make_room`, before the memory is counted) and after ten
  minutes of rest, and comes back from the bytes.
- The session's solver is locked only to ask what it solves and where the line
  leads, never while the kept one is unpacked or read. While a solve runs
  nothing is compared; the page asks again when it is done.
- Kept is the solve with the locks it was SOLVED with (`settled`): somebody who
  locks first and then presses KEEP gets the solve from before the lock.
- Decisions are matched by what the actions are, never by their place in the
  list. A bet is matched by its amount in pots of the root, so a 75% bet stays
  the 75% bet in a spot with another pot.
- Compared are spots with the same players and the same cards on the board.
  Everything else may differ and is named in the line above the grid, in the
  words of the setup form (`differences`).

On the page:

- With nothing kept the page is as it was before this came. Kept and hidden:
  only the line above the grid is there.
- The decision is drawn first and the old numbers are added when they are
  there (`readWas`). They belong to one `view` object: an answer for another
  one is dropped. What draws a decision anew has to go through `refresh`.
- CHANGES shows for each hand the action whose share moved most, in points, and
  the one it takes MORE often when two moved about as far. An action that only
  the kept solve has is never shown there: after a change of sizes it would be
  on every hand that bets. One dashed line under the action tiles names it
  ("Gone: Bet 10 (50%), was 16.7%"). Under 2 points a cell says nothing, and a
  hand that gets here under 2% as often as the busiest one has no play to
  compare.
- The bar is as long as the change is big, hollow when it is less often. It lies
  under the name, on a faint track: bars from the bottom up ran through the
  number, and on a phone the number had no other place that is not the name's.
- EXPLOIT has no old numbers (the best reply is no solve's), and neither has a
  decision solved on from (`browser.sizes`).

Tests: `cargo test --release -p solver --lib alike`,
`cargo test --release -p server kept::`,
`cargo test --release -p server --test kept`, `node tools/test_kept.mjs`.

## The README's pictures

`node tools/readme_pictures.mjs` takes the pictures in `docs/screenshots` again,
or only those it is given by name (`browse why`). It needs Node 22 and Google
Chrome, and builds the server when there is none yet (`--server PATH` names
another one; one that is there already is taken as it is, so build it first after
a change of the server). It solves the spots itself, on a server of its own in a
temporary folder with an empty `saves/` (`tools/own_app.mjs`), and cleans up at
the end. All of them take about 6 minutes on an M1 Max with its GPU, and 40 on
three processor threads, most of it for `preflop` and the reports.
Each picture is a small function in `PICTURES`: when a button or a heading it
looks for gets another name, change it there. Look at every new picture before
you commit it, and check README's text for it and the version README names for
the screenshots. The four of My Hands are not in it: they need a hand history.
