# GTOpen change log

What changed in GTOpen, newest first, in plain words. The version you are running shows at the right end of the app's top bar.

## 1.139.1 - 2027-01-02

- On an Apple silicon Mac, BUILD TREE now says when a tree of two players is too big for the Mac's GPU: "too big for the GPU (22.3 GB free): solves on the CPU". Before, the page said "no GPU in use", and it also said so for some big trees that the GPU then solved.
- With three players on such a Mac, BUILD TREE right after you stopped another solve no longer calls a tree too big that fits.
- A hand from My Hands that you open in Browse on such a Mac can now get more bet sizes, because GTOpen counts more exactly what fits the GPU.
- While the GPU gets ready for a solve, the line under SOLVE no longer says "CPU". This also goes for graphics cards.
- Refresh the page to get the last one. The rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.139.0 - 2027-01-01

- Preflop Lab: new games count the cards of players who folded. Players mostly fold low cards, so the ones still to act hold high cards more often, and a late raise gets called more often. It matters most for the blinds with short stacks: with eight players, 10 bb each and only all-in or fold, the small blind goes all in with 67% of its hands after everyone folds, not 71%. The tag under 4 · MODEL says what a game counts. A saved game keeps its answers: press BUILD GAME for one with folded cards.
- Preflop Lab: open a folder of your own preflop ranges, as PioSOLVER keeps them, one `.txt` file per action. Pick **PioSOLVER folder…** under "Ranges from", then follow the hand action by action, as with a solve. **copy range** takes a range to Setup with every single combo.
- Preflop Lab: set who may limp and who may cold call by clicking the seats, right under the raise settings.
- Preflop Lab: games where nobody posts a blind and everyone pays the same ante. Set the small and the big blind to 0 and the ante to what everyone pays. For 3 to 9 players.
- Preflop Lab: one row above the hand grid, as wide as the grid, holds Strategy or EV, how far to trust the numbers, **node locking** and **copy range**. The grid no longer moves when a solve starts or ends.
- Preflop Lab: on an NVIDIA or AMD card, big tournament and side games, games with different stacks and games where you trust a read on a player are solved a part at a time when they do not fit in its memory. Until now they went to the processor. On the AMD card we tried, rounds of six-handed games are about 6% faster.
- Four players after the flop: solves can run on an NVIDIA or AMD graphics card, by themselves where the card finishes first. "Solve on" in Setup lets you pick. On the processor they are faster too, because all its cores share the bets of the first street.
- Three players after the flop: faster on a graphics card and on the processor, also on a river. On the same AMD card, spots with tournament prizes or a side game and rivers with very wide ranges take a quarter to a third of the time, and small spots as long as before. On a few flops the accuracy improves less evenly from check to check, and such a flop can need some more rounds. Flops build faster and in less memory, and one over the size limit is refused at once.
- Two players after the flop: faster on the processor, turns most of all. On a graphics card a big flop that does not fit in one piece starts sooner, and one that is too big for the card in full detail solves faster.
- WHY in Browse: rest the pointer on a hand, and a small chart shows which of the other player's hands each reason comes from (two players). The key of the colors is a small table now.
- Postflop Reports: the files for a spreadsheet say what the page says, with the average on their first line. The arrow beside FLOPS AS CSV has two more. COMBOS AS CSV has a line for every exact hand of both players on each flop, PIO-STYLE CSV has the columns of PioViewer's report.
- The installed app solves preflop games with different stacks on the graphics card again. Since 1.136.0 it lacked the program for them.
- When a graphics card measures an accuracy that cannot be, GTOpen takes that for a failure of the card and no longer shows it.
- Browse: locking a whole range with **Least exploitable** where that player has only one play no longer moves the solve from the graphics card to the processor. It did since 1.136.0.
- In a seven-deuce game the EVs beside the hand grid also count, for a seat that can check for free, what it pays when somebody else wins with 7-2.
- A skill in the folder `skills/gtopen` teaches AI agents to use GTOpen for you ([the skill](skills/gtopen/SKILL.md)).
- Where nothing else is said, the answers are the same, and saves open and go on as before.
- This arrives the next time GTOpen is restarted (it rebuilds itself). Most of it was built by Atatapupu for the original GTOpen.

## 1.138.1 - 2026-12-31

- The second set of colors, for red-green color blindness, is no longer in the display menu of Browse and the Preflop Lab. Every page shows the usual colors, also in a browser where you had picked the other set.
- Refresh the page to get this.

## 1.138.0 - 2026-12-30

- Browse with two players answers about twice as fast on big flops, with exactly the same numbers.
- EXPLOIT in Browse takes half as long with three players, with the same numbers.
- Linux with an AMD card: `./start.sh` finds AMD's ROCm in more places, where its newest versions install it and wherever `HIP_PATH`, `ROCM_PATH` or `LD_LIBRARY_PATH` point. A copy you unpacked by hand works with `HIP_PATH` alone, and if it cannot be loaded, the page says what is wrong with it. The notes on AMD cards (docs/amd-cards.md) say how to set it up.
- Scripts can set single bets in trees for two players, with `add_line`, `remove_line` and `clear_lines` ([docs/upi.md](docs/upi.md)). A save with such bets opens in the app like any other, and the line under SOLVE says that a rebuild leaves them out. GTOpen before this version cannot open such a save.
- On a graphics card, a time limit in a script (`go 10 seconds`) now counts from when the card is ready to solve.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.137.0 - 2026-12-30

- Two- and three-player CPU solves keep rare actions in full precision when memory allows, improving player model EVs. For older solves, rebuild and solve the spot before applying the model again.
- Scripts can build, solve, save and open three-player spots using UPI.
- Faster hand ranking, restarts after editing a spot, two-player WHY and four-player CPU solves.
- Faster small saves and loads after the flop. Heads-up saves open in full precision when memory allows.
- Two-player solves on supported graphics cards use faster kernels, and three-player solves check for room to copy the answer back.

## 1.136.0 - 2026-12-30

- In Browse, solve a heads-up line more closely, preview its accuracy and undo the result.
- With three players, apply a separate model to each seat and keep your own locked decisions.
- Practice a heads-up spot or a line from the Preflop Lab on fresh flops.
- New heads-up solves use less memory when only one action is possible.
- The Preflop Lab can process several side pots together on supported graphics cards.

## 1.135.0 - 2026-12-30

- In the Preflop Lab, set how often a player folds to a 4-bet separately from a 3-bet. The player adjusts to the raise size, even with antes.
- In a heads-up spot, pin a hand in Browse and open RUNOUTS to see its most common line on each turn and river.
- Point at the accuracy chart to see the result of each check.
- The Preflop Lab comes with smaller files for the same learned flop values.
- Scripts can drive the solver with [solve-cli upi](docs/upi.md).
- Practice skips rare actions even when it has to choose a move from the whole range.
- If a graphics card stops halfway through copying a solve, Browse refreshes suit-equivalent hands before showing them.

## 1.134.4 - 2026-12-30

- With three players, WHY now says “less than 0.1%” when a play is so rare that its frequency could round to 0.0%.

## 1.134.3 - 2026-12-29

- The installed app no longer has a QUIT button in the browser. Wait for saves to finish, then stop gto-server in Activity Monitor on Mac or Task Manager on Windows.

## 1.134.2 - 2026-12-29

- Three and four players: when you press STOP on a large flop, there may be no time to measure the accuracy once more. A save made then no longer comes with the accuracy from just before, which was not quite that of the play in it. It says none, and SOLVE measures it again.
- Browse: SOLVE CLOSER and OTHER BET SIZES stay under a memory limit you set yourself (`SOLVER_MEM_MB`) against a player model too. Its locks are in memory three times then, and were counted once.
- Preflop Lab, node locking against a player model: with one of the model's decisions locked, it folded a wrong share of its hands to the next raise. Its "fold to" numbers are now shares of the hands the lock left it. Before, they counted the hands the model would have had without the lock.
- The same goes for a model you painted some all-in hands into. Those have nothing left to decide, and no longer count among the hands that fold to a 3-bet or call it.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.134.1 - 2026-12-29

- Preflop Lab, node locking: when you make a player play more hands, those hands no longer play at random later on if you had frozen that seat first and then turned HERO on for another one. In an example with three players they lost 2.5 bb each when they faced a 3-bet, and lose nothing now.
- The same goes for a size that player hardly ever uses. When the button was made to open to 14 bb, the extra hands lost 1.8 bb each against a 3-bet, and now lose 0.14.
- UNDO of a lock no longer makes a held player play every hand alike, aces like 7-2 offsuit. This happened when the decision had been locked since the solve began.
- If you have such a game with HERO on, turn HERO off and on again and solve once more. If you froze a seat before you turned HERO on, turn HERO off, unfreeze the seat and solve first.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.134.0 - 2026-12-29

- Setup: hover undo or redo under the range grid to read what it takes back, for example "Undo: clear", and how many steps are left. When you use Ctrl+Z, a short message says it, and whose range it was.
- When you go back to a range from before a spot you opened (a loaded solve, a PioSOLVER tree, or a spot from the Preflop Lab, a report or My Hands), a line under the grid says so. Only that range goes back, the rest of Setup stays as it is. The line is gone once you build or solve with that range.
- Ctrl+Z takes back what you just painted, also when you had typed in a box before that. It went to the box.
- A spot you loaded keeps its ranges exactly as they are when you build it again with other bet sizes. Weights were rounded to a tenth of a percent, so a hand below half of that fell out of the range.
- Preflop Lab, tournaments: a saved game from before the learned flop values is built again as a new game would be. Flops that three players see came out too low there, most of all for the player who calls last.
- Refresh the page to get this.

## 1.133.0 - 2026-12-29

- SOLVE on an opened save now goes on from where the solve was, with two and with three players. Until now it first got worse, an accurate solve up to five times, and then had to win that back. Now it takes 15 to 25% more rounds than if you had never closed it.
- Saves are up to 25% larger for that. A flop that took 18 MB takes 21 MB.
- Saves of the original GTOpen 1.87 open here, and yours open there. Two kinds do not: spots with a bet size that the original does not have ("e" or "a300"), and some spots for two players with millions of chips.
- Solves you saved before open as they were. Solving on from one still gets worse first, so SAVE it again once it is done. A save from this version does not open in an older GTOpen.
- "find best size" works again when you set "trust the read" back to 100%. It told you to turn that off, which you had just done.
- BUILD TREE stays off for a four-player spot that is too big for your computer. It lit up again a moment later.
- When you build another spot or solve on while a big SAVE is still being written, that is no longer shown as saved.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.132.0 - 2026-12-28

- The list of saved solves in Setup/Solve Postflop shows how much room each save takes and from which day it is, for example "K72 btn vs bb · 3 players · 412 MB · 28 Dec". The newest is on top now.
- You can delete a save there: pick it and press "delete". GTOpen asks first, and then says how much room that made. A solve that is open stays open.
- The same for the saved games of the Preflop Lab. Picking a game in that list only picks it now, so that you can load or delete it: press LOAD to open it.
- What a save left on the disk when GTOpen was closed or crashed in the middle of it goes too when you delete that save.
- When Windows cannot delete a save, a report or a hand session because another program has it open, GTOpen says so in plain words.
- Needs GTOpen restarted.

## 1.131.0 - 2026-12-28

- Player models fold more to a flop bet. The number they have for the flop is the fold to a bet of 40% of the pot now, which is what players bet today. It counted as the fold to 60%, the usual bet of 2009. A model with 44% there folded 30% to a third of the pot, where CoinPoker's players of 2025 fold 40%. Now it folds 40% to that, 50% to half the pot and 66% to a pot-size bet.
- The measured types from HandHQ ("Data · Nit", "Data · TAG" and so on) fold as before: their number for the flop is lower by as much as the smaller bet makes. They raise a flop bet a little less often.
- The models you saved play differently from the next time you put one on a spot or run a report against it. Two kinds fold too much on the flop now, so make them again: a player you made from one of those types, also on a seat of a saved Preflop Lab game, and a model you made of your opponents in My Hands. A solve that has a model on it keeps it as it was, also after you load it.
- Browse while a solve runs: the line over the grid now says how accurate the numbers are that you see, and how far the solve is by now when that is much further. It named the solve's own accuracy. LOCK works while the page reads new numbers; until now a press in that moment did nothing. In EXPLOIT the grid no longer goes grey each time.
- A lock or a level of trust that you set just when a solve gets to its target is in the answer now. The solve could end as done without it.
- While a solve runs, WHY and the turn and river report buttons say that they wait for its end.
- With other bet sizes from the box under "find best size" on screen, SOLVE leaves them there. A few seconds later you were thrown back to the solve with an error message.
- DRILL HERE goes away when you change a lock, until you solve again: it graded you against the play from before the lock. When another spot was opened in the meantime it deals nothing and says so.
- Needs GTOpen restarted. Most of this comes from the original GTOpen 1.84.0 to 1.86.0, which has these parts from here and put them right.

## 1.130.0 - 2026-12-28

- In EXPLOIT "copy range" now copies the best reply that the grid shows. It copied the solve's own play. The open menu also follows the grid when you go to another decision, instead of closing.
- My Hands: a hand you type in on your phone while the PC still asks "Delete this hand?" about another one is kept. And when CHECK THIS FLOP ended while GTOpen was not open in any window, the list on the left gets its number when you open the session.
- Reports: when a report was deleted in another window, going to another line of it or picking it in Compare now says that it is not there any more, and the list lets go of it. It said "No such file or directory (os error 2)".
- SAVE also asks before it replaces a save whose name differs only in letters that Windows and macOS take for the same, such as the two small Greek sigmas.
- Refresh the page to get this, and restart GTOpen for the words about a deleted report. Most of it comes from the original GTOpen 1.81.1 to 1.83.3.

## 1.129.0 - 2026-12-28

- A player model you put on an opened solve plays as it would on the solve itself. SAVE wrote 0 for everything a hand does less than about once in 2,000 times, and a model cannot raise a 0. So after LOAD the same model could fold, bet or call up to 13 percentage points more or less than before SAVE. Saves of two players keep how rare such a play is now, which makes them up to 5% larger.
- Solves you saved before open as they were. Solving on does not bring back what is missing, so solve such a spot again before you put a model on it. A save from this version does not open in an older GTOpen.
- Preflop Lab, tournaments with different stacks: when a short stack is all in and two others call, those two can still play on against each other. That is priced as a flop of two players now, not of three, so calling behind an all-in and a call costs a little more. With 4 bb all in on the bubble and three stacks around 30 bb, the big blind called there with 4% of its hands and now never does. Its all-ins went from 6% to 8%.
- A tournament game with such stacks that you saved before opens with its ranges, but without its accuracy. Press RE-SOLVE to bring it up to the new prices.
- "copy range" in Browse and the Preflop Lab lets you choose what to copy for an action. "range" is what is left of each hand after it, as until now. "strategy" is how often a hand takes it once it is here: 55 that is opened 43% of the time and then calls 70% of the time is 0.3 in the calling range and 0.7 in the strategy. Thanks to mainpok, who asked for it at the original (issue 413).
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.128.0 - 2026-12-28

- My Hands: on the river, wherever you could bet, the opened hand has a new block, SIZES, as in the original GTOpen 1.80. It compares a check, 25, 50, 75, 100 and 150% of the pot, all-in and your own bet, and shows:
  - how much more each size earns with your cards than a check, and what your choice gave up against the best one. Sizes that earn about the same all read BEST.
  - what the other player folds, calls and raises against each size, by kind of hand.
  - what each size earns as the one size of your whole range, and a chart of which of your hands like which size.
- The list of mistakes counts as before: a size that earns less does not add to what a hand lost.
- On a flop that three players took, the river has SIZES too once one of them has folded.
- A bet that the solve hardly ever makes can cost another amount in SIZES than in the list. A line under the block then says where the difference comes from.
- Hands you check from now on have it. A hand you checked before gets a SIZES button that solves its flop again.
- My Hands, flops that three players took: beside CHECK there is a tick, "include 3-player flops", as in the original GTOpen 1.81. It is on, as until now. Take it away and a check leaves these flops out, since they take longest. Each such hand then has a button of its own, CHECK THIS FLOP, that solves just that one.
- A session you checked before GTOpen solved such flops no longer has to be checked again from the start: open the same game in the Preflop Lab and press CHECK THE REST, or CHECK THIS FLOP on one hand.
- A check with many such flops gets going sooner. How big they are is worked out now, where each one was built first just to see.
- ODDS with three players still in has EQR too. It can be well under or over 100% there, since one of the others can still fold or call behind you, and the tip on it says so.
- ODDS on a decision that was not checked showed MDF for a bet made into two players when one of them had folded before you. The two share the defending, so that number was wrong, and it is gone.
- Turn and river reports made after you locked a play or gave a seat a player model say more about it: how the locked play mixes, the name of the model, and that the solve was not run again since, when that is so. One made after you took a lock away says so too, until you solve again.
- When a check stops with an error while you look at another session, the message names the session it is about. Until now it showed as if it were about the one on screen.
- Four players: a turn is done a little sooner. On seven turns it took about a tenth fewer rounds to the same accuracy.
- Needs GTOpen restarted.

## 1.127.0 - 2026-12-28

- Four players after the flop (beta), as in the original GTOpen 1.79. Setup/Solve Postflop has a 4 beside 2 and 3 under "Players": one range and one stack for each seat, side pots, rake, and tournament payouts with or without bounties. Thanks to Atatapupu, who built it.
- It runs on the processor and is made for turns and rivers. A river takes seconds, a turn seconds to minutes. A flop needs far more memory and time, so keep it to short stacks and one bet size. Setup says how much memory the spot needs before you solve, and when it is too big for your computer.
- Browse Postflop shows all four ranges with strategy, EV and equity, and EXPLOIT for each seat against the other three. NODE LOCKING takes percentages for the whole range or single hands you pick. With tournament payouts EV and EQR are counted in prize money, as with two and three players.
- Not there for four players yet: WHY, find best size, other bet sizes, the reports, Practice, and what changed between two solves.
- Saving a four-player solve keeps its locks. Such a save does not open in an older GTOpen.
- My Hands and Practice, ODDS: when you face a bet on the river or an all-in, no betting is left after your call, so EQR is under 100% only because of rake. The EQR line says so now ("40% equity × 97% after rake = 39% of the pot"), and the tip on EQR says about how many bb of the pot the rake takes.
- A turn or river report and Find best size say so when the solve they come from has tournament payouts.
- When you ask for another spot while a save is still opening, the spot waits for the save and then takes its place. Until now the save could take the place of the newer spot.
- It arrives the next time GTOpen is restarted.

## 1.126.0 - 2026-12-28

- ODDS in My Hands and Practice, for tournament hands: how often a call and a bluff have to win, and how much of your range has to go on, are worked out in prize money now, bounties included. The line beside each number has the sum in chips and what the prizes make of it: with "25% in chips, +6% for the prizes" a call has to win 31% of the time.
- EQR is there for tournament hands again, counted in prize money. The lines add up as they do in a cash game: what you get less what you need is what the call makes more than the fold.
- The pot odds that Practice shows before you answer follow the same sums.
- Tournament hands you checked before show the sums in chips, as until now. Press ODDS under the opened hand to add the rest. It solves that hand's flop again.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.125.1 - 2026-12-28

- In a seven-deuce game a fold reads 0.00 after the flop now, as in every other game. Until now all EVs there were a little too low, by what giving up the pot pays the other player's 7-2. EQR goes by what winning the pot is worth with the prize in it.
- ODDS in My Hands and Practice, for tournament hands: what a call makes more or less than a fold is told in prize money, and pot odds, MDF and how often a bluff has to work are marked as sums in chips. The EQR and the share of the pot that stood there mixed the two, so they are gone.
- Reports: comparing two reports where only one has tournament payouts shows no EV change, since one counts prize money and the other chips. With payouts or a side game, reports on bet sizes and the best size box tell EVs in bb and not as a share of the pot. The bars of a turn or river report also show EVs below 0.
- Trust the read says what its EVs are counted in, and shows the worst case in a winner-take-all tournament, too.
- A solve that the command-line tool saved with a raise limit of its own no longer says "SETUP changed" though nobody touched it. SOLVE then built the spot anew, and the solution, the locks and the player model were gone.
- Loading a solve, or solving again, at the very moment WHY finishes its work no longer leaves WHY's copy of the old solve in memory.
- This is what was missing here of the original GTOpen's versions 1.78.1 and 1.78.2. Thanks to Atatapupu, who found and built it there (issue 346, pull requests 385 and 390).
- How to play is the same as before, so there is no need to solve a spot again. Reports made before keep their EVs until you make them again.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.125.0 - 2026-12-28

- Seven-deuce after the flop, for two players, from version 1.78.0 of the original GTOpen. A flop you send to Setup/Solve Postflop from a seven-deuce game in the Preflop Lab is solved with the prize now: 7-2 bluffs far more often, and the other player calls a little more.
- Setup says what winning with 7-2 pays, with a box to solve the flop without it. The spot's line at the top of the postflop pages shows the prize, the bb values include it, and saving, locks, reports and WHY work with it.
- My Hands and Practice solve the flops of two players from such a game with the prize as well.
- A flop for three players is still solved without the prize, and the page says so.
- It solves on the processor, on a graphics card and on a Mac's GPU. Flops without the prize give the same results as before.
- A save with the prize does not open in a GTOpen from before this version.
- On Browse the arrow of an action goes on from the decision you see. While the next decision was loading, a second click went two decisions on. DRILL HERE, the turn and river report and the cards to pick follow the same rule.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.124.0 - 2026-12-28

- Seven-deuce in the Preflop Lab, from version 1.77.0 of the original GTOpen. Pick "Seven-deuce" under "Side game", type what each player pays, and say whether suited 7-2 counts and who pays: everyone dealt in, or only the players who did not fold before the flop.
- The solve pays the prize in every pot: when everyone folds, when the players are all in, and after the flop. With a prize to win, 7-2 bluffs its way to far more pots than its cards deserve, and the numbers for that come from solved flops.
- Setup/Solve Postflop does not have it: a flop you send there is solved without the prize, and the page says so. So are the flops that Practice and My Hands solve from such a game.
- It solves on the processor, on a graphics card and on a Mac's GPU. Not for tournaments. Games without it give the same results as before.
- LOCK on Browse locks the decision you see, with two players and with three. Clicked while the next decision was still loading, it locked that one instead. After BUILD or LOAD the lock box is gone until the new solve is on the screen.
- The OLD SOLVE note is now also there when you open a save whose last lock was never solved, when another window set the lock, and when you stop a solve before it has taken the lock up. The next SOLVE then still adjusts to the lock.
- EXPLOIT shows the best action on lines the other players hardly ever take. Actions many chips apart were shown there as equally good.
- The lock box no longer counts hands that hold a card of the board.
- A SOLVE or a lock you click just before another spot opens is not done to the new spot, and the page says so.
- Three-player solves with locks that were saved in the original GTOpen open here, locks and all. A save with damaged locks is refused, and the page says why.
- When you pick a Preflop Lab setting that the running program does not know yet, the page asks you to restart GTOpen. It showed an error for developers.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.123.0 - 2026-12-28

- Undo and Redo for locks in the Preflop Lab. The buttons are in the LOCKS line above the chart, and Ctrl+Z and Ctrl+Shift+Z do the same as on Browse. One Undo brings back everything "clear all" removed. Back at the locks the game was solved with, its accuracy counts again and there is nothing to solve.
- If GTOpen was started again while the Preflop Lab was open, the page says so now and keeps your setup, the players on the seats and HERO. SOLVE builds the game again, or you open your save. Until now SOLVE only said "no preflop game built yet", until you reloaded the page.
- If another window opens a preflop game, the Lab says that, too, and either shows you that game or builds yours again. It asks before it closes a game that is not its own. Until now a SOLVE or a lock in the first window went to the game of the second one.
- A seat you froze stays marked as frozen when you reload the page, or open a save, with HERO chosen. It showed as "Solver" until now and played that way once HERO was off.
- A scenario picked after opening a game from before 1.122.0 starts a game that values pots of three players exactly. It took over the estimate of the older game.
- This is what the original GTOpen's 1.75.0 brings that was missing here. It has locks in the Preflop Lab now as well, made another way, and saved games with locks open in both. Thanks to Atatapupu, who built it there (pull request 377), and to mainpok, who asked for locks (issue 312).
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.122.4 - 2026-12-28

- Deep preflop games without learned flop values reach the accuracy you ask for on the processor. Some stopped short of it, however long they went on: a three-handed 200 bb game stayed 0.0046 bb off, a four-handed one 0.015 bb. The solve skipped lines that nobody takes at the moment, and what it knew about them grew old. Both get to 0.0005 bb now.
- Where the skipping did no harm, such a game can take up to half as long again now: a six-handed 100 bb game with limps needs 13 to 16 seconds for 0.005 bb on an M1 Max, and needed 10. The other eight games we timed get there about as fast as before, or faster.
- New games have learned flop values and have never skipped anything. Neither have graphics cards and a Mac's GPU.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.122.3 - 2026-12-28

- The Preflop Lab valued some hands wrongly in pots of three players since 1.122.0: hands with a card of a pair that both opponents hold nearly all the time. Aces against two players who hold little else than aces could come out half a pot too low, or too high. In deep games without learned flop values that changed decisions, too: in a three-handed 200 bb game the big blind folded aces to an all-in and a call, which it took for a loss of 54 bb where it makes 58. With learned flop values we found wrong numbers, but no wrong decision.
- Games you solved since 1.122.0 show the right values as soon as they are open here. RE-SOLVE puts their strategies right.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.122.2 - 2026-12-28

- Solves you saved with the original GTOpen open here with their "trust the read" level, after the flop and in the Preflop Lab, and go on from there. The original keeps the level since its version 1.74.3. Three-player solves with different stacks that it saved since 1.74.2 open as they were solved, too.
- Saved solves of two and three players have another mark at the start of the file once more. The original has begun to use the one from 1.122.1 for something else, so each program could take a save of the other for the wrong kind. The new marks are ones that the original does not use, and this program reads both.
- Everything you saved opens as before. A GTOpen from before this version cannot open what you save from now on, so update every computer you share saves with.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.122.1 - 2026-12-28

- Saved solves of two players have another mark at the start of the file. The original GTOpen uses the old one for solves with a side game, so it took a solve saved here for one of those and stopped with an error that did not say why. It says now that it does not know the file.
- Everything you saved opens as before, and so do solves saved with the original. A GTOpen from before this version cannot open what you save from now on, so update every computer you share saves with.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.122.0 - 2026-12-28

- The Preflop Lab works out pots that three players can win exactly: all three hands and the board are dealt from one deck, over every deal there is. Until now those pots went by an estimate that was off by 1.4 to 3.3% of the pot on average, and by far more where three strong ranges meet. In a six-handed 100 bb game aces that 3-bet and then see an all-in and a call were told that calling makes 71 bb. It makes 129.
- This is on for every new game, tournaments, antes and side games too, on the processor, on graphics cards and on a Mac's GPU, and a solve takes about as long as before. The box "exact 3-way equity" is gone. It did this until now, took minutes the first time and slowed a solve down.
- What changes in your ranges: how often a seat opens or folds hardly moves, on average by 0.03 points in a six-handed 100 bb game. The big blind calls a little more behind a raise and a call (28% instead of 24% after a button open and a small blind call). A single hand can play quite differently where a third player is in the pot, above all when it faces an all-in or a big re-raise.
- Pots with four or more players still go by the estimate, and flops three players see by the learned values as before.
- Games you saved keep the numbers they were solved with. RE-SOLVE goes on with those, and BUILD GAME starts a game with the new ones. The small tags under "4 · MODEL" say which a game has.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.121.2 - 2026-12-28

- The Preflop Lab solves games of six and more players two to five times as fast on a computer without a graphics card. On a Ryzen 7 9800X3D a six-handed 100 bb game is within 0.005 bb after 12 seconds instead of 26, an eight-handed 25 bb game after 4 instead of 20.
- It works out roughly what hardly ever comes up, and more closely than before what matters. The accuracy you ask for means what it always did. A game that is solved again can come out a little different where two actions are worth nearly the same.
- Solves on a graphics card and on a Mac's GPU go on as before.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.121.1 - 2026-12-28

- Flops, turns and rivers with two players solve faster on a computer without a graphics card. A round takes about a sixth less time, on the river a third less, and an accuracy check about a quarter less. On a Ryzen 7 9800X3D a flop of 1.35 million spots takes 0.26 seconds a round instead of 0.31. The answers are the same to the last digit.
- With a graphics card it helps where the processor still does the work: SOLVE CLOSER and OTHER BET SIZES at small decisions. On a Mac that is small spots of any kind.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.121.0 - 2026-12-28

