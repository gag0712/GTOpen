// My Hands, a flop three players took: the job for the server's worker
// (web/js/hand_check.js), how it is packed with the session and what its row
// says (web/js/my_hands.js), and ODDS and WHY at its decisions.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { readHistory } from '../web/js/hand_history.js';
import { flopJob, isThreeJob, threeSpot, threeNote, handScore, browseMenus, THREE_MENUS, THREE_LEVEL, ADDED_WEIGHT } from '../web/js/hand_check.js';
import { timeline, sizedDecision } from '../web/js/hand_words.js';
import { oddsOf, bareOdds, moneyAt, lacksOdds, lacksCutEq } from '../web/js/hand_odds.js';
import { lacksWhy, oldRules, whyNote, decisionWhys } from '../web/js/hand_why.js';
import { lacksWho } from '../web/js/hand_who.js';
import { handPanel } from '../web/js/hand_panel.js';
import { replayFrames } from '../web/js/hand_replay.js';
import { rowsOf, summaryOf, unpackJob } from '../web/js/my_hands.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';

const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) < eps, `${a} vs ${b}`);
const { hands } = readHistory(readFileSync(new URL('./fixtures/hands_three.txt', import.meta.url), 'utf8'));
const [raiser, caller] = hands;
const exp = { positions: ['SB', 'BB', 'BTN'], ranges: ['99', 'KQs', 'AA'], pot_bb: 7.5, stacks_bb: [97.5, 97.5, 97.5], rake_pct: 5, rake_cap: 3 };
const held = [0, 0, 0, 0.4, 0.4, 0.4];
assert.ok(NEEDS_SERVER_LEVEL >= THREE_LEVEL);

// ----- the job: seats in the order they act, real pot, stacks and sizes -----
const job = flopJob(raiser, exp, { held, three: true });
assert.equal(isThreeJob(job), true);
assert.equal(job.hero, 1);                         // SB, BB (the user), BTN
assert.equal(job.combo, 'KsQs');
assert.equal(job.added, false);
assert.deepEqual(job.spot.seats, ['SB', 'BB', 'BTN']);
assert.deepEqual(job.spot.ranges, exp.ranges);
assert.equal(job.spot.board, 'Kd7d2d');
near(job.spot.starting_pot, 7.5);
assert.deepEqual(job.spot.stacks, [33.5, 41.5, 37.5]);
assert.equal(job.spot.rake_pct, 5);
assert.equal(job.spot.max_raises, 1);
assert.equal(job.spot.allin_threshold, 67);
// 3 into 7.5 is 40%, the raise to 9 over it 3x, 10 into 25.5 on the river 39%
assert.deepEqual(job.spot.sizes, [{ bet: '40', raise: '3.00x' }, { bet: '75', raise: '60' }, { bet: '39', raise: '60' }]);
// the steps, folds in the middle and all, end at the user's last decision
assert.deepEqual(job.steps.map(s => (s.kind === 'card' ? s.card : `${s.who} ${s.action}${s.to ? ` ${s.to}` : ''}`)),
  ['0 check', '1 check', '2 bet 3', '0 fold', '1 raise 9', '2 call', '5h', '1 check', '2 check', '9s', '1 bet 10']);
// the leaner menus keep the hand's own raise, and one that is no leaner is dropped
assert.deepEqual(job.leaner, [[{ bet: '40', raise: '3.00x' }, { bet: '75', raise: '' }, { bet: '39', raise: '' }]]);
const other = flopJob(caller, exp, { held, three: true });
assert.equal(other.hero, 2);
assert.equal(other.leaner.length, THREE_MENUS.length - 1);
assert.equal(other.leaner[1].some(s => s.raise), false);
// the names of the server's own fields and no others (it refuses unknown ones)
assert.deepEqual(Object.keys(job.spot).sort(), ['add_allin', 'allin_threshold', 'board', 'max_raises', 'rake_cap', 'rake_pct', 'ranges', 'seats', 'sizes', 'stacks', 'starting_pot']);
assert.deepEqual(Object.keys(job).sort(), ['added', 'combo', 'hero', 'id', 'leaner', 'spot', 'steps']);

