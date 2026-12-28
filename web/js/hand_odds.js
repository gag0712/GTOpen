// My Hands: the ODDS of one of the user's decisions after the flop, in the
// opened hand. Four known numbers and the sums behind them:
//   facing a bet
//     pot odds   call ÷ (pot + call): the share of the pot with the call in
//                it that the call has to get back; beside the sum the same
//                price as betting odds, pot ÷ call to 1
//     equity     how often the user's cards win against what the other
//                player bets with, if no more chips went in (`d.eq`)
//     EQR        the share of that equity the call turns into chips. The
//                call is worth  got × (pot + call) − call  to the cards, so
//                got = (call − fold + call) ÷ (pot + call)  and EQR = got ÷
//                equity. Written this way the three numbers close: the call
//                beats the fold by (got − pot odds) × (pot + call), exactly.
//                On the river or when the call is all-in no betting is left,
//                so it is 100% less rake, and the row and its tip say that.
//     MDF        pot before the bet ÷ (that pot + the bet): how much of the
//                RANGE has to continue so that a bet with any two cards does
//                not profit, beside how much of it the solve continues
//   a bet or raise that is a bluff (the user's own, or one the solve makes
//   with their cards)
//     folds needed   risk ÷ (risk + pot): how often it has to get a fold to
//                    break even with no chance when called, beside how often
//                    the solve's other player folds to it (`d.folds`)
// The amounts come from the hand as it was played (`replayFrames`), the
// values from the decision the hands worker kept (`evs`, `freqs`, `eq`,
// `folds`; hands.rs). A hand checked before the worker kept `eq` and `folds`
// (server level 28) shows the sums that need neither. After the flop. With
// three players still in, the equity is against both others, so EQR also has
// in it how often one of them folds later and can pass 100%. A bet made into
// two players has no MDF, not even once one of them has folded: that sum is
// for one player who has to defend alone.
// A decision the check did not reach still faces a bet with a price:
// `bareOdds` gives the sums that need no solve, and where the check ended at
// a bet the solve hardly makes, the user's equity against everything the
// other player held before it (the cut's `eq`, server level 40).
// In a side game (stand-up, squid) taking the pot brings more than the pot, and
// the solve's values count that. So every sum here has it as a part of the pot
// (`sideExtra`, from `hand.sideGains`: the gains the flop was solved with, by
// the hand's seats), or the three numbers would not close. So has what the
// user's own 7-2 wins in a seven-deuce game (`hand.prize`).
// With tournament payouts (`spot`, what the flop was solved as) the values are
// prize money and the pot is chips. The worker then keeps what the chips of
// each action cost in prize money when they are lost, and what winning the pot
// they are in is worth over losing it (`d.prices`; `faced`: the same for the
// bet faced, to the player who made it). What a call, a bluff or a range needs
// is the one over the other, as in chips it is the call over the pot, so the
// numbers close again; the line of a sum ends with what it is in chips. A hand
// checked before they were kept (`PRICES_LEVEL`) shows the sums in chips, which
// say so, without the line they would be read against and without EQR.
// Pure: `node tools/test_hand_odds.mjs`.

import { replayFrames } from './hand_replay.js';
import { evMode, prizeMode } from './postflop_ev.js';
import { num } from './hand_words.js';
import { bestAction, mixOf, MIXED } from './hand_check.js';
import { decisionWhy } from './hand_why.js';
import { PLAYED, storyGroup, sortOf } from './why.js';
import { classify } from './classify.js';
import { sideExtra } from './preflop_side_game.js';
import { SUIT_GLYPH, cardFromString } from './cards.js';

const LOUD = a => a?.kind === 'bet' || a?.kind === 'raise';
/** A whole percent: "29%". */
export const pct = x => `${Math.round(x * 100)}%`;
/** A percent with one decimal, for a difference of two: "2.3%". */
const pct1 = x => `${(x * 100).toFixed(1)}%`;
const r1 = x => Math.round(x * 10) / 10;
const signed = (x, digits = 1) => `${x > 0 ? '+' : x < 0 ? '−' : ''}${Math.abs(x).toFixed(digits)}`;