- Tournaments in the Preflop Lab: you can type every stack at the other tables, not only their average. "35, 22, 3x18" is five players, three of them with 18 bb. A saved game shows its list again.
- As many different stacks as you like work now, in the Lab and after the flop. Until now nine players at the table and more than ten different stacks elsewhere were refused.
- Making a tournament game is four to six times faster. On a Ryzen 7 9800X3D a bubble with 144 players elsewhere and eight different stacks at the table takes 0.35 seconds instead of 1.9. The prizes are the same as before.
- On a phone the Lab's page no longer scrolls sideways a little.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.120.0 - 2026-12-27

- Side games, from version 1.74.0 of the original GTOpen (pull request 370). The Preflop Lab's form has a new list, "Side game", for cash tables that play one on top of the pots:
  - Stand-up (also called the nit game): win a pot and sit down, and the last player standing pays everyone. Type what the loser pays and click who is still standing.
  - Squid: every pot wins a squid, and whoever ends the round without one pays the others. Type what a squid pays and how many each player holds. Rounds of a fixed length and a higher price for several squids are under "More squid rules".
  - Prize for one seat: money only that seat can win, by winning the pot, such as a prize for the small blind.
- GTOpen works out what winning the pot is worth to each player as the round stands, shows it on the form, and counts it in every pot of the solve. It works with rake, antes, straddles, different stacks and "trust the read", on the processor, on a graphics card and on a Mac's GPU.
- A flop you send to Setup/Solve Postflop takes the side game along, for two and three players. A box there solves the flop without it. The EVs have the side game's money in them, and a fold is still 0.
- The rest of GTOpen counts it too: WHY, reports, SOLVE CLOSER, OTHER BET SIZES, KEEP TO COMPARE, Practice, and My Hands when you check your hands against such a game. ODDS and the pot odds in Practice take it as part of the pot. With 15 in the pot, 6 to call and 4.5 to win in the side game, a call needs 24% and not 29%.
- A save with a side game does not open in an older GTOpen, which would have dropped the side game without a word. What version 1.74.0 of the original saved opens here, side game included.
- With a big side game the weakest hands of a range are close to break-even, and GTOpen's flop values are a little too kind to them. Read the bottom of those ranges as somewhat too loose.
- Two simplifications. Every player is taken to win the later pots of the round equally often. And a hand history does not say who was still standing, so My Hands checks every hand with the round as it stands in the Preflop Lab's game.
- Not for tournaments, and the seven-deuce game is not in it yet. Share Solves leaves out flops with a side game.
- Reports with tournament payouts: EQR in turn and river reports, and at the first decision of a flop report, now goes by the prize money that winning the pot brings, as everywhere else. It went by the chips in the pot. Make such a report again to get it.
- Games without a side game give the same results as before.

## 1.119.6 - 2026-12-27

- Preflop Lab on a Mac: games with learned flop values solve faster, at the same accuracy. On an M1 Max an eight-handed game at 25 bb takes 4.8 seconds instead of 8.3, a six-handed 100 bb game 9.8 instead of 12.7, and a larger one with limps and two sizes to open 36 instead of 46. Four players at 40 bb take half a second instead of one and a half. A tournament on the bubble gains the least, about a tenth.
- How: the Mac's graphics now work out what the flops are worth themselves, in a few thousandths of a second, or a few hundredths in a big game. So that is done every 5 rounds, as on a graphics card. Until now the processor did it, every 25 rounds.
- With "trust the read" below 100% the processor still does it, and a solve takes as long as before.
- Solving a game again gives slightly other numbers than before, just as close to the answer.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.119.5 - 2026-12-27

- Preflop Lab on a computer without a graphics card: working out what the flops are worth, which happens every 5 rounds, takes about half the time. On a Ryzen 7 9800X3D that is 7 thousandths of a second instead of 15 in a six-handed 100 bb game, and 2 instead of 10 in an eight-handed one at 25 bb. A whole solve gets 2 to 5% shorter. The answers stay the same.
- With a Mac's graphics it helps more, because the processor works out the flops there too.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.119.4 - 2026-12-27

- AMD cards on Windows: a solve that needs much of the card's memory no longer crawls because other programs hold some of it. With nothing but the desktop open, a two-player flop of 12 GB took 434 ms a round on a Radeon RX 9070 XT. It takes 99 now, with the same answers.
- Why: what the desktop, a browser or a game holds lies all over the card's memory. A solve needed large gaps between, and whatever found none went to the computer's own memory without a word, where the card works about ten times slower. GTOpen now fills the small gaps too.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.119.3 - 2026-12-27

- Preflop Lab with learned flop values: a solve takes about half the time again, at the same accuracy. A six-handed 100 bb game is done in 4 seconds instead of 7 on a Radeon RX 9070 XT, and in 19 instead of 30 on a computer without a card (Ryzen 7 9800X3D). An eight-handed game at 25 bb takes 2.3 instead of 5.1 seconds on that card, and 13 instead of 32 without one. The accuracy checks come on top, about half a second on the card.
- How: what a flop is worth depends on the ranges that see it, and those change while the game solves. The value of every flop is worked out again every 5 rounds now, it was every 50.
- With a Mac's graphics it is every 25 rounds, because the processor works out the flops there. An eight-handed game gains about a quarter, a six-handed one hardly anything.
- Solving a game again gives slightly other numbers than before, just as close to the answer.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.119.2 - 2026-12-27

- This version brings what the original GTOpen has repaired in its versions 1.73.8 and 1.73.9 and made faster in 1.73.11 and 1.73.12; what its 1.73.10 repairs was here already. Thanks to Atatapupu, who did most of it (pull requests 354, 360 and 366).
- Preflop Lab: tournament games solve faster on a graphics card. The original measured it on an NVIDIA Tesla T4: a round of an eight-player final table with bounties at 20 bb takes half the time, of a mystery bounty game a quarter. A part of that gain was in this version already. On a Mac's GPU a round takes 4 to 10% less time (measured on an M1 Max). The answers stay the same.
- Preflop Lab: games with "exact 3-way equity" switched on solve four to thirteen times faster on a graphics card (measured by the original on the same T4), with the same answers.
- After the flop, STOP right after you set a lock, a player model or the "trust the read" dial keeps the solve. When a graphics card or a Mac's GPU was solving, the strategy could be gone, or no accuracy was shown. With three players the accuracy shown after STOP now counts what the last round changed.
- Reports: a report you ask for while My Hands checks your hands waits in the queue and starts when the check ends. It was refused.
- Preflop Lab: a setup with a mistake in it no longer stops the solve that is running.
- WHY and Practice know the position names of a spot you have just built, or whose names you have just changed. They had them only after the spot was saved and opened again.
- Share Solves: solves that wait to be sent go out under the name you have now. After a change of name they still carried the one before, and the pool refused them for good.
- With the extra pool solve of Share Solves switched on, starting a preflop solve or a My Hands check could leave the page without an answer for up to 20 seconds. The pool's solve now also makes room at once for WHY, SOLVE CLOSER and OTHER BET SIZES.
- Names Windows keeps for itself, such as CON or NUL, are refused for everything you save, and new names have 100 characters at most. What you saved under a longer name opens as before.
- Three players: a spot or a save that is too big for this computer's memory is refused before anything is loaded, now also where only its betting tree makes it too big.
- After an error inside one part of GTOpen the other parts still answer. Until now some of them could fail until a restart.
- A two-player flop that does not fit your graphics card's memory takes about 4% less time (measured on an NVIDIA Tesla T4). Spots that fit take as long as before. On the processor and on a Mac's GPU, two-player spots without rake take 2 to 3% less. The answers stay the same.
- What is in the page works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.119.1 - 2026-12-27

- Preflop Lab on an NVIDIA or AMD card: a round of a tournament game takes 13 to 21% less time, and one of a cash game in which the players have different stacks 10 to 12% less. The answers stay the same. Thanks to Atatapupu, who found where the time went (issue 353 of the original).
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.119.0 - 2026-12-27

- Preflop Lab: a solve with three or more players is done two to seven times as soon, at the same accuracy. A six-handed 100 bb game takes 7 seconds instead of 22 on a Radeon RX 9070 XT, and 31 instead of 221 on a computer without a card (Ryzen 7 9800X3D).
- How: such pots are priced on 1,024 sample deals. A round now learns on 64 of them, other ones every time, until the solve is nearly done. Graphics cards did that already, but only for the first part of a solve. The processor and a Mac's graphics did not do it at all. Every check of the accuracy still uses all 1,024, so the number you see means what it always did.
- "Trust the read" under 100% is as fast now. It always used every deal.
- Solving a game again gives slightly other numbers than before, just as close to the answer.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.6 - 2026-12-27

- Three players after the flop with different stacks: a bet of most of what a player can win or lose is an all-in now, as it is with two players. It went by the bettor's own stack only. With 100 bb against two stacks of 20, a bet of 19.5 was no all-in and left half a blind to play for.
- Three players: after an all-in that is less than a full raise, a player who has already acted can only call or fold, as at the table. The solve let that player raise again.
- Nothing changes where all three stacks are the same. With different stacks, build and solve the spot again to get the new answer. Many such spots also need less memory: with 25, 14 and 40 bb, 15 to 23% less.
- Three-player solves you saved before open as they were, and what you solve on from them keeps its old rules. An older GTOpen cannot open a new three-player save with different stacks.
- My Hands: the check of a hand three players took to the flop goes on where a big stack bet most of what the others had left and the hand went on. Where a player raised although a short all-in did not allow it, the check ends and says so.
- A three-player report with different stacks from before this version keeps its numbers, and OPEN IN BROWSE shows its flop from the start. Run it again before you compare it with a new one.
- Thanks to Atatapupu, who found this (issue 347 of the original).
- What is in the page works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.5 - 2026-12-27

- Preflop Lab with tournament payouts: when two players are all-in and split the pot, the split now has its real price. It counted as half a win and half a loss. That is right for chips and wrong for prizes, because in a split nobody goes out and nobody moves up a place. Only games with bounties had it right. Ranges move a little: on a bubble with 10 bb the small blind now shoves 71.9% of the hands instead of 75.4%, and the big blind calls slightly more. Thanks to Atatapupu, who found it (issue 345 of the original).
- A tournament game without bounties that you saved before opens with the ranges you saved, but without its accuracy. Press RE-SOLVE to bring it up to the new prices.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.4 - 2026-12-27

- "Trust the read" is saved now, after the flop and in the Preflop Lab. Load a solve you made with the dial under 100%, also after a restart, and the level, the play and the line about what the read wins and risks are back, and SOLVE goes on from there. Until now such a save opened as if you trusted the read fully, and solving on mixed two games. If you stopped a solve after the flop, that line comes back with the next one. Thanks to Atatapupu, who found it (issue 348 of the original).
- Solves you saved with the dial before this version do not have the level in them. Set it again and press RE-SOLVE.
- An older GTOpen cannot open a save made with the dial under 100%. All other saves stay as they were.
- Browse: the trust level is on the player model's button as soon as you open or refresh the page. It was missing until you went to another decision.
- KEEP TO COMPARE keeps the trust level too.
- What is in the page works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.3 - 2026-12-27

- A solve that comes out exact is no longer taken for one you stopped. That happens only in a very small spot, for example with nearly every decision locked: rounding measured what was left to gain a hair under zero, and the app reads that as "stopped". My Hands ended its check of all hands there, and a report left the board out.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.2 - 2026-12-27

- After the flop with tournament payouts, a fold shows an EV of 0, as it does without payouts. The EVs there mixed prize money with chips: a fold could show +1.32 or -2.67, and a call that loses money could look like one that wins. How the solve plays was right and stays the same, only the numbers you read change. It holds for two and three players: in Browse, EXPLOIT, WHY, Practice, My Hands, the reports and the box that tries other bet sizes. Thanks to Atatapupu, who found it (issue 346 of the original).
- EQR with tournament payouts compares a range's EV with the prize money that winning the pot brings. It used the chips in the pot.
- A report with tournament payouts that you ran before this version keeps its old EVs. Run it again before you compare it with a new one.
- What is in the page works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.1 - 2026-12-27