// ----- what is not a job -----
// a server that cannot solve it: as it always was
assert.deepEqual(flopJob(raiser, exp, { held }), { skip: '3 players saw the flop' });
// one of the three all-in before the flop
{
  const short = { ...raiser, seats: raiser.seats.map((s, i) => (i === 4 ? { ...s, stack: 2.5 } : s)) };
  assert.match(flopJob(short, exp, { held, three: true }).skip, /^3 players saw the flop, one of them all-in/);
}
// the hand's seats deeper in chips: a bet of most of a stack that is not all-in stays one
{
  const big = { ...raiser, river: raiser.river.map(s => (s.a === 'bet' ? { ...s, to: 26 } : s)) };
  assert.equal(flopJob(big, exp, { held, three: true }).spot.allin_threshold, 100);
}
// the user's cards are not in the range that reaches the flop
{
  const added = flopJob(raiser, exp, { held: [0, 0, 0, 0.4, 0.4, 0], three: true });
  assert.equal(added.added, true);
  assert.deepEqual(added.spot.ranges, ['99', `KQs,KsQs:${ADDED_WEIGHT}`, 'AA']);
}
// tournament payouts: three stacks are the spot's own, so `behind` stays out
{
  const icm = { payouts: [50, 30, 20], others: [1], behind: [1, 1] };
  const { behind, ...sent } = icm;
  const spot = flopJob(raiser, { ...exp, icm: sent }, { held, three: true, game: { stack: 100 } }).spot;
  assert.equal('behind' in spot.icm, false);
  assert.deepEqual(spot.icm.others, [100, 100, 100]);
}
// a side game goes along as the Lab priced it, for the three in the order they act
{
  const gains = [[2, -1, -0.5], [-1, 3, -0.5], [-1, -2, 1.5]];
  const withIt = flopJob(raiser, { ...exp, side_gains: gains }, { held, three: true });
  assert.deepEqual(withIt, { ...job, spot: { ...job.spot, side_gains: gains } });
}
assert.deepEqual(browseMenus(raiser), []);         // opens on the check's own sizes

// ----- kept with the session and sent -----
const packed = { ...job, spot: { ...job.spot, ranges: ['#0', '#1+KsQs:0.05', '#2'] } };
const sent = unpackJob(packed, exp.ranges, true);
assert.deepEqual(sent.spot.ranges, ['99', 'KQs,KsQs:0.05', 'AA']);
assert.equal('added' in sent || 'lab' in sent, false);
assert.deepEqual(sent.leaner, job.leaner);