/**
 * The money at the user's `k`-th decision of a hand (the k-th entry of
 * `timeline(hand)`), as it stood when they acted, or null when the hand has
 * no such decision:
 *   pot      everything in the middle and in front of the players
 *   call     what there is to call (0 when nothing is bet)
 *   bet      the chips the other player put in with the bet or raise faced
 *   before   the pot before that bet
 *   mine     what the user has in front of them on this street
 *   room     the most the user can put in on top of that and still be called
 *   who      the seat that bet, -1 when nothing is faced; `other` the
 *            other player still in, whoever bet
 *   raise    that bet was a raise, `to` what it raised to
 *   share    that bet or raise as a share of the pot, as it was made
 *            (`potShare`; null when nothing is faced)
 *   did      the chips the user's own bet or raise put in at this decision
 *            (0 for a fold, check or call)
 *   over     the part of that bet the user has too few chips to call; it
 *            is in none of the amounts above (`to` + `over` is what the
 *            other player really raised to)
 *   side     what taking the pot brings the user on top of it in a side game,
 *            `theirs` what it brings `other` (0 without one, and for a prize
 *            that goes with their cards)
 *   street   the street of the decision; `players` how many are still in,
 *            the user among them; `against` how many the bet faced was made
 *            against (0 when nothing is faced); `behind` another player
 *            still has to answer it when the user has called; `short` one of
 *            two others is all-in for less than the call, so a part of the pot
 *            is not played for against them; `stuck` one of three players
 *            still in is all-in, so no bet can win the whole pot at once
 * A bet bigger than the user can call counts as far as they can call it: the
 * rest goes back whatever they do (or, with a third player in who can call
 * it, is played for without the user).
 */
export function moneyAt(hand, k) {
  const frames = replayFrames(hand);
  const at = frames.findIndex(f => f.mine === k);
  if (at < 1) return null;
  const f = frames[at - 1], me = hand.hero;
  const mine = f.put[me];
  const top = Math.max(...f.put);
  const cap = mine + f.stacks[me];
  const call = Math.min(top - mine, f.stacks[me]);
  const over = top - mine - call;
  // the bet faced: the last bet or raise of the street by someone else
  let who = -1, bet = 0, raise = false, to = 0, share = null, against = 0;
  for (let i = at - 1; i > 0 && frames[i].street === f.street && !frames[i].deal; i--) {
    const s = frames[i].step;
    if (s && (s.a === 'bet' || s.a === 'raise')) {
      if (s.p !== me && call > 0) { who = s.p; bet = frames[i].added - over; raise = s.a === 'raise'; to = s.to - over; share = frames[i].share; against = frames[i].live.filter(Boolean).length - 1; }
      break;
    }
  }
  const pot = f.pot + f.put.reduce((a, b) => a + Math.min(b, cap), 0);
  // the other players still in, and what the deepest of them can call
  const others = f.live.map((on, i) => (on && i !== me ? f.put[i] + f.stacks[i] : -1));
  const room = Math.max(0, Math.min(f.stacks[me], Math.max(...others) - mine));
  const other = who >= 0 ? who : f.live.findIndex((on, i) => on && i !== me);
  const own = frames[at].step;
  const did = own && (own.a === 'bet' || own.a === 'raise') ? frames[at].added : 0;
  return {
    pot, call, bet, before: pot - bet, mine, room, who, other, raise, to, did, share, over: who >= 0 && over > 0.005 ? over : 0,
    side: sideExtra(hand.sideGains, f.live, me) + (hand.prize || 0), theirs: other >= 0 ? sideExtra(hand.sideGains, f.live, other) : 0,
    street: f.street, players: f.live.filter(Boolean).length, against,
    behind: call > 0 && f.live.some((on, i) => on && i !== me && f.stacks[i] > 0.005 && f.put[i] < top - 0.005),
    short: call > 0 && f.live.filter(Boolean).length > 2 && f.live.some((on, i) => on && i !== me && !(f.stacks[i] > 0.005) && f.put[i] < Math.min(top, cap) - 0.005),
    stuck: f.live.filter(Boolean).length > 2 && f.live.some((on, i) => on && i !== me && !(f.stacks[i] > 0.005)),
  };
}

/** A decision after the flop that the worker priced. */
const priced = d => !!d && d.street !== 'pre' && Array.isArray(d.actions) && d.actions.length > 1;

/** The server level whose check keeps, with each decision after the flop,
 *  the user's equity and how often the other player folds to each bet. */
export const ODDS_LEVEL = 28;
/** The server level whose check keeps what chips mean in prize money at each
 *  decision of a tournament hand (`d.prices`). */
export const PRICES_LEVEL = 72;

/** Such a decision, checked before the worker kept the user's equity and the
 *  other player's folds, or what chips mean in prize money (`spot`, with
 *  tournament payouts): the hand's flop has to be solved again for them. */
