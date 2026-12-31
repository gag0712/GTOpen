# Using GTOpen

The details behind the [README](../README.md)'s tour: units, preflop sizes and values, player models, reports, your own hands, and how far to trust each kind of result.

## Units

- **Preflop:** every amount is in big blinds, the blinds too. For $2/$5, enter a small blind of `0.4` and a big blind of `1`.
- **Postflop bet sizes** are percentages of the pot. `33 75` offers two sizes, `a` means all-in, `a300` means all-in only where that is at most 300% of the pot, and `2.5x` means a raise multiple. `e` is the geometric size: the same share of the pot on every street that is left, so that the last bet is all-in. With 100 in the pot and 1,300 behind it bets the pot on the flop, the turn and the river. `2e` does that over two streets (this one and the next), and `e150` never bets more than 150% of the pot.
- **Preflop Lab action labels** read in bb: "Raise 4 bb", "Call 3 bb", "3-bet 11 bb (2.75x)". A raise shows the total it goes to, a call shows what you add.

## Preflop Lab

**Ranges from.** Leave this on **GTOpen's solver (Leafnet model)** to work out the ranges for the game you set up. **Pre-solved GTO charts** shows ready-made charts in place of a solve. The chart files are not part of GTOpen, so that choice only works if you have them on your computer. **PioSOLVER folder…** shows a folder of your own ranges.

### Open a PioSOLVER range folder

Choose **PioSOLVER folder…** under **Ranges from**. Pick the top folder of your ranges or drop it in the window. A folder from inside a set, like `vs_3bet`, does not tell GTOpen what happened before it. Check which files GTOpen recognized and why it skipped any others, then press **OPEN RANGES**. You can switch back to your solve at any time. The folder stays open in this tab until you reload.

Give each action its own `.txt` file. Put the hands in it as you would in Setup, like `AA,KK:0.5,AKs:0.75`. Name the files by the line of play.

| Decision | Folders and files | In one folder |
| --- | --- | --- |
| UTG opens | `UTG/RFI.txt` | `UTG_open.txt` |
| BTN calls the open | `UTG/Raise/BTN/Call.txt` | `BTN_vs_UTG_call.txt` |
| BTN 3-bets instead | `UTG_Raise/BTN_3bet.txt` | `BTN_vs_UTG_3bet.txt` |
| BB raises over a limp | `SB_Limp/BB_Iso.txt` | `SB_limp_BB_iso.txt` |
| BB 3-bets to 11 bb | `BTN/2.5bb/BB/11bb.txt` | `BTN_2.5bb_BB_11bb.txt` |
| CO 3-bets | `LJ2bets/HJfolds/CO_raise.txt` | |

Keep different games in separate folders, for example `50bb` and `100bb`. GTOpen skips a file when it cannot tell the whole line from its name. A range includes how often the hand got there. If UTG opens half its aces and calls a 3-bet with half of those, put `AA:0.5` in the open file and `AA:0.25` in the call file. At each decision the remaining hands fold, or check for free. When the files only show part of the starting range, the chart says so.

Pick a **Decision** or click actions above the chart. The line over the chart says what was played before it, also when the folder has no chart for that. At the end of a line you see the hands that took the last action. **Copy range** keeps the individual suits for Setup. The chart averages suits. To keep a chart in a player model, press **COPY CHART FOR A PLAYER MODEL**, switch to **GTOpen's solver**, edit the player, choose the situation and press **paste**. Check the chart before **SAVE PLAYER**.

### Raise sizes

**Sizes by seat.** Expand **Sizes by seat** to override opens, 3-bets, and 4-bets or later raises for each seat. Blank cells inherit the defaults above. A 3-bet multiplier of `4` facing a 6bb open raises to 24bb. Build a fresh game after changing sizes.