- This version brings what the original GTOpen has repaired up to its version 1.73.7, and what its pull request 352 repairs. Thanks to Atatapupu, who found and repaired nearly all of it (pull requests 342, 343, 344 and 349 to 352), and to Thomas-MMJ for the smaller three-player spots (338).
- After the flop, playing against a player model: the model keeps its strong hands. A type that folds a lot could fold even top set on the river, because the app reached the fold percentage by giving hands that never fold in the solve the same mix as all the others. That made such players look easier to beat than they are. Lock such a player again and solve to get the new answer. The price: where a player's hands all have one clear play, the model can miss its percentage by some points. The line that appears when you put the model on names the worst miss, as before.
- "Scale" in Node locking after the flop works the same way: hands the solve always plays one way stay as they are. On deep stacks, a player model now also covers river spots that are rarely reached. Those used to be left to the solver.
- Preflop Lab: in games where both blinds post the same (such as $2/$2), the generated player types gave up their blinds far too often against a raise. They now defend like a player with a full blind in the pot. In games with limping, how often a type folds to a 3-bet is closer to the percentage you set.
- Preflop Lab: a player whose whole stack is exactly one big blind (or one straddle) can call all-in when limps are switched off. That player could only fold, aces included. Build such a game again: one saved before this version does not open.
- Preflop Lab: "What this flop is worth (estimate)" counts blockers, as the solve does. On most flops it moves by a few hundredths of a big blind, in big raised pots by up to a few percent of the pot. Raise sizes set for each position work with the general raise sizes left empty.
- Preflop Lab: solving again after you change a seat's model starts with fresh flop values, not with the ones from the game before, and needs fewer rounds. A game saved with HERO on shows the "trust the read" dial as soon as it is loaded. On the pre-solved charts, a line you clicked right after opening the page stays.
- My Hands and Practice: your call or raise is now compared with folding every time. Where the solve's whole range folds less than 5% of the time, the fold was left out, so a call that was worse than folding could show as no loss at all. Hands you checked before get the corrected grade too, with nothing solved again.
- My Hands: the replay's pot, stacks and result are right where the big blind alone pays the ante and where a player posts a dead blind, in files you drop from now on. Files with amounts such as "€1,50" are read, and so are those whose first line starts with a name such as "PokerStars.es".
- On Windows with an NVIDIA card, GTOpen now sees how much of the card's memory is really free. The figure it used left out what your browser, the desktop and other programs hold, so a big solve could be planned too large and spill into normal memory, where it crawls. Such a solve now runs in the memory there is: in smaller numbers, or a part at a time. AMD cards had this already.
- Reports, My Hands and size comparisons solve a flop that does not fit an NVIDIA card whole in smaller numbers there. It used to go to the processor.
- Three-player spots after the flop take a little less of an NVIDIA or AMD card's memory on boards where some suits are interchangeable, such as those with two or more cards of one suit. K♠9♠4♠ with 20 bb in the pot and 90 behind needs at least 1.1 GB instead of 1.4, K♠9♠4♣ 1.7 instead of 1.8. The speed stays the same.
- When only NVIDIA's NVRTC library is missing, which GTOpen needs when it is built from the source code, the Preflop Lab says so.
- Tournament prizes: a flop from the Preflop Lab could be refused when a stack had many decimals, such as 14.3333 big blinds. It solves now, and pays the bounty when that stack is all-in. With payouts on, the shorter player's chips behind and the effective stack must be the same. If you change only one of them, GTOpen now tells you, where it used to solve a game in which nobody could go out.
- Three players: a save somebody else gave you can no longer run hidden code in the page. The code could sit in a seat's name, and ran as soon as Browse showed it. Seat names now lose the characters `< > & " '` and the backtick, as the names of two players already did. And EXPLOIT for a player who has folded no longer fills the grid with 0.00. A hand that needs a card on the turn or river shows no equity and no EV.
- After the flop, a bet that leaves less than a millionth of a chip behind is an all-in. It could add streets of play with nothing left to bet.
- Reports: the progress of a new run shows also on a slow connection. A late reply from the moment before RUN REPORT could keep it off the page until a refresh.
- For programs that use GTOpen's API and for solve-cli: a locked preflop spot can have its own mix of raise sizes for every hand, there is a list of the locks, and one call removes them all. Settings that cannot be solved, such as a pot of nothing, get a plain message. `solve-cli resume` answers locks that changed since the last round, and a mistyped number is an error where it was ignored.
- What is in the page works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.118.0 - 2026-12-27

- Three players: a spot with locks solves on your NVIDIA or AMD card now, as it does on a Mac. Until now one lock was enough to send it to the processor, where a big flop takes many times as long.
- Three players: when an answer is still good after you changed the locks, a graphics card notices and goes on from it.
- My Hands, a flop three players took: a play of yours that the solution hardly ever makes is priced on the graphics card too. With GPU only the check of such a hand used to end there.

## 1.117.0 - 2026-12-27

- Browse: SOLVE CLOSER and OTHER BET SIZES solve on your NVIDIA or AMD card now, with two players and with three, as they do on a Mac. Small spots stay on the processor, which is as fast there. On a Radeon RX 9070 XT beside a Ryzen 7 9800X3D a larger spot takes a third to a sixth of the time.

## 1.116.1 - 2026-12-27

- Preflop Lab: a frozen seat, and one that stays as it is while HERO learns, keeps its own play at a spot you have locked, also when a graphics card solves. Under the lock the card slowly forgot it: after a few solves and UNLOCK the seat could play that spot at random. The processor and a Mac's GPU always kept it.

## 1.116.0 - 2026-12-27

- GTOpen solves on AMD graphics cards: spots after the flop with two or three players, reports, the hands of My Hands, and Preflop Lab games. All it needs is AMD's newest graphics driver. The installed app finds the card by itself once you have installed this version. With the source code, stop GTOpen and start it again: it finds the card and builds itself for it, which takes a few minutes once.
- It was tried on a Radeon RX 9070 XT with Windows 11. A two-player flop is solved about as fast there as on an RTX 3090, and almost 8 times as fast as on the processor of that PC (a Ryzen 7 9800X3D). A three-player turn takes a few seconds. Other Radeons from the RX 5000 series on may work too, and so may Linux with AMD's ROCm, but nobody has tried them yet. [The page about AMD cards](docs/amd-cards.md) has more speeds and a check that says what works on yours.
- Before its first solve an AMD card has to get a few small spots right, and a few small games before its first one in the Preflop Lab. If it does not, the processor solves instead and the page says why. The very first time this takes the Preflop Lab some seconds, and its progress line says "getting the graphics card ready".
- A graphics driver can crash the program that uses it. So a second GTOpen in the background, which you do not see, tries an AMD card first, once for every driver. If it crashes, yours goes on with the processor and says why, and what you have not saved is still there.
- A game or another program may hold part of the AMD card's memory: on Windows a solve works with what is left, in smaller parts if it has to.
- Three players: when a graphics card fails in the middle of a solve, the processor goes on from what the card had found, as it already did with two players. Such a solve ended with an error, on an NVIDIA card too.
- Reports: when a graphics card did not take some of the boards, the line above the report also says why, on every kind of card. It only counted them.
- The top bar says "starting GPU…" until the graphics card has begun with a solve. It said "CPU · iter 0" for a second or two.
- NVIDIA cards solve as before, and nothing changes without a graphics card. The Preflop Lab says "getting the graphics card ready" for an NVIDIA card too now, in the seconds before its first round.

## 1.115.5 - 2026-12-27

- This version puts right what a second look at the changes since 1.72 found. What could lose your work or show a wrong number comes first.
- My Hands keeps what you saved. Two windows that saved one session at the same moment lost it. A file dropped while GTOpen did not answer replaced a session you had checked, and a session begun with a typed hand replaced the one another device began that evening. With a full disk, CHECK ALL AGAIN lost the results of the check before, and a player model or scenario saved over an older one was lost too.
- My Hands: a check no longer mixes two preflop games. It did when another game was opened in the Preflop Lab while the check ran, and when CHECK THE NEW HAND found a game there with as many seats and chips but other raise sizes or another rake. CHECK THE REST and WHY work on the session as it is now, also when another window changed it.
- My Hands: a flop three players took is saved as soon as it is solved, so closing GTOpen during a check loses none of them. A note you write during a check stays on the page, and a session you open during a check shows its own flops and notes.
- My Hands reads more hands right: Ignition, Bovada and Bodog hands with two side pots of the same size, partypoker tournament files with a hand that lacks its button line (it stopped the whole file), and hands PokerStars dealt before ten in the morning, which lost their time of day.
- Preflop Lab: a player model that called a raise of an unusual size folded the wrong share to the next one. A nit that called an open to 4 bb folded 2% to a 3-bet to 12, and folds 44% now. Press RE-SOLVE in a saved game with player models to have the others adjust.
- Preflop Lab: locking a spot again after a solve keeps the play of hands that hardly ever get there. They were locked at random play: a button that folded 95% of them to a 3-bet folded 23% after the second lock.
- Preflop Lab: the EVs on the chart belong to the play beside them. After HERO was switched off they were up to 0.4 bb off until the next solve, and after another window or your phone had locked something or solved on, the old ones stayed. SOLVE no longer waits until they are worked out, which took 15 seconds in a big game.
- Preflop Lab: a saved game that you solve again is no longer called saved after a refresh, so opening another game asks before the new solve is dropped. SAVE offers a name with the stack of the solved game, and the scenario list knows your own tournaments. The model editor says when "fold vs big raise %" is not used.
- STOP no longer leaves the whole page without an answer. While the last accuracy check of a wide flop ran, 20 seconds and more, a few clicks in Browse were enough for that. SOLVE during a SAVE of a big solve did the same.
- A lock set right before STOP, or in the last round of a solve on a graphics card, an NVIDIA card or a Mac's own, counts for the accuracy on show. One solve said 1.70% of the pot and was at 3.59%.
- On a Mac, a spot the GPU has just solved is solved there again after a lock, and so is the next spot of that size. Its memory was counted twice, and big ones went to the processor, several times slower. A GTOpen built with a Rust for Intel processors sees all of the Mac's free memory there, not about a third.
- Practice no longer deals you the seat of a player model, or a decision you locked yourself. It called that play right even when it lost a lot. DEAL uses the solve or the game that is open now.
- Three players with tournament prizes: when two bust in the same hand, the one who had more chips finishes higher. With some stacks it was the other one, or they shared.
- Three players: a solve in big tournament chips, pots of millions for example, that version 1.72 saved opens with the play it was saved with. Opening a save that was cut off no longer closes the solve that is open. A hand that cannot be there shows no EV, and an all-in is called one at any amount (some were shown as "Bet 97.50 (488%)").
- Two players in chips of that size: an all-in could be raised once more by next to nothing, and part of the calls went there. Such a spot has the same choices as in big blinds now.
- Reports: equity and EQR show "—" where a report keeps none, not 0%. A turn or river report no longer keeps cards of another solve that was opened while it was being read. A report in the queue that failed says so and why, instead of "done". Deleting one size's report no longer ends the size run that writes it. Reports against different player models, or with names that differ only in capital letters, no longer replace each other.
- Find best size shows its answer as soon as its own run is done, and only at the decision and in the solve it was asked for. Its STOP no longer stops the report behind it.
- Browse: a save shows as soon as it is open, and the boxes above the grid are always those of the solve that is open. With two windows, "Other bet sizes" and "Closer from here" no longer show what the other window asked for. A finished SOLVE CLOSER stays when you go on and come back.
- Setup: undo no longer leads from the open spot back to the ranges of a new page, the right mouse button no longer paints in the range grid, and SPEED no longer shows the number of the solve before. SOLVE works in a browser whose storage is full.
- PioSOLVER trees: a row without a bet size gets no all-in, raises like 3x say that the re-raises come out larger here, and lines changed by hand in PioSOLVER 3 are named under the ranges.
- Keys: the arrows of the number pad walk the line when Num Lock is off (they could take an action), Escape closes the display menus, and the board can be picked with the keyboard.
- On a phone and in a small window: a tap opens the tips of the solve's numbers, a report shows its views Turn cards, Why and Compare, Browse shows all its buttons, and nothing slides sideways on the smallest phones.
- Another website can no longer stop a solve or throw your locks away through your browser.
- The installed app can still be quit after you moved it on a Mac while it was running, and asks for a restart when you put a newer version over it. On Linux, `start.sh` finds an NVIDIA card's driver also on a computer with a long list of libraries and without `nvidia-smi`; it could build GTOpen without the card.
- What is in the page works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.115.4 - 2026-12-26

- While a big flop is being solved on a graphics card, a PC's or a Mac's own, Browse shows numbers that say something much sooner. It got the solve's numbers once right after the start, when every action still has the same share, and on a big flop the next ones came minutes later or not before the end. Now the first ones come when the solve is within about 10% of the pot, and the next ones when it has got much better. On a three-player flop that takes a Mac 87 seconds, Check and Bet stayed at 50% each until the end. Now Check shows 69% after 33 seconds, 80% after 51 and 85% after 75, and ends at 86%. The solve takes as long as before.
- The line over the grid says how far the solve is by now. On such a flop it kept saying that the solve has just started. It also said that when you press SOLVE once more for a finer answer, although the numbers on screen are good.
- It arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.115.3 - 2026-12-26

- Browse follows a solve that is still running on a flop with wide ranges too. Its chart went on showing the start of the solve, such as Check 50% and Bet 50%, until a few seconds after the solve had ended. The page asked for new numbers every second without waiting for the answer, and that also slowed the solve down: on a Mac a flop that takes 50 seconds took 90. It happened when Browse was open during such a solve. The line over the grid now also says when the numbers on screen are from an earlier stage of the solve.
- This is in the page and works after a refresh.

## 1.115.2 - 2026-12-26

- Three-player spots after the flop solve faster on an NVIDIA graphics card. Working out who wins at the end of a hand took most of the time, and that step now skips cards nobody can hold and looks up less. A round of a big flop takes about a third less time, measured on a rented NVIDIA L4 card. The answers stay the same. Thanks to Thomas-MMJ, who found and built it (pull request 321).
- Three-player flops of middle size solve faster on an NVIDIA graphics card. The quick first pass, which plays a much smaller version of the spot first and starts the real solve from what that learned, now helps these too. Only the biggest three-player flops got it before. Measured on an RTX 5090, to 0.3% of the pot: K♠9♠4♣ with 20 bb in the pot and 90 behind went from 24.3 to 22.5 seconds, K♠9♦4♣ with 30 bb in the pot and 85 behind from 40.4 to 34.5. No accuracy shows while the first pass runs, about 6 seconds there. Thanks to Thomas-MMJ, who proposed it (pull request 322).
- Preflop Lab: games you save here open in the original GTOpen again, also in its version 1.72.2, which refused them. A game saved there after a lock was changed opens here too. Both note in a save whether a lock was changed since the last solve, but in two forms. (A lock restarts the solve there too since that version, built by Alergenic in pull request 328.) Tournament games built here since 1.106.0 are the exception: the original cannot price the flops three players see in them, and refuses the file.
- A solve that starts while another one is still stopping waits until that one has given back the graphics memory. It could find too little of it and solve on the processor instead. The Preflop Lab did wait already; now it also says so, a flop or turn waits for a stopping Preflop Lab, and Macs do the same with their own GPU.
- Three players: STOP in the middle of an accuracy check that takes long ends it at once. It went on for up to ten seconds.
- On a phone, tapping a hand in Browse shows all its numbers. With five combos or more the EV was cut off, and next to a kept solve it was missing. What WHY says about a hand no longer ends below the screen, and the tiles under the grid name the bets ("Bet 33%") where they said "Be…", as do the columns of BLOCKERS. On a laptop's window of about 1,280 px those tiles cut the names too, for a hand of five combos or more.
- The phone part is in the page and works after a refresh, the rest arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.115.1 - 2026-12-26

- Setup: SPEED also shows a number for a solve that is done within a second, such as a river, and after a refresh of the page. It stayed empty there.
- The page opens after you switch between two copies of GTOpen, such as the installed app and a folder of your own with an older version. The browser could mix the files of both, and the page stayed half empty until you emptied the browser's cache.
- The first is in the page and works after a refresh, the second arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.115.0 - 2026-12-26

- There is a second set of colors for people who tell red from green badly. In the usual colors a check and a bet, a good play and a mistake, or hearts and clubs can look the same to them. In the second set blue stands where green was and orange where red was, a fold is grey, and colors that stand side by side also differ in brightness. White text on them reads at least as well as before.
- The switch is in the **display** menu above the grid in Browse, and in a new one above the Preflop Lab's chart: "Colors: usual" or "Colors: for red-green color blindness". It counts for every page: Browse with EV, EQ, WHY and CHANGES, the Preflop Lab, the reports, My Hands and Practice. This browser remembers it.
- Nothing changes for anyone who does not switch: the usual colors are exactly as they were.
- This is in the page: it works after a refresh.

## 1.114.2 - 2026-12-26

- Preflop Lab: SOLVE after a lock that hardly changes anything, such as a spot locked as it was solved, takes a few rounds. It started over every time, which took about as long as solving the game again. A lock that does change the game starts over as before.
- The page also works in a browser that is set to keep no site data. It stopped halfway there: the scenario list and the Practice page stayed empty, and buttons did nothing. What it would remember for next time lasts until a refresh then.
- The first arrives the next time GTOpen is restarted (it rebuilds itself), the second after a refresh.

## 1.114.1 - 2026-12-26

- Preflop Lab: a saved game still reads "saved", under its name, after a refresh of the page. It read "unsaved", as if the save had not worked. It becomes "unsaved" again when you solve on, lock something or change a player.
- Preflop Lab: after a refresh, or after opening a saved game, the scenario list names the scenario the game was built from. It said "Current game (custom settings)".
- Preflop Lab: an opened game says "opened" beside its iterations. It said "stopped", also when its solve had been finished.
- Browse, WHY: the words in the hand grid ("semi-bluff", "eq. denial") are no longer cut off in windows of 1280 to 1440 pixels, and the "?" of the heading stays beside its last word.
- "saved" and "opened" arrive the next time GTOpen is restarted (it rebuilds itself), the rest after a refresh.

## 1.114.0 - 2026-12-26

- Setup, bet sizes: there is a new size, `e`. It bets the same share of the pot on every street that is left, so that the last bet is all-in (geometric sizes). With 100 in the pot and 1,300 behind it bets the pot on the flop, the turn and the river. `2e` does that over two streets, and `e150` never bets more than 150% of the pot. It works for bets, raises and leads, with two players and with three.
- With three players it counts on one caller each time. When both others call, the next bet is a smaller share.
- A solve with this size stays on your computer when SHARE SOLVES is on: the data pool does not know it yet.
- Browse, OTHER BET SIZES takes `e` too, and a PioSOLVER tree with geometric sizes keeps them.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.113.0 - 2026-12-26

- My Hands: the tag and the note on a hand are quicker to reach. Point at a hand in the list and click the small ring in front of its number: a box opens with the five colors and room to write, without opening the hand. On a phone, open the hand and tap the ring beside your seat. It saves by itself.
- The ring becomes a dot in the tag's color, or a small page when there is a note. Point at it to read the note. In an opened hand the note is beside the table; click it to change it. The filter for them is called **Tag** and is there once a hand has one.
- Tags and notes are kept beside the session, hand by hand, so what you mark on your phone while the PC checks the same hands is on both. Deleting a session deletes them too.
- Browse, node locking: a "Least EV loss" lock now lands on the frequencies you ask for. With three or more actions it could stop a little short of them, and in a spot that was hardly solved yet by several points. It is also worked out much quicker.
- This arrives the next time GTOpen is restarted (it rebuilds itself). Until then the page shows no tags and notes.

## 1.112.0 - 2026-12-26

- Setup: the range grid has undo and redo, also with Ctrl+Z and Ctrl+Shift+Z. They take back a stroke, clear, fill 100%, an applied text or a range that came with another spot. Each player's range has its own steps. A slip of the mouse or a click on clear could not be taken back before.
- Setup: beside the number of combos stands what share of all hands the range is, for example "272.0 combos · 20.5%".
- This is in the page: it works after a refresh.

## 1.111.0 - 2026-12-26

- Browse and the Preflop Lab can be walked with the keys of Practice: F folds, C checks or calls, A goes all-in, R makes the one bet or raise there is, and 1 2 3 choose among several. In Browse every action shows its key. ← (or Backspace) goes back a decision, → goes forward again.
- Browse: + and − put the next higher or lower card on the turn or the river and stay at the decision you are looking at, so one press shows how the play changes with the card. Picking another card with the mouse keeps what was played after it too. The line used to end there.
- The keys work with Korean, Russian, Greek or other letters turned on, in Practice and for typing in a hand too. They did nothing there.
- Browse: the FILTER tag on a chosen action no longer covers its name when the actions stand close together.
- This is in the page: it works after a refresh.

## 1.110.1 - 2026-12-26

- Opening a save, a Preflop Lab game or a report that you deleted in another window says that it is not there any more, and the list lets go of it. It said "No such file or directory (os error 2)". Deleting one that is gone already is no error.
- The list of saved solves keeps the one you picked when you save another one.
- On the narrowest phones Setup no longer slides sideways a little.
- The plain words of the messages arrive the next time GTOpen is restarted (it rebuilds itself).

## 1.110.0 - 2026-12-26

- Browse shows what changed between two solves. Press KEEP TO COMPARE, change something (a lock, a bet size, a range, the stacks) and solve again: every decision then says how often each action is taken now and how often it was, for the whole range, for each hand and for its combos, and what the EV of each player was.
- A new view of the hand grid, CHANGES, shows at one look which hands play differently. +23 in the color of a bet means that the hand makes this bet 23% of the time more often than before (52%, was 29%). Click an action to see the change in that action alone.
- The line above the grid says what is different about the two spots, for example "1 lock, was none" or "river bets 33 75, was 50". HIDE takes the old numbers off the page, DROP lets go of the kept solve.
- The kept solve stays while you build, open and solve other spots, until you drop it, keep another one or close GTOpen. A save can be the kept one too: pick it in the list of saved solves and press "compare".
- It works with two players and with three. GTOpen has to be restarted for it (it rebuilds itself).

## 1.109.0 - 2026-12-26

- Macs with Apple silicon (M1 or newer, macOS 13): the Preflop Lab now solves on the Mac's own GPU, cash games and tournaments alike, by itself. With four players or more it is about four to six times as fast on an M1 Max, and the processor stays free meanwhile. The line under the game's settings says where a game will solve; very small games, heads-up with the usual sizes for example, stay on the processor.
- This arrives the next time GTOpen is started with start.sh (it rebuilds itself).

## 1.108.0 - 2026-12-26

- Macs with Apple silicon: three-player flops and turns now solve on the Mac's own GPU too, by themselves: on the Setup/Solve Postflop page, in the flop reports, in My Hands, and with SOLVE CLOSER and OTHER BET SIZES in Browse. On an M1 Max a flop takes about a quarter of the time it took on the processor, and the processor stays free meanwhile. STOP, the time left and the accuracy work as before, and a spot with locks is solved there as well.
- My Hands: a Mac now checks a three-player flop with more bet sizes where the memory allows it, because the GPU has the time for them. The line under the hand says which sizes it was solved with, as before.
- Three players who play for tournament prizes are solved on the GPU too, with bounties or without. That takes it about 1.7 times as long as playing for chips, and it is still three to four times as fast as the processor. A spot that does not fit in the free memory is solved on the processor, as before.
- On a Mac, what a new tree says about the GPU's memory no longer counts the spot that was open before it. After a big one it could say that the processor would solve, although the GPU did.
- Three players: a solve that you let go on and stopped right away is saved with its accuracy again. The save could say that the accuracy was not known.
- "copy range" pressed while Browse or the chart is still opening does nothing now. It ran into an error.
- Preflop Lab: the model editor works while a size in the form cannot be read, "3x" for example. It opened half empty, and nothing could be painted in it.
- Preflop Lab: a decision that arrives after you changed to the pre-solved charts is no longer drawn as one of them.
- Starting GTOpen while it is already running says so and gives the address to open. It first said that it was running, and then that it could not start.
- This arrives the next time GTOpen is started with start.sh (it rebuilds itself).

## 1.107.0 - 2026-12-26

- Browse and the Preflop Lab: "copy range", above the hand grid, copies a range as text: every hand that gets to the decision on the screen, or the hands that take one of its actions, each with how often. Paste it into the range box in Setup or into another program. In Browse only the hands your filters leave are copied.
- This works after a refresh of the page.

## 1.106.1 - 2026-12-26

- On a Mac with Apple silicon, SOLVE CLOSER and OTHER BET SIZES in Browse now solve on the Mac's GPU when two players are in the hand. On a flop that is four to five times faster: on an M1 Max a decision that took 100 seconds takes 21, one that took 35 takes 7. With three players the processor still does it.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.106.0 - 2026-12-26

- Preflop Lab, tournaments: a flop that three players see was worth too little to each of them, so the big blind folded too many hands behind a raise and a call. At a 20 bb final table it now calls a button raise and a small blind call with 21% of its hands instead of 6%, and a cutoff raise and a button call with 18% instead of 10%. Against a button raise alone it plays as before.
- The stacks go in less often when three players see the flop than when two do. The Preflop Lab now counts that with a rate of its own, measured on solved flops, and prices these flops with the three-player net, as in cash games.
- A tournament game you saved keeps the values it was solved with, also when you build it again. Pick a scenario to start a game with the new ones, and solve it before you check hands in My Hands: calls like these were judged by the old values.
- My Hands: a hand that lost 6.35 bb said −6.3 in the list and −6.4 when opened. Both say −6.4.
- The first three arrive the next time GTOpen is restarted (it rebuilds itself).

## 1.105.4 - 2026-12-26

- My Hands: a hand you type in or delete no longer undoes what you added on another device since the page was opened, a phone beside the PC for example. The hand or the note from the other device was gone without a word.
- My Hands: a second file dropped while the first one is still being read could take its place, when both are of the same stakes and the same day. Files are now read one after the other, and every hand is kept.
- Preflop Lab: when you press SOLVE while SAVE is still writing the file, the new solve is called unsaved, as it is, and opening another game asks before it is dropped.
- Preflop Lab: numbers you typed in the lock box stayed there when you built or opened another game, and LOCK WHOLE RANGE used them. The box now starts from the game on the screen.
- Practice: END while a hand was being dealt could leave every later round of your leaks, or of the hands you missed, at "Dealing…" without buttons. TRY IT AGAIN pressed before the solve had answered left the hand without WHY in the list at the end.
- Practice: SHOW IN BROWSE says so when the hand is from another spot than the one that is open now. It used to show the same line in that other spot.
- Reports: with Compare open, a report with another number of players failed to open and left the old comparison on the screen. A double click on RUN REPORT runs one report; a copy with the date as its name went into the queue as well. A report you give no name is named after the time on your own clock, not the one in London.
- Turn and river reports: the table is no longer empty after you sorted it by ALL-IN and went to a decision without that action, and a report you left while it was still being read opens from the list.
- My Hands, OPPONENTS: hands typed in with a straddle are left out, as the note under the table says. When there is nothing to count the view says why, instead of "No hand is checked yet".
- My Hands: a hand whose ending cannot be read from its file says that, and no longer asks for the file again.
- OPEN IN BROWSE from a report or from My Hands says so when something fails on the way, with a RETRY. Nothing at all happened before.
- Setup: when a spot is put there and one of its ranges cannot be read, because GTOpen does not answer for a moment, the ranges of the spot before no longer stay under the new pot and board. They are empty then, and the page says why.
- Setup: after OPEN IN BROWSE the IP tab could be lit while the grid under it was the other player's.
- This works after a refresh of the page.

## 1.105.3 - 2026-12-26

- A build and a save that is being opened wait for each other: BUILD TREE and SOLVE cannot be pressed while LOAD is at work, and the line under them says that the save is being opened. A tree you built and solved in that time used to go away again as soon as the save was there.
- Opening a big save while another spot was solving: that solve could go on behind the save, change the numbers shown for it and not hear STOP. It ends when the save is open.
- Setup shows the spot that is open, also when another browser or a program built it. With two players it showed the last spot of this browser and said "SETUP changed", and SOLVE then threw the open solve away and solved the other spot. A solve whose ranges were written in another way, as `QQ-99, AKs` for example by solve-cli, no longer says so either.
- Preflop Lab: freezing the seat that HERO is on could be refused and clear HERO's chart at the same time, when every other seat follows a player model. A refused change leaves everything as it was, and there the seat now keeps what HERO plays.
- Practice: the list of your last rounds fits a window of 760 to 900 pixels, an upright tablet for example.
- The two repairs of the server arrive the next time GTOpen is restarted (it rebuilds itself).

## 1.105.2 - 2026-12-26

- SAVE and LOAD show "saving…" and "loading…" while they work. A big flop takes a few seconds, and nothing on the page said so. The Preflop Lab's SAVE does the same.
- Preflop Lab: a size box you leave empty now says what that means, for example "all-in". The first scenario on the list is a push/fold game, so its raise sizes are empty: type one if you want to raise less than all-in.

## 1.105.1 - 2026-12-26

- Preflop Lab: in windows between 1,460 and 1,790 pixels wide, which most laptops have, the chart was squeezed to a narrow strip or not to be seen at all since node locking came in 1.94.0. It has its full size again. With the lock box open the letters of a smaller chart fit their cells.
- Windows between about 980 and 1,270 pixels wide: the top bar no longer runs out of the window once a tree is built. STOP, the state of the solve, "Share solves" and the version stand in two short lines at its right end, and the words under the name make room for them. Before, the version and half of "Share solves" were cut off, and the whole page could be pushed sideways.
- The same goes for wider windows while My Hands checks your hands or the note to restart GTOpen shows.
- My Hands in a window up to 1,260 pixels wide: the list of hands fits, so what a hand lost is no longer cut off at the right. Your sessions stand in one row above the list.
- Browse no longer keeps a hand grid that is too wide when you make the window narrower.

## 1.105.0 - 2026-12-26

- Macs with Apple silicon (M1 or newer): two-player flops and turns now solve on the Mac's own GPU, by themselves. On an M1 Max a turn takes about a third of the time it took on the processor, a flop a quarter to a fifth, and the processor stays free meanwhile. Rivers, three players and the Preflop Lab solve on the processor as before.
- It needs macOS 13. On an older system, or when a tree does not fit in the free memory, the processor solves, as before.
- This arrives the next time GTOpen is started with start.sh (it rebuilds itself).

## 1.104.2 - 2026-12-26

- Macs: GTOpen now looks at how much memory is free before it builds a tree, as it does on Windows and Linux. The Preflop Lab turned down every game over 2 GB on a Mac, however much memory it had; now a game may take 40% of what is free, 16 GB on a 64 GB Mac.
- After the flop up to 48 GB were allowed on every Mac, so a big tree could bring a small Mac to a standstill. A tree that does not fit is now turned down before it is built, with the numbers.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.104.1 - 2026-12-26

- Three players with tournament prizes solve about nine times faster on the processor. On an M1 Max with 5 threads one round of a flop went from 17 seconds to 2. Prizes now cost about a quarter more time than playing for chips alone; before it was ten times as much.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.104.0 - 2026-12-26

- Practice has a fourth choice, READ THE PLAYER, and it needs no solve. You watch a stranger for 12, 25 or 60 hands and say which of seven types they are, from nit to maniac.
- You see what you would see at a live table: how many hands they folded, where they limped, raised, called or 3-bet, what they did when they were raised, how they bet and folded after the flop, and the cards they had to show.
- The answer says how likely each type is after exactly these hands, the two or three things that gave it away, with numbers, and what to do against this player. The hands are dealt by the types' measured numbers, the same as in the Preflop Lab's player types.
- You are judged by what the hands say, not by luck: a type they fit about as well is no mistake. A real mix-up has a price in bb/100, and the ones with a nit or a maniac cost the most.
- After ten players you see how many you read right, what your reads cost and which types you mix up. The round stays in the list under LATELY.
- This works after a refresh of the page.

## 1.103.0 - 2026-12-26

- A running solve says about how long it still takes, "about 3 min left", beside the round and the accuracy. With two and three players on the Setup/Solve Postflop page and in the top bar, in the Preflop Lab, in Browse for SOLVE CLOSER and other bet sizes, and in My Hands for a flop that takes a while. It is a guess from how fast the solve has gone so far and shows after the second accuracy check.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.102.2 - 2026-12-26

- Windows: GTOpen builds again. Since 1.99.2 an update ended with an error there instead of a new version. If that happened to you, start GTOpen once more after getting this one.

## 1.102.1 - 2026-12-25

- Three players: STOP ends a solve at once, even on a big flop where one round takes a minute. It used to wait for the round to end and then for a last accuracy check, which could take minutes together. Until then the solve kept the graphics card's memory, and a game you solved in the Preflop Lab meanwhile ran on the processor.
- The last accuracy check is left out when it would take more than about ten seconds. The accuracy you see then is the one measured before, with its round: "stopped · iter 47 · 0.82% at iter 40".
- STOP of a check in My Hands and of a report ends a three-player flop at once too.
- Three players: the round counter goes up with every round. It used to move only when the accuracy was measured, so on a big flop it stood at 0 for minutes. After you lock a decision, the accuracy from before the lock is no longer shown while the solve runs.
- The Preflop Lab waits for a postflop solve that is being stopped, and then takes the graphics card. When a three-player solve is still running there and leaves too little memory, the Lab says so.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.102.0 - 2026-12-25

- My Hands reads Betclic's hand histories too: cash games, Spin & Rush, tournaments and knockouts, as Betclic's own program has written them since December 2024. Betclic sends your hands as a .zip: unpack it and drop the .txt files in it.
- In Betclic's knockout tournaments each player's own bounty is used, because it can be worked out from these files. For the other sites added in 1.101.0 the bounties of the game you have open still count.
- When the big blind was all-in with less than a full blind, calling the blind was counted too small, and so the result of the hand was off. That is right now for hands of every site you add from now on. These hands are listed but not checked, as before.
- Tried on 4,449 real hold'em hands, nearly all of them Spin & Rush, with a few from cash tables and one Smash Knockout. If a file of yours is not read right, please tell us.
- This works after a refresh of the page.

## 1.101.1 - 2026-12-25

- Windows with an NVIDIA card: the Preflop Lab works again on a copy of GTOpen that was downloaded with Git's usual settings for Windows. Git then ends the lines of every file the Windows way, and some of the card's programs, which are put together from parts of other files, could not be put together from those: building or solving a game stopped with an error. How the lines end no longer matters.

## 1.101.0 - 2026-12-25

- My Hands now reads the hand history files of more poker sites, just as the site writes them: Winamax, Ignition, Bovada, Bodog, 888poker, partypoker, ACR and the other rooms of its network, and the iPoker rooms. Cash games and tournaments both work, and you no longer need a converter. PokerStars, GGPoker and CoinPoker files are read as before.
- You can drop files of several sites at once. iPoker's files end in .xml, and the file picker shows those now too.
- GTOpen counts the chips of every hand from these sites: what each player put in, and what the winners took. When that does not fit the file, the hand is listed but not checked, and its note says "the amounts do not add up". A wrong pot would give you a wrong answer.
- Only no-limit hold'em with up to nine players is read. Omaha and other games are counted and left out. Hands with a straddle or an extra blind are listed but not checked, as before.
- Ignition, Bovada and Bodog files show everybody's cards. My Hands keeps yours, and those of players who were still in at the showdown. Nobody's name is kept, from any site.
- In knockout tournaments of these sites the bounties of the game you have open are used, because the files do not say what a bounty was at the start.
- Tried on 7,500 real hands from these sites. Only a few of them were from ACR's files since 2019, and none from the newest iPoker programs. If a file of yours is not read right, please tell us.
- This works after a refresh of the page.

## 1.100.2 - 2026-12-25

- My Hands: a check no longer loses what it found when you open another session while it runs and come back. The session you look at meanwhile keeps its own results on the page too; it used to look as if it had never been checked.
- My Hands: when a check ended while GTOpen was not open in any window, the list on the left kept saying how many flops were left. It takes over the numbers when you open the session.
- My Hands: a session that is open in two windows, on the computer and on the phone for example, keeps the hands you added in the other one when a check starts or ends.
- My Hands, three-player flops with a graphics card under Windows: some flops were solved on the processor or left out although a leaner menu of bet sizes fits the card. The menu now goes by what the card really takes there, and "GPU only" names the memory it needs.
- OPPONENTS: the numbers of ALL SESSIONS follow at once when you delete a session, and a typed hand you correct is counted anew. MAKE A PLAYER MODEL works after that too.
- Turn and river reports: when you go on to another decision while READ THE RIVERS or the reasons for a bet are still being worked out, the numbers of the two decisions no longer mix. Going back reads on where it stopped.
- Turn and river reports: a click on a card opens it in Browse only while the report's own solve is open, and the page says so otherwise. It used to open the same line in whatever solve was there.
- FIND BEST SIZE in a turn or river report: the saved report has the pot in its name and no longer replaces the one for the same card after another line or in another spot. In a tournament it now counts the chips both players have left on that street, not what they had on the flop.
- Reports, Compare: two reports with other tournament payouts or other all-in settings are no longer called the same spot.
- Reports with three players can be saved as CSV: FLOPS AS CSV did nothing there, and the hand classes left out the third player.
- Reports: starting a report while another one is running is refused, but it had already deleted a part of an older report with the same name. The old report stays whole.
- Reports: the warning that a report is too big for your graphics card no longer counts the memory of a three-player solve that is still running.
- Practice: when another spot is opened during a round, the round says so and ends there. It used to go on with hands of the new spot under the old players and board, or to judge a hand by the wrong spot.
- Practice: MDF was too high facing a raise, because only what was left to call was counted. It now counts the whole raise, as My Hands does.
- Browse: a card of a report, or SHOW IN BROWSE in Practice, opens the solve itself again. After SHOW in "Other bet sizes" it could still show the other sizes.
- WHY with a locked play: two turn or river cards that are alike, a heart and a club on a board of spades for example, could show different reasons, and one of them was wrong. They say the same now. "Closer from here" had the same fault in how good it says the play on screen is; what it solves was right.
- WHY: when you went on to another decision, the page could keep saying that something was still being worked out.
- Preflop Lab: a box of the form that is only half filled in, "2.2," for example, no longer stops the page. The end of a running solve was not seen then, and a click on an action did nothing.
- A saved preflop game keeps how far its solve got. LOAD used to forget it: the Preflop Lab said "accuracy not measured", and a game that was stopped early no longer counted as rough. Games saved before this say nothing, until you press RE-SOLVE and save them again.
- Preflop Lab, node locking with HERO on or with a frozen seat: a hand that only your lock brings into the pot went on almost at random. In one example it folded 23% of the time to a 3-bet; now it folds 95%.
- Preflop Lab: freezing the seat that HERO is on holds it as the table was solved. It was held at its best answer to the others instead, or refused right after HERO was chosen.
- Player models with numbers by raise size: where the smallest sizes reach far, "up to 15 bb" for example, an ordinary open to 2.5 was folded to much less often than the number says.
- SAVE also asks before it replaces a save whose name differs only in upper and lower case: Windows and macOS keep the two as one file. This goes for solves, the Preflop Lab and reports; a session in My Hands gets a number.
- A postflop solve that you stopped right after RE-SOLVE against a player model and then saved came back with every hand playing at random. It comes back as it was.
- A solve made with TRUST THE READ under 100% is saved without its accuracy. The dial is not saved, so the number was not true of what you open.
- Three players: a save keeps its name in any alphabet. Letters outside a to z used to become dashes, so two Korean or Greek names of the same length were one save, and the second replaced the first.
- Three players: SAVE while a solve is running is refused, as with two players, because such a save is out of date the moment it is written. A save no longer names the accuracy of an earlier round, or of before you changed a lock.
- Three players: opening a save that needs more memory than this computer has says so and leaves the open spot alone. The spot was closed first.
- Three players: a spot in big tournament chips, stacks of millions for example, could make GTOpen close. It opens like any other now.
- Three players: a new spot waits for the end of a solve that is just being stopped. The last numbers of the old solve could appear on the new spot.
- On a Mac with solving on its GPU turned on: after you changed a lock in a big spot the next solve could go to the processor. It waits a moment for the memory now.
- QUIT also says so when other bet sizes, a closer solve or the reasons of a three-player spot are still being worked out.
- Most of this arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.100.1 - 2026-12-25

- Practice says "rough solve" too, beside the game or the solve you are about to practice against, when it was stopped too early to learn from.
- The SPOT line and a report's heading say "tournament payouts" when a spot was solved with them (and "and bounties"). Until now such a solve looked like one of a cash game.
- Turn and river reports: a report of the same cards no longer takes the place of one from another spot. Until now a report made after you locked a play, or in a 3-bet pot on the same flop, silently replaced the one you had. Only the same spot solved the same way still does.
- Such a report says what it was read from: the pot is named in the library and over the report, with "locked play" or "player model" beside it when you had settled one of the two. Point at the word to see which play.

## 1.100.0 - 2026-12-25

- The installed GTOpen for Windows now solves on your NVIDIA card, with nothing else to install. It takes a card of the GTX 10 series or newer and a driver from February 2024 or newer (551.61). If the driver is too old, GTOpen says so and solves on the processor.
- Without such a card it solves on the processor, as before.
- If you run GTOpen from the source, nothing changes, except for one mistake that is gone: a GTOpen built for NVIDIA cards stopped a postflop solve with an error on a computer that has no NVIDIA driver. It solves on the processor there.

## 1.99.3 - 2026-12-25

- My Hands says when the preflop game your hands are checked against was stopped early: "rough solve" beside the game. Until now a game stopped after ten rounds looked like a finished one, and the losses it gave could be far off.
- My Hands: "GPU only" is not offered any more by a GTOpen that cannot use a graphics card, such as the one for the Mac. Ticked there, it would have kept every flop from being solved.
- Browse, node locking: a hand you picked keeps its small letter in the closed box ("K7s picked", not "K7S PICKED").
- Postflop Reports on a phone: the button that turns the sort order around was partly outside the screen and made the page wider than the phone. It is back beside the sort menu.

## 1.99.2 - 2026-12-25

- Browse and the Preflop Lab say what to do when nothing is solved yet. They were an empty grid and an empty box, and Browse's note about it was below the grid, out of sight on most screens.

## 1.99.1 - 2026-12-25

- An error message is shown in full. Long ones were cut short, often just before the part that says what to do. Every message now also stays up for as long as it takes to read.
- Browse: after REBUILD & SOLVE the page shows the new spot at once. It kept showing a decision of the old one until the solve was done.
- Browse, node locking: "Least EV loss" now tells you when you ask for an action the solve hardly ever takes. Which hands do it is a guess then, so look at them in the grid.

## 1.99.0 - 2026-12-25

- Preflop Lab: player models now fold more to a big raise than to a small one. One number used to stand for every size, so a solve against a model found that the smallest re-raise folds out just as many hands, and played little else. The numbers of a model are now for a usual size. A player with 45% in "fold to 3-bet+" who opened to 2.5 in the hijack folds 43% to a 3-bet to 8, 15% to one to 5 and 64% to one to 12.
- Where a raise comes from counts too. The big blind folds less than the button to the same raise, because its call costs less. Everyone folds less to a raise from the small blind, and more to one from an early seat or over limpers. A button that opened folds more to a 3-bet than an early seat that did.
- This goes for the measured types as well ("Data · Whale" and the others). They used to fold as many hands in the big blind against a small steal as anywhere else.
- The measured types of 25 and 50NL had two mistakes in their numbers. "Fold to 3-bet+" counted players who had only called or limped: it is now 19% for a whale instead of 40%, 31% for a loose-passive fish instead of 47% and 39% for a tight-passive player instead of 50%. And heads-up hands had been read with the blinds swapped: first in, the maniac now raises 60% and limps 13%, not 33% and 55%.
- Hands you paint in the model editor do what you painted against every size. The other hands make up for them.
- Models and games you saved keep the answers they had. Generate a model again to give it the new ones. The counts are in docs/raise_sizes.md.

## 1.98.2 - 2026-12-25

- Three players, solving on a graphics card: after STOP the accuracy shown could be that of an earlier check, a little too high or too low. The strategies you stopped at are now measured once more.

## 1.98.1 - 2026-12-25

- Preflop Lab: the measured player types ("Data · Nit", "Data · TAG" and so on) called far too often when someone had raised and another player had called in front of them. They were using the number of players who had already called or limped themselves. A nit went on with 59% of all hands there and now does with 9%, a TAG with 16% instead of 53%, a loose-passive fish with 29% instead of 61%. All 19 types were measured again over the same 8 million hands.
- The types from CoinPoker and Ignition were right and stay as they are.
- A player model you made from one of these types keeps its old numbers. Make it again from the type, or change "fold vs squeeze %" yourself: 91 for a nit, 84 for a TAG, 71 for a loose-passive fish.

## 1.98.0 - 2026-12-25

- My Hands: a new view, OPPONENTS. It counts what everybody else at your tables did, the way a tracker does, beside your own numbers in the same hands: VPIP, PFR, raises and limps first in, 3-bets, folds to a raise, c-bets, folds on every street, and how often they fold to small, middle and big bets.
- It works as soon as a file is read, without a check. Count one session or all of them, and narrow it by date or by the seat you had. Nobody's name is kept, so it is all your opponents together, never one of them. Rows counted fewer than 50 times are grey.
- MAKE A PLAYER MODEL turns the numbers into a player for the Preflop Lab, before the flop and after it: check it in the model editor, save it, and give it to any seat. Numbers with few hands behind them stay close to an average online player's.

## 1.97.0 - 2026-12-25

- Player models: after the flop they now fold more to a big bet than to a small one. Until now one number per street stood for every size, so a player who folds 45% gave up 45% to a third of the pot and to three times the pot alike. The numbers of a model are now for the usual bet, 60% of the pot on the flop, 55% on the turn and half the pot on the river. The other sizes follow from how players fold in 8.1 million hands of 25 and 50NL: on the flop 45% becomes 31% against a third of the pot and 58% against a pot-size bet.
- They also fold less to an all-in than to another bet of that size, and much less to a raise of their own bet: whoever has bet has more to go on with. One number for everything folded 21 points too much to raises. How often they raise now follows the hands they do not fold.
- New in the model editor: "fold vs pot-size bet %". Leave it empty for a player who reacts like most, or enter what you have seen. The same number as in the boxes beside it makes a player who does not look at the size.
- This changes how every model plays after the flop, the ones you saved too: in "Play as model", in the trust dial and in reports against a model. Spots locked before keep their locks until you lock them again. The counts are in docs/bet_sizes.md.

## 1.96.1 - 2026-12-25

- Postflop solves get to the same accuracy in fewer rounds, on the graphics card and on the CPU, with two players and with three. On 13 flops they took 14% fewer to 0.3% of the pot and 20% fewer to 0.1%, on 20 turns 20% and 24% fewer. With the narrow ranges of a 4-bet pot little changes, and a few spots take slightly more. Rivers are as before.

## 1.96.0 - 2026-12-25

- Browse: "Closer from here" and "Other bet sizes" work with three players now. Rest at a decision of a solved three-player spot for a moment and the box says how much a player could still gain there by playing differently, in % of the pot. SOLVE CLOSER solves on from that decision with the same bet sizes, until that is about 0.05%. "Other bet sizes" compares the sizes you type for the player to act.
- All three players keep the hands they bring to that decision in your solve. The cards of a player who folded on the way stay gone, as in the solve. SHOW puts an answer on the same page, BACK TO THE SOLVE returns to where you were, and your solve, your locks and your saves stay as they are.
- With three players there is more than one good way to play a spot. A small number means that nobody can gain much by changing, not that this is the only answer, and a small lead of one bet size can come from that too. The box says so. Once a player has folded, the two who are left are told how far their play is from perfect, as with two players.
- With three players it takes longer: next to nothing on the river, from some seconds to a minute or more on the turn, and from some seconds to many minutes on the flop. On the flop nothing starts unless you press it, and STOP ends it.
- "Other bet sizes" works beside your locks, with two players and with three. Until now one lock anywhere after the decision was enough to refuse. A lock that comes after a check or a call always counts. One that comes after a bet counts when every size you compare has that bet beside it: with a lock after the 50% bet, compare 33+50 with 75+50. When it has not, the box says so. A lock on the decision itself still means no comparison, because it is for the sizes in the solve.
- Fixed in "Closer from here": a lock on one river card could also hold on the same card of another suit, or not hold at all. That needed a turn card that pairs the flop, and a flop where nobody ever bets.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.95.2 - 2026-12-25

- On a phone or tablet, tap a hand in the Preflop Lab's chart to see its exact numbers. The same goes for every number, word and column heading that explains itself when a mouse points at it. The next touch closes the box again.
- The round "?" buttons open on a tap, and on a click with a mouse. Most of them only opened when a mouse pointed at them, so on a phone their help could not be read at all.

## 1.95.1 - 2026-12-25

- Preflop Lab: the player model editor shows its messages again. SAVE PLAYER now says that the player was saved, or what is missing: a name, or a solved game to work out the ranges from. They were written to a hidden line, so a click on SAVE PLAYER looked as if nothing had happened.

## 1.95.0 - 2026-12-25

- Preflop Lab: the chart can show EV. Click EV above it, beside STRAT, and every hand shows what it makes from that decision on, in bb. Green hands make money, grey hands make nothing and red hands lose.
- 0 means folding now: money already in the pot is gone, the way the Browse tab counts it. Where a player can only check or raise, 0 means giving the hand up. In a tournament with payouts the numbers are prize money, counted in bb.
- Point at a hand to see what each action is worth beside how often it is taken, and how close it is: "Raise 2 bb is best, 0.07 better than Limp 1 bb". This is there in the STRAT view too. A "~" marks an action the solve hardly ever takes, so its EV is rough.
- The chart comes first and the EV follows: after about a second at the start of a six-player game, after some seconds in the biggest games, and sooner further on. You can click on without waiting for it.
- While a solve runs, and on a line that is not solved, the chart keeps showing the play and says why.
- Working out these values is up to 19 times faster in a big game. My Hands uses them to price your plays before the flop, and so does a lock by least EV loss.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.94.1 - 2026-12-25

- Preflop Lab: without an NVIDIA card a game with three or more players now solves several times as fast. On the Mac this was measured on, a round of a six-handed 100bb game with limps went from 20 seconds to 3, and a four-handed one from 0.8 seconds to 0.2. The accuracy checks got faster by as much.
- The results are the same as before, to the sixth decimal.

## 1.94.0 - 2026-12-25

- Preflop Lab: you can lock how a seat plays one spot, the way you do on the Browse tab. For example: the big blind folds 70% to a button open, so how should the button open now? Go to the big blind's decision, open NODE LOCKING beside the chart, type 70 for Fold, lock it and press RE-SOLVE. In a three-player game with 40 bb the button then opened 51% of hands instead of 37%.
- Type how often the whole range takes each action, click hands in the chart to set only those, or lock the decision as it was solved. For a whole range you choose which hands change: every hand's mix is scaled, or the hands that lose the least by switching are moved. When scaling cannot get to your numbers, GTOpen moves hands instead and says so. When you ask for an action the solve hardly ever takes, which hands do it is a guess. The box says that too: click the hands you want instead.
- A lock counts for that exact spot. The seat's other decisions stay free. A lock wins over a player model, and it works with HERO and with frozen seats.
- The chart shows the locked play at once. A line above it says that nobody has adjusted yet, until you press RE-SOLVE. After that the strip shows what changed: "Raise 2.5 bb 51%, was 37%".
- A locked decision has a padlock in the strip. All locks are listed above the chart: click one to go there, press x to take it off. They are kept in saved games.
- The accuracy of a solve with a lock leaves out what the locked seat would gain by playing differently there. No solve can win that back.
- "How to study this line" now starts with the quick way: go to the decision that leads there, click the hands that should take that action and lock them.
- My Hands checks against the game open in the Preflop Lab, so it now says "locked play" when that game has a lock. Practice does not deal a decision you locked. SHARE SOLVES never sends ranges from a game with a lock.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.93.0 - 2026-12-25

- Saved postflop solves are 20 to 40 times smaller now, for two players and for three. A flop that took 4 GB on disk takes about 150 MB.
- A save now holds how often each hand takes each action, to about a tenth of a percent. Everything works as soon as you open it: every street, EVs, EXPLOIT, WHY, reports and your locks.
- SOLVE on an opened save goes on from there. It takes a little longer than going on without closing the solve: about a tenth more rounds, with three players about half more.
- An opened save says how accurate the solve was. It used to show a dash.
- Your old saves open as before and stay as they are. Open one and press SAVE to make it small. A GTOpen from before this version cannot open the new ones.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.92.0 - 2026-12-25

- Browse now says how good the play on screen is. A solve works on a line as often as it is played. So after a bet it hardly ever makes, the play can be rough, even when the solve as a whole is close. Rest at a decision for a moment and "Closer from here" says how far the play from there on is from perfect, in % of the pot.
- SOLVE CLOSER solves on from that decision with the same bet sizes, until the play there is within about 0.05% of the pot of perfect play. SHOW puts it on the same page, with its hands and the streets after it. BACK TO THE SOLVE returns to where you were. On the turn and the river it takes seconds, on the flop it can take some minutes. It starts only when you press it. STOP ends it, and so does a step to another decision.
- Both players keep the hands they bring to that decision in your solve. Behind a bet that is made less than 1% of the time those hands are leftovers, not a range. Solving closer cannot repair that, and the box says so: give the bet some weight in NODE LOCKING and solve again.
- Your solve, your locks and your saves stay as they are, and locks from that decision on count in the closer solve too. It is for two players.
- WHY says "less than 0.1% of the time" about a bet that rare. It said "only 0.0%".
- The solver part arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.91.0 - 2026-12-25

- My Hands: WHY works on flops that three players took. At each of your decisions after the flop, under the table, your play is compared with the others the solve has: a bet with a check, a raise with a call or a fold, a call with a fold. It goes by what the other two do after it: both fold, one of them stays in, or both do. For each you see how often it happens, what the two plays make then in big blinds, how often you are ahead and what the others mostly have. Where your play lost chips the best one comes first.
- Practice shows the same after your answer when you play against a three-player solve. On a big flop it can take some seconds the first time. You can go on without waiting for it.
- After a call with a player still to act behind you, WHY shows how often that player folds or stays in, and what your call makes then. When nobody acts behind you it shows what you are up against; the price of the call is in ODDS, as before.
- A play the solve makes less than 5% of the time is left out, because what comes after it was never solved. The hand says so. If you made such a play yourself, My Hands solves on for it and does explain it.
- Three-player hands you checked before: open one and press WHY under it. That solves the flop again, which takes as long as it did the first time.
- On the first street of the very biggest spots Practice has no WHY, the same as Browse.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.90.0 - 2026-12-25

- Setup: open a tree from PioSOLVER. Copy the tree's settings in PioSOLVER and pick "PioSOLVER tree…" in the list above the range grid, or just paste them into the range box. Ranges, board, pot, stacks, rake, all-in threshold and every bet size are filled in; a tree saved as a .txt file opens too.
- What GTOpen does otherwise is listed under the ranges, for example a rule not to 3-bet, or lines taken out by hand.
- New bet size "a300": all-in, but only where that is at most 300% of the pot. PioSOLVER trees use such a limit, and it is handy on its own: no shove for ten times the pot. Any number works, for two and for three players.

## 1.89.1 - 2026-12-25

- Browse: a flop three players took shows how the hand went before the flop, in the boxes left of the board ("BTN Raise 2.5 bb", "SB Call 2 bb", "BB Call 1.5 bb"). Until now only two-player spots did. It comes back after a refresh or a loaded save too, as long as the spot is one you sent from the Preflop Lab.
- "from Preflop Lab…" in Setup names a three-player spot by its preflop line, so two lines with the same players and pot no longer replace each other. Under the ranges it says how far the preflop solve was, as it does for two players.
- The date on a turn or river report is written like every other date in the app.

## 1.89.0 - 2026-12-25

- My Hands: flops that three players took are now solved on almost any computer, also in single-raised pots 100 bb deep with wide ranges, which needed a graphics card before. Three-player flops solve about ten times faster on the processor since 1.87.0, so GTOpen takes on eight times bigger ones. Such a pot took under 3 minutes on an M1 Max; count on some minutes more with fewer or slower cores.
- Smaller three-player flops, which used to be solved with bets and calls only where the processor was slow, get raises more often.
- Hands that were left out as too big before: press TRY AGAIN in My Hands and they are looked at once more.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.88.0 - 2026-12-25

- WHY works with three players. Open a decision of a solved three-player spot in Browse and press WHY: it shows what a bet earns each hand more than a check, split by what the other two do after it. Both fold, one of them stays in and you play heads-up, or both stay in. With one opponent left it is folds or stays. Facing a bet, it compares the raise with the call.
- Point at a hand for the numbers. For each way it can go you see how often it happens, what the bet makes, what a check would have made against the same hands, and what that adds. Below that it says how often you are ahead, or how often a better hand folds, and what the others mostly have. The HANDS tab shows this for every combo, and the WHY tab has one line per kind of hand.
- With three players a bet is not called value or a bluff. When one player folds and the other calls, both earned the bet its money together.
- A bet or a check that is made less than 5% of the time has no WHY with three players, because the play after it was never solved. WHY then says who hardly ever does it. Give it some weight in NODE LOCKING and solve again to see it.
- A big flop takes some seconds the first time, turns and rivers less, and coming back to a decision is instant. On the very biggest flops, where Browse has no EVs either, WHY works from the turn on.
- Practice and My Hands have WHY for two players only, as before.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.87.0 - 2026-12-25

- Three players after the flop solve about ten times faster on the processor. On an M1 Max a turn spot that took 17 seconds takes 2, one round and its accuracy check on a flop went from 93 seconds to 8, and river spots are done almost at once. This is for every three-player spot that is not solved on an NVIDIA card. The answers are the same but for the last digits.
- Reading EV and equity of such a spot in Browse is faster too, so flops up to three times as big as before show them. Above that the first street has no EVs, as before.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.86.0 - 2026-12-25

- Three players: flop reports work. Set up a three-player spot, open REPORTS and press RUN REPORT. The report solves the spot on many flops, in the queue like any other, and shows for each flop and each kind of flop how often every action is played and the EV and equity of all three players. You can walk the hand action by action, onto the turn and river too, and open any flop in Browse.
- Hand classes, Textures, Turn cards, In short and Compare work with three as well. A player who has folded shows a dash. A three-player report is compared with another three-player report.
- It uses the bet sizes from SETUP: the standard report sizes make a three-player game too big for most computers. Keep the sizes few. Three players take much longer than two, above all without an NVIDIA card. Once the first flop is done the page says how much time is left, and STOP keeps the finished flops.
- Still for two players only: find the best bet size, player models and WHY.
- Your old reports open as before. A GTOpen from before this version cannot open a three-player report.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.85.0 - 2026-12-25

- Three players: the turn report and the river report work. In Browse, go to the point where the next card is dealt and press TURN REPORT or RIVER REPORT. You see one decision on every card that can come: how often each action is played, and each of the three players' EV, equity and EQR, as a chart, hand grids, a table and a comparison of two kinds of card.
- Barrel paths with three players asks who calls the bet: one of the other two, or both. The rivers that follow are read for that case.
- A player who has folded shows as "folded". Cards that are the same but for the suit read the same, also when you locked how someone plays on one of them.
- The report is read from the solve that is open. On a small solve that takes seconds, on a big flop up to a minute or so. While the solve is still running on the processor each card has to wait for it, and the page says so: stop the solve to read faster.
- Still for two players only: why a bet is made (WHY), trying bet sizes that are not in the solve, and flop reports.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.84.0 - 2026-12-25

- DRILL HERE works with three players. At a decision of a solved three-player spot in Browse, press it and PRACTICE deals you that decision again and again, each time with other cards, and the solve plays the other two. All three hands come as often as the solve brings them there, so your locks count too. The button is missing where the solve hardly ever gets, and while a solve is running.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.83.1 - 2026-12-25

- On a phone, Browse now fits the screen. A row of buttons used to make the page about 620 wide, so everything was drawn small. The buttons and the FILTERS list now wrap.
- The hand grids on a phone are readable: the hand's name and its number have a line each instead of covering one another. This goes for the range editor in Setup too.
- WHY on a phone writes the kind of bet into a cell only where the whole word fits ("value", "bluff"). Longer ones were cut in half; the color and the tap still tell them.
- Setup on a phone shows the "3" players button again; it was cut off.

## 1.83.0 - 2026-12-25

- Practice works with three players. Open a solved three-player spot, go to PRACTICE and pick your seat, or ANY to be dealt all three. The solve plays the other two with its own cards, and after each of your decisions you see how often it makes each play with your hand and what the others give up. Hands that go to showdown with a side pot are paid out the right way.
- ODDS is there too. With two opponents left it shows your equity against both, and how often both fold to a bet. EQR is left out while two opponents are in, and MDF for a bet made against two players, because those are sums for one against one. WHY is still for two players only.
- On a very big three-player flop, working out what a flop play is worth takes too long to wait for. Your flop answers are then judged by how often the solve makes the play with your cards, with no price, and the page says so. The turn and river have their prices as usual.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.82.0 - 2026-12-25

- Browse has a new box, "Other bet sizes": at any decision after the flop, solve on from there with other sizes for the player to act and see which one earns more. SHOW puts a size on the same page, with its hands, its answers and the streets after it. BACK TO THE SOLVE returns to where you were.
- On the turn and the river an open box compares 25, 33, 50, 75 and 125% of the pot by itself when that takes only a moment. On the flop, and for bigger spots, press COMPARE. Type your own sizes, "a" for all-in, or "33+75" to give both at once.
- Both players keep the hands they bring to that decision in your solve. So it compares sizes at this decision. It does not say how good the whole game would be with them. Sizes that are too close to tell apart are called level.
- Your solve, your locks and your saves stay as they are. It is for two players, and it says so when it cannot compare: while a solve runs, where the decision or one after it is locked, on a line that is hardly ever played, or when there is too little memory.
- The solver part arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.81.0 - 2026-12-25

- After the flop, Browse now opens by itself as soon as a solve is close enough to read, at about 1.5% of the pot. The solve goes on to your target underneath and ends with the same result as before. This works with two and with three players.
- It opens once per solve, and only from Setup/Solve Postflop. If you are on another tab, changing something in the setup or typing, you stay where you are.
- While the solve runs, a line over the grid says how accurate the numbers are so far and that they still move. They refresh by themselves as the solve gets better. Your line, the hand you picked, your filters and your place on the page stay as they are.
- Without a graphics card, Browse now answers while a two-player solve runs. Before, a node could stay empty until the solve was over.
- The solver part arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.80.0 - 2026-12-25

- My Hands now checks flops that three players took. Up to now such a hand was checked before the flop only. Every decision you made after the flop gets what it gave up, the solve's mix with your cards and ODDS, as with two players. When one of the three folds, the hand goes on with the two who are left.
- A three-player flop is many times bigger than a two-player one, so it is solved with fewer sizes: one bet size on each street, the sizes really used in your hand, and few or no other raises. A line under the hand says which.
- How big a flop may be goes by your computer, there is nothing to set. A 3-bet pot is fine without a graphics card. A single-raised pot 100 bb deep with wide ranges needs one. A flop that is too big is left out, the play before the flop is still checked, and the grey tag says how far off it was. TRY AGAIN looks at those flops once more.
- With three players there is more than one equilibrium. The loss is measured against the one that was solved, and the hand says so. WHY stays for flops two players took, and four or more players on the flop are still checked before the flop only.
- To check three-player flops of a session you checked before, press CHECK AGAIN. Hands you leave alone keep their check. This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.79.2 - 2026-12-25

- Preflop Lab on Apple silicon Macs: pots with two players left are priced faster. A heads-up game needs about a tenth less processor time. The results are the same to the last digit.
- Pots that three or more players see are priced as before, so games with many callers gain little.

## 1.79.1 - 2026-12-25

- Two-player solves after the flop that run on the processor, not on a graphics card, are faster: on an Apple M1 Max a test turn needs a third less processor time. The results are the same to the last digit, and so are saved solves.

## 1.79.0 - 2026-12-25

- Reports: a warning before a report that is too big for your graphics card. New report now says how many of its flops do not fit the card's memory, how much they need and how much there is, and asks before it starts. Such flops are solved on the processor, which takes many times longer; until now you found out from the clock.
- Nothing changes for reports that fit, or on a computer without a graphics card GTOpen can use.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.78.0 - 2026-12-25

- Setup: paste ranges from other tools as they are. The range box now also reads one weight for several hands, "[50]AA,KK[/50]" (GTO+, Flopzilla), a space after the colon, "KcQc: 0.56" (GTO Wizard), and a percent sign, "AKs:75%". PioSOLVER's "AA:0.5,AKs:1" and Equilab's "22+,A2s+,KTo+" worked already.
- A number between square brackets is always a percentage: "[0.5]" is half a percent, "[50]" is half the time.
- When a part of the text cannot be read, the message names it and your range stays as it was.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.77.0 - 2026-12-25

- Practice one decision from Browse. DRILL HERE, under the actions, opens PRACTICE at the decision you are looking at: you play the player to act, get one hand after another there, and play each on to its end against the solve. Your answers are graded as in any other round.
- The cards you get are the ones the solve brings to that decision, as often as it brings them. If "Your hands" in Practice is on CLOSE ONES, that counts here too.
- The button shows for solved spots with two players, and not after an action the solve hardly ever takes: nobody has learned how to play on from there.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.76.0 - 2026-12-25

- Reports: take a report into a spreadsheet. FLOPS AS CSV, beside the report's name, downloads a line for each flop with both players' equity, EV and EQR and how often each action is taken. The first line is all the flops together.
- In the Hand classes view the button gives the hand classes instead: every kind of hand on each flop, with its share of the range, EV, equity and actions.
- You get the point of the hand you are reading and only the flops your filter shows. It works on reports you already have.

## 1.75.0 - 2026-12-25

- GTOpen can now be installed like any other program, without Rust, Git or a build: an app for Macs with Apple silicon and a setup file for Windows. The README says how to install them and what to click when your computer warns about a new program. The files come out with GTOpen's releases on GitHub, from the first release that has them.
- The installed GTOpen starts from its icon and opens in your browser. Opening it again while it runs only opens the page.
- It has a QUIT button at the right of the top bar. Closing the page leaves GTOpen running, with your solve. QUIT ends it, and asks first when something is still being solved.
- Your solves, games and hands are kept in a folder of your own, outside the program, so a new version never touches them.
- The installed GTOpen for Windows solves on the processor only. To solve on an NVIDIA card, install GTOpen from the source as before.
- If you run GTOpen from the source, nothing changes: same start, same folders, no QUIT button.

## 1.74.0 - 2026-12-25

- Three players: each seat can have its own bet and raise sizes after the flop. On Setup/Solve Postflop with Players on 3, set SIZES FOR to EACH SEAT under Bet sizing: every player then gets a Bet row and a Raise row with their seat's name, as with two players. They start as a copy of the shared sizes, so you only change what differs. Leave a box empty and that player never bets, or never raises, on that street (unless "add all-in" is ticked).
- One set of sizes for all three stays the default, and gives the same tree as before. Giving a player fewer sizes makes the solve smaller.
- Max raises, the all-in threshold and "add all-in" still count for all three players.
- Your older three-player saves open as before. An older GTOpen cannot open a save where the seats have different sizes.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.73.0 - 2026-12-25

- Three players: node locking works after the flop. In Browse, open NODE LOCKING under a decision and set how that player plays there: the whole range, single hands you click in the grid, or the hands your filters show. RE-SOLVE then lets all three players adjust, and EXPLOIT shows one player's best reply right away. Undo, the list of locks and "also keep the earlier decisions" are the same as with two players.
- A three-player spot with locks is solved on the processor, not on the graphics card, so it takes longer, most of all on a big flop. GTOpen switches by itself and says so. Remove the locks and it uses the card again.
- Saved three-player solves keep their locks. An older GTOpen cannot open a save with locks in it. Your older saves open as before.
- The locks cannot be changed while a three-player solve runs: stop it first. Still for two players only: the "Least exploitable" way of locking and locking a seat to a player model.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.72.0 - 2026-12-25

- My Hands: you can put a color tag and a note on a hand. Open the hand and both are at the bottom: five colors to pick from, and a box to write in. They save by themselves.
- The list shows them in front of the spot: a dot for the tag and the start of the note. Point at it to read the whole note.
- A new filter, **Tag and note**, shows only the hands with the tags you pick, or only the ones with a note. Like the other filters it also narrows the leaks, your numbers and the charts.
- Tags and notes stay when you check the hands again, and when you change a hand you typed in. They are kept with your hands on this computer and are never shared. Deleting a session deletes them too.
- Green, yellow and red are not among the tags: in My Hands those colors say how a decision compares with the solve.

## 1.71.2 - 2026-12-25

- Solving on the processor is faster on Macs with Apple silicon and on other processors with one thread per core: GTOpen now uses every core there. It used to run on half of them. On an M1 Max (10 cores) 40 rounds of a flop took 31 to 32 seconds instead of 47, with the same result.
- Processors with two threads per core, such as most Ryzen desktops, use one thread per core as before.

## 1.71.1 - 2026-12-24

- My Hands: raises before the flop now say how much of the pot they are too, in brackets after the amount: "SB raises to 24.2 (79%)", "Raise to 9 (83%)". After the flop this was added in 1.70.2. It is in the hand's story, the step's headline and the solve's list of actions.
- It is counted the same way as after the flop: what the raise adds on top of the call, as a share of the pot with the call in it. Blinds, antes and any other money in the pot count. Sizes stay in bb, the percent only follows them.
- This works on hands you checked before, after a refresh.

## 1.71.0 - 2026-12-24

- My Hands: a decision that is "not checked" still shows ODDS when you face a bet. It used to show nothing, for example when the other player went all-in where the solve hardly ever does. The pot odds, the same price as betting odds, and MDF need no solve, so they are there for every such decision after the flop, on hands you checked before too.
- Where the check stopped at that very bet, ODDS also shows your equity. The solve cannot say which hands make a bet it hardly makes, so this is your two cards against every hand the other player has at that point, not only the ones that bet. The line says so. Against a player who only bets like this with strong hands you have less.
- There is no EQR and no "call − fold" there: those need a solve of what comes after the bet.
- The equity arrives the next time GTOpen is restarted (it rebuilds itself). A hand checked before that gets an ODDS button under it, which solves its flop again.

## 1.70.2 - 2026-12-24

- My Hands: in an opened hand every bet and raise after the flop now says how much of the pot it is, in brackets after the amount: "Raise 28.72 (60%)", "HJ bets 9 into 15 (60%)", "CO raises to 21.5 (50%)". Bets the solve offers had this already. Now raises and all-ins have it too, and so do the other players' bets and your own raises, in the hand's story, in ODDS and in the WHY headings.
- A raise is counted the usual way: what it adds on top of the call, as a share of the pot with the call in it. The tip on the solve's list of actions says so.
- Before the flop sizes stay in bb alone. This works on hands you checked before, after a refresh.

## 1.70.1 - 2026-12-24

- My Hands: a hand you checked before keeps its result when solving it again does not work. The WHY button under an older hand solves its flop again, and if that failed, or the flop did not fit on the graphics card, the error took the place of the finished check. Now only a solve that succeeds replaces it.
- When it does not work, a line under the hand says so and why, and the button stays there to try again.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.70.0 - 2026-12-24

- Preflop Lab: new tournament games, with and without bounties, value flops better. Leafnet learned from flops played for chips, and a fixed rule turned its answer into prize money. A second small net now corrects that rule. It learned from 8,160 flops of 136 tournament games, each solved once for chips and once for prize money, with knockout, progressive and mystery bounties and without.
- Measured on eight bounty games the net never saw, 768 flops: the step from chips to prize money is now off by 0.4% of the pot for a whole range (1.4% before) and by 0.7% for one hand (2.2% before). All eight got better. The start of a progressive tournament gained least: 1.0% for a range, 1.9% before.
- How play changes, in two progressive games with 20 bb: the big blind folds more to an open (28% to 34% with 100 players left, 37% to 39% at the final table), and openers fold more to a 3-bet (1 to 2 points with 100 left, 4 to 6 at the final table). At the start of a progressive tournament with 30 bb both go the other way: the big blind folds 17% instead of 19%, and most openers fold 2 to 5 points less to a 3-bet. Opening ranges hardly move; the small blind opens 2 to 3 points less. Solves take as long as before.
- Saved games keep the values they were solved with. To use the new ones, build the game again. Games for chips are the same as before.

## 1.69.0 - 2026-12-23

- After the flop: solves that start on the flop finish sooner on your graphics card. GTOpen first plays a much smaller version of the spot, in which similar turn cards and similar river cards count as one. The real solve then starts from what that taught it instead of from nothing. There is nothing to set: GTOpen does this by itself where it saves time.
- Measured on an RTX 5090, to 0.3% of the pot: 22 flops against one opponent took 11% less time together (the best went from 4.9 to 3.7 seconds, a few gained nothing), four with very many bet sizes 5% less. Three players gain most on big flops: one went from 236 to 183 seconds, another from 129 to 92.
- The answers are as good as before. The real solve still plays every turn and river card, and the accuracy you see is always its own. The last digits can differ from an older version's.
- For the first moments of such a solve no accuracy is shown yet. With two players that is a second or two longer than before, with big three-player spots about 20 seconds.
- Small spots, solves that start on the turn or the river, spots with a locked decision, a fitted player or Trust the read, and solves on the processor go as before. So do Reports and My Hands.
- Every new solve on the card also starts a little sooner, because GTOpen no longer copies empty memory to it. With three players that saves a second or more.
- Thanks to Thomas-MMJ: the idea and the method come from pull request 291.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.68.0 - 2026-12-23

- WHY (Browse and My Hands) no longer names hands a line cannot be true of. A bet with A4 on T55 read "Improves: called by top pair, quads and better ace high, with a bigger pot for when it improves", and ace high never catches up with quads. "Improves" now names only hands it can catch up with. Hands that call and then fold to a later bet are "Bluffs later", and hands it merely loses less to are "Loses less".
- WHY says how much of a kind of hand does what: "folds out half the top pair", "called by better: some top pair". Where a worse hand raises instead of calling it says so, and "Gets raised" says whether your hand has to fold.
- The last line of WHY now tells you something: "Betting is better. They fold 47%, call 50% and raise 3%. You are ahead of 22% of the hands that stay in."
- WHY is shorter where it was long. It shows the five or six biggest reasons and puts what is left in "The rest", so the lines add up to the total. A raise compared with a fold has all the folds in one line, "Wins the pot".
- "Equity denial" is no longer used where there is no equity to deny: on the river it is "Stops bluffs". A fold by the same hand as yours is "Takes the chop", no longer a bluff.
- These rules were tried on 2,200 WHY explanations from 100 solved flops. 43 in 100 of the old ones named at least one hand that did not belong there; now it is fewer than 2 in 100.
- Hands you checked earlier keep their old WHY, with more careful words. Press WHY under the hand to work it out again.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.67.4 - 2026-12-23

- My Hands: the box that shows which hands a WHY line means is now packed the same way for every line, wherever it opens. Near the right edge of the window the table could still drop under the chart, which left half the box empty and pushed its end off the bottom of the screen.
- On a phone that box now fits the screen: the chart on top, the table under it with every number in view.
- No tooltip in the app slides under the window's scroll bar any more.

## 1.67.3 - 2026-12-23

- My Hands: the Pot odds line of an opened hand now ends with the same price as betting odds, the pot to your call. A bet of 5.5 into 16.6 reads 20% and 4:1.

## 1.67.2 - 2026-12-23

- My Hands: the box that shows which hands a WHY line means no longer has an empty half. On lines like Value, where the last column reads CALLS OR RAISES, the table dropped under the small chart; now it sits beside it, as it does for the other lines.
- In that box, the hands of a cost line (Gets raised, Loses action, Pays off) are now blue on the chart. They were light grey on the range's own grey and could hardly be told apart.

## 1.67.1 - 2026-12-23

- After the flop: spots too big for your graphics card now solve faster, and more of them stay on the card. When a spot does not fit, GTOpen keeps its numbers in a smaller form. There is nothing to set.
- Two players: a flop that had to be solved a part at a time now takes about a quarter less time per round (RTX 5090).
- Spots with a locked decision, a fitted player or Trust the read cannot be solved a part at a time, so the big ones went to the processor. Now they stay on the card if the smaller form fits, where a round takes a small fraction of the time.
- Three players: more flops stay on the card. One that needed at least 3.5 GB of graphics memory now gets by with 2 GB.
- Spots that fit your card are solved as before, with the same answers at the same speed. This matters most on cards with little memory, or while other programs fill the card.
- In the smaller form the last digits of an answer can differ. The accuracy target is the same. To 0.3% of the pot a solve takes as many rounds as before; to 0.1% some boards take up to half as many again.
- Thanks to Thomas-MMJ, whose pull request 289 this is built on.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.67.0 - 2026-12-23

- Preflop Lab: bounty tournaments. With tournament payouts on, choose **Bounties**: knockout (the bounty is paid in full), progressive (half is paid, half goes on your own head) or mystery (counted at its average prize, once everyone left is in the money). Before this, GTOpen could only solve such a tournament as if knocking a player out paid nothing.
- What to expect: calls of an all-in get wider when you have the shover's stack covered, and most of all early in the tournament. At 12 bb with 100 of 1,000 players left, the big blind calls a button shove with 28% of hands in a progressive tournament and 19% without bounties; at the final table 21% against 15%.
- Each stage fills in the usual bounties. If you know a player's bounty, type it under **Stacks and bounties by seat**, counted in starting bounties: 3 is three times what everyone started with. After BUILD GAME, the advanced settings say what each knockout pays in big blinds.
- There is a new stage, **Start of the tournament**, where bounties weigh the most.
- After the flop bounties count too, for two and three players. A flop you send from a bounty game takes them along, and Setup/Solve Postflop has the same **Bounties** choice under its payouts. Whoever wins the pot with a player's last chips is paid their bounty.
- My Hands checks knockout hands against such a game. Where the file has each player's bounty (PokerStars writes them), the hand is checked with those, before and after the flop, and the replay shows them at the seats: "KO 3x" is three starting bounties. A file without them, such as GGPoker's, is checked with the game's bounties, and a note under the hand says so.
- A knockout hand is left out when its stacks or bounties make an all-in's price too different from the game's, and the grey tag says by how much. A hand without bounties, typed in or from a file, is not checked in a bounty game, and a knockout hand is not checked in a game without them. Knockout files you dropped before were listed only: drop them again to check them.
- How good are opens and calls that see a flop? The Preflop Lab estimates what a flop is worth instead of playing it out. We checked that against 384 really solved flops from eight bounty tournaments: the estimate is off by about 1.3% of the pot, against 0.7% in the same games without bounties. It is weakest for mystery bounties (2.4%), so read close calls there with care. Shoves and calls of a shove do not depend on it.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.66.1 - 2026-12-23

- Postflop solves that start on the flop or the turn reach the same accuracy in about 10% fewer rounds, so they finish about 10% sooner. The strategy you see is an average over all rounds of a solve, and the later, better rounds now count for more in it.
- Measured on an RTX 5090, to 0.3% of the pot: flops against one opponent need about 10% fewer rounds, turns 7%, flops with three players 11%. Trust the read gains too, most at full trust. A flop that took 4.5 seconds now takes 4.0. Some solves gain nothing or take longer, most often small ones with only a few kinds of hands in each range. Solves that start on the river are as before.
- The accuracy targets have not changed, and the answers are as good as before. The last digits can differ from an older version's. Saved solves open as they are and can be solved further.
- The Preflop Lab's own solves are not affected.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.66.0 - 2026-12-23

- Preflop Lab: games with tournament payouts now count blockers, as every other game has since November. The cards in your hand make some of the other players' hands less likely, so an offsuit ace gets a shove through more often than 54s does.
- What changes: in 10 bb shove-or-fold games at a final table and on the bubble, each seat shoves about as often as before, but with other hands. Offsuit aces and kings go in, small suited connectors and small pairs come out. That is 3 to 11% of a seat's hands.
- There is nothing to set. The tag under 4 · MODEL says "blockers". A tournament game you saved earlier keeps the solve it has; BUILD GAME starts one with blockers.
- Solve times on an RTX 5090: a final table takes as long as before. An 8-player bubble game took 94 to 101 seconds instead of 83, because working out the blockers costs a little time in every round.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.65.2 - 2026-12-23

- My Hands: in a game with tournament payouts, a tournament hand is now checked only when the prizes weigh about the same at both tables. 1.65.0 compared the stacks you could win or lose and nothing else, so 10 bb beside stacks of 100 and 12 was checked in a game with 10, 56 and 56. The same 10 bb is at stake, but your all-in has to win 69% of the time at one table and 54% at the other, and right folds were called mistakes.
- The hand's grey tag says so: "with these stacks an all-in against SB has to win 69% of the time, in the game 54%". Give the seats in the Preflop Lab stacks closer to the hand's and check again to see it.
- This matters near the money and at a final table. Far from it, and in a game without payouts, the same hands are checked as before.
- If you checked tournament hands in a game with payouts on 1.65.0 or 1.65.1, check them again.

## 1.65.1 - 2026-12-23

- Preflop Lab: all-in equities are now exact. GTOpen looked up how often one hand beats another in a table made from 20,000 random deals per matchup, which was a quarter of a point off on average and 1.2 points at worst: 33 against A2o read 67.6% and is 68.8%. The new table counts every possible board.
- Expect small changes. At 100 bb the ranges barely move. With short stacks a few borderline hands can switch, such as 76s on the button between a small raise and a shove at 15 bb. In the games we compared, playing the old answers cost less than 0.1 bb per 100 hands.
- Games you saved keep their strategies. Their EVs can differ in the last digits, because they are worked out with the new table.
- Pots with three or more players all-in are priced another way and do not change.
- Thanks to adihebbalae for the report (issue 123).
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.65.0 - 2026-12-23

- My Hands checks tournament hands. Drop a tournament file and open a game in the Preflop Lab with about the same stacks, with tournament payouts on if they matter: hands within a quarter of that depth are checked, with your payouts counted before and after the flop. The others stay in the list, and their grey tag says why ("you had 12 bb, the game has 20 bb"). Open a game for the other depth and check again to see those.
- What counts is the stack you could win or lose: yours against the biggest other one, and against each player who put money in. A game that takes rake does not check tournament hands.
- After the flop, prizes are worked out from the stacks the hand was really played with. In a game with payouts this used the game's stacks, and a hand played deeper than the game could not be checked past the flop at all.
- OPEN IN BROWSE in My Hands works again. Since 1.60.0 the button did nothing.
- A hand or a report flop from a game with tournament payouts now keeps them when it opens in Browse. It was solved for chips there.
- Knockout tournaments are listed but not checked, because GTOpen does not count bounties. Tournaments where the big blind pays the ante for everyone are not checked yet either.
- To check a tournament file you added before, drop it again.

## 1.64.2 - 2026-12-23

- My Hands: a hand you typed in can now be checked against a Preflop Lab game with a big blind ante, the usual ante in live tournaments. CHECK THIS HAND stayed grey and said the antes did not match. Type each player's share in the Ante box: $1,000 at 8 seats is $125.
- The same button also refused a hand with a straddle when the game had that very straddle. It works now. A small blind far from the game's is told before you check, not after.
- If a hand's ante is not the game's, the note under the opened hand now says when the game's is paid by the big blind alone.

## 1.64.1 - 2026-12-22

- Solves on a graphics card finish 5 to 29% sooner, with the same answers. A solve stops now and then to check how accurate it is, and to copy the unfinished strategies over so you can browse them. It did both more often than was useful. It now works out from its last checks when the target can be reached and leaves out the checks before that, and it copies less often when a copy is slow.
- Measured on an RTX 5090, before and after. Flops against one opponent: 6.5 to 5.5 seconds, 4.7 to 3.9, and a 3-bet pot 2.0 to 1.4; to a target of 0.1%, 11.4 to 8.5. A three-player flop: 485 to 441. Preflop Lab games: six players 208 to 195, two short stacks 11.1 to 10.5, a final table 58 to 51, eight players 153 to 144. A turn spot takes a tenth of a second, as it did.
- The accuracy targets have not changed. All ten solves stopped at the same round as before, nine of them with exactly the same strategies. The tenth is the three-player flop, which on a graphics card never came out the same twice to the last digit, before this change either.
- The convergence chart has fewer points, because there are fewer checks. The Solve panel's "check every" box is gone: GTOpen decides this by itself.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.64.0 - 2026-12-22

- Preflop Lab: big games that only just fit your graphics card solve much faster. GTOpen solved such a game in one piece with barely enough room, and then it could not use the faster way of learning that other games have had since 1.45.0. It now solves the game a part at a time instead. An 8-player game with 2.9 million decisions did its first 300 rounds in 96 seconds on an RTX 5090, where it took 759. A 9-player game with 875,000 decisions, with the card held to the memory of an 8 GB one, did 400 rounds in 57 seconds instead of 476. The last stretch to a very exact answer gains less, 1.5 to 2 times.
- Games too big for the card in one piece are faster as well, because working a part at a time got quicker: the biggest game we tried (11.5 million decisions) does a round in 1.2 seconds instead of 1.75, with exactly the same answer.
- Smaller games gain too when the card is nearly full.
- GTOpen picks the fastest way by itself, from the size of the game and the free memory on your card. There is nothing to set. Games with plenty of room solve exactly as before.
- The answers are as good as before. Where a game is now solved another way, the last digits can differ from an older version's.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.63.0 - 2026-12-22

- Preflop Lab: games too big for the graphics card in one piece solve faster. Every 50 rounds a solve works out its flop values again with the learned nets, and in these games that was still done on the processor while the graphics card waited. It now runs on the graphics card, one part of the game at a time. In the biggest game we tried, 8 players at 150 bb with limps and two open sizes (11.5 million decisions, RTX 5090), that step went from 42 seconds to under 1, and the first 150 rounds of the solve from 466 seconds to 355.
- Games that fit the card in one piece get some of this too, because the values of flops three players see are now worked out there as well: an 8-player 150 bb game went from 161 to 142 seconds to the usual target.
- The answers are as good as before. The last digits can differ from an older version's because the graphics card rounds a little differently; no seat's EV moved by more than 0.0003 bb in a finished solve.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.62.0 - 2026-12-22

- Solving again after you lock a decision takes about half the time. The solve now goes on from the answer you had without letting that old answer slow it down. Measured on an RTX 5090, 15 locks on three flops: 71 seconds before, 34 now, and none of them slower.
- Putting a player model on a solved spot and solving again takes under 3 seconds on a flop where it took about 29. The answer is also closer to the best one: the EVs are 4 to 11 times nearer to a very long solve.
- Reports against a player model are more than twice as fast (8 flops: 106 seconds before, 44 now), and they are now right. Until now such a report stopped before your best answer to that player was found. On our 8 test flops it showed your EV 4 to 8% of the pot too low, and some bets too rarely (Ks7h2d: 66% where the full answer is 77%). Run saved reports against a player model again if you use them. Plain reports and reports with "Trust the read" below 100% were not affected.
- Change a spot you have solved and BUILD it again: the new solve starts from the one before when the two are close, that is the same board, similar ranges and stacks, any bet sizes. That saved about a third of the time over 33 edits on three flops, and the answers were as close to a very long solve as those of a solve from nothing.
- WHY for range bets works its check out in fewer rounds, for the same reason.
- After solving again, the iteration count starts over instead of adding to the old one.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.61.0 - 2026-12-22

- Preflop Lab: games with tournament payouts, games with unequal stacks and games too big for the graphics card in one piece now solve about twice as fast on a graphics card. They get the method other games have had since 1.45.0: while a solve is still rough, a learning round uses 64 of the 1,024 sample deals that price pots with three or more players, a different set every time. Once the accuracy check shows the solve is close, it goes back to all 1,024.
- Measured on an RTX 5090, to the usual target: an 8-player final table went from 101 to 58 seconds, the bubble of a big tournament from 173 to 105, a six-player table with two short stacks from 26 to 12, and an 8-player 150 bb game solved in parts from about 740 to 377. To a gap of 0.01 bb they are 2.5 to 5.6 times faster.
- The biggest game we tried, 8 players at 150 bb with limps and two open sizes (11.5 million decisions), did its first 100 rounds in 5 minutes instead of about 27.
- The answers are as good as before: against much longer solves of the same games the new strategies are as close as the old ones, and no seat's EV moved by more than 0.0004 bb. Every accuracy check still uses all 1,024 deals. The numbers are no longer the same to the last digit as an older version's.
- Solves with the trust dial work as before.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.60.2 - 2026-12-22

- Three-player postflop solves on the graphics card are faster on every flop where suits can be swapped: two-tone, one-suit, paired and three of a kind. On K♠9♠4♣ nothing changes when hearts and diamonds swap, so a heart turn and a diamond turn are the same game, and GTOpen now solves only one of them. Two-player solves and three-player solves on the processor already did this.
- Measured on an RTX 5090: 1.5 to 1.7 times faster on most two-tone and paired flops, 3.3 times on three of a kind and 3.6 times on one-suit flops. A round of a big K♠9♠4♣ solve went from 1.27 to 0.75 seconds, and one of K♠9♠4♠ from 1.26 to 0.35. They also need less of the card's memory (27 GB became 17 and 8), so spots that were a tight fit have more room.
- Flops with three different suits and no pair, about 3 in 10, take as long as before: no two suits are alike there.
- The strategies are the same. Browse and saved solves still hold every turn and river card.
- The pool's three-player solves gain too, once a contributor updates.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.60.1 - 2026-12-22

- Reports and My Hands finish sooner when the graphics card solves them, with exactly the same answers. The card used to wait while the last flop was written down and the next one was made ready. Now those happen beside it: the next flop is set up and the last one is read while the card solves the one between. Making the card ready for a flop is also quicker.
- Measured on an RTX 5090: a report over 8 flops went from 55 to 33 seconds, one with WHY over 4 flops from 48 to 32, and a check of 24 hands from 52 to 36. A report against a player model gains little (60 to 56 seconds), because nearly all of its time is the solve itself. Every number in them is the same to the last digit.
- Without a graphics card nothing changes: the solve already uses the whole processor.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.60.0 - 2026-12-22

- New tab, 5 · PRACTICE: you see the table and act, and the solve's answer comes after you do. It is the same answer an opened hand in My Hands shows: what the solve does with your cards, what each action gives up, ODDS and WHY.
- Your leaks: hands you played are dealt again at one decision, up to 20 in a round. A round is one of your leaks or a mix of them all, and the hands that cost you are mixed with ones you got right. After each answer it says what you did when you played the hand. Your hands are already checked, so nothing has to be solved.
- The solve you have open: whole hands from the flop, turn or river on. You play one seat and the solve plays the other, up to a fold or the showdown.
- Before the flop: one decision a hand from the game open in the Preflop Lab. Pick your seat and the spot: first in, facing an open or facing a 3-bet.
- CLOSE ONES leaves out the easy hands: you get cards whose two best plays are worth nearly the same.
- At the end of a round: how many you played as the solve, what the misses cost next to what they cost when you played them for real, and each miss with its WHY. PRACTICE THESE AGAIN deals only those. Your last rounds are listed under LATELY.
- On a phone each hand is a full screen with the buttons in reach of your thumb. At the desk the keys work too: F, C, R, A, the numbers for the bet sizes, and space for the next hand.
- The six tab names at the top now stay on one line in a window down to about 1,500 pixels wide, also while a solve runs, and on a phone the top bar no longer makes the page slide sideways.
- My Hands: the note that the solve mixes several actions, "so none of them is a mistake", no longer shows under an action that was a mistake.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.59.0 - 2026-12-22

- My Hands: type in a hand you played at a real table. ENTER A LIVE HAND, beside the place for a hand history file, opens a table you click. Pick your seat and your two cards, then say what each player did: fold, check, call, one of the usual sizes, or any amount. Click a seat further round and everyone before it folds. The flop, turn and river come from a deck you click or from the keyboard. Amounts are in dollars or in big blinds.
- Change anything later: click a step in THE HAND SO FAR to change it (what came after stays if it still fits), a stack to correct it, or UNDO to take back the last click. Blinds, seats, an ante and a straddle from UTG or the button are set once per session, and the button moves on by itself for the next hand.
- CHECK THIS HAND checks it against the game open in the Preflop Lab, like the hands of a file, and opens it with the replay, ODDS and WHY. SAVE, NEXT HAND keeps it for later: CHECK THE NEW HANDS then checks only the ones you added. A hand you typed in can be changed or deleted from its replay.
- My Hands on a phone: the live hand is a full screen with an upright table and big buttons at the bottom, so a hand can go in between two deals. The list of hands and the replay now fit a phone's width too, and the tabs at the top stay on one line.
- A hand with a straddle is checked only against a Preflop Lab game with the same straddle. Before, the straddle was not looked at.

## 1.58.0 - 2026-12-21

- Preflop Lab: built-in scenarios for the tables of five more poker sites, the biggest by cash players besides CoinPoker: GGPoker, PokerStars, WPT Global, iPoker and Winamax. There is one per stake, NL2 to NL1000 where the site runs it, each with the site's own rake and cap as its rake page lists them this month. The raise sizes and limps are the ones the CoinPoker scenarios use.
- GGPoker has CoinPoker's rake and caps and rakes a 3-bet pot that ends before the flop, but its six-seat tables have no ante. PokerStars, iPoker and Winamax take no rake before the flop. PokerStars is the ordinary tables; Zoom charges a little less at NL2 to NL10.
- WPT Global is its usual table, not a six-seat one: eight seats, a 2 bb straddle from the first seat and an ante of one small blind from everyone, 4% rake. Its scenarios are 100 bb deep like the others, which is a choice: the site lets you sit with 100 to 1,000 bb, and limps are off, because eight seats with limps make a game of about 5 GB. Tick "allow limps" if your computer has the room.
- The Scenario list now shows each site's tables under the site's name.

## 1.57.0 - 2026-12-21

- My Hands: point at a line of WHY in an opened hand, or tap it, to see which of the other player's hands the line means. A small chart shows their range with the hands of that line lit. Beside it is each kind of hand with what it brings, how much of their range it is, and how many of that kind call, fold or raise. Hands with a draw are listed apart from those without, so "called by third pair" now says whether that is every third pair or only the ones with a flush draw or a gutshot.
- Hands checked before this version get a WHICH HANDS button under the opened hand. It solves that one flop again and adds the hands to its WHY lines.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.56.3 - 2026-12-21

- My Hands: when a player shoves for more than you have left, the opened hand now shows one pot and one price everywhere. With 69.3 bb behind against a raise to 94.1, the line over the solve said "pot 160 bb · 80.9 bb to call" while ODDS worked with 149 and 69.3. ODDS was right: you can only call 69.3, and the 11.6 bb above your stack go back to the raiser whatever you do. The line now reads "pot 149 bb · 69.3 bb to call · 11.6 bb of CO's raise goes back", the table's pot says the same, and ODDS names the raise as it was made: "CO raises to 94.1 (82.5 effective)".
- Nothing needs checking again: open the hand and the amounts are right.

## 1.56.2 - 2026-12-21

- WHY: on the river, the Bluff line no longer counts a better hand's raise as a fold. A hand that bets, is raised by a better hand and folds can still do better than after a check, because the bet it loses is smaller than the bet it would have called after checking. That gain was listed under Bluff as "folds out" those hands, so a top pair that bet half pot could read "folds out straights, sets and better top pair" when the straights and sets had raised it. It now sits in the Block line, which on the river reads "loses less to ... than after a check", and Bluff keeps only hands that really fold, to the bet or to a raise back. The total of a hand does not change. This is the same in Browse, in reports and in My Hands.
- My Hands: a hand checked before this version that shows a Bluff line on the river gets a WHY button under it. It solves that hand's flop again and works WHY out again.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.56.1 - 2026-12-21

- WHY no longer calls the same hand a better one. With A K on a jack-high flop, a call's WHY said "Catches up: behind better ace high now, wins often enough later", and a raise's said it "folds out better ace high". There is no better ace high than A K: those were the other player's A K, which splits the pot. WHY now names them "the same hand", in Browse, in reports and in My Hands, and a call compared with a fold has its own line for them: "Chops: splits the pot with the same hand".
- My Hands: a hand checked before this keeps its old words. Where they may be wrong, a WHY button under the opened hand solves its flop again and puts them right.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.56.0 - 2026-12-21

- Preflop Lab: flops three players see are now valued by a second learned net, trained on solved three-player flops, instead of as if everyone checked to showdown. Checking down gave every hand its full share of the pot, so calls into three-way pots looked too good: in a button, small blind and big blind game the big blind called an open and a call 67% of the time, and now 22%. Against exact solves of real three-way flops the old values were off by 10 to 16% of the pot for a hand, the net by about 5%.
- New games use it by themselves, except games with tournament payouts. Saved games keep the values they were solved with, so RE-SOLVE continues them as before. Flops four or more players see are still valued as a check-down.
- This arrives the next time GTOpen is restarted (it rebuilds itself). A game saved with the new values cannot be opened by an older GTOpen.

## 1.55.4 - 2026-12-20

- Preflop Lab: games with the Leafnet model solve faster on a graphics card. Every 50 rounds the learned flop values are now worked out on the card itself, in about a hundredth of a second, instead of copying the whole solve to the processor and running the model there for about 2 seconds. On our test desktop (RTX 5090) a six-player 100 bb game took 117 seconds to reach its accuracy target instead of 202, at the same round, and every seat's EV came out the same to within 0.0001 bb. It uses about 40 MB more of the card's memory. Games the card has no room for this, and the trust dial, work as before.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.55.3 - 2026-12-20

- Postflop solves on a graphics card work out showdowns faster. On our test desktop (RTX 5090) the showdown step took 0.62 thousandths of a second a round instead of 1.00, a report over eight flops took 50 seconds instead of 61, and a trust sweep 54 seconds instead of 63. The answers are the same, apart from rounding in the last digits, and it uses no extra card memory.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.55.2 - 2026-12-20

- Reports, size comparisons and My Hands keep each flop's solve in full precision when it runs on a graphics card and the computer has the memory for it. Reports against a player model, with or without the trust dial, are then faster and their numbers no longer drift (by up to 0.2 bb in a 5.5 bb pot in our tests). When memory is short, or the flop is solved on the processor, they keep the smaller form as before, so nothing gets slower.
- This arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.55.1 - 2026-12-19

- Reports are a little faster on a graphics card. Between flops GTOpen now keeps its link to the card and its working memory instead of setting both up again, reads back only what the report shows, and keeps the solve on the card while the hero adapts to a player model. On our test desktop (RTX 5090) a report over eight flops took 51 seconds instead of 55, the same report against a player model 154 seconds instead of 162, and with the trust dial at 50% 150 seconds instead of 181.
- A plain report gives the same numbers as before. A report against a player model can differ in the third decimal of a big blind (at most 0.002 bb on those eight flops): the solve used to be rounded on its way off the card and back before the hero adapted, and now it stays on the card as it is.
- Preflop Lab: solves with three or more players in a pot are a little faster on a graphics card, with the same results to the last digit. On that desktop a learning round of a six-player 100 bb game took 40 thousandths of a second instead of 45 and an accuracy check 0.32 seconds instead of 0.39. With the Leafnet model, whose refreshes take as long as before, 300 rounds took 22.7 seconds instead of 23.9.
- After its first postflop solve on a graphics card GTOpen now keeps a few hundred MB of the card's memory and up to 256 MB of the computer's memory until it is closed. That is what saves the set-up time.
- The speed-up arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.55.0 - 2026-12-19

- My Hands: the list of hands has a new column, RESULT, BB: what you won or lost in each hand, in big blinds (what you took from the pot less what you put in). Click the heading to sort by it, biggest loss first; click again for the biggest win first.
- A session read in before version 1.48 shows a dash there. Drop the same hand history file again and the results are added; nothing is checked again.

## 1.54.3 - 2026-12-19

- My Hands: the table of streets under an opened hand comes right under what the step shows. No empty room is kept any more for steps with ODDS and WHY when the step you are on has neither. The arrows stay where they are while you step through the hand.

## 1.54.2 - 2026-12-19

- My Hands: the table of an opened hand is less tall. The line with the arrows and street dots under it now ends about level with the ODDS box beside it when you face a bet, so the WHY blocks start right under both and the hand takes less room. Each seat's chips sit in the free row over the board or under the pot, where they no longer run into the board in a narrow window.

## 1.54.1 - 2026-12-19

- My Hands: the line with the back and forward arrows, NEXT MISTAKE and the street dots sits right under the table of an opened hand, above the WHY blocks. Nothing over it changes height, so it is in the same place at every step and in every hand. It is always a single line: where the room is short the streets read PRE, FLOP, TURN, RIVER, END, and in a very long hand the dots get smaller.

## 1.54.0 - 2026-12-19

- My Hands: the opened hand is laid out tighter, in two columns of one width. The table is on the left with the first WHY block under it; your action, the solve's mix and ODDS are on the right with the second WHY block under them, edge on edge. Before, everything was in one long column beside the table. The hand takes about a fifth less room.
- ODDS and WHY each have a header that stands out: the name on a lit tag and what the block is about in plain words. The verdict (AS THE SOLVE, MISTAKE) sits on the line of your action.
- A click on a header folds that block to one line with its main numbers (pot odds, equity, EQR, MDF, what a bluff needs; for WHY the net and the kind of bet). It stays folded while you step through hands, until you click it again.
- In ODDS a line now parts the three sums: the call, MDF and the bluffs.
- Fixed: "Bluff needs" for your own bet or raise wrote the solve's nearest size instead of the chips you put in (a raise to 7.5 read "7.4 ÷ (7.4 + 7.5 pot)"). It now counts your own chips. The percent was right to within a point.

## 1.53.0 - 2026-12-18

- My Hands: an opened hand now shows the ODDS of each decision after the flop, with the sums written out in the hand's own amounts.
- Facing a bet or a raise: your **pot odds** (the call ÷ the pot with your call in it), your **equity** against the hands the solve bets with there, and your **EQR**, the share of that equity the call really gets you once the betting still to come is counted. The three close: what you get less what you need, as a share of the pot, is exactly what the call earns more than the fold.
- **MDF** against the bet (the pot ÷ the pot plus the bet), beside how much of your range the solve really continues with.
- A bet or raise that is a bluff with your cards, your own or one the solve makes: **how often it has to get a fold** to break even (the bet ÷ the bet plus the pot), beside how often the solve's other player folds to it when you hold those cards.
- Every row has a small bar with a line at the number it has to reach, and its name explains itself when you point at it.
- Hands checked before this version show the pot odds, MDF and the folds a bluff needs right away. Their equity, EQR and the other player's folds were not kept: the ODDS button under an opened hand solves its flop again and adds them (the WHY button does too).
- After the flop and two players only, like WHY.
- Equity, EQR and the other player's folds arrive the next time GTOpen is restarted (it rebuilds itself). Until then the app asks for that restart.

## 1.52.1 - 2026-12-18

- My Hands: the forward and back arrows of an opened hand stay where they are while you step through it. Before, a step with WHY under it was taller than the others, so the arrows and the table of streets below them jumped down under the mouse. The space beside the table is now as tall as the hand's longest step from the start.
- A WHY line in the opened hand uses the room on its right before it goes onto a second line.

## 1.52.0 - 2026-12-18

- My Hands: an opened hand now says why the solve's best action beats yours, folds included. Before, WHY only compared a bet with a check or a raise with a call, so after a call that should have been a fold it explained the raise and said nothing about the fold.
- At each decision after the flop WHY now compares your action with every other choice the solve has there: a call with a fold, a bet with a check, a raise with a call, one bet size with another. Where your action lost chips, the solve's best action comes first and its heading says so, such as "Fold is best: your call compared with a fold".
- A call compared with a fold has its own four lines: **Ahead** (the hands you beat), **Catches up** (hands that are ahead now, where calling still earns), **Loses** (the hands you lose to) and **Loses later** (hands you are ahead of now and lose to by the river). A call that earns its keep is named a bluff-catcher, a value call, a drawing call, a float or a call to improve.
- When you folded, the same lines show what a call would have won and lost, so you can see whether the fold was right.
- The numbers are exact, as before: the lines of a comparison add up to the difference between the two actions' EVs with your cards.
- WHY in Browse and in the hand review: where a better hand calls and the bet still gains, the line read "Draw" for every hand without a pair. For a hand with no real draw, such as ace high that can pair up, it now reads **Improves**. "Draw" is kept for flush and straight draws.
- Hands checked before this version keep the one comparison they had. The WHY button under an opened hand solves its flop again and adds the rest.
- A choice the solve hardly ever makes at that spot is left out, because the solve never learned what follows it. After the flop and two players only, as before.
- The new comparisons arrive the next time GTOpen is restarted (it rebuilds itself). Until then the app asks for that restart.

## 1.51.0 - 2026-12-18

- Finding the best bet size is faster. The comparison solves the same flop once for each candidate size, and those solves end close to each other. Each size now starts from what the solve of the nearest size learned instead of from nothing, and reaches the same accuracy in about half the rounds. This is the Best size report, FIND BEST SIZE in Browse and in a street report.
- On our test desktop (RTX 5090), comparing five sizes plus the fine search on eight single-raised flops took about 4 minutes instead of 4 minutes 50. Four flops for the first player to act took 2 minutes 10 instead of 2 minutes 36, and four 3-bet pot flops 37 seconds instead of 47. The seconds fall less than the rounds because on a graphics card about 2 seconds of every solve are setting up and reading the result back, which this does not touch.
- On a computer without a graphics card the gain is bigger, because there the rounds are nearly all of the time: in a processor test on turn spots, the solves that had a neighbour to start from took 10 seconds instead of 17.
- The results are the same within the accuracy of the solves. In 82 pairs of solves on the desktop every EV agreed between the two ways. The best size was the same on 13 of 16 flops; on the other 3 the sizes tie, and the one named best changed inside the same tie band. One tie band came out one size wider.
- There is nothing to set. A size more than twice or less than half the nearest solved one still starts from nothing, because a start from that far away does not help.
- GTOpen is now built for the processor of your own computer instead of for any 64-bit processor. The results are identical to the last digit; the parts of a solve that run on the processor are faster. On the test desktop (Ryzen 5950X) 60 rounds of a deep flop on the processor took 31 seconds instead of 37. Solves on the graphics card change little.
- Both arrive the next time GTOpen is restarted. That start rebuilds everything once, which takes about 4 minutes.

## 1.50.0 - 2026-12-18

- Postflop solves are smaller and faster on flops with a pair in two suits and a third card in another suit (7♣7♦A♥, about 1 flop in 12), and on three-of-a-kind flops. On 7♣7♦A♥ nothing changes when clubs and diamonds swap, so the two halves of the game are the same and GTOpen now solves one of them. It did this for two-tone and one-suit flops already, but missed it when the suits to swap were on the board.
- On our test desktop (RTX 5090) 200 rounds of a deep single-raised pot took 3.4 seconds instead of 5.0 on 7♣7♦A♥, with a fifth less card memory, and 2.0 seconds instead of 5.3 on 7♣7♦7♥, with a third less. Turn boards with two pairs gain the same way. Every other board solves exactly as before.
- The results are the same, within the accuracy of the solve. There is nothing to set.
- On these flops a lock on single combos now has to treat twin combos alike (A♣K♣ and A♦K♦ on 7♣7♦A♥), as it already did on two-tone flops. The lock editor names the twin that is missing.
- A solve of such a flop that an older version saved with locks loads and runs as it always did. Where its locks treat twins differently, GTOpen keeps solving it the old way instead of reading it wrong.
- Thanks to soray42, who found and built the speed-up (pull request 213).
- The speed-up arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.49.1 - 2026-12-18

- A solve's progress no longer freezes just after it starts. If you started a solve right after building, editing a lock, stopping or loading, a late status reply from before the solve could stop the progress line, the iteration count and the chart from updating while the solve went on. In the postflop solver it could also show "solve done" at once, and then miss the real end of the solve and the Browse refresh. Fixed in the Preflop Lab and the postflop solver. A refresh of the page is enough.
- Thanks to Eric Hauser, who found and fixed this (pull request 218).

## 1.49.0 - 2026-12-17

- My Hands: an opened hand now shows WHY at each of your decisions after the flop. Under the solve's mix for your cards it lists what your bet gains (value, equity denial, bluff) and what it costs (pays off, gets raised, loses action), in big blinds, with the kinds of hand each comes from, and how they net out against a check. It is the same split as WHY in Browse, for your own two cards.
- When you checked or called, WHY is about the bet or raise the solve makes most there, so you see what you passed up.
- The check works WHY out while it has the hand's flop solved. On our test machine that added 0.2 seconds to a flop whose solve took a minute.
- A hand that was checked before this version has no WHY stored. A WHY button under the opened hand solves that one flop again and adds it.
- No WHY before the flop, for a fold, or in pots with three or more players. Where the solve bets its whole range and you bet too, the hand says so and Browse's WHY covers it.
- This version needs GTOpen restarted (it rebuilds itself): the header shows "restart GTOpen" until then.

## 1.48.6 - 2026-12-17

- My Hands: OPEN IN BROWSE in an opened hand now has dark text on its green, like SOLVE and the app's other green buttons. Its text was yellow, which was hard to read.
- The step buttons above it (back, on, NEXT MISTAKE) had the same stray yellow text and now read like the app's other buttons.
- A refresh of the page is enough to get this.

## 1.48.5 - 2026-12-17

- Browse, HANDS: the tip on a color block of a hand card now looks like the app's other tips: the action with its color, the hand, and how often and EV lined up in a small table. It was one plain line of text.
- A refresh of the page is enough to get this.

## 1.48.4 - 2026-12-17

- My Hands: the text in the YOU column now has the color of the action you took, the same colors as the charts: a fold is blue, a check or call green, a bet or raise red, and a bet or raise all-in purple. This holds in the hands list and in the opened hand.
- In the opened hand the row of your costliest decision keeps its red edge and tint. Its YOU text no longer turns red for that, so red there always means a bet or raise.
- A refresh of the page is enough to get this.

## 1.48.3 - 2026-12-17

- My Hands: the green line round an opened hand now goes all the way round. The hand's row in the list had no line on top, a double line on its left and none on its right.
- A refresh of the page is enough to get this.

## 1.48.2 - 2026-12-17

- Preflop Lab: the ante in the built-in CoinPoker scenarios from NL25 up is now 0.24 bb from every seat, not 0.16. CoinPoker's NL25 tables charge $0.06 today; the 0.16 came from hands played in the spring, when it was $0.04.
- Only NL25 is confirmed at the table. NL50, NL100, NL200 and NL500 use the same 0.24 bb as our best estimate, so check the lobby if you play those.

## 1.48.1 - 2026-12-17

- Preflop Lab: the built-in CoinPoker scenarios from NL25 up now have the ante those tables play with: 0.16 bb from every seat ($0.04 at $0.10/$0.25, $0.08 at $0.25/$0.50). NL2, NL5 and NL10 have no ante, as before.
- The NL25 and NL50 ante is read from real hands played there. For NL100, NL200 and NL500 we assumed the same 0.16 bb and have not confirmed it, so check the lobby if you play those.
- The small blind is now 0.4 bb in the NL5, NL25 and NL500 scenarios, because those tables are $0.02/$0.05, $0.10/$0.25 and $2/$5. It was 0.5 bb.

## 1.48.0 - 2026-12-17

- My Hands: the replay of a hand now ends with how the hand ended. One more step after the last action, RESULT, shows who took the pot and how much, the cards the other players turned over at the showdown, and what the hand did to your stack ("YOUR RESULT · −30.4 BB").
- A player who mucked reads "did not show". A hand run twice lists each board with who won it. A cash-out of an all-in is shown as what it paid.
- Hands you read in before this version do not have their ending stored. Drop the same hand history file on My Hands again: the hands you already have get their ending, no new session is made and nothing is checked again. Until then the last step of a replay says so.
- A refresh of the page is enough to get this.

## 1.47.2 - 2026-12-17

- My Hands: in a hand's replay it is now plain who you are up against. A player still in the hand has a lit seat and blue card backs, and a seat that folded fades further into the table. Before, the two looked almost alike.
- A refresh of the page is enough to get this.

## 1.47.1 - 2026-12-17

- My Hands: an opened hand now replays from the beginning, at the deal. Before, it opened at your costliest decision. NEXT MISTAKE still jumps straight to the mistakes.
- A refresh of the page is enough to get this.

## 1.47.0 - 2026-12-17

- My Hands: OPEN IN BROWSE now fills Bet sizing with more than the hand's own sizes. The sizes the hand was played with are still there, and the common ones come beside them: a small bet (33%), a big one (75%) and an overbet (125%) on every street, the usual raise, and a lead on the turn and river into the player who bet last.
- A real size that is about the same as a common one takes its place (a 67% bet stands where 75% would be). Any other real size is added (a 188% shove sits beside 125%), and a real raise is added beside the usual one. Before, a real size always replaced the nearest one, and a real raise was the only raise.
- How many of the common sizes you get depends on room. A 3-bet pot fits with all of them. A single-raised pot 100 bb deep with every size on every street is too big for any graphics card, so GTOpen tries the widest set first and steps down until the solve fits your card as it is at that moment: the flop overbet and the leads go first, then turn sizes, then river sizes. With no room for any of it you get what you had before. Without a graphics card the same is done by the size of the tree.
- Browse still opens at your decision with your hand picked. The solve has more sizes than the check had, so it takes longer than before and its numbers can differ a little from the ones in the list.
- A refresh of the page is enough to get this.

## 1.46.0 - 2026-12-17

- My Hands: a hand that is already in one of your sessions is no longer read in twice. Drop a newer export of the same tables and the new session holds only the hands you did not have yet, so no flop is solved a second time.
- Under the drop area it says how many hands were skipped and which session has them. If the file holds nothing new, no session is made.
- Sessions you already have are not changed. To read a file in from the start, delete its session first.
- A refresh of the page is enough to get this.

## 1.45.1 - 2026-12-17

- Preflop Lab: eight new built-in scenarios for CoinPoker's six-max cash tables, one per stake from NL2 to NL500. They differ only in the rake cap: 5% rake at every stake, capped at 10 bb (NL2, NL5, NL10), 8 bb (NL25, NL50), 5 bb (NL100), 3 bb (NL200) and 1.6 bb (NL500).
- The rest is the same in all eight: 100 bb stacks, opens of 2 bb, 3-bets and later raises of 3 times the raise in position and 3.5 times out of position with the callers' money added, up to 4 raises, all-in as a raise size, a jam once a raise commits over 33% of the stack, and limps allowed.
- Their rake type is GG Network, because CoinPoker uses the same rule: a pot that ends before the flop is raked only after a 3-bet.
- The caps are the ones for five or more players dealt in, as listed by rake trackers in October 2026. Check the lobby if a cap matters to you.

## 1.45.0 - 2026-12-17

- Preflop Lab: solves with three or more players in a pot are about two and a half times faster on a graphics card. On our test desktop (RTX 5090) 200 rounds of a six-player 100 bb game took 19 seconds instead of 50.
- How: pots with three or more players are priced on 1,024 sample deals. While a solve is still rough, a learning round now uses 64 of them, a different set every time, so every deal is still used equally often. Once the accuracy check shows the solve is close (a total gap under 0.01 bb), it goes back to all 1,024, because the last digits need them. So the gain is largest early: about 3 times faster to a gap of 0.02 bb, 2 times to 0.01 and 1.5 times to 0.005 on the games we timed.
- Every accuracy check uses all 1,024 as before, so the accuracy shown is measured exactly as it was.
- A solve's numbers are no longer the same to the last digit as an older version's. Solving the same game the same way twice still gives the same answer.
- Games with tournament payouts (ICM), the trust dial, side pots from unequal stacks, and games too big for the card in one piece are solved as before for now.
- The speed-up arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.44.3 - 2026-12-17

- Preflop Lab: solves with three or more players in a pot are faster on a graphics card, with the same results to the last digit. On our test desktop (RTX 5090) 200 rounds of a six-player 100 bb game took 42 seconds instead of 53.
- The card used to start eight small jobs for every range it might need in a pass, and most of them had nothing to do. It now starts one.
- Leafnet games: preparing what the net reads at each refresh takes a little over half the time (0.4 seconds instead of 0.7 per refresh on that game).
- The speed-up arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.44.2 - 2026-12-17

- Browse and Reports: WHY is worked out much faster. It used to go through the other player's range one hand at a time and replay the whole spot for each; it now follows each of your hands down only the lines that hand actually plays. The answers are the same as before.
- On our test machine (4 processor threads) WHY on a wide single-raised flop took 3 seconds instead of 3 minutes. A report with WHY switched on saves that time on every flop.
- A bet the whole range makes (a range bet) still takes a while the first time: GTOpen has to work out what a check would have earned first, and that part is a solve of its own.
- The speed-up arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.44.1 - 2026-12-17

- Preflop Lab: solving with the Leafnet model is faster. Most of the model's file turned out to be dead weight that does nothing except slow the processor down, and GTOpen now skips it. The results are exactly the same as before, to the last digit.
- How much it saves depends on the game. On our test PC a six-player 100 bb cash game solved about a fifth faster (200 rounds in 60 seconds instead of 75). A game with few two-player flops, such as a short-stacked tournament table, hardly changes.
- The speed-up arrives the next time GTOpen is restarted (it rebuilds itself).

## 1.44.0 - 2026-12-16

- Preflop Lab: games with tournament payouts (ICM) now use the Leafnet model for two-player flops, like every other game. Until now they used a simpler estimate. GTOpen turns Leafnet's answer into prize money and counts the risk to the stacks still behind.
- We checked it on 24 two-player flop pots from four tournament stages (final tables, the bubble and 10% left), each solved on 8 flops with the payouts on. What a whole range is worth was off by 1.5% of the pot on average, against 2.7% with the simpler estimate. Single hands are still rougher than that, so treat close decisions as approximate.
- These games take about twice as long to solve as before. They are still solved without blockers.
- A saved tournament game keeps the flop values it was solved with. Press BUILD GAME and solve again to get the new ones.
- This version needs GTOpen restarted (it rebuilds itself): the header shows "restart GTOpen" until then.

## 1.43.0 - 2026-12-16

- Preflop Lab: a player model built from real hands can now answer a raise differently depending on which seat raised and how big the raise is. Until now it had one answer per situation, with only a few size steps. The models that ship with GTOpen do not have this data and play as before; docs/raise_corrections.md says how to add it to a model of your own.
- Such a model also answers big raises itself when you put it on a seat. Other models still leave a raise of 25% of the stack or more to the solver. "Adaptive responses from % of stack" in the model editor changes this for either kind.
- This version needs GTOpen restarted (it rebuilds itself): the header shows "restart GTOpen" until then.

## 1.42.1 - 2026-12-16

- Fixed a rare wrong EV. When a hand's own cards block nearly everything the other player can hold, so it is only up against a tiny sliver of their range, the EV shown for it could be off by several big blinds (a fold could show +7 bb instead of 0). Those hands now show the right EV, whether the solve ran on the CPU or the graphics card.
- Solving speed is unchanged.
- Thanks to Tomasz Boguslawski, who found and fixed this (pull request 219).
- This version needs GTOpen restarted (it rebuilds itself): the header shows "restart GTOpen" until then.

## 1.42.0 - 2026-12-12

- Postflop solves too big for your graphics card's memory now still run on the graphics card, a part at a time, instead of dropping to the much slower CPU. Trees about one and a half to two times bigger than before fit this way. There is nothing to set: GTOpen picks it by itself.
- A solve that fits the card runs exactly as before, with the same results at the same speed. A part-at-a-time solve gives the same results too; each step takes about a quarter longer than a normal GPU solve, or more when the card is very tight.
- Before a solve, the memory line says "fits the GPU a part at a time" for such a tree. Solves with node locks, least-exploitable fitting or Trust the Read are not covered yet: when too big they go to the CPU as before.
- Thanks to soray42, who built this (pull request 115).
- This version needs GTOpen restarted (it rebuilds itself): the header shows "restart GTOpen" until then.

## 1.41.0 - 2026-12-12

- Preflop Lab: a new "Rake type" choice decides which pots the rake is charged on. "No Flop, No Drop" (the default) only rakes pots that reach the flop; "Full" rakes every pot, including one that ends before the flop; "GG Network" rakes a preflop pot once there has been a 3-bet.
- The choice belongs to the game you build, so saved scenarios and saved games keep theirs. Older scenarios and saves stay No Flop, No Drop.
- Update and refresh the page. GG Network needs the program rebuilt and restarted (close and reopen GTOpen); the header says when a restart is waiting.

## 1.40.2 - 2026-12-11

- Bold zeros are easier to read. In small bold numbers (the WHY tables in Browse and every other bold number in the app) the zero no longer has a dot in the middle, so it cannot be mistaken for an 8 or a 9. Numbers that are not bold look as before, and nothing moved or changed size. A refresh of the page is enough.

## 1.40.1 - 2026-12-11

- My Hands: the CHECK THE REST button now says how many hands it is for ("CHECK THE REST · 258 HANDS"). When some of them were left out before as too big for the graphics card, a note beside the button says how many, and what happens to them this time with and without GPU only. A refresh of the page is enough.

## 1.40.0 - 2026-12-11

- **My Hands: OVER TIME.** A fifth view. One bar per sitting, week or month shows the big blinds per 100 hands your mistakes cost, so you can see whether the number is coming down. Point at a bar for its hands and loss; click it to see those hands.
- Below it, your biggest leaks then and now: what each cost per 100 hands in your first third of the hands and in your last third, a small line of the time between, and a plain verdict: getting fixed, getting worse, no change, or too few to tell.
- A verdict is only given when the number of mistakes moved more than chance would move it. Click a leak to see its hands.
- A sitting ends with a break of more than an hour. The filters above narrow it: pick a seat to see that seat over time.
- Nothing has to be checked again, and a refresh of the page is enough.

## 1.39.0 - 2026-12-11

- **My Hands: PREFLOP CHART.** A fourth view. Pick a seat and a spot (folded to you, against an open, your open was 3-bet and so on) and see two charts side by side: what you did with each hand, and what the solve does with the very same cards.
- Hands where you made the same mistake again and again are framed in yellow. Point at a hand for the numbers; click it to see its hands in the list.
- WHERE YOU DIFFER adds the mistakes up in words ("You fold, the solve raises"), with the hands, how often and what it cost. Click one to see those hands.
- Against an open you can pick the seat that opened: the big blind against a button open is a chart of its own.
- A hand you were not dealt in the spot is dark in both charts. The filters above (date and the rest) narrow the charts too.
- Nothing has to be checked again, and a refresh of the page is enough.

## 1.38.0 - 2026-12-11

- **My Hands: YOU VS THE SOLVE.** A third view beside HANDS and LEAKS. It lists the numbers a tracker shows (VPIP, PFR, raise first in, 3-bet, fold to a 3-bet, big blind defence, c-bet, fold to a c-bet, and the turn and river bets, folds and raises), each beside how often the solve does the same thing with the very cards you were dealt in the very same spots.
- So the yardstick is not a "healthy range" taken from other players: it is the solve of your own hands. A dot and a tick on one line show the gap, and numbers close to the solve are dimmed.
- Each line also shows the mistakes that moved the number and the big blinds they cost. Click a line to see those hands in the list, each opened at that decision.
- The filters above narrow it: pick a seat to see your numbers from that seat only.
- Nothing has to be checked again, and a refresh of the page is enough.

## 1.37.0 - 2026-12-11

- **My Hands: LEAKS.** A new view beside the list of hands (the HANDS / LEAKS switch under the four tiles). It adds your mistakes up by habit, costliest first: "BB against a BTN open: you fold too often".
- Each line shows how often you were in the spot, how often you took the action and how often the solve takes it with the very cards you were dealt, how many times it was a mistake, the big blinds it cost, and the cost per 100 hands. A dot and a tick on one line show you against the solve at a glance.
- When you take an action no more often than the solve but with other hands, the line says "the wrong hands" instead of "too often". A bet or raise of the wrong size is a line of its own.
- GROUP BY puts the same mistakes together by spot, by street, by the line you took to get there ("River, after you bet the flop and checked the turn"), or by what you held (top pair, a flush draw, a pocket pair).
- Click a leak to see its hands in the list. Each opens with the replay at that very decision. The filters above (date, seat, spot and the rest) narrow the leaks too.
- Nothing has to be checked again: the leaks are counted from the hands already checked.

## 1.36.0 - 2026-12-11

- **Share solves: your own solve is shared, and nothing is solved twice.** With SHARE SOLVES on, each flop you solve with ranges from a Preflop Lab solve now goes to the public pool just as you solved it, with your bet sizes. Before, GTOpen solved every shared spot a second time on the pool's bet sizes. The pool gets solves with many different bet sizes this way, each labelled with its sizes so it can be picked or skipped for training.
- The panel says what is sent: the flop, both ranges, pot, stacks, rake, the bet sizes of your solve and the solved values. From My Hands the flop you played is sent with its pot and stacks, and the bet sizes of that solve include the sizes that were bet in the hand; your cards, the turn and river cards, names and dates are never sent. Untick My Hands under Set up to keep those to yourself.
- Only a plain, finished solve is shared: none with a lock, a player model or tournament payouts, and none stopped before it was accurate to 1% of the pot.
- Solving each spot once more on the pool's bet sizes is now an option under Set up, off unless you tick it. Flops that were waiting for that second solve are dropped from the list.
- The top bar item reads SHARE SOLVES whether it is on or off; the light beside it shows which.
- GTOpen has to be closed and started again for this one.

## 1.35.3 - 2026-12-11

- My Hands, with two GTOpen programs open on one PC: when both were asked to check hands at the very same moment, both could start, and on the same session one could write over the other's results. Now only one can start, whatever the timing; the other says "Hands are being checked already." If GTOpen is closed or crashes in the middle of a check, nothing is left behind to clear. GTOpen has to be closed and started again for this one.

## 1.35.2 - 2026-12-11

- **Share solves: My Hands sessions checked before the switch now share too.** With SHARE SOLVES on, CHECK THE REST first finds the Preflop Lab spot behind each waiting flop again (the same game has to be open in the Lab), and each flop it then solves puts that spot on the sharing list. They show as waiting while the check runs and are solved for the pool once it has ended. A refresh of the page is enough.

## 1.35.1 - 2026-12-11

- **Share solves: the relay has a new home.** The small service that takes shared solves moved to another host, and GTOpen now looks its address up before it sends, so a later move needs no update. Solves waiting to be sent are kept. GTOpen has to be closed and started again for this one.

## 1.35.0 - 2026-12-11

- **My Hands: filters for the list.** A line of six buttons over the list: Date, Spot, Seat, Worst street, Hole cards and Lost. Each opens a small box of picks, and the line says how many hands are left and what they lost. Picks inside one filter are alternatives (CO or BTN), and the filters narrow each other (CO or BTN, in 3-bet pots, in the last 7 days).
- Spot has three parts: the pot before the flop (limped, single-raised, 3-bet, 4-bet or more), your part in it (you made the last raise, you called or checked, you folded) and the players on the flop (two, three or more, or no flop for you). Hole cards is a grid of all 169 hands with buttons for pairs, suited, offsuit, broadway, suited aces and suited connectors. Date takes two days or the session's last day, 7 days or 30 days.
- A refresh of the page is enough for this one.

## 1.34.1 - 2026-12-11

- My Hands: the progress bar of a check now fills with the number of flops solved, so it agrees with "flop 216 of 1,395" beside it. With the quickest first it went by the size of the flops and stood near empty for a long time. The time left still goes by size, and pointing at it says why. A refresh of the page is enough for this one.
- My Hands: the pace of a check says what it is. "2.1 s a flop now" is how fast the flops went over about the last minute; before, it was the average since the check began, which says little once the quick flops are done. Pointing at it gives that average too. Also a refresh only.
- My Hands, GPU only: a flop that would fit the graphics card but not the memory other programs leave free on it right now is left out and marked, like one too big for the whole card. Before, it ended the check. The check still stops with a note when the card has no room at all or stops answering. GTOpen has to be closed and started again for this one.
## 1.34.0 - 2026-12-11

- **Share your solves with the public pool (off unless you turn it on).** A new switch at the right of the top bar, SHARE SOLVES. With it on, each flop you solve with ranges from a Preflop Lab solve is solved once more on the pool's bet sizes, while nothing else is solving, and added to the public training data behind the Preflop Lab's flop values. It stops the moment you solve something yourself.
- No account and no setup are needed, and sharing is anonymous unless you give a name. The panel says what is sent (the flop, both ranges, pot, stacks, rake and the solved values) and what never is (hand histories, your cards, anything anyone did, screen names), and "see what was sent" shows the files exactly as they left your PC.
- Postflop solves, reports and My Hands can each be left out. My Hands shares the kind of spot on a new random flop, never the hand you played. Flops with ranges you typed, pasted or edited, or from the Pre-solved GTO charts, are never sent.
- GTOpen has to be closed and started again for this one.

## 1.33.0 - 2026-12-11

- **My Hands: choose the order the flops are solved in.** QUICKEST FIRST (the new default) sizes every flop up and solves the small ones first, so most hands are checked early and the long solves come last. FILE ORDER solves them as they are in your file. With the quickest first, the time left is worked out from the flops' sizes, not their number.
- **My Hands: GPU only.** Tick it and no flop is solved on the processor. A flop too big for the graphics card is left out and marked in its row, and CHECK THE REST tries it again. If the card cannot be used at all (other programs fill it, or its driver stopped), the check stops and says so instead of crawling on the processor for hours.
- GTOpen has to be closed and started again for this one.

## 1.32.3 - 2026-12-11

- **My Hands: the list shows each hand's number and date.** The number is the hand's place in your file, the date is the day it was played; point at either for the site's own hand number and the time. Both columns sort, and in those two orders every hand keeps its place, the unchecked ones too.

## 1.32.2 - 2026-12-10

- **My Hands: a running check shows in every GTOpen on the PC.** With two GTOpen programs open at once (say one for the desk and one for the phone), a check started in one now shows in the other too, with its progress and a working STOP, and the other can no longer start a second check on top of it. GTOpen has to be closed and started again for this one.

## 1.32.1 - 2026-12-10

- **My Hands says clearly when a check is running.** The top bar shows "checking hands · flop 13 of 2,104" on every tab, also after a refresh, and a click on it opens My Hands. Solving the flops is what keeps the GPU busy.
- The progress line beside STOP now shows the hand whose flop is being solved, how long a flop takes and about how long is left. The session list marks the session being checked, and another session's page says which one is running, with a button to go there.

## 1.32.0 - 2026-12-10

- **My Hands: a hand replayer.** Click a hand and a table plays it back, starting at your costliest decision. Step back and on with the two arrow buttons or the arrow keys, or jump with NEXT MISTAKE. Your seat and your action are marked green where you played as the solve, yellow for a small loss and red for a mistake.
- Beside the table, at each of your decisions: what the solve does with your exact cards and what each action gives up. Under the table there is one dot per step of the hand, your decisions as the bigger dots in the same three colours. A click on a dot, or on a line of the list below, jumps there.

## 1.31.1 - 2026-12-10

- **My Hands now reads CoinPoker's own hand history files.** A file exported from CoinPoker was read as "not no-limit hold'em" from the first hand to the last, so CHECK ran for a second and checked nothing. It is read properly now, all-ins, straddles and hands run twice included. A file read by the older version has to be dropped on the tab once more: delete the old session, drop the file, press CHECK.
- Bomb pots and Omaha hands in a file are left out, and the tab says how many. A hand with a straddle, an extra blind or a splash pot is listed and not checked, and so is a hand whose ante or small blind is far from the game's in the Preflop Lab (the grey tag says which).
- A session is named by the stakes most of its hands were played at and by its first and last day.

## 1.31.0 - 2026-12-10

- **Browse: a COMPARE tab puts the two ranges side by side.** It sits with HANDS, FILTERS and the other tabs under the actions. One row each for combos, EV, equity and EQR, with one player's number on the left, the other's on the right and a bar for each growing out from the middle. Under them, the equity buckets: how much of each range has 90 to 100% equity, 80 to 90, and so on down to 0 to 25, so you can see at a glance who holds more of the strong hands and who holds more of the weak ones. The larger number of each row is the brighter one.
- The equity rows work like the rows of FILTERS: point at one and the grid shows those hands of the player it is on, click to keep the filter. The numbers stay those of the whole ranges. Three-player spots get the same rows with a column per player.

## 1.30.0 - 2026-12-07

- **New tab: 4 · MY HANDS. Load the hands you played and see where your play cost the most against the solve, worst first.** Drop a hand history file (the text a poker site writes) on the tab and press CHECK. Every hand is checked before the flop against the game open in the Preflop Lab, and every hand that two players took to the flop gets its own flop solve, with the two ranges that reach it and the bet sizes really used.
- **The list is one line per hand:** your cards, your seat, the spot, your costliest decision, what the solve does there with your exact cards, and the big blinds it cost. Click a column to sort. On top, in words: what you gave up in all, per 100 hands, the one mistake that costs most if there is one, and the loss street by street.
- **Click a hand to see it street by street,** with every decision you made, the solve's mix for your cards as a bar, and what you lost. Point at a bar for each action: how often the solve takes it with your hand and with all hands, and what it gives up. OPEN IN BROWSE solves that flop again and opens it at your decision with your hand picked.
- **Only solved play is judged.** A hand with three or more players on the flop is checked before the flop only, and a hand that leaves what the solve covers (a limp in a game solved without limps, a play the solve never makes) is checked up to there. A grey tag in the row says which, and why.
- The hands stay on your computer, in GTOpen's saves folder. Nobody's name is kept. Checking the flops uses the same solver as the reports, so the two take turns. Typing in a live hand is not in yet.
- This version needs GTOpen restarted (it rebuilds itself): the header shows "restart GTOpen" until then.

## 1.29.1 - 2026-12-07

- **WHY: a reason that is true of only some combos now says which.** On A♠7♠6♠ the popup for Q8s read "Value: called by flush draws and top pair", but only Q♠8♠, the flush, bets for value; the other three combos are bluffs. Such a line now starts with the combos it is about ("Only Q♠8♠: called by top pair and flush draws", or "Only with a ♠:" for an offsuit hand), and the heading names the odd combos' kind of bet: "Q8s · Bluff and equity denial (Q♠8♠: value bet)". A reason most of the hand's combos share reads as before.

## 1.29.0 - 2026-12-06

- **Turn and river reports: strong hands and draws are listed one by one.** The filters beside the grids used to pool every strong hand into "Two pair or better" and every draw into "Draws". They now list straight flush, quads, full house, flush, straight, set, trips and two pair apart, and combo draw, flush draw nuts, flush draw, OESD and gutshot apart, under the same names as Browse. The rare ones show too, with their share of the range. The same finer kinds are in the Follow menu of Barrel paths, the rows of Best size and the menu of Compare. A river read made before this is read again once.
- **Grids: a filter for a rare kind of hand lights its cells.** With a filter on, a cell went dark when the hands left in it were under 1% of its combos, so a filter such as "Flush" could show a number over a grid with no cell lit. Under a filter the cut now follows the fullest cell of the grid.

## 1.28.3 - 2026-12-06

- **Best size: the card to try sizes on is picked from a box of cards in the four suit colours.** The old menu was drawn by the phone itself, which ignores the app's colours (diamonds came out red, clubs black). The button now opens the app's own box: one row per suit, ace to two, each card in its suit colour. Sizes already typed beside it are kept when a card is picked.

## 1.28.2 - 2026-12-06

- **Turn and river reports: a read no longer fails on one bad reply.** Reading the rivers is about a thousand replies, and on a phone over the tunnel one of them can be dropped or cut short, which stopped the whole read with "200 — invalid JSON response". A reply that fails like that is now asked for again, up to four times. If the connection really is gone, the message says so in plain words beside the button, and pressing READ THE RIVERS again reads only the rivers that are still missing.

## 1.28.1 - 2026-12-06

- **Turn and river reports by rank: a rank is no longer called a "Flush card" when only one of its cards brings the flush.** On a flop with two of a suit, every rank row read "Flush card", named after its one card of that suit. A rank now says what its cards are (overcard, blank, straight card, pairs the board) and names the flush card beside it, for example "Overcard · A♠ flush". This shows in the Grids list and grid headings, Barrel paths and the tooltips. Grouping by KIND OF CARD is unchanged: there the flush cards are their own group.

## 1.28.0 - 2026-12-06

- **Barrel paths: pick the hand to follow from a grid, down to the exact combo.** The text box is replaced by a "one hand" button. It opens the 13 by 13 grid with the hands the player holds lit; click one to follow it, and the combos it is made of appear under the grid (A♣3♣, A♥3♥ and so on) so you can follow just one of them. For one exact combo the rivers are read again once per visit (seconds).

## 1.27.1 - 2026-12-06

- **Best size: cleaner rows.** The two columns of words to the right of the bars are gone (the size in words and the average size). Point at a row for a formatted box with the share of each bet size. The number left of a bar is now headed "bets, any size": how often the player bets at all there; the bar splits those bets by size.

## 1.27.0 - 2026-12-06

- **Turn and river reports, Barrel paths: follow one hand.** A box beside Follow takes a hand (55, A5s, KQo, or AK for the suited and the offsuit hand together) and the three columns then show that hand alone: how often it bet the flop, what it does on each kind of turn card, rank or suit, and on the rivers after a bet and a call. Rivers read before this version are read again once (seconds).

## 1.26.0 - 2026-12-06

- **Turn and river reports, Barrel paths by rank: slim rows.** With a row per rank, each row is now one line (the rank, its bar and the number side by side), so all thirteen fit in about half the height. The river column does the same when it lists ranks.
- **Barrel paths: both lists sort.** A "Sort by" line over the turn list and the river list sorts by rank (or kind of card, or suit) or by any one action: each bet size, the check, or all bets together. Click again to turn the order round. Sorted by an action, the number on each row is that action's share.
- **An all-in shows its size as a share of the pot**, like the other bets ("All-in 81.37 (215%)"), everywhere in the turn and river reports.

## 1.25.0 - 2026-12-06

- **Turn and river reports: tooltips laid out like the rest of the app, and at the pointer.** Pointing at a column of the Chart (a card, a group heading or a TOTALS bar) now shows a formatted box beside the pointer, not a line of text under the chart: the card, one row per action with its colour, and EV, equity and EQR for both seats. The hands in Grids get the same kind of box in every view (STRATEGY, CHANGE FROM AVERAGE, KIND OF BET, EV).
- **Chart: EV, EQUITY and EQR bars are shaded** like Browse's EV view, red at the lowest card (or group) through yellow to green at the highest, with a key under the chart.

## 1.24.1 - 2026-12-06

- **Turn and river reports: progress shows where you pressed.** READ THE RIVERS on Barrel paths, WORK OUT WHY on Compare and KIND OF BET on Grids now show their count and a progress bar in place of the button (or beside the switch), not in a line at the top of the page.

## 1.24.0 - 2026-12-06

- **Turn and river reports, Grids: a FILTERS panel in place of the long row of hand types.** The kinds of hand now sit in a panel beside the grids, built like the FILTERS tab of Browse: each row shows the hand's share of the range and a bar of how it plays over all the cards. Point at a row and the grids show those hands only; click to keep it on. Several can be on at once, INCLUDE / EXCLUDE turns the choice round, and clear takes them all off. "As held on the flop / turn" is in the panel too.
- With the panel beside them the grids keep their size: four to a row when the library panel is hidden or the window is wide, three otherwise.

## 1.23.1 - 2026-12-06

- **Turn and river reports, Chart: TOTALS.** A new switch beside the grouping shows one bar per group (each kind of card, rank or suit, its cards added up) in place of a column for every card. Works with STRATEGY, EV, EQUITY and EQR. A click on a bar opens the hand grid for those cards.
- **Grids, ONE AT A TIME: the list sorts by column.** Click a heading (rank, kind of card, or the number) to sort by it; click again to turn the order round.
- **In short folds away.** It now shows a small arrow; click the line to close or open it. Reports remember how you left it.

## 1.23.0 - 2026-12-06

Edits to the turn and river reports from testing.

- **Grids: every grid is the same size, four to a row.** The size no longer changes with the text above a grid, with what the grids show (KIND OF BET used to rearrange them) or with how many there are. A narrower window gets fewer grids on a row instead of smaller ones.
- **Grids: ONE AT A TIME.** A new switch beside ALL GRIDS shows a list with one row per rank, suit or kind of card, each with its bar and number, and one bigger grid beside it. Point at a row to see its grid; click to keep it.
- **Barrel paths by rank or suit.** The turn column and the river column can be grouped by KIND OF CARD, RANK or SUIT. Rivers read before this version are read again once.
- **Cards in their suit colours** in the card menu of Best size and in report names such as "Best size As7h2dQs BTN", in the library and on top of the report.
- **The library panel can be hidden.** A small arrow on the panel puts it away so the report gets the full width; a LIBRARY tab at the left edge brings it back. The choice is remembered.
- **The RUNOUTS REPORT is gone from Browse's card picker.** The TURN REPORT and RIVER REPORT replace it.
- Compare can also set one suit against another.

## 1.22.1 - 2026-12-06

- **Turn and river reports, Chart: columns no longer overlap.** In a window that was not very wide, the EV, EQUITY and EQR views ran the columns of one group into the next. Every card now gets a column of the same width that shrinks to fit the page, and the numbers over the columns stand on end when there is no room to lay them flat.
- **Chart and Grids: group the cards by KIND OF CARD, RANK or SUIT.** A new switch on the Chart (and one more choice on the Grids) shows the cards rank by rank, ace to deuce, or suit by suit, without the grouping by what the card does to the board.

## 1.22.0 - 2026-12-05

- **Turn reports and river reports.** Where Browse asks you to pick the next card, a new **TURN REPORT** (or **RIVER REPORT**) button opens Postflop Reports with that decision on every card that can come: which hands bet which cards, with what size, who keeps barreling and who gives up, and why. It is read from the solve you have open in a few seconds; nothing is solved again. The report sits in the library beside your flop reports.
- **In short** says the main points in words, and the ribbon on top steps through the street: the check, each bet, and the reply to it.
- **Chart**: one bar per card, in groups by what the card does to the board (high card, blank, straight card, flush card, pairs the board, overcard). Also as EV, equity and EQR.
- **Grids**: one hand grid per kind of card, or per rank, side by side. Chips on top keep one kind of hand ("low pairs (66 to 33)"), as held before the card or with it. Three more ways to colour the grids: CHANGE FROM AVERAGE (which hands bet more or less on these cards), KIND OF BET (the WHY colours: value, bluff, equity denial, draw) and EV.
- **Barrel paths**: one kind of hand street by street. How often it bet the flop, how often it bets again on each kind of turn card, and, after a click, how often it fires a third time on each kind of river.
- **Best size**: which size is picked on each card and by which hands, from the sizes in the solve. **Try sizes that are not in the solve** takes one card, solves that street once per size in the background and names the best size with what each earns.
- **Compare**: two kinds of card for one kind of hand, with **why here and not there**: only the reasons that change between the two.
- **Table**: every card with both players' EV, equity and EQR. Click a row, or a bar of the chart, to open that card in Browse.
- These reports are kept in the browser you made them in. The parts that are read when you first open them (another step of the street, KIND OF BET, the rivers, other sizes) need the same solve to be open still.

## 1.21.0 - 2026-12-05

- **WHY is right on range bets, with nothing extra to press.** The SOLVE THE CHECK button is gone, and so is the lock it put on your solve. Where a player bets nearly their whole range, WHY now works out by itself what a check would earn, on a hidden copy of the solve. Your solve, its strategy and its locks stay exactly as they are. The first WHY at such a decision takes about as long as a solve, and the line under the grid says what it is doing. After that, other bet sizes at the same decision come quickly.
- **Every hand that bets gets a kind of bet**: value bet, equity denial, bluff, semi-bluff or block bet. It shows in the popup, in the WHY tab and in the grid. The exact split of the money stays underneath.
  - A **semi-bluff** makes better hands fold, and can still get there when they call.
  - A **block bet** is a made hand that better hands call, and that still loses less than it would after a check. On a flop this is rare; it is mostly a turn and river thing.
- **Names.** "Denial" is now "Equity denial". The old "Draw" covered every gain from a better hand that calls: it now reads "Draw" for a hand that is drawing and "Block" for a made hand, and on the river, where nothing is left to draw to.
- **Range bet.** Where a player hardly ever checks, the WHY tab says so in one line on top, with how many of the hands earn more by betting than by checking. Each hand still has its own reason below it.
- **Balance.** A hand that both bets and checks earns the same either way. Its popup now says that balance sets how often it bets.
- **No more unexplained grey grid.** While WHY is working, or where it has nothing to show, pointing at a hand says why, over the hand's strategy. Where a player hardly ever bets, WHY says there is no bet to explain; click a bet's tile to see what that bet would gain and cost.
- **Reports.** The Why view now includes the flops where the range bets nearly always, worked out the same hidden way, and names the kind of bet for each kind of hand. A report made before this version still leaves those flops out: run it again to have them in.

Needs GTOpen rebuilt and restarted.

## 1.20.0 - 2026-12-05

- **WHY no longer guesses on range bets.** Where a player bets nearly their whole range (checks under 5% of the time), the solve never learned what a check earns, and the reasons WHY read off it could be plain wrong: on an ace-high flop KK showed a big "draw" gain against aces, when betting into aces really costs it money. On such a decision WHY now shows no reasons. It says so and offers one button, **SOLVE THE CHECK**: every hand is made to check 10% of the time and the spot is solved again, so both players learn the play after a check, and WHY then shows the true reasons. The lock shows in NODE LOCKING; undo it there and solve again to get the first solve back. The same goes for a bet size that is hardly used (**SOLVE THE BET**).
- **Reports.** The Why view leaves such flops out and says how many, instead of adding their guesses to the rest.

Nothing to restart: refresh the page.

## 1.19.0 - 2026-12-04

The WHY view was checked against solves made for the purpose, and three things changed:

- **Combo by combo.** Point at a hand in the WHY view and the popup now also lists each of its combos on a line of its own: how often it bets, what the bet gains it, what it costs it, and what is left (bet minus check). A combo that always bets shows its own gain instead of being averaged with the combos that mix. With the HANDS tab open, each combo of the hand you point at (or click) gets its own reasons in words. The popup also shows the hand's own total, bet minus check, as a number.
- **A hand that always bets no longer looks better than it is.** WHY compares the bet with what the hand would earn by checking instead. For a hand that never checks, that used the hand's own play after a check, which the solve hardly worked on, so the gain came out too big. Now the hand plays its best after either action. Hands that mix read as before.
- **Range bets are marked as rough.** Where a player checks less than 5% of the time, nobody's play after a check was solved. The numbers are then about right for the range as a whole and rough hand by hand, and WHY says so; the **!** beside it gives the steps to get exact numbers.

The second and third need GTOpen restarted.

## 1.18.0 - 2026-12-03

Postflop Reports got a round of work:

- **In short.** A block on top of every report says its main points in words: how often the player bets and with which size, on which kinds of flop the big bet and the check are used most, which hands they come from, where the player does best, and the flops that play unlike the rest. It follows the action line, so it also reads the reply to a bet, or the turn. Click a kind of flop to see those flops, or a flop to pick it. It works on the reports you already have.
- **Seat names.** Reports name the two players by seat (BB, BTN) when the spot knows the seats, instead of OOP and IP.
- **The queue.** While a report runs, the button reads ADD TO QUEUE and the new report starts by itself when its turn comes. Waiting reports are listed under the running one, each with a × to take it out. The queue is forgotten when GTOpen is closed.
- **Time.** The New report form names the spot it will run and says about how long it will take, going by your last report of that spot (or, marked as rough, by your last report of any spot).
- **Turn cards.** A new view reads a turn decision by what the turn card did to the flop (overcard, pairs the top card, pairs a lower card, flush card, straight card, blank), over all flops of the report. Reports run before this version need a new run to show it.
- **Why.** Tick "Explain the bets (WHY)" in New report and the report also works out why each kind of hand bets on every flop, as in Browse's WHY, added up by kind of flop and by kind of hand. It adds time to each flop.
- The chart names the flop groups under its bars (A-high, K-high and so on) when it is sorted by board rank. The flop you pick shows its cards in suit colors, with both players' numbers side by side.
- A report opened while its first flop is still solving no longer shows an error, and an open report fills in while it runs. The report you had open comes back after a page refresh.
- Plainer words in the New report form: "Find the best bet size" and "Against a player model".
- In short, seat names and the chart work after a page refresh. The queue, the time estimate, Turn cards and Why need a restart of GTOpen (it rebuilds itself).

## 1.17.1 - 2026-12-03

- Browse Postflop, WHY tab: every line is now a filter, as in the FILTERS tab. Point at a kind of hand (Sets, Top pair, Gutshots) and the grid shows those hands only; click to keep it on, click again to take it off. It works in every view (STRAT, EV, EQ, WHY) and with the filters of the FILTERS tab, and the lock box can lock just those hands.
- A kind of hand here counts each hand once: under its made hand, or under its draw when it has nothing else. So "Gutshots" in WHY is the gutshots with no pair, while "Gutshot" in FILTERS is every hand with a gutshot. Page only: no restart needed.

## 1.17.0 - 2026-12-03

- Browse Postflop: a new **WHY** view, after EXPLOIT. It shows why each hand bets: what the bet gains over a check, split into **value** (worse hands put money in), **bluff** (better hands fold), **denial** (worse hands fold instead of seeing a free card) and **draw** (a bigger pot for when it hits).
- In the grid, the colored part of a hand is how often it bets, colored by those reasons, with the main one written on it. Hover a hand for its gains and its costs in chips, and which of the other player's hands each comes from: "called by top pair", "raised by sets", "folds out air, which pay more after a check".
- A new **WHY** tab beside HANDS, SUMMARY, FILTERS and BLOCKERS tells the story one line per kind of hand (sets, overpairs, top pair, draws, ace high and so on), with a bar on top for all the bets together.
- The numbers are exact, not an estimate: for every hand the gains and costs add up to the difference between its bet EV and its check EV, later streets included.
- With several bet sizes, WHY explains the one used most; click another size's tile to explain that one. Facing a bet it explains the raise compared with the call.
- Worth knowing: a flop takes a minute or two to work out (a bar shows how far it is), turns and rivers take seconds, and coming back to a spot is instant. It works on two-player spots, once the solve has stopped or finished.
- Needs a restart of GTOpen after you update (it rebuilds itself). Until then the header shows "restart GTOpen".

## 1.16.2 - 2026-12-03

- Browse Postflop: the equity graph now has a line on its top, bottom, left and right edges, in the same style as the lines at 25, 50 and 75.
- Page only: update and refresh the page, no restart needed for this change.

## 1.16.1 - 2026-12-03

- The page is slightly more compact: the dark gaps between the parts of each tab (the top strip, the action boxes, the hand grid and the panels beside it) are a little smaller, on all four tabs. Nothing else about the look changed.
- Page only: update and refresh the page, no restart needed for this change.

## 1.16.0 - 2026-12-03

- Preflop Lab: **splash pots**. A new **Splash (bb)** box under the rake sets money the card room adds to the pot before the cards are dealt. Nobody pays it and whoever wins the hand takes it, also when everyone folds before the flop.
- Everything else about the hand is as usual: the same blinds, stacks and raise sizes. Ranges widen because there is more to win. You may want bigger open sizes for a big splash; the sizes stay the ones you set.
- The splash is raked like the rest of the pot. A flop you send on to the postflop solver starts with the splash in its pot.
- No splash pot together with tournament payouts: the box is greyed while they are on.
- Games without a splash are built and solved exactly as before, at the same speed. Your saved games and scenarios still load.
- Worth knowing: the learned flop values were trained on pots as big as betting makes them. A small splash stays inside that; with a large one (well over 10 bb) read the results as rough.
- A game with a splash saves in a new format that an older GTOpen refuses to open.
- Needs a restart of GTOpen after you update (it rebuilds itself). Until then the header shows "restart GTOpen".

## 1.15.2 - 2026-12-03

- GTOpen now **always opens on the Preflop Lab**. Before, if it was holding a finished postflop solve, the page jumped to Browse Postflop a moment after it opened.
- Refreshing the page keeps you on the tab you were on, so a refresh in Browse stays in Browse.
- Page only: update and refresh the page, no restart needed for this change.

## 1.15.1 - 2026-12-01

- Postflop Reports, best size report: the boards in the **FLOPS** list now show each card in its suit's color (spades white, hearts red, diamonds blue, clubs green), the same colors as the SPOT line at the top. Before, every card was white.
- Page only: update and refresh the page, no restart needed for this change.

## 1.15.0 - 2026-12-01

- Preflop Lab: **more straddle types**. The UTG straddle tick box is now a **Straddle** list: none, UTG, a double or triple straddle from UTG, the button with the small blind acting first (the Mississippi straddle), the button with UTG acting first, or another seat. It takes the same space in the scenario form as before.
- The line under the list says who posts what, who acts first and the smallest legal open, for example "BTN posts 2 bb · SB acts first · BTN acts last · minimum open 4 bb". Click it to change who posts, who acts first, or each amount (for a double or triple that is not plain doubles, such as 2, 5).
- In a double or triple straddle each one is at least double the one before, and the first straddler has to call, raise or fold like anyone else. The last straddler acts last and can check or raise. After the flop every seat acts in its usual place.
- **Button · UTG acts first**: the button is passed over the first time round and acts after the big blind, and keeps that place for the whole preflop round. Card rooms that put the button back in its normal turn once somebody raises are not covered.
- Every straddling seat reads "(str)" in the results, and the action ribbon starts with each straddle.
- Games you could already set up, with or without a UTG straddle, are built and solved exactly as before, at the same speed. Your saved games and scenarios still load.
- Worth knowing: the learned flop values were trained on pots as big as one straddle makes. A double straddle goes somewhat past that and a triple well past it, so read triple-straddle results as rough. The pre-solved charts cover only the 2 bb UTG straddle.
- A game with one of the new straddles saves in a new format that an older GTOpen refuses to open.
- Needs a restart of GTOpen after you update (it rebuilds itself). Until then the header shows "restart GTOpen".
## 1.14.6 - 2026-12-01

- Browse, Find best size: a **progress bar** now runs under the box while the sizes solve, and the minutes beside it count up all the time (before, they only moved when the next size started). The bar fills one share per size, with up to three extra solves between the best size's neighbours at the end. Those extra solves are skipped when the best size is the smallest or largest one you gave, so the result can appear while the bar is a little past half.
- Find best size now names the players **by their seats** (BB, BTN) instead of OOP and IP, when the hand knows them: in "BB's bet here", in "EV of BB in % pot", in the saved report's name and in that report's page in Reports. A spot with no seat names still says OOP and IP.
- Page only: update and refresh the page, no restart needed for this change.

## 1.14.5 - 2026-12-01

- On a tablet or an unfolded foldable phone (a Galaxy Z Fold, for one) GTOpen now shows **the same page as on a desktop**, shrunk to fit the screen: the top bar on one line and the side panels beside the hand grid, on every tab. Before, such a screen got the narrow-window page, with the tabs folded onto two lines and the panels pushed under a very large grid.
- The text is small at that size. Pinch to zoom in on a part of the page, as on any web page.
- A normal phone, a foldable's cover screen and every desktop browser show what they showed before.
- Page only: update and refresh the page, no restart needed for this change.

## 1.14.4 - 2026-12-01

- Preflop Lab: in a game with a straddle, the straddling seat now reads **UTG (str)** in the action ribbon, in the line under it ("UTG (str) to act") and in the seat chips, so it is clear why that seat acts last. The preflop boxes at the left of Browse's action ribbon show it too.
- The seat just before HJ is now called **LJ** instead of MP, at 7 and 8 players. With 6 players that seat is UTG and stays UTG. With 9 players nothing changes: LJ was already there and MP is the seat before it.
- Games you saved earlier and your saved scenarios show LJ as well, and settings you typed for MP under "Sizes by seat" or "Stacks by seat" now sit under LJ. Nothing in the saved files changes.
- Page only: update and refresh the page, no restart needed for this change.

## 1.14.3 - 2026-11-29

- Browse now **remembers the Preflop Lab hand** a spot came from. The preflop boxes at the left of the action ribbon and the **PLAY AS MODEL** button used to vanish after a page refresh, a GTOpen restart or loading a saved solve, and came back only when the flop was sent from the Preflop Lab again. Now they are there whenever the spot on screen is one you sent from the Preflop Lab.
- A player model that was on before a page refresh still shows as its chip in LOCKS, with its name and the trust level, and still opens trust the read. Before, the refreshed page showed a chip without the model's name.
- The page finds the hand among the last 20 flops sent with SEND TO POSTFLOP in this browser, by ranges, pot and stack. A spot whose ranges, pot or stack you changed in Setup is a different spot and gets no preflop boxes, as before.
- Page only: update and refresh the page, no restart needed for this change.

## 1.14.2 - 2026-11-29

- Browse: the controls above the hand grid take one line in place of three, so the grid sits higher on the page.
- The **LOCKS** list moved onto the HANDS OF line. Same chips as before: click one to go to that decision, × to remove it. With more locks than fit, they run onto a second line.
- A player model that is on is now the first chip in LOCKS, for example "CO = Maniac Alt · trust 0%". It replaces the PLAY AS MODEL button while the model is on, and its × turns the model off. With the model off, the PLAY AS MODEL button is where it was.
- **Trust the read** opens from that chip. Click the chip and the slider, SWEEP, the numbers and the sweep curve drop down over the grid, with the curve drawn larger. The box stays open while you re-solve or sweep. Close it with the chip, its × or Esc. Closed, it takes no room, and the chip still shows the trust level, or the sweep's progress.
- While there are locks, the whole HANDS OF line stays in view when you scroll down, as the LOCKS list did.
- Page only: update and refresh the page, no restart needed for this change.

## 1.14.1 - 2026-11-29

- Hand grids: the hand names and the numbers in the cells are now plain **black or white**, whichever is easier to read on the colour behind them. The dark outline round the letters is gone. In practice: white on the action colours and on the dark cell, black on the bright yellows and greens of EV and EQ.
- Where a name or a number sits half on a bright bar and half on the dark cell, its letters change colour where the bar ends, so every part of it stays readable.
- The combo tiles in the hover pop-up and under HANDS follow the same rule in EV and EQ: black letters on a bright tile, white on the others, no outline.
- This goes for Browse (three players too), the Preflop Lab grid, the player editor's grid and the range editor.
- Page only: update and refresh the page, no restart needed for this change.

## 1.14.0 - 2026-11-29

- Player models bet a real size after the flop. In the player editor, **usual bet, % of pot** replaces the old min / max choice: the model bets and raises with the nearest size on your menu. A maniac set to 75 now bets 75% of the pot and only shoves when all-in is the nearest size.
- **Lead %** and **stab %** replace the single donk / stab number. Lead is betting first into the player who made the last bet or raise. Stab is betting once that player has checked, or when nobody raised.
- With a usual bet set, the hands that bet are the ones the solve bets most at any size, not only at that one size.
- The built-in types (Whale, Nit, Calling station, LAG, Maniac, TAG) have their own numbers for all three. They lead rarely and stab more often, and none of them always takes the largest size any more.
- A model you saved before today plays exactly as it did until you edit it: its lead and stab boxes show the old single number, and the empty size box says "smallest" or "largest".
- These numbers are used by **Play as model** in Browse and by vs-villain reports.
- Needs a restart of GTOpen after you update (it rebuilds itself). Until then the header shows "restart GTOpen".

## 1.13.3 - 2026-11-29

- The tabs at the top have new names: **0 · Preflop Lab**, **1 · Setup/Solve Postflop**, **2 · Browse Postflop**, **3 · Postflop Reports**. The pages themselves are unchanged.
- On windows narrower than 1600 pixels the tab names sit a little closer together, so the longer names still fit on one line.
- Page only: update and refresh the page, no restart needed for this change.

## 1.13.2 - 2026-11-29

- Browse: the **Node locking** box under the action tiles now folds away, and it starts closed. Click its heading to open or close it. Your choice is remembered after a refresh.
- Closed, the heading still tells you what matters: what is locked at this decision, "unlock this decision", Undo and Redo, and a small "picked" mark when hands are picked in the grid for the box.
- The action tiles above it and Find best size below it are as before, always in view.
- Page only: update and refresh the page, no restart needed for this change.

## 1.13.1 - 2026-11-29

- Postflop setup & solve, "All-in threshold %": a new setup now starts on **67** in place of 85. A bet or raise that puts in two thirds or more of the stack you had when the street began is offered as all-in. It is a common setting among solver users.
- The page remembers the setup you built last, so a threshold you typed before stays as it is until you change it. Saved solves keep the value they were made with.
- Page only: update and refresh the page, no restart needed for this change.

## 1.13.0 - 2026-11-29

- Player editor, "The ranges this player plays": two shortcuts for giving many hands their own mix. Painting itself works as before.
- **Mouse wheel over a hand** shifts that hand 10% at a time, with no click. Up gives it more of the brush's biggest action, down gives it less. With a brush of two actions (say raise 90% and call 10%) the wheel trades those two, so a hand goes between raise and call. With a brush that does one thing (a click on RAISE) it trades with whatever else that hand does most. A share such as 37% lands on 40% or 30%. On a hand that has the keyboard focus, + and - do the same.
- **Recent mixes**: under the brush, the mixes you painted last show as small swatches, up to eight. Click one to paint with that mix again. They are still there after a refresh.
- Undo takes back a whole run of wheel turns on one hand in one step. While the wheel is scrolling the page it keeps scrolling when the chart comes under the pointer; move the pointer off the chart to scroll past it.
- Page only: update and refresh the page, no restart needed for this change.

## 1.12.0 - 2026-11-29

- Player editor, "The ranges this player plays": two new small buttons beside undo and clear, **copy** and **paste**. Copy takes the chart on show. Open another tab (VS LIMPS, VS RAISE and so on) or another player and press paste: that chart becomes the copied one, ready to edit from there.
- Every hand keeps how often it raises, goes all-in and calls. A call is a limp in UNOPENED and VS LIMPS. Where checking is free (a blind facing limps), the folding share checks. The raise size of the tab you paste into stays as it was.
- Undo takes a paste back in one step, and the copied chart stays ready until you copy another one or reload the page. Paste does not show on a grid that cannot be painted.
- Page only: update and refresh the page, no restart needed for this change.

## 1.11.3 - 2026-11-29

- Browse: the pop-up you get when you hover a hand in the grid now stays inside the grid. It never lies over the panels on the right (the action tiles, node locking, HANDS) any more.
- The pop-up never covers the hand it is about. Where the hands beside it are outside the range, it sits over those, so nothing of the range is hidden. In a full part of the grid something has to be covered: there it stays on the right of the hand as before (on the left near the right edge), and moves only when another side hides clearly fewer hands.
- Preflop Lab: the tooltip of a hand in the grid follows the same rule and stays inside the grid's panel.
- Page only: update and refresh the page, no restart needed.

## 1.11.2 - 2026-11-29

- Browse grid: a hand you press for the lock box now gets its yellow box at once. Before, the hand pressed last had a thick green box instead, so of two picked hands one was yellow and one green.
- No green box stays behind on the last hand pressed after you press it again to let it go, or after Esc. That leftover box was also thinner on its right and bottom sides.
- The boxes in short: thin green is the hand under the pointer, yellow is a hand picked for the lock box, thick green is the hand pinned in HANDS when the grid shows the other player's hands. The thick green box also still follows the arrow keys.
- Page only: update and refresh the page, no restart needed for this change.

## 1.11.1 - 2026-11-29

- Browse, FILTERS tab: while you point at a row (Flush, Top pair, a suit button and so on), the hands of that group now show only their matching combos in the grid. The colours and the number of a hand are for those combos alone, in STRAT, EV, EQ and EXPLOIT. Before, a hand such as AKs kept the colours of all its combos, so it could look mostly check while its flushes mostly bet. The other hands stay dimmed as before.
- Clicking a row keeps the filter on and already showed the matching combos only. The row's tooltip now says so.
- The dimming no longer stays on the grid after a click on a row.
- Page only: update and refresh the page, no restart needed for this change.

## 1.11.0 - 2026-11-29

- Browse now names the two players by their positions (BB, BTN and so on) instead of OOP and IP: in the action ribbon, the "Hands of" switch and everywhere else a player is named.
- A spot sent from the Preflop Lab knows its positions already. For a spot you set up by hand, Setup & Solve has two new boxes under Pot & stack, "OOP position" and "IP position". Type the names there at any time, also on a solve that is already done; nothing is rebuilt or solved again. Leave them empty and the players stay OOP and IP.
- The positions now stay with the spot: they are still there after a page refresh, and a saved solve keeps them. Solves saved before this version have no positions yet: load one, type them in, and save it again.
- Needs a restart of GTOpen after updating.

## 1.10.3 - 2026-11-29

- Browse: the pop-up on a hand and the HANDS tiles now show what the grid shows. In EQ each combo is a block in its equity colour with its equity. In EV each combo is in its EV colour with its EV, and for the player to act also what each action is worth. STRAT and EXPLOIT are as before.
- Page only: update and refresh the page, no restart needed.

## 1.10.2 - 2026-11-29

- Three-player solves on the graphics card now also start on 20-series cards (RTX 2060 to 2080) when the ranges are wide. Before, such a solve stopped at once with "showdown kernel needs ... bytes of shared memory".
- Needs a restart of GTOpen after updating.

## 1.10.1 - 2026-11-25

- Hand grids: the hand names and the numbers in the cells now have a dark edge round the letters, so they stay easy to read on bright green, yellow and orange cells. This covers every view in Browse (STRAT, EV, EQ, EXPLOIT), the Preflop Lab grid and the range editors.
- Hands that are not in the range show in a slightly lighter grey.
- Page only: update and refresh the page, no restart needed.

## 1.10.0 - 2026-11-25

- Three-player postflop spots now live on the Postflop Setup & Solve and Browse pages. The separate Beta 3-Way tab is gone.
- Setup & Solve has a new switch at the top right: Players 2 or 3. On 2 the page is as it was. On 3 you get a third range tab with the seat names, one stack per player, a Max raises box, and one Bet row and one Raise row that all three players use. "Solve on" (Auto, GPU, CPU) and the algorithm sit under "Advanced" in step 05. Click a seat name beside a stack to rename it.
- Three-player ranges are painted with the same editor as two-player ones, and the board picker and the progress chart work for them too.
- Browse shows a three-player spot like any other: the line on top, HANDS OF with three names, STRAT and EV, the hand tiles, SUMMARY, FILTERS and BLOCKERS. New for three players: EQ (with the equity chart and one range card per player) and EXPLOIT, the best reply of one player to the other two as they play now.
- Node locking, find best size, the runouts report and Reports are for two players only for now. On a three-player spot they stay in view, greyed, with a tooltip.
- One list of saved solves holds both kinds; three-player ones are marked "3 players". Loading one fills in the form, seat names included for solves saved from now on.
- Preflop Lab's SEND for a three-player flop lands on Setup & Solve with Players on 3.
- Only one postflop spot is loaded at a time. Building or loading a three-player spot replaces a two-player one and the other way round, with the usual question about an unsaved solve.
- Browse can be opened while a three-player solve runs on the CPU. Before, it waited for the solve to finish.
- Rebuild and restart GTOpen for this one, then refresh the page.

## 1.9.1 - 2026-11-25

- Preflop Lab: the two "Ranges from" choices have clearer names. "GTOpen's solver (Leafnet model)" solves your exact game, with the Leafnet model supplying the flop values. "Pre-solved GTO charts" are the ready-made charts for a few standard games.
- "Pre-solved GTO charts" replaces "Canonical GTO charts" everywhere in the app.
- Update and refresh the page. Two notes that come from the program itself show the new name after a rebuild and restart.

## 1.9.0 - 2026-11-25

- Player models: the brush in "The ranges this player plays" can now mix actions. CALL, RAISE and JAM each have their own percent box, so a hand can call 60% and raise 40%. Whatever is left folds. Clicking a name still gives a brush that only does that.
- Right-click a hand to copy its mix into the brush. Undo now takes back a whole drag at once. The colour key under the grid shows what the grid adds up to.
- Page only: update and refresh the page, no restart needed.

## 1.8.0 - 2026-11-25

- Preflop Lab: new games use a new set of learned flop values (leaf net v4). It was trained to value the hands just outside a range properly. Older nets priced those hands too low, which kept some of them out of calling ranges. On six test games the net never saw, that error is about half what it was, and the hands a range does play are valued as accurately as before.
- What changes in solves: the big blind defends a little more against opens, and openers call 3-bets a little more (14% against 12% in a six-max test game; the canonical GTO charts say 19%). Calls from the seats between the opener and the button are still well under the charts.
- Two known costs. Against a small 3-bet from the blinds the opener can call a few points too often (29% in one test spot, where exact flop solves support about 23 to 26%). And in a game without rake the small blind limps more than it should (about 56%, where a reference solution has 49%). Solves also need about a quarter more iterations to settle.
- Games you solved before keep the values they were solved with. Rebuild and restart GTOpen to get the new net.

## 1.7.1 - 2026-11-22

- Preflop: two players holding the same hand class now split all-in equity exactly equally, including when an older cached table is loaded. Other matchups keep their existing estimates. Rebuild and restart to use the correction.

## 1.7.0 - 2026-11-19

- Preflop Lab: the raise settings now sit together. Max raises, "All-in as a raise size" (the old "all-in option", unchanged) and a new box: "Jam if a raise commits over 30 % of stack".
- The new box turns any raise that would put in more than that share of the stack into an all-in. It used to be fixed at 85%. New games and the built-in scenarios use 30; leave it empty to switch it off. Scenarios you saved before keep 85 until you change it.
- Why it matters: the last raise that Max raises allows can never be re-raised, so solves used it for hands that should just call. In an 8-max test game with max raises 3 the opener called 3-bets 4% of the time; with one more raise allowed, as an all-in, 11% (the canonical GTO charts say 18%). To study 4-bets, set Max raises to 4. With the 30% rule that extra raise is an all-in, which keeps the game from growing as much as it used to. How much it grows depends on your sizes: 6% in the built-in 8-max $2/5 scenario, about five times in a test game where a 4-bet to 36 bb stays a normal raise.
- Page only: update and refresh the page, no restart needed.

## 1.6.3 - 2026-11-19

- Preflop Lab: new solves call raises more often, mostly from the big blind. Since blockers were added, the learned flop values were read slightly wrong, which made calling look worse than it is. In an 8-max test game a UTG open is now called 4.0% of the time instead of 2.5% (the canonical GTO chart says 7.1%), and the big blind's reply to a button open is close to the chart.
- Calls from the seats between the opener and the button are still well under the charts. That is a separate piece of work.
- Games you solved before keep their ranges. Solve them again to get the fix.

## 1.6.2 - 2026-11-19

- Postflop: after you load a saved solve and then refresh the page, the setup form still shows that solve's spot. It used to fall back to the last tree you built, so the page said "SETUP changed" and offered REBUILD & SOLVE for a solve you had not touched.
- While a tree is building, SOLVE is dimmed and keeps its wording, and the speed readout is cleared for a tree that has not been solved yet.

## 1.6.1 - 2026-11-19

- Beta 3-Way: the hand detail beside the grid shows again. The grid had grown across the whole panel and covered it. Hover a hand to see each combo's play and EV on the right.

## 1.6.0 - 2026-11-19

- The Solve page is now part of the Setup page. The tab is called "01 · Postflop Setup & Solve": set the spot up in steps 01 to 04, then build and solve it in step 05 on the same page, with the progress numbers, the chart and your saved solves beside it. On a wide window everything fits on one screen.
- SOLVE builds the tree for you, so BUILD TREE is now optional. STOP takes SOLVE's place while a solve runs, as in the Preflop Lab. A new BROWSE button under them opens the tree as soon as it is built.
- The amber "SETUP changed" bar across the top of the page is gone. The line under the buttons says it instead, BUILD TREE turns amber, and hovering the line explains it.
- The other tabs are renumbered: 02 · Browse and 03 · Reports. The 3-way tab is now called "Beta 3-Way" and stays last.
- Nothing was removed. The RE-SOLVE and STOP buttons in the top bar work as before, from any page.

## 1.5.4 - 2026-11-19

- The Browse tab now says, right at the grid, when what it shows is older than your locks. After a lock change an amber line above the grid reads OLD SOLVE and names the two ways on: RE-SOLVE to solve with the locks, or EXPLOIT to see the best reply at once. The action tiles carry the same OLD SOLVE tag, and both buttons turn amber until you use one. It used to be a small note at the far end of the LOCKS row.
- The two buttons that lock a player to a saved player model now sit under the caption PLAY AS MODEL and read "BB = My Response". They lock every decision of that player after the flop, which is separate from the lock box (one decision). Nothing is locked until you press one, and a model that is on shows in LOCKS.

## 1.5.3 - 2026-11-19

- The "learned flop values" tick box is gone from the Preflop Lab. Every new cash game uses learned flop values, and games with tournament payouts use the simpler estimate, as before.
- The small tag under 4 · MODEL still says which one a game used. Hover it to read what the leaf net is and where the simpler estimate applies.
- A cash game you saved with the box unticked loads as it was solved, and RE-SOLVE continues it. BUILD GAME starts a new game with learned flop values.

## 1.5.2 - 2026-11-19

- The logo in the top left has room to breathe: the bottom of the "p" in "GTOpen" no longer drops into "open-source solver" under it.

## 1.5.1 - 2026-11-19

- Tournament payouts are now a tick box in the Preflop Lab's scenario form, right under the rake boxes, so you can see and switch them without opening anything. Ticking it shows one more choice: the stage of the tournament.
- The rest (players at other tables, their stack, stack-off rate, your own payout list and the prize-pool read-out) sits under "Advanced tournament settings", closed until you open it. Nothing was removed. Choosing the Custom stage opens it for you.
- With tournament payouts on, the two rake boxes are greyed out at 0 and their tooltip says why: a tournament game has no rake. The cramped "ICM · 0" labels are gone. Your own rake numbers come back when you turn tournament payouts off.
- The explanation of tournament payouts moved into a small "?" beside the tick box.
- The Setup and 3-Way tabs got the same tick box and greyed rake boxes.

## 1.5.0 - 2026-11-19

- Preflop Lab has a big blind ante. A new "Paid by" choice beside the Ante box says who pays it: each seat, as before, or the big blind for the whole table, as in most tournaments.
- The ante is paid on top of the stack either way, so every seat still plays the stack you set. To make the big blind shorter by its ante, give it its own stack under Stacks by seat.
- A 1 bb ante from the big blind makes the same pot over the same stacks as 0.125 bb from each of 8 seats, so the ranges come out close to the same. The results per seat differ, because the big blind paid for everyone.
- Scenarios and games you saved are unchanged: their ante is still paid by each seat.
- Close GTOpen and start it again after updating. Until then the header shows "restart GTOpen" and a game with a big blind ante will not build.

## 1.4.3 - 2026-11-19

- The BEST REPLY button is gone from the list of locks in the Browse tab. It did the same as EXPLOIT: pick whose hands to show under HANDS OF, then press EXPLOIT.

## 1.4.2 - 2026-11-19

- The small hand tiles in the Browse tab (HANDS, lower right) now say how often each action is taken. Each action has its own row: name, "how often" in bold, then EV, with the two column names right above the numbers.
- The popup that shows when you hover a hand in the grid has the same two columns, and it is now as wide as it needs to be, so a raise no longer gets its name cut off.
- A tile grows when a spot has many actions, so no row is hidden.

## 1.4.1 - 2026-11-19

- The three ways to shift a whole range in the Browse lock box are called Scale, Least EV loss and Least exploitable again. Hover one to read what it does in plain words.

## 1.4.0 - 2026-11-19

- Node locking in the Browse tab is reworked to take a few clicks. Nothing it could do before is gone.
- One lock box. Click the hands you want in the grid (drag to pick several), type how often they take each action, and press LOCK. With no hand picked, the lock is for the whole range. What you typed stays when you change anything else in the box, and "always" sets an action to 100%. The three ways to shift a whole range now read "every hand a little", "the cheapest hands" and "hardest to punish".
- Lock by hand group or by suit: set FILTERS (top pair, flush draws, one suit) and choose "the hands your filters show".
- A list of locks sits above the grid. Each says who, where and what ("BTN · after Check · 9 hands set · 59% Check, 41% All-in"). Click one to go there, the x removes it, and "clear all" removes them all (Undo brings them back). After a lock, the list offers the two next steps: BEST REPLY shows at once how the other player should answer, and RE-SOLVE lets both players adjust.
- EXPLOIT shows every hand in the player's range, also the hands the solve rarely takes down this line (they are faded). The small hand tiles show the best reply too, with what each action is worth. When it is the other player's turn the grid says so, and hands with nothing to gain are grey, not red.
- Each action tile has an arrow that follows that action. A click on the rest of the tile still only filters the grid.
- Fixed: on a spot with tournament payouts the app always said Setup had changed and offered only REBUILD & SOLVE, which threw the locks away. It now offers RE-SOLVE and keeps them. Building a new tree also says how many locks it would throw away.
- Changed: "keep earlier decisions as solved" now holds only the locked player's own earlier decisions on the line, so the other player stays free to answer the lock. It used to hold both players'.
- Close GTOpen and start it again after updating. Until then the header shows "restart GTOpen", the list of locks has no click-to-go or remove buttons, and "keep earlier decisions" works the old way.

## 1.3.1 - 2026-11-18

- Preflop Lab now shows every size in bb. Raises used to read as multiples ("3-bet 2.75x") beside calls in bb ("Call 3 bb"). A raise now shows the total it goes to, and a re-raise adds its multiple in brackets: "Raise 4 bb", "3-bet 11 bb (2.75x)", "Call 3 bb". A call still shows what you add.
- When a re-raise adds the callers' money, the brackets say so: "3-bet 15 bb (3x + callers)".
- The same wording is used in the action strip, the spot title, the colour key under the grid and the hand tooltips.

## 1.3.0 - 2026-11-18

- Bigger Preflop Lab games can solve on the GPU. A game too big for the GPU all at once used to go to the CPU. Now the GPU takes it a part at a time ("large-game mode"), which needs roughly 40% less GPU memory, so games up to about 1.7 times as big fit. The answer is the same.
- Tested on an RTX 5090: an 8-max 150bb game with two open sizes, limps and the all-in option took about 7 minutes a step on the CPU and now takes about 7 seconds on the GPU.
- Games that already fit the GPU solve exactly as before, at the same speed. Large-game mode is used only when the normal solve has no room, and the "Solves on" line says when it is.
- Not covered yet, so these still go to the CPU when too big: tournament payouts, the trust dial, unequal stacks and the exact 3-way table.

## 1.2.0 - 2026-11-18

- Preflop Lab can size raises the way players do. Three new settings sit beside the sizes they change: an extra amount per limper when raising over limps, a tick box that adds the callers' money to a 3-bet or 4-bet (3 times an open of 3 is 9, and over two callers it becomes 15), and separate 3-bet and 4-bet sizes out of position. Out of position means acting before the raiser on the flop.
- The built-in scenarios use these sizes: 1 bb more per limper, callers' money added, and 3-bets of 3 times the raise in position and 4 times out of position. The three 8-max scenarios had two 3-bet sizes to choose from and now have one for each position, which makes them about a third to a half smaller.
- Scenarios and games you saved are unchanged: the new settings stay off in them until you fill them in. The game does not get bigger when you turn them on, because each spot keeps the same number of raise sizes.
- "Sizes by position" is now called "Sizes by seat", so that "position" only means in or out of position.
- The bigger squeezes make some flop pots larger than the leaf net was trained on. It values them the same as the same spot in smaller chips (checked: its values move about 0.2% of the pot), so the learned flop values hold there too.
- Close GTOpen and start it again after updating: until then the header shows "restart GTOpen" and the new sizes cannot be built.

## 1.1.5 - 2026-11-18

- STOP answers at once. The button turns to "STOPPING…" and the progress line says "stopping" from the click until the solve has really ended, in the Preflop Lab and in the postflop Solve tab. Before, nothing changed for a few seconds and the click looked lost.
- A stopped Preflop Lab solve says how accurate it is. It ends with one last accuracy check, so the line under SOLVE reads "stopped · iter 110" and "gap 0.5712 → 0.0050": the gap of the strategy on screen, next to the target. Before, a stopped solve showed no gap at all.
- That last check is why STOP takes a few seconds on a big game. The progress line says "checking final accuracy…" while it runs. Pressing STOP during an accuracy check no longer throws that check away and repeats the work.
- A stopped postflop solve also measures its accuracy once more, so the exploitability it shows belongs to the iteration it stopped at, not to an earlier check.

## 1.1.4 - 2026-11-18

- The "?" beside the Preflop Lab title now names the leaf net: a neural net trained on real flop solves that values each hand on a two-player flop. It also says that other pots, and games without learned flop values, use a simpler estimate.
- Sizes by position explains itself. Each empty box shows in grey the main size that seat will use, a line on top says what to type (for example 4 or 4,6), and each column heading has a tooltip.

## 1.1.3 - 2026-11-18

- Preflop Lab's memory lines say "GPU" and "CPU" plainly, and "GPU memory" for what the game needs on the card. The last line now says what a solve uses: a GPU solve uses both the RAM and the GPU memory, a CPU solve uses the RAM only.

## 1.1.2 - 2026-11-18

- Preflop Lab's memory lines are clearer. RAM and the graphics card each get their own line, with what the game needs and what is there: "RAM: needs about 18.8 GB, fits" and "Graphics card: needs 31.5 GB, has 31.4 GB, too big". Before, "18.8 GB of RAM fits" sat next to "too big for the graphics card" and read like a contradiction.
- The "?" beside those lines now says why a game needs more memory on the graphics card than in RAM.
- The "Show early strategy previews" checkbox under SOLVE is gone. Previews are always on; the gold line above the hand grid already says when you are looking at one.

## 1.1.1 - 2026-11-18

- Preflop Lab's tooltips and help text are shorter and in plain words, and the ones that had gone out of date are fixed. The "?" beside the panel title now says what the screen does in three sentences, and the title reads "Preflop game · 2 to 9 players".
- The help no longer says only two-player flops can be sent to the postflop solver. Three-player flops can be sent too, and the SEND box now says so.
- The small labels under MODEL say "learned flop values", "3+ players · estimate" and "blockers" instead of internal names.
- Tournament payouts: an empty stack-off rate showed "off" but used 0.4. It now shows 0.4.

## 1.1.0 - 2026-11-18

- Preflop Lab: a spot that is not solved now has a **How to study this line** button beside its title. It lists the steps for that exact action: which player type to give the seat, where to check or change its hands, and to solve again. "Show me" points at each control. The old advice mentioned a lock, which Preflop Lab has no control for; that is gone.

## 1.0.4 - 2026-11-18

- If you update GTOpen's files without restarting it, the page now says so: a "restart GTOpen" note shows at the top right until you close GTOpen and start it again. Before, parts of the page could just go blank, such as Preflop Lab's memory line.
- Preflop Lab's memory line never goes blank. If it cannot work something out, it says what is missing and why.

## 1.0.3 - 2026-11-18

- The ready-made preflop charts are now called "Canonical GTO charts" everywhere in the app.
- "Ranges from" in the Preflop Lab says what each choice is: GTOpen's solver works out the ranges for your exact game, the canonical GTO charts are ready-made for a few standard games with nothing to solve. A line under the choice says the same.
- When the charts fold a seat for you, that seat now reads "no chart" and "Auto-fold" instead of "Fold 100%". Hover it to see why: the charts only cover the common lines.
- The second chart under a solved hand grid is gone.

## 1.0.2 - 2026-11-18

- Preflop Lab now says in plain words how much memory a game needs, in RAM and on the graphics card, and whether it will solve on the graphics card (GPU) or the processor (CPU), before you build it. When it will be the processor it says why, and the "?" beside it explains how to make the game fit the card. The words "CPU arenas" are gone.
- The bubbles under SOLVE no longer repeat the progress bar. While a solve runs you see only GPU or CPU there; when it ends you see how it ended and its gap, once.

## 1.0.1 - 2026-11-18

- Preflop Lab's results area carries fewer messages. The "Target reached" line is gone. "Not solved from here on" is now a small warning icon before the spot's title, and Evidence is a small link at the end of that row. Hover or click either one to read the same text as before.

## 1.0.0 - 2026-11-18

The first numbered version. From here on, every change to the app gets a version number and a line in this file.

- The app shows its version and release date at the right end of the top bar. Click it to open this change log.

## Before version numbers

GTOpen had no version numbers before 18 November 2026. This is a short history of what shipped up to then.

### November 2026

Preflop Lab

- **Learned flop values.** Preflop solutions now value each hand by how it plays after the flop, using a neural net trained on many thousands of exact flop solves, and they count rake on the final pot. This is the default for new games. The current net (v3) also covers common live and online games: higher rake, bigger opens, straddles and deeper stacks.
- **Blockers.** The solver accounts for the cards in your hand making some of your opponents' hands less likely. On for every new game.
- **Unequal stacks and side pots.** Each seat can have its own stack.
- **Tournament payouts (ICM).** Enter the payouts and the stacks at the other tables, from a final table to a 1,000-player bubble.
- **Trust the read.** With a hero seat chosen, a slider sets how far to trust your read on the other players, from fully exploiting them to playing it safe.
- **Lines the solution never plays are marked "not solved"**, so you don't read a strategy off a spot the solver never worked on.
- Blinds are entered in big blinds like every other amount, and the build progress bar only moves forward.

Postflop

- **3-way postflop solving** in its own tab, from the flop to the river.
- **Tournament payouts (ICM)** in heads-up and 3-way postflop solves. A flop sent over from a tournament game in the Preflop Lab keeps its payouts.
- **Trust the read** in Browse and in reports: choose how much the solution leans on a player model, and see what it costs if the read is wrong.
- **Least-exploitable locking.** Lock a spot to an overall frequency ("bet a quarter of the time here") and let the solver pick which hands, in the way that gives up the least.
- **Best bet size.** A report that finds the best single size for a flop bet on every board, and **Find best size** in Browse for the board you are on.

The app

- A strip under the top bar shows the loaded spot and whether it is built or solved. Errors show in one bar with a retry button, and the screens carry less explanatory text.
- **Contribute compute.** Anyone with an NVIDIA graphics card can help make the training data behind learned flop values. [How to contribute](docs/contribute-compute.md).

### October 2026

- **Compare two reports** side by side, and **undo and redo for lock edits** in Browse (Ctrl+Z, Ctrl+Shift+Z).
- **Canonical GTO charts in the Preflop Lab.** If you have the chart files on your computer, the Preflop Lab can show them in place of a solve. The charts themselves are not part of GTOpen.
- Fixes for the all-in option: the all-in threshold is read correctly, and CPU solves with all-in sizes converge again.

### Earlier

The app as it stood by September 2026:

- **Heads-up postflop solver** for the flop, turn and river, on the CPU or an NVIDIA graphics card, with any bet sizes, rake, and locks on a hand or a whole range.
- **Preflop Lab** for 2 to 9 players, with limps, your own raise sizes for each position, rake, antes and a UTG straddle.
- **Player models** built from real online hands (Ignition and CoinPoker), to solve against how people actually play.
- **Reports** that solve one setup across up to 1,755 flops and compare the results by board, high card, hand class or texture.
- A Windows launcher that builds the app, starts it and opens the browser.