export function lacksOdds(d, spot) {
  return priced(d) && (!('eq' in d) || (!d.prices && !!prizeMode(spot)));
}

/** The level of the server that keeps what `lacksOdds` finds missing. */
export const oddsLevel = d => ('eq' in d ? PRICES_LEVEL : ODDS_LEVEL);

/** How often chips put in have to win, by their price in prize money: what
 *  losing them costs over what winning the pot is worth. null without one. */
const needs = price => (price?.[0] > 0 && price[1] > 0 ? price[0] / price[1] : null);

/** An action whose line the solve was trained on: the range takes it often
 *  enough, or it is the user's own (solved on by the worker). A fold has no
 *  line. */
const solved = (d, a) => a === d.chosen || d.actions[a]?.kind === 'fold' || (d.freqs?.[a] || 0) >= PLAYED;

/**
 * Pot odds, equity and EQR of the call the user faces, or null when they
 * face no bet (`side`, of a side game, counts as a part of the pot in all of
 * it; `spot` is what the flop was solved as):
 *   pot, call   the pot with the bet in it, and the price
 *   chips       call ÷ (pot + call)
 *   odds        how often the call has to win: the same, or with payouts what
 *               it costs ÷ what the pot is worth in prize money (`price`)
 *   eq          the cards' equity (null: not kept, see lacksOdds)
 *   gain        what the call earns the cards more than the fold, in bb
 *               (null when the solve has no value for the call)
 *   got         the share of the pot with the call in it that the call
 *               brings back: (gain + call) ÷ (pot + call), with payouts
 *               (gain + cost) ÷ worth; null where there are payouts and no
 *               price
 *   eqr         got ÷ eq
 */
export function callOdds(d, m, spot) {
  if (!priced(d) || !m || !(m.call > 0)) return null;
  const call = d.actions.findIndex(a => a.kind === 'call'), fold = d.actions.findIndex(a => a.kind === 'fold');
  if (call < 0) return null;
  const side = m.side || 0, total = m.pot + side + m.call;
  const eq = Number.isFinite(d.eq) ? d.eq : null;
  const ev = a => (a >= 0 && Number.isFinite(d.evs?.[a]) ? d.evs[a] : null);
  const gain = solved(d, call) && ev(call) != null && ev(fold) != null ? ev(call) - ev(fold) : null;
  const need = needs(d.prices?.actions?.[call]), price = need == null ? null : d.prices.actions[call];
  const got = gain == null ? null : price ? (gain + price[0]) / price[1] : prizeMode(spot) ? null : (gain + m.call) / total;
  return {
    pot: m.pot, side, call: m.call, total, chips: m.call / total, odds: need ?? m.call / total, price, eq, gain, got,
    eqr: got != null && eq > 0.005 ? got / eq : null,
  };
}

/**
 * MDF against the bet the user faces, or null when they face none, or when
 * the bet was made against two players, who share the defending:
 *   chips      before ÷ (before + bet), with `side` in both, what a side game
 *              brings the player who bet
 *   mdf        the same, or with payouts by what the bet costs that player and
 *              what the pot is worth to them (`paid`)
 *   defends    how much of the user's range the solve continues with here
 *              (`calls` + `raises`)
 */
export function mdfOf(d, m) {
  if (!priced(d) || !m || !(m.call > 0) || !(m.bet > 0) || !(m.before > 0) || m.against > 1) return null;
  const share = kinds => d.actions.reduce((s, a, i) => s + (kinds.includes(a.kind) ? d.freqs?.[i] || 0 : 0), 0);
  const calls = share(['call']), raises = share(['raise', 'bet']);
  const need = needs(d.prices?.faced);
  return { bet: m.bet, before: m.before, side: m.theirs || 0, chips: mdfAt(m), mdf: need == null ? mdfAt(m) : 1 - need, paid: need != null, defends: calls + raises, calls, raises };
}

/** How much of a range has to go on against the bet faced: what the bet wins
 *  when everybody folds, over that and the bet. */
export const mdfAt = m => {
  const wins = m.before + (m.theirs || 0);
  return wins / (wins + m.bet);
};

/** Under its share of the pot in equity (half of it against one player) a
 *  hand with no pair is behind the ranges it bets into. */
const weak = players => 1 / Math.max(2, players || 2);
// The kind of a bet that has no WHY split to read it from: by what the cards
// are on the board and how they stand against the other player's range.
function plainKind(d, cards, players) {
  if (cards?.length !== 2 || !Array.isArray(d.board)) return null;
  const sort = sortOf(storyGroup(classify(d.board.map(cardFromString), cardFromString(cards[0]), cardFromString(cards[1]))));
  if (sort === 'made' || (Number.isFinite(d.eq) && d.eq >= weak(players))) return null;
  return { main: sort === 'draw' && d.board.length < 5 ? 'semi' : 'bluff', second: null };
}