**Sizes that follow the action.** `+ per limper (bb)` adds that many big blinds to an open for each limper already in. `re-raises add the callers' money` adds what the callers of a raise put in to a 3-bet or 4-bet over them (3x an open of 3 is 9; over two callers it is 15). The `out of position` boxes give 3-bets and 4-bets their own multipliers for a player who will act before the raiser on the flop. The built-in scenarios use all three. They are off in scenarios and games saved before version 1.2.0. [Raise sizing details](preflop_balanced_model.md#sizes-that-follow-the-action).

### Antes and straddles

**Ante.** The **Paid by** choice beside the Ante box says who pays it: each seat, or the big blind for the whole table, as in most tournaments. The ante is paid on top of the stack either way.

**Straddle.** Pick one in the **Straddle** list and enter its size (default **2 bb**, tables of 3 to 9 players): the first seat (UTG), two or three straddles in a row from UTG, the button with the small blind acting first, the button with UTG acting first, or another seat. The line under the list says who posts, who acts first and the smallest legal open, and opens to change who posts, who acts first and each amount. The last straddler acts last before the flop and keeps the final check/raise option. All sizes stay in the original big blind: a 2 bb straddle needs an ordinary opening raise of at least 4 bb. [Straddle types, rules and limits](straddles.md).

### Limps and cold calls

Two lines under the raise settings show every seat. A lit seat may do it: click a seat to change it, or the box in front for everyone or nobody. A dash marks a seat that never has the choice.

**Limps** says who may call the big blind, or a straddle, without raising. A seat that may not limp raises or folds when nobody has raised, and can still call a raise. In tournaments often only the small blind limps. That game is 3 to 5 times smaller than one with limps for everyone.

**Cold calls** says who may call a raise before having acted. A call from the blinds counts too. A seat that may not raises or folds there, and the solve finds which hands raise. It still calls an all-in, or a raise that comes after its own limp or raise. Fewer callers also make the game smaller, so it needs less memory and solves faster.

**SAVE SCENARIO** keeps both choices with the rest of the setup.

### Node locking

Follow the action strip to a decision and press **node locking** above the chart. The box opens beside the chart, on a phone under it. Type how often the player takes each action and press **LOCK WHOLE RANGE**, then **RE-SOLVE**. Everyone else adjusts to the lock, and the strip shows how often each action is taken now and how often it was.

- **Whole range or single hands.** Click hands in the chart, or drag over several, to lock only those. `Esc` drops them.
- **Which hands change.** **Least EV loss** moves the hands that lose the least by it. **Scale** changes every hand in proportion, so it does little where most hands always play the same way.
- **LOCK AS SOLVED** keeps a decision exactly as it is played now.
- **Your locks** are listed above the chart: click one to go there, × to take it off. **Undo**, **Redo** (`Ctrl+Z`, `Ctrl+Shift+Z`) and **clear all** are there too. A saved game keeps its locks, but not the steps to undo.
- **OLD SOLVE** means the numbers on screen are from before your last change. Press **RE-SOLVE** beside it, or undo the change. **PREVIEW** means a solve has not reached its target yet, so the numbers can still move.

A lock holds at that one decision, on that exact line. For a player who is off everywhere, use a player model.

### How hands are valued

The Preflop Lab does not play out the flop, turn and river. It estimates what each hand is worth once the flop comes:

- **Two-player flops** use **learned flop values**: a neural net (the leaf net, `cache/leaf_net_v4.bin`) trained on exact flop solves. It values hands by how they play after the flop and counts rake on the final pot.
- **Three-player flops** use a second net (`cache/leaf_net_3p_v1.bin`) trained on solved three-player flops. With tournament payouts its share of the pot is turned into prize money. Without it a three-way flop was valued as if everyone checked to showdown, which gives every hand its full share of the pot and made calls into three-way pots look too good.
- **Tournament payouts and bounties** use one more net on two-player flops (`cache/leaf_net_icm_v1.bin`), trained on flops solved for prize money: it knows that players take fewer risks near the money and more when a bounty can be won.
- **Flops with four or more players** are valued as if everyone checked to showdown.
- **All-ins** are worth each hand's share of the pot at showdown. With two or three players in them that share is worked out from every deal and every board. With four or more it is an estimate.
- **Blockers** are on for every new game, tournament payouts included: each hand accounts for the cards it takes away from the other players' ranges.
- **Folded cards** count too: players who fold mostly fold low cards, so the players still to act hold high cards more often. It matters most in the blinds with short stacks. A game you saved before GTOpen counted them keeps its answers; press BUILD GAME for one that counts them.

There is no switch for any of this. The small tag under **4 · MODEL** says what a game used. A game can still ask for the simpler estimate alone through the API (`realization: "balanced"`, about twice as fast). [What the net is and how it was checked](technical_reference.md#preflop-continuation-model) · [The simpler estimate and rake](preflop_balanced_model.md).

**Rake.** Set rake to `0` for no rake. With a positive rake, a cap of `0` means uncapped. With tournament payouts on, the rake boxes are greyed out: a tournament game has no rake.

**Older saves** keep the model they were solved with, and **Re-solve** continues it. For a fresh game with the current model save your work, pick a scenario, then **Build game → Solve**. Building the loaded game again without that prices pots of three exactly, but keeps its learned flop values.

### Memory, GPU and CPU

Before you build, the lab shows how much RAM and GPU memory the game needs and whether it will solve on the GPU or the CPU. On an NVIDIA or AMD card a game too big for it all at once is solved there a part at a time (large-game mode), with the same answer. The CPU solves games that are still too big, the kinds of game this mode does not cover (tournament payouts, side games, different stacks, trust below 100%), and on a Mac every game too big for its GPU.

### Tournament payouts (ICM)

Tick **tournament payouts (ICM)** under the rake boxes and choose the stage. The rest (players at other tables, their stacks, your own payout list) sits under **Advanced tournament settings**. Games solve on the GPU or CPU, from final tables to a 1,000-player bubble. A flop sent to the postflop solver from a tournament game keeps its payouts, and the Setup/Solve Postflop page has the same tick box, for two or three players. [ICM details](technical_reference.md#icm-payoffs-tournaments).

**Bounties.** For a tournament that pays for knocking players out, choose the kind under the stage: **Knockout** (the bounty is paid in full), **Progressive** (half is paid, half goes on your own head) or **Mystery** (counted at its average prize, once everyone left is in the money). The usual bounties for the stage are filled in. A bounty you know goes next to that player's stack under **Stacks and bounties by seat**, counted in starting bounties: 3 is three times what everyone started with. After BUILD GAME the advanced settings say what each knockout pays in bb. A flop sent to the postflop solver takes the bounties along, and Setup/Solve Postflop has the same choice under its payouts, for two or three players. [Bounty details](technical_reference.md#bounties).

### Side games

Pick one in the **Side game** list when your table plays one. The solve then counts its money in every pot, and the bb values include it. For cash games only.

- **Stand-up.** Who wins a pot sits down, and the last player standing pays all the others. Say who still stands before this hand.
- **Squid.** Every pot wins a squid. When the round ends, a player without one pays the others for each squid they hold. Say how many each player has. **More squid rules** is for rounds of a fixed number of pots, and for squids that are worth more once a player has several.
- **Prize for one seat.** Money on top of the pot that only one seat can win.
- **Seven-deuce.** Who wins a pot with 7-2 is paid by the others. Say what each of them pays, whether suited 7-2 counts, and who pays: everyone dealt in, or only the players who stay in.

A flop sent to the postflop solver takes the side game along, and the box **side game** on Setup/Solve Postflop solves it without. The flops that My Hands and Practice solve from such a game have it too. Seven-deuce counts on flops of two players, not of three. [Side game details](technical_reference.md#side-games).

### Player models

Use **Manage models** to create, edit, copy, or remove models from the menus. Assign models to seats, then apply them and re-solve. The **Evidence** link distinguishes measured hand policies and sizing from estimates and fallbacks.

The library includes Ignition NL10 and CoinPoker NL10/NL25/NL50/NL100 models. Coverage differs by dataset, position, and situation; saved or edited models keep their own settings. [Player types](player_types.md) · [Ignition](ignition_models.md) · [CoinPoker](coinpoker_models.md) · [Evidence labels](model_evidence.md).

With a hero seat chosen, the **trust** slider sets how far to trust your read on the other players, from fully exploiting them to playing it safe.

### Lines the solution never plays

The solver works on a spot in proportion to how often hands reach it. The ranges behind an action the solution almost never takes (shown as `<0.1%` in the action strip) are not a strategy, and two solves of the same game can disagree completely there. The Preflop Lab marks these spots and says which action led off the solution.

To study such a line, make that seat take the action, then solve again. **How to study this line**, above the chart of such a spot, lists the steps for that exact action. The quick way is to lock that one decision with **node locking**. The long way is a player type that takes the action, for all of the hand. The result is how to play against that player, not the equilibrium of the original game.

## Setup/Solve Postflop

**A tree from PioSOLVER.** The last entry of the list beside the OOP and IP ranges opens one: copy the tree's settings on PioSOLVER's tree building page and paste them, or open the `.txt` file they were saved in. The ranges, board, pot, stacks, rake and bet sizes go into Setup, and a note under the ranges says what is not the same here.

## Browse Postflop

- **While it solves.** With two or three players, Browse opens by itself once a solve is within about 1.5% of the pot, and the solve goes on to your target. The line above the grid says how accurate the numbers you see are, and they refresh by themselves. With two you can already set locks: the solve starts again with them. WHY and the turn and river reports wait for its end.
- **Keys.** F folds, C checks or calls, A goes all-in, R makes the one bet or raise there is, 1 2 3 choose among several: each action shows its key. ← (or Backspace) goes back a decision and → forward again. + and − put the next higher or lower card on the turn or the river and stay at the decision on screen. The same keys, without + and −, walk the line in the Preflop Lab.
- **Lock box.** Click or drag hands in the grid (none picked means the whole range), type how often they take each action, and press **LOCK**. For a whole range, **Scale**, **Least EV loss** and **Least exploitable** are three ways to choose which hands shift; hover each to read what it does.
- **Lock by group.** Set FILTERS (top pair, flush draws, one suit) and choose "the hands your filters show".
- **Locks list.** On the HANDS OF line above the grid, each lock is a chip that says who, where and what. Click one to go there, or remove it with its ×. Undo and redo lock edits with the buttons or Ctrl+Z / Ctrl+Shift+Z.
- **After a lock,** an amber **OLD SOLVE** line reminds you the strategy on screen is from before the lock, until you press **RE-SOLVE** (the players adjust) or **EXPLOIT** (the best reply, at once). It is there again when you open a save that was made in between.
- **What changed.** Press **KEEP TO COMPARE** first, then change something (a lock, a size, a range) and solve again. Every action then says how often it is taken now and how often it was, and **CHANGES**, after WHY, marks the hands that play differently: +23 in a bet's color means that the hand makes that bet 23% of the time more often than before. The line above the grid names what is different about the two spots. To compare with a save, pick it beside LOAD on the Setup/Solve Postflop page and press **compare**. The kept solve is not a save: it goes when you drop it, keep another one or close GTOpen.
- **WHY.** The view after EXPLOIT shows why each hand bets. The colored part of a hand is how often it bets, colored by what the bet gains over a check: value (worse hands put money in), bluff (better hands fold), bluffs later (better hands call and fold to a later bet), equity denial (worse hands fold instead of seeing a free card), draw or improves (better hands call, and the pot is bigger for when the hand gets there), loses less (better hands call, and it costs less than checking would) and takes the chop (the same hand folds its half of the pot). Each hand that bets also gets a kind of bet: value bet, equity denial, bluff, semi-bluff or block bet. Hover a hand for its gains and costs and the hands they come from. The **WHY** tab beside HANDS tells it one line per kind of hand; each line is a filter too: point at it and the grid shows those hands only, click to keep it on. The numbers are exact: they add up to the difference between the hand's two EVs. A hand that both bets and checks earns the same either way, and balance sets how often it bets. With several sizes, click a size's tile to explain that one; facing a bet, WHY explains the raise compared with the call. A flop takes a few seconds, later streets less. It cannot run while a solve runs. Where a player bets nearly their whole range (checks under 5% of the time), the solve never learned what a check earns, so WHY first works that out by itself on a hidden copy of the solve. This takes about as long as a solve, once per decision, and your solve and its locks stay as they are. The WHY tab then has a **Range bet** line on top. Where a player hardly ever bets, there is no bet to explain unless you click a bet size.
  - **With three players** WHY goes by what the other two do after the bet: **Both fold**, **Heads-up** (one of them stays in) or **Three-way** (both do). With one opponent left it is folds or stays. Hover a hand to see, for each of these, how often it happens, what the bet makes, what a check would have made against the same hands, and what that adds. Below each is how often the hand is ahead, or how often a better hand folds, and what the others mostly have. A bet is not called value or a bluff here: when one player folds and the other calls, both earned it the money together. A big flop takes some seconds the first time. A bet or check made under 5% of the time has no WHY with three players, because the play after it was never solved: give it some weight in NODE LOCKING and solve again. My Hands and Practice show the same for your own two cards, and there a call or a raise is compared with a fold as well.
- **Play as model.** With a flop sent from the Preflop Lab, a seat's player model can be locked onto every one of its postflop decisions. Once on, the model is the first chip in the locks list. Click it for **trust the read**: the slider, SWEEP and the sweep curve drop down over the grid, and close again with the chip, the × or Esc.
  - The page remembers which Preflop Lab hand a spot came from (the last 20 sent from this browser), so the preflop boxes in the ribbon and Play as model are still there after a page refresh, a restart or loading a saved solve.
  - The model's **postflop tendencies** (in the player editor) are used only here and in a report **Against a player model**. Without Play as model the seat plays the flop like a solver.
  - **Lead %** is how often the player bets first into whoever made the last bet or raise. **Stab %** is how often they bet once that player has checked, or when nobody raised.
  - **Usual bet, % of pot** puts their bets and raises on the nearest size on your menu. A player set to 75 shoves only when all-in is the nearest size.
  - A model saved before these boxes has one number for lead and stab and always uses the smallest or the largest size, until you edit it.
  - **Fold vs bet %** is for the usual bet: about 40% of the pot on the flop, 55% on the turn and half on the river. They fold more to a bigger bet and less to a smaller one, [as players do](bet_sizes.md). An all-in counts as a bet half its size, a raise of their own bet as one about a quarter of its size. **Fold vs pot-size bet %** is a player's own number for big bets. Leave it empty for one who reacts like most. This goes for models you saved earlier too; a solve that has a model on it keeps what it was solved with.
- **Copy range.** The button on the line above the grid copies the hands that get to this decision as text, or only those that take one action, for Setup's range box or another program. "range" in its menu is what is left of each hand after the action, "strategy" how often a hand takes it: 55 that is opened 43% of the time and then calls a 3-bet 70% of the time is 0.3 in the calling range and 0.7 in the strategy. In EXPLOIT it copies the best reply that the grid shows. The Preflop Lab has the same button above its chart.
- **Find best size** (Actions panel, at OOP's first flop decision or IP's after a check) searches for the best single bet size on the current board.

## Postflop Reports

Reports use the configuration in **Setup/Solve Postflop** and solve each flop independently. You do **not** need to build a tree or solve first just to generate a report.

- **In short**, on top of an open report, says its main points in words at the point of the hand you are reading: how often the player acts and with which size, the kinds of flop where the biggest size and the check (or the fold) are used most and least, the hand classes they come from, where the player's EV share of the pot is best and worst, and the flops furthest from the average play. Every number comes from the report's stored flops (each weighted by how often it comes), so nothing is solved again and old reports have it too. A kind of flop is named only when the report has at least three flops of it. Click a kind of flop to filter the table to it, or a flop to pick it. The heading folds the block away.
- **New report** names the spot it will run (the one in Setup) and says about how long it will take. The time is the pace of your newest report of the same spot times the flops asked for ("Takes about"); without one it goes by your newest report of any spot ("Takes roughly", a rough guide only). Nothing is shown before the first report on a PC. With three players only reports with three count, and the form says when there is none yet.
- **The queue.** One report runs at a time. While one runs, the button reads **Add to queue**: the new report waits its turn and starts by itself. Waiting reports are listed under the running one, each with a × to take it out. STOP stops the running report only; the next one then starts. The queue is kept in memory: closing GTOpen forgets the reports still waiting.
- **Standard report sizes** replaces Setup's bet menu with a shared report menu. Turn it off to use your Setup sizes.
- **Explain the bets (WHY)** also works out, on every flop, why each kind of hand bets: Browse's WHY at each player's first bet (the first to act's first decision, and the other player's after a check). The report's **Why** view adds it up by kind of flop and by kind of hand, with the same reasons and words. On each flop the bet explained is the size used most there. Where the player hardly ever checks, the check is worked out on a hidden copy of the solve, as in Browse. A flop where the player hardly ever makes that bet is left out, because there is no bet to explain; the view says how many. It adds time to every flop, most with wide ranges, and is left out of a best size run and of a "trust the read" below 100%.
- **Turn cards** reads a turn decision by what the turn card did to the flop: an overcard, a card that pairs the top card or a lower one, a flush card (the third or fourth of a suit), a straight card (a straight becomes possible), or a blank. Walk the action past the flop, then open the view. A card can be in two lines. The numbers are kept for the first turn decision and the replies to it, in reports run from version 1.18 on.
- **Against a player model** (was "vs modeled villain") applies one available player model from the Preflop export. It does not copy Browse's manual locks or lock both players. The current selection prefers OOP when both players have models.
- **Compare** reads a second report at the same point of the action line, over the flops both reports share. Each step of the line is matched by action label, or by the same kind of action at the nearest pot-relative size (within 5% of the pot), so a 50% bet in a 10bb pot matches a 50% bet in a 20bb pot. When the starting pots differ, EV is shown as a share of the pot. IP's EV change mirrors OOP's, so only OOP's is listed per flop.
- **Find the best bet size** (a best size sweep) finds the best single size for one bet: IP's flop bet after a check, or OOP's first flop bet. Each flop is solved once per candidate size (default 25 / 33 / 50 / 75 / 125% pot, to 0.15% pot), then up to 3 more times between the best size's neighbours. The **Best size** view shows the best size per flop, the tie band (sizes whose EV gap is within the solves' combined exploitability, which the solves cannot separate), the best size mix by texture, and the EV lost by always using one size. Each candidate size is also kept as an ordinary report you can browse by node. A sweep costs about (sizes + 3) solves per flop. After the first size of a flop, each solve starts from what the solve of the nearest size learned, so it needs about half the rounds; the accuracy it stops at is the same.
- **As CSV.** The button beside an open report's title saves the point of the hand you are reading for a spreadsheet: a line per flop with every player's equity, EV and EQR and how often each action is taken, or in the Hand classes view a line per player and kind of hand on each flop. Only the flops your filter shows are in it. The first line is all of them together, as on the page, and "Weight %" is how much each flop counts in it. An empty field is a number the report does not have. If your spreadsheet puts everything into one column, import the file with a comma between the columns and a point for decimals.
  - **Combos as CSV** in the arrow menu saves both players' exact hands at the start of a heads-up flop or after the first check. Each row gives one hand on one flop. "Reach %" includes its starting weight and how often it takes this line. "Opponent combos" counts the opposing hands left after card removal, weighted by their reach. "Share of range %" multiplies these two numbers and divides by the total for that player on that flop. Only the player to act has a frequency and an EV for each action. Run an older report again to save combos. Excel opens about a million lines, and a report over all 1,755 flops with wide ranges has more: filter the flops first.
  - **Pio-style CSV** in the same menu gives a PioViewer-style aggregation table for heads-up flop decisions with chip EV. The column names are on line four and the weighted average comes last. "Global %" is how often the hand gets here on that flop, so it starts at 100 on every flop. The EQR of the player facing a bet uses the pot before the unmatched bet. Both files follow your filter and sort order.
- **Open in Browse** rebuilds and solves the selected report spot; it does not load a stored full solve. Match the board, action line, sizes, and modeling assumptions when comparing frequencies. Different convergence targets can still produce differences.

The players are named by seat (BB, BTN) when the report's spot knows the seats, otherwise OOP and IP. Sorted by board rank, the chart names each run of flops with the same high card under its bars. Use **Group by → High card** in Chart or Table, click column headings to sort, or switch to Hand classes and Textures. Hover a strategy bar for every action's frequency, including zeroes. Search and delete completed reports from the library.

## My Hands

**Files it reads.** Drop in the hand history files as your poker site writes them, several at once if you like. My Hands reads PokerStars, GGPoker, CoinPoker, Winamax, Betclic, Ignition, Bovada, Bodog, 888poker, partypoker, ACR and the other rooms of its network, and the iPoker rooms, whose files end in `.xml`. Betclic sends your hands as a `.zip`: unpack it and drop the `.txt` files in it. A file from another site works when a converter has turned it into PokerStars text.

**Hands that are left out.** Only no-limit hold'em with up to nine players is read. Omaha, limit hold'em and other games are counted and left out.

**Hands that are listed but not checked.** Their row says **not checked**. Point at it to see why: somebody straddled or posted an extra blind, for example, or the file does not show your own cards. "The amounts do not add up" means GTOpen counted the chips of the hand, and they do not fit what the file says was bet or won. A wrong pot would give you a wrong answer, so the hand is not checked.

**Ignition, Bovada and Bodog.** Their files show everybody's cards. GTOpen keeps yours, and those of the players who were still in at the showdown.

**Knockout tournaments.** Each player's own bounty is used only from PokerStars and Betclic files. The other sites do not write what a bounty was at the start, so there the bounties of the game you have open count. In Betclic's Smash Knockout lots are drawn for how much of a bounty is paid. On average that is the whole bounty, so it counts like in any progressive knockout.

## Saving

Files stay in the repository's `saves/` directory (the installed app has the same folders in [your own folder](../README.md#install-the-app)). Turn and river reports are not among them: they stay in the browser you made them in.

| Folder | Contents |
| --- | --- |
| `saves/` | Postflop solve sessions |
| `saves/preflop/` | Preflop game sessions |
| `saves/scenarios/` | Preflop Lab scenarios |
| `saves/profiles/` | Saved player models |
| `saves/reports/` | Reports and their per-node summaries |
| `saves/3way/` | Three-player postflop solves (they show in the same saved-solves list, marked "3 players") |
| `saves/hands/` | My Hands: the hands you dropped in and how they were checked |
| `saves/practice.json` | Practice rounds |
| `saves/share/` | Share solves: its setting, what was sent and what waits to be sent |

The lists of saved solves (Setup/Solve Postflop) and saved games (Preflop Lab) show how much of the disk each save takes and from which day it is, the newest first. **Delete** beside a list removes the save you picked for good, after a question. The solve or game that is open stays open.

Saved solves use GTOpen's own format. They keep your locks, the player models and how far you **trust the read**, and solving goes on from where it was. A GTOpen from before the trust was saved cannot open a save that has it.

## What the results mean

- **Postflop** solves the configured tree to the target you set. Results depend on the ranges, sizes, rake, locks, and convergence target you choose.
- **Preflop** uses an approximate continuation model (see [How hands are valued](#how-hands-are-valued)). It does not solve the full multiway game through the river, and what a hand is worth in a pot of four or more players is an estimate that is roughest when several tight ranges meet. [Model details](technical_reference.md#preflop-continuation-model).
- **Rare preflop lines are not solved**; see [Lines the solution never plays](#lines-the-solution-never-plays).
- **Player models** combine observations and inference. Sparse or unsupported situations need estimates; a dataset label is not proof that every displayed hand frequency was observed.
- **3-way postflop** is in beta. Set **Players** to 3 on the Setup/Solve Postflop page. The turn and river reports and the flop reports work with three, without WHY, player models and trying other sizes. A flop report with three players uses the bet sizes from SETUP and takes much longer than one with two. Find best size in Browse is for two players only for now.