// ----- the worker's decisions, as rows -----
const CB = [{ kind: 'check', label: 'Check', amount: 0 }, { kind: 'bet', label: 'Bet 3.00 (40%)', amount: 3 }];
const FCR = [{ kind: 'fold', label: 'Fold', amount: 0 }, { kind: 'call', label: 'Call 3.00', amount: 3 }, { kind: 'raise', label: 'Raise 9.00', amount: 9 }];
const dec = x => ({ mine: null, held: 1, aside: false, why: { none: 'three' }, whys: [], opp: null, eq: 0.55, folds: x.actions.map(() => null), loss: 0, ...x });
const decisions = [
  dec({ street: 0, players: 3, board: ['Kd', '7d', '2d'], pot: 7.5, actions: CB, freqs: [0.8, 0.2], chosen: 0, evs: [4, 3.9], path: [] }),
  dec({ street: 0, players: 2, board: ['Kd', '7d', '2d'], pot: 10.5, actions: FCR, freqs: [0.3, 0.5, 0.2], mine: [0, 1, 0], chosen: 2, evs: [0, 5, 3.8], loss: 1.2, path: [] }),
];
const result = { ok: true, players: 3, menu: 1, exploit_pct: 0.3, decisions, cut: { street: 1, who: 'tree', why: 'x' } };
const doc = { hands: [raiser, caller], pre: { 9301: { decisions: [], cut: null }, 9302: { decisions: [], cut: null } }, skips: {}, jobs: { 9301: job, 9302: other } };
{
  const [row, wait] = rowsOf(doc, { 9301: result });
  assert.equal(row.any, true);
  near(row.lost, 1.2);
  assert.equal(row.worst.text, 'Raise to 9 (45%)'.replace('45', Math.round(6 / 13.5 * 100)));
  assert.equal(wait.tag, 'flop not solved yet');
  assert.equal(summaryOf(doc, [row, wait]).waiting, 1);
}
// too big for this computer: checked before the flop, and nothing to wait for
{
  const left = { ok: false, left: 'three', error: 'This three-player flop is about 3 times too much.' };
  const rows = rowsOf(doc, { 9301: result, 9302: left });
  assert.equal(rows[1].tag, 'preflop only');
  assert.match(rows[1].why, /about 3 times too much\. The play before the flop was checked/);
  assert.equal(rows[1].big3, true);
  assert.equal(summaryOf(doc, rows).waiting, 0);
}
// what ended the check: whose play it was
{
  const pre = { decisions: [], cut: null };
  const cut = c => handScore(raiser, pre, { ...result, cut: c }, null);
  assert.match(cut({ street: 0, who: 'other', pos: 'BTN', action: 'Bet 3.00 (40%)', freq: 0.02 }).why, /^BTN's bet 3\.00/);
  const own = cut({ street: 0, who: 'you', action: 'Call 3.00', freq: 0.01 });
  assert.equal(own.tag, 'checked to the flop');
  assert.match(own.why, /^Your call 3\.00 is a play the solve hardly makes/);
  // a two-player result of any age still reads as it did
  assert.match(cut({ street: 0, who: 'other', action: 'Bet 3', freq: 0.02 }).why, /^The other player's bet 3/);
}

// ----- nothing offers to work out what a three-player check does not have -----
for (const d of decisions) {
  assert.equal(lacksWhy(d) || lacksOdds(d) || oldRules(d) || lacksWho(d), false);
  assert.deepEqual(decisionWhys(d, raiser.cards), []);
  assert.match(whyNote(d, true), /only there for flops two players took/);
}

// ----- the solve and its limits in words -----
assert.deepEqual(threeSpot(job, result).sizes, job.leaner[0]);
assert.deepEqual(threeSpot(job, null).sizes, job.spot.sizes);
assert.match(threeNote(job, result), /bets of 40% on the flop, 75% on the turn, 39% on the river, raises only on the flop\. With three players there is more than one equilibrium/);
assert.match(threeNote(other, { ok: true, menu: 2 }), /no raises/);
assert.match(threeNote(other, { ok: true, menu: 0 }), /every bet can be raised once\./);
assert.equal(threeNote({ spot: { range_oop: 'AA' } }, result), '');
assert.equal(threeNote(job, { ok: false }), '');

// ----- ODDS with all three in: both others, and no MDF -----
{
  const k = timeline(caller).findIndex(e => e.street === 0);
  const m = moneyAt(caller, k);
  assert.equal(m.players, 3);
  const d = dec({ street: 0, players: 3, board: ['Jc', '8c', '4c'], pot: 11.5, actions: [FCR[0], { kind: 'call', label: 'Call 4.00', amount: 4 }], freqs: [0.5, 0.5], chosen: 1, evs: [0, 0.5], eq: 0.3, path: [] });
  const o = oddsOf(caller, k, d);
  assert.deepEqual(o.rows.map(r => r.key), ['odds', 'eq', 'eqr', 'net']);
  assert.match(o.rows[1].text, /against both other players’ hands/);
  // a bluff has to make both fold
  const b = dec({ street: 0, players: 3, board: ['Jc', '9c', '4c'], pot: 7.5, actions: CB, freqs: [0.5, 0.5], mine: [0, 1], chosen: 1, evs: [1, 1.2], eq: 0.2, folds: [null, 0.4], path: [] });
  const bets = { ...caller, flop: [{ p: 4, a: 'check' }, { p: 5, a: 'check' }, { p: 3, a: 'bet', to: 3 }], board: ['Jc', '9c', '4c'], turn: [], river: [] };
  const oo = oddsOf(bets, timeline(bets).findIndex(e => e.street === 0), b);
  assert.equal(oo.head, 'how often a bluff has to make both others fold');
  assert.match(oo.rows[0].text, /others both fold 40%/);
  // the check ended at the bet faced: the equity is against both ranges
  const e = { ...timeline(caller)[k], cut: { street: 0, who: 'other', players: 3, eq: 0.31 } };
  const bare = bareOdds(caller, k, e);
  assert.deepEqual(bare.rows.map(r => r.key), ['odds', 'eq']);
  assert.match(bare.rows[1].text, /the two others have/);
  assert.equal(lacksCutEq(caller, k, e), false);
  // a cut kept with three in says nothing of a decision with two
  assert.deepEqual(bareOdds(caller, k + 1, { ...timeline(caller)[k + 1], cut: { street: 1, who: 'other', players: 3, eq: 0.3 } }).rows.map(r => r.key), ['odds', 'mdf']);
}
// down to two after a fold: MDF is back, and it is the one still in
{
  const k = timeline(raiser).findIndex(e => e.a === 'raise');
  assert.equal(moneyAt(raiser, k).players, 2);
  const o = oddsOf(raiser, k, { ...decisions[1] });
  assert.ok(o.rows.some(r => r.key === 'mdf'));
  assert.match(o.head, /^BTN bets 3 into 7\.5/);
}

// ----- the panel draws it: a verdict, the mix, ODDS, no WHY block -----
{
  const entries = timeline(raiser), k = entries.findIndex(e => e.a === 'raise');
  const e = { ...entries[k], d: decisions[1] };
  assert.equal(sizedDecision(e.d, e).actions[2].label, 'Raise 9.00 (44%)');
  const f = replayFrames(raiser).find(x => x.mine === k);
  const p = handPanel({ level: () => 99, fold: {} }).decision(raiser, f, e, { what: 'x' });
  assert.equal(p.under, '');
  assert.match(p.say, /MISTAKE · LOST 1\.2 bb/);
  assert.match(p.say, /only there for flops two players took/);
  assert.doesNotMatch(p.say, /Press (WHY|ODDS)/);
}
console.log('hand three: ok');