const isBluff = kind => !!kind && [kind.main, kind.second].some(k => k === 'bluff' || k === 'semi');

/**
 * The bets and raises at a decision that are bluffs with the user's cards:
 * their own when they made one, and each one the solve makes with those
 * cards (the best action, or 5% of the mix and more). What kind of bet an
 * action is comes from its WHY split against the check, call or fold (`why`,
 * `whys`); for a size that has no split of its own, from the user's own bet.
 * Where the solve bets its whole range there is no split at all (no solved
 * check to compare with): a bet with no pair or better that is behind the
 * other player's range (equity under `weak`) is a bluff then, a draw's a
 * semi-bluff.
 * Two at most, the user's own first:
 *   a, label   the action
 *   mine       the user made it
 *   risk       the chips it puts in now
 *   pot        what it wins when the other player folds
 *   side       what a side game brings the user on top of it
 *   chips      risk ÷ (risk + pot + side)
 *   needs      how often that has to happen: the same, or with payouts by what
 *              the bet costs and what the pot is worth (`paid`)
 *   folds      how often the solve's other player folds to it against these
 *              cards (null: not kept, or nobody was trained on the reply)
 *   semi       the hand can still win when called, so it needs less
 */
export function bluffsOf(d, m, cards) {
  if (!priced(d) || !m || m.stuck) return [];
  const splits = [...(Array.isArray(d.whys) ? d.whys : []), d.why].filter(w => Array.isArray(w?.parts) && LOUD(d.actions[w.target]));
  const kindOf = a => {
    const mine = splits.filter(w => w.target === a && !LOUD(d.actions[w.base]));
    // the check or call it is compared with says most; a fold will do
    const w = mine.find(x => d.actions[x.base].kind !== 'fold') || mine[0];
    return w ? decisionWhy(d, cards, w)?.kind : null;
  };
  const own = (LOUD(d.actions[d.chosen]) ? kindOf(d.chosen) : null) || (splits.some(w => !LOUD(d.actions[w.base])) ? null : plainKind(d, cards, m.players));
  const mix = mixOf(d), best = bestAction(d, PLAYED);
  const out = [];
  d.actions.forEach((a, i) => {
    if (!LOUD(a) || !solved(d, i)) return;
    const mine = i === d.chosen;
    if (!mine && i !== best && !((mix?.[i] || 0) >= MIXED)) return;
    const kind = kindOf(i) || own;
    if (!isBluff(kind)) return;
    // the user's own bet is the chips they really put in: the solve's size
    // for it is the nearest one its tree has, a little off (a bet of 36.4% of
    // the pot is solved as 36%, and the raise over it moves with it)
    const risk = Math.min(mine && m.did > 0 ? m.did : a.amount - m.mine, m.room);
    if (!(risk > 0) || !(m.pot > 0)) return;
    const folds = Number.isFinite(d.folds?.[i]) ? d.folds[i] : null;
    const side = m.side || 0, chips = risk / (risk + m.pot + side), need = needs(d.prices?.actions?.[i]);
    out.push({ a: i, label: a.label, mine, best: i === best, risk, pot: m.pot, side, chips, needs: need ?? chips, paid: need != null, folds, semi: kind.main === 'semi' || (kind.main !== 'bluff' && kind.second === 'semi') });
  });
  out.sort((x, y) => y.mine - x.mine || y.best - x.best || (mix?.[y.a] || 0) - (mix?.[x.a] || 0));
  return out.slice(0, 2);
}

/** The side game's part of a sum, as " + 1.2 side game"; '' without one. */
const plusSide = x => (Math.abs(x) > 0.005 ? ` + ${num(x)} side game` : '');
/** A tip about a sum that a side game is a part of. */
const withSide = (tip, side) => (Math.abs(side) > 0.005
  ? `${tip} The side game counts as part of the pot here: it is what taking this pot is worth on top of the chips in it, and the solve’s values have it too.` : tip);

/** With payouts: what a sum comes to in chips, and what the prizes (bounties
 *  among them) make of it: "25% in chips, +6% for the prizes". The difference
 *  is that of the two numbers as they are read. */
export const inChips = (chips, real) => {
  const by = Math.round(real * 100) - Math.round(chips * 100);
  return `${pct(chips)} in chips, ${by ? `${by > 0 ? '+' : '−'}${Math.abs(by)}% for` : 'the same with'} the prizes`;
};

/** The same price as betting odds: the pot to the call, as "4:1". */
const toOne = x => `${Math.round(x * 10) / 10}:1`;

/** The bet or raise the user faces, as the block's heading: "HJ bets 9 into
 *  15 (60%)". A bet for more than the user has is told as it was made, with
 *  its share of the pot as it was made and the part that counts: "(400%, 60
 *  effective)". */
function facedHead(m, they) {
  const notes = [Number.isFinite(m.share) ? `${Math.round(m.share * 100)}%` : '', m.over > 0 ? `${num(m.raise ? m.to : m.bet)} effective` : ''].filter(Boolean);
  const counts = notes.length ? ` (${notes.join(', ')})` : '';
  return (m.raise ? `${they} raises to ${num(m.to + m.over)}` : `${they} bets ${num(m.bet + m.over)} into ${num(m.before)}`) + counts;
}

/** The server level whose check keeps, where it ends at a bet of the other
 *  player that the solve hardly makes, the user's equity against everything
 *  that player held before it (the cut's `eq`). */
export const CUT_EQ_LEVEL = 40;

/** The check ended at the bet this entry answers, before the worker kept the
 *  user's equity there: solving the hand's flop again adds it. `e`: the k-th
 *  entry of `timeline(hand)`, with the cut on it (`rowsOf`). */
export function lacksCutEq(hand, k, e) {
  if (!e || e.d || !e.cut || 'eq' in e.cut) return false;
  const m = moneyAt(hand, k);
  return !!m && m.call > 0 && m.who >= 0 && m.street === e.cut.street;
}

/** The sum behind MDF: "9 pot ÷ (9 + 3 bet)", in a side game "(9 pot + 1.2
 *  side game) ÷ (10.2 + 3 bet)". */
const mdfSum = m => {
  const side = plusSide(m.theirs || 0), wins = m.before + (m.theirs || 0);
  return `${side ? `(${num(m.before)} pot${side})` : `${num(m.before)} pot`} ÷ (${num(side ? wins : m.before)} + ${num(m.bet)} ${m.raise ? 'raise' : 'bet'})`;
};

const TIPS = {
  eqAll: 'The solve hardly ever makes this bet, so it cannot say which hands make it. This is how often your two cards win against every hand the solve’s other player gets to this point with, before the bet, if the rest of the board were dealt with no more betting. A tie counts as half. Against a player who only bets like this with strong hands you have less than this. Against one who also does it with draws and bluffs you can have more.',
  mdfBare: 'Minimum defence frequency. If your whole range folded more often than this allows, the other player would profit by betting any two cards. It is about your range, not this one hand, and it is only the sum: this decision was not solved, so there is no solve to compare it with.',
  odds: 'What the call costs as a share of the pot with your call in it. The call pays when it gets you back more than this share of that pot. At the end of the line the same price as betting odds, the pot to your call: at 4:1 you win 4 for each 1 you put in.',
  eq: 'How often your two cards win against every hand the solve’s other player has here, if the rest of the board were dealt with no more betting. A tie counts as half.',
  eqr: 'Equity realization. The betting still to come changes what your equity is worth: you can be bet off the best hand, and you can win more when you hit. EQR is the share of your equity that calling turns into chips, by the solve’s play from here on. All-in or on the river after your call nothing is left to come, and it is 100% less rake. The money of a side game or of a 7-2 prize is in it as well, so with one it can be far from 100% even then.',
  eqrClosed: 'Equity realization: the share of your equity that calling turns into chips. No betting is left after this call, so you get all of your equity: 100%, less rake in a game that takes it.',
  eqrRake: (rake, pot) => `Equity realization: the share of your equity that calling turns into chips. No betting is left after this call, so you get all of your equity. It is under 100% here only because of rake: about ${num(rake)} bb of the ${num(pot)} bb pot goes to rake.`,
  eqr3: 'Your equity is against both other players at once here, and one of them can still fold or call behind you, so EQR can be well under or over 100%.',
  eqr3later: 'Your equity is against both other players at once here, and one of them can fold later on, so EQR can be well under or over 100%.',
  eqr3side: 'Your equity is against both other players at once here. One of them is all-in for less, so a part of the pot is between you and the other one alone, and EQR can be well under or over 100%.',
  net: 'What you get less what you need, as a share of the pot with your call in it, is what the call earns more than the fold. The same difference as in the list above.',
  needs: 'How often the call has to win to earn as much as the fold, counted in prize money: what losing these chips costs you, out of what winning the pot is worth over losing it. The line has the pot odds in chips and what the prizes add to them, which tournament players call the risk premium: chips you lose are worth more than chips you win. A bounty you can win takes it down.',
  paid: 'It is counted in prize money here, by what the chips cost when they are lost and what the pot is worth when it is won. The line has the sum in chips as well.',
  eqrPaid: 'Equity realization, counted in prize money. The betting still to come changes what your equity is worth: you can be bet off the best hand, and you can win more when you hit. EQR is the share of your equity that calling turns into prize money, by the solve’s play from here on. All-in or on the river after your call nothing is left to come, and it is about 100%.',
  netPaid: 'What you get less what you need, as a share of what the pot is worth in prize money, is what the call earns more than the fold. The same difference as in the list above.',
  mdf: 'Minimum defence frequency. If your whole range folded more often than this allows, the other player would profit by betting any two cards. It is about your range, not this one hand. A solve can defend less (the bettor’s range is strong, or rake) or more (a bluff that is called still has outs).',
  eq3: 'How often your two cards win against the hands the solve’s two other players have here, both at once, if the rest of the board were dealt with no more betting. A tie counts as its share of the pot.',
  bluff3: 'A bet with no chance when called breaks even when both players fold this often: it risks the bet to win the pot. A hand that can still win when called, such as a draw, needs fewer folds. Beside it, how often the solve’s other two players both fold to this bet when you hold these cards.',
  bluff: 'A bet with no chance when called breaks even when it gets a fold this often: it risks the bet to win the pot. A hand that can still win when called, such as a draw, needs fewer folds. Beside it, how often the solve’s other player folds to this bet when you hold these cards.',
};

/** With tournament payouts and no prices kept: the sum stays, as a sum in
 *  chips. What the call or the bluff really needs depends on the prizes, so no
 *  bar is read against it. */
function chipsOnly(row) {
  const CHIPS = 'This is a sum in chips. With tournament payouts chips you lose are worth more than chips you win, and a bounty adds to the pot, so what you need can be more or less than this.';
  const name = { odds: 'Chip odds', mdf: 'Chip MDF', bluff: 'Bluff, chips' }[row.key];
  return { ...row, mark: null, over: null, ...(name ? { label: name, tip: `${row.tip} ${CHIPS}` } : {}) };
}

/** The row of what a call has to win: the pot odds, or with payouts and their
 *  price (`need`) what it takes in prize money. */
function callRow(m, chips, need, spot) {
  const side = m.side || 0, sum = `${num(m.call)} to call ÷ (${num(m.pot)} pot${plusSide(side)} + ${num(m.call)} call)`;
  const row = { key: 'odds', label: 'Pot odds', value: pct(need ?? chips), fill: need ?? chips, mark: null, over: null };
  if (need != null) return { ...row, label: 'Call needs', tip: TIPS.needs, text: `${sum} = ${inChips(chips, need)}` };
  const plain = { ...row, tip: withSide(TIPS.odds, side), text: `${sum} · ${toOne((m.pot + side) / m.call)}` };
  return prizeMode(spot) ? chipsOnly(plain) : plain;
}

/**
 * Everything the ODDS block of a decision shows, or null when there is
 * nothing to show: `{ head, rows, held }` (`held`: the user's cards as the
 * texts write them, for a page that draws cards its own way) with rows of
 *   key     'odds' | 'eq' | 'eqr' | 'net' | 'mdf' | 'bluff'
 *   label   the row's name, `value` its number as text
 *   fill    0..1, the bar; `mark` 0..1, the line on it the bar is read against
 *   over    the bar clears the mark (null: nothing to clear)
 *   text    the sum behind the number, `tip` the name in plain words
 * `hand`: the played hand, `k` the decision's place in `timeline(hand)`, `d`
 * the checked decision, `spot` what its flop was solved as.
 */
export function oddsOf(hand, k, d, spot) {
  if (!priced(d)) return null;
  const m = moneyAt(hand, k);
  if (!m) return null;
  const pos = p => hand.seats[p]?.pos || 'the other player';
  const they = pos(m.other);
  // with two other players still in, a sentence about "the other player" is about both
  const three = m.players > 2;
  const both = replayFrames(hand).find((f, i, all) => all[i + 1]?.mine === k)?.live
    .map((on, i) => (on && i !== hand.hero ? pos(i) : '')).filter(Boolean).join(' and ') || they;
  const held = (hand.cards || []).map(x => x[0] + (SUIT_GLYPH[x[1]] || x[1])).join('');
  const rows = [];
  let head = '';
  const mode = prizeMode(spot);
  // (a row with payouts and no price in prize money is a sum in chips)
  const row = (x, paid) => (mode && !paid ? chipsOnly(x) : paid ? { ...x, tip: `${x.tip} ${TIPS.paid}` } : x);
  const c = callOdds(d, m, spot);
  if (c) {
    head = facedHead(m, they);
    rows.push(callRow(m, c.chips, c.price ? c.odds : null, spot));
    if (c.eq != null) {
      rows.push({ key: 'eq', label: 'Equity', value: pct(c.eq), fill: c.eq, mark: mode && !c.price ? null : c.odds, over: null, tip: three ? TIPS.eq3 : TIPS.eq,
        text: three ? `${held} against ${both} at once, if no more chips went in` : `${held} against what ${they} ${m.raise ? 'raises' : 'bets'} with, if no more chips went in` });
    }
    if (c.eqr != null) {
      // On the river, or when the call puts the last chips in, no betting is
      // left that could change what the equity is worth: what is missing from
      // 100% is the rake, and the row says so (Matt, 2026-12-28). Payouts, a
      // side game and the prize for 7-2 change it too: their words stay. (With
      // three in, one may still answer the bet, or both play on beside an
      // all-in, or an all-in for less leaves a side pot without its player.)
      const closed = !evMode(spot) && (m.street === 2 ? !m.behind && !m.short : !three && m.call >= m.room - 0.005);
      const why3 = !three ? '' : m.behind ? TIPS.eqr3 : m.short ? TIPS.eqr3side : m.street < 2 ? TIPS.eqr3later : '';
      const raked = closed && +spot?.rake_pct > 0 && Math.round(c.eqr * 100) < 100;
      rows.push({ key: 'eqr', label: 'EQR', value: pct(c.eqr), fill: Math.max(0, Math.min(1, c.got)), mark: c.odds, over: c.got >= c.odds,
        tip: raked ? TIPS.eqrRake((1 - c.eqr) * c.total, c.total) : closed ? TIPS.eqrClosed : `${c.price ? TIPS.eqrPaid : TIPS.eqr}${why3 && ` ${why3}`}`,
        text: `${pct(c.eq)} equity × ${pct(c.eqr)}${raked ? ' after rake' : ''} = ${pct(c.got)} of ${c.price ? 'what the pot is worth' : `the pot${plusSide(c.side) && ' and side game'}`} is what the call gets you` });
    }
    if (c.gain != null) {
      const more = Math.abs(c.gain) < (mode ? 0.005 : 0.05) ? 'calling and folding earn the same' : c.gain > 0 ? 'calling earns more' : 'folding earns more';
      const of = c.price ? `${num(c.price[1])} ${mode.units} the pot is worth` : `${num(c.total)} bb pot${plusSide(c.side) && ' and side game'}`;
      rows.push({ key: 'net', label: 'call − fold', value: signed(c.gain, mode ? 2 : 1), fill: null, mark: null, over: c.gain >= 0, tip: c.price ? TIPS.netPaid : mode ? mode.what : TIPS.net,
        // the difference of the two numbers as they are written, so the line adds up as read
        text: c.got == null ? `${more}, in ${mode.units}`
          : `you get ${pct1(c.got)}, you need ${pct1(c.odds)}: ${signed(r1(c.got * 100) - r1(c.odds * 100))}% of the ${of}, so ${more}` });
    }
    const f = mdfOf(d, m);
    if (f) {
      rows.push(row({ key: 'mdf', label: 'MDF', value: pct(f.mdf), fill: f.defends, mark: f.mdf, over: f.defends >= f.mdf, tip: withSide(TIPS.mdf, f.side),
        text: `${mdfSum(m)}${f.paid ? ` = ${inChips(f.chips, f.mdf)}` : ''} · the solve continues ${pct(f.defends)} of your range` }, f.paid));
    }
  }
  for (const b of bluffsOf(d, m, hand.cards)) {
    const what = b.mine ? `your ${d.actions[b.a].kind}` : b.label;
    const reply = b.folds != null ? (three ? ` · the solve’s ${both} both fold ${pct(b.folds)}` : ` · the solve’s ${they} folds ${pct(b.folds)}`) : '';
    rows.push(row({ key: 'bluff', label: 'Bluff needs', value: pct(b.needs), fill: b.folds, mark: b.needs, over: b.folds != null ? b.folds >= b.needs : null, tip: withSide(three ? TIPS.bluff3 : TIPS.bluff, b.side),
      text: `${what}: ${num(b.risk)} ÷ (${num(b.risk)} + ${num(b.pot)} pot${plusSide(b.side)})${b.paid ? ` = ${inChips(b.chips, b.needs)}` : ' folds'}${reply}${b.semi ? ' · less with a draw' : ''}` }, b.paid));
  }
  if (!rows.length) return null;
  if (!head) head = mode && !d.prices ? `a bluff against ${three ? both : they}` : `how often a bluff has to get a fold from ${three ? `both ${both}` : they}`;
  return { head, rows, held };
}

/**
 * ODDS of a decision after the flop that was NOT checked, or null when the
 * user faces no bet there: the sums that need no solve, in the same shape as
 * `oddsOf`. The pot odds always; MDF of a bet made into the user alone; and
 * the equity only where the check ended at the very bet faced (`e.cut`, the
 * other player's bet that the solve hardly makes): the user's cards against
 * the whole range that player had BEFORE the bet, which the row says, since
 * no solved range makes the bet. No EQR and no "call − fold": they need a solve
 * of what comes after. With payouts the check keeps the prices in prize money
 * at that bet, too (`e.cut.prices`); elsewhere the sums are in chips.
 * `e`: the k-th entry of `timeline(hand)`; `spot` what the flop was solved as.
 */
export function bareOdds(hand, k, e, spot) {
  if (!e || e.d || e.street === 'pre') return null;
  const m = moneyAt(hand, k);
  if (!m || !(m.call > 0) || m.who < 0) return null;
  const they = hand.seats[m.who]?.pos || 'the other player';
  const held = (hand.cards || []).map(x => x[0] + (SUIT_GLYPH[x[1]] || x[1])).join('');
  const head = facedHead(m, they);
  const cut = e.cut && e.cut.street === m.street && m.players === (e.cut.players || 2) ? e.cut : null;
  const mode = prizeMode(spot);
  // (the call is the first action that puts chips in)
  const chips = m.call / (m.pot + m.side + m.call), need = needs(cut?.prices?.actions?.find(Boolean));
  const rows = [callRow(m, chips, need, spot)];
  if (cut && Number.isFinite(cut.eq)) {
    rows.push({ key: 'eq', label: 'Equity', value: pct(cut.eq), fill: cut.eq, mark: mode && need == null ? null : need ?? chips, over: null, tip: TIPS.eqAll,
      text: `${held} against every hand ${m.players > 2 ? 'the two others have' : `${they} has`} here, not only those that ${m.raise ? 'raise' : 'bet'}` });
  }
  if (m.against === 1 && m.bet > 0 && m.before > 0) {
    const lost = needs(cut?.prices?.faced), mdf = lost == null ? mdfAt(m) : 1 - lost;
    const row = { key: 'mdf', label: 'MDF', value: pct(mdf), fill: mdf, mark: null, over: null, tip: withSide(TIPS.mdfBare, m.theirs), text: mdfSum(m) };
    rows.push(lost != null ? { ...row, tip: `${row.tip} ${TIPS.paid}`, text: `${row.text} = ${inChips(mdfAt(m), mdf)}` } : mode ? chipsOnly(row) : row);
  }
  return { head, rows, held, bare: true };
}

/** A sentence for a decision whose ODDS lack numbers the worker keeps now
 *  (`lacksOdds`), or ''. `canAdd`: the running server keeps them, so the
 *  button under the hand can get them; `whyToo`: the hand lacks WHY as well,
 *  and the note about that already says to press the button. */
export function oddsNote(d, odds, { canAdd = true, whyToo = false, spot } = {}) {
  if (!odds || !lacksOdds(d, spot) || !canAdd || whyToo) return '';
  if ('eq' in d) return 'ODDS: these sums are in chips. What the prizes make of them was not kept when this hand was checked. Press ODDS under the hand to add it.';
  const bluff = odds.rows.some(r => r.key === 'bluff'), call = odds.rows.some(r => r.key === 'odds');
  const what = [...(call ? ['your equity', 'EQR'] : []), ...(bluff ? ['how often the other player folds'] : [])];
  const them = what.length > 1;
  return `ODDS: ${what.join(' and ')} ${them ? 'were' : 'was'} not kept when this hand was checked. Press ODDS under the hand to add ${them ? 'them' : 'it'}.`;
}
