// My Hands, a flop three players took: the job for the server's worker
// (web/js/hand_check.js), how it is packed with the session and what its row
// says (web/js/my_hands.js), and ODDS and WHY at its decisions.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { readHistory } from '../web/js/hand_history.js';
import { flopJob, flopSeats, isThreeJob, jobNow, threeOnFlop, threeSpot, threeNote, handScore, browseMenus, withSideGame, THREE_MENUS, THREE_LEVEL, ADDED_WEIGHT } from '../web/js/hand_check.js';
import { timeline, sizedDecision } from '../web/js/hand_words.js';
import { oddsOf, bareOdds, moneyAt, lacksOdds, lacksCutEq } from '../web/js/hand_odds.js';
import { lacksWhy, oldRules, whyNote, leftOutNote, decisionWhys } from '../web/js/hand_why.js';
import { lacksWho } from '../web/js/hand_who.js';
import { handPanel, whyLevel, THREE_WHY_LEVEL } from '../web/js/hand_panel.js';
import { GROUPS } from '../web/js/why.js';
import { waysHtml } from '../web/js/why_three.js';
import { graded } from '../web/js/practice_deck.js';
import { replayFrames } from '../web/js/hand_replay.js';
import { rowsOf, summaryOf, toSolve, unpackJob } from '../web/js/my_hands.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';

const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) < eps, `${a} vs ${b}`);
const { hands } = readHistory(readFileSync(new URL('./fixtures/hands_three.txt', import.meta.url), 'utf8'));
const [raiser, caller] = hands;
const exp = { positions: ['SB', 'BB', 'BTN'], ranges: ['99', 'KQs', 'AA'], pot_bb: 7.5, stacks_bb: [97.5, 97.5, 97.5], rake_pct: 5, rake_cap: 3 };
const held = [0, 0, 0, 0.4, 0.4, 0.4];
assert.ok(NEEDS_SERVER_LEVEL >= THREE_WHY_LEVEL && THREE_WHY_LEVEL > THREE_LEVEL);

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
// most of what can be won or lost: on the river BB has 32.5 left and BTN 28.5
{
  const bets = (to, more = {}) => ({ ...raiser, river: raiser.river.map(s => (s.a === 'bet' ? { ...s, to, ...more } : s)) });
  const rule = (...x) => flopJob(bets(...x), exp, { held, three: true }).spot.allin_threshold;
  assert.equal(rule(19), 67);
  assert.equal(rule(20), 100);     // 62% of what BB has, and 70% of what BTN has
  assert.equal(rule(28), 100);
  // all BTN has or more is all-in in the tree with the rule and without
  assert.deepEqual([rule(28.5), rule(30), rule(32.5, { allin: true })], [67, 67, 67]);
  // SB has more than both, and has folded
  const deep = { ...bets(20), seats: raiser.seats.map((s, i) => (i === 4 ? { ...s, stack: 100 } : s)) };
  assert.equal(flopJob(deep, exp, { held, three: true }).spot.allin_threshold, 100);

  // a job kept with the session from before that: the rule as it is now, the rest as it was
  const now = flopJob(bets(20), exp, { held, three: true }), kept = { ...now, spot: { ...now.spot, allin_threshold: 67 } };
  assert.deepEqual(jobNow(kept, bets(20)), now);
  assert.equal(kept.spot.allin_threshold, 67);
  const doc = { hands: [bets(20)], pre: { 9301: { decisions: [], cut: null } }, skips: {}, jobs: { 9301: kept } };
  assert.equal(rowsOf(doc, {})[0].job.spot.allin_threshold, 100);
  // (nothing to change it by, or another kind of job)
  const two = { id: '1', spot: { range_oop: 'AA', allin_threshold: 67 } };
  for (const x of [[kept, undefined], [two, bets(20)], [null, bets(20)]]) assert.equal(jobNow(...x), x[0]);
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
// a side game: the three on the flop, in the order they act. ODDS gets it by the hand's seats
{
  const gains = [[2, -1, -0.5], [-1, 3, -0.5], [-1, -2, 1.5]];
  const withIt = flopJob(raiser, { ...exp, side_gains: gains }, { held, three: true });
  assert.deepEqual(withIt, { ...job, spot: { ...job.spot, side_gains: gains } });
  const played = withSideGame(raiser, withIt), at = flopSeats(raiser);
  assert.deepEqual(at.map(i => raiser.seats[i].pos), ['SB', 'BB', 'BTN']);
  at.forEach((w, i) => at.forEach((p, j) => assert.equal(played.sideGains[w][p], gains[i][j])));
  // BTN bet and SB folded: against BTN alone the big blind has 3 − (−2) on top of the pot; before that, with both in, 3 − (−1 − 2) ÷ 2
  const [flop, turn] = timeline(played).flatMap((e, k) => (e.street === 'pre' ? [] : [moneyAt(played, k)]));
  assert.deepEqual([flop.players, flop.side, turn.players, turn.side], [3, 4.5, 2, 5]);
  assert.equal(rowsOf({ hands: [raiser], pre: { 9301: { decisions: [], cut: null } }, skips: {}, jobs: { 9301: withIt } }, {})[0].hand.sideGains[at[1]][at[1]], 3);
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
// solved with the others ('on'), left to the button under each hand ('off'), or by nobody (an older program)
{
  const saw3 = { decisions: [], cut: null, end: { kind: 'flop', three: true, held } };
  const all = (jobs, results = {}, skips = {}) => (running, three) => rowsOf({ ...doc, pre: { 9301: saw3, 9302: saw3 }, jobs, skips }, results, running, three);
  const row = (of, running, three) => { const [r] = of(running, three); return [r.tag, r.waits, r.of3]; };
  const kept = all(doc.jobs), waiting = (of, three) => summaryOf(doc, of(false, three)).waiting;
  assert.deepEqual(row(kept, false, 'on'), ['flop not solved yet', true, true]);
  assert.match(kept(false, 'on')[0].why, /^The check stopped before .* CHECK THIS FLOP solves it alone\.$/);
  assert.deepEqual(row(kept, true, 'on'), ['flop being solved', true, true]);
  assert.deepEqual(row(kept, false, 'off'), ['preflop only', false, true]);
  assert.match(kept(false, 'off')[0].why, /CHECK THIS FLOP under the hand/);
  assert.deepEqual([waiting(kept, 'on'), waiting(kept, 'off')], [2, 0]);
  // a check that leaves them out does not say it solves them, and does not count them as checked in full
  assert.deepEqual(row(kept, true, 'off'), ['preflop only', false, true]);
  assert.deepEqual(kept(false, 'off').map(r => r.score.tag), ['preflop only', 'preflop only']);
  // the flops being solved are known: those rows say so, whatever the choice is by now, and no others
  const ids = (...list) => new Set(list);
  assert.deepEqual(kept(ids('9301'), 'off').map(r => r.tag), ['flop being solved', 'preflop only']);
  assert.deepEqual(kept(ids('9301'), 'on').map(r => r.tag), ['flop being solved', 'flop not solved yet']);
  assert.deepEqual(kept(ids('9301', '9302'), 'off').map(r => r.tag), ['flop being solved', 'flop being solved']);
  assert.deepEqual(kept(ids(), 'on').map(r => r.tag), ['flop not solved yet', 'flop not solved yet']);
  // and it counts as still to solve until it is, not as checked in full
  assert.equal(summaryOf(doc, kept(ids('9301'), 'off')).waiting, 1);
  assert.deepEqual(all(doc.jobs, { 9301: result })(ids('9301'), 'off').map(r => r.waits), [false, false], 'solved already: the list fills in');

  // a session checked before such flops were solved has no job for them
  const before = all({}, {}, { 9301: '3 players saw the flop', 9302: '3 players saw the flop' });
  assert.deepEqual(row(before, false, 'on'), ['flop not solved yet', true, true]);
  assert.match(before(false, 'on')[0].why, /before GTOpen solved such flops/);
  assert.deepEqual(row(before, false, 'off'), ['preflop only', false, true]);
  assert.match(before(false, 'off')[0].why, /CHECK THIS FLOP under the hand/);
  assert.deepEqual(before(ids('9302'), 'off').map(r => r.tag), ['preflop only', 'flop being solved']);
  assert.deepEqual(row(before, false, null), ['preflop only', false, true]);
  assert.doesNotMatch(before(false, null)[0].why, /CHECK TH/, 'an older program offers nothing it cannot do');
  assert.equal(waiting(before, null), 0);

  // solved: graded whatever the choice is. Too big, or no room on the card: said, and never waited for in vain
  for (const three of ['on', 'off', null]) assert.deepEqual(row(all(doc.jobs, { 9301: result }), false, three), ['checked to the turn', false, true]);
  const none = all(doc.jobs, { 9301: { ok: false, left: 'three', error: 'Too much.' }, 9302: { ok: false, left: 'gpu', error: 'No room.' } });
  for (const three of ['on', 'off']) assert.deepEqual(none(false, three).map(r => r.waits), [false, three === 'on']);
  assert.match(none(false, 'on')[1].why, /CHECK THE REST tries it again/);
  assert.match(none(false, 'off')[1].why, /CHECK THIS FLOP tries it again/);

  // what a check sends: CHECK THE REST, and the button for those that were too big. The choice holds for both
  const sent = (mode, three, results, more = {}) => toSolve(doc.jobs, results, { mode, three, ...more }).map(j => j.id);
  const big = { ok: false, left: 'three' }, full = { ok: false, left: 'gpu' };
  assert.deepEqual([sent('rest', 'on', {}), sent('rest', 'off', {}), sent('rest', 'on', { 9301: result })], [['9301', '9302'], [], ['9302']]);
  assert.deepEqual([sent('rest', 'on', { 9301: big }), sent('big3', 'on', { 9301: big }), sent('big3', 'off', { 9301: big })], [['9302'], ['9301', '9302'], ['9301']]);
  assert.deepEqual([sent('rest', 'on', { 9301: full, 9302: result }), sent('big3', 'on', { 9301: full, 9302: big })], [['9301'], ['9302']]);
  assert.deepEqual(sent('new', 'on', {}, { only: ids('9302') }), ['9302']);
  assert.deepEqual(toSolve({ 1: { id: '1', spot: { range_oop: 'AA' } }, ...doc.jobs }, {}, { mode: 'rest', three: 'off' }).map(j => j.id), ['1']);

  // which hands have such a flop
  assert.equal(threeOnFlop(raiser, saw3), true);
  assert.equal(threeOnFlop(raiser, null), false);
  assert.equal(threeOnFlop(raiser, { ...saw3, cut: { street: 'pre' } }), false);
  assert.equal(threeOnFlop(raiser, { ...saw3, end: { two: true } }), false);
  assert.equal(threeOnFlop({ ...raiser, board: [] }, saw3), false);
  assert.equal(threeOnFlop({ ...raiser, seats: raiser.seats.map((s, i) => (i === 4 ? { ...s, stack: 2.5 } : s)) }, saw3), false, 'one of the three all-in before it');
  assert.equal(threeOnFlop({ ...raiser, flop: raiser.flop.slice(0, 1), turn: [], river: [] }, saw3), false, 'nothing for the user to decide');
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

// ----- checked before WHY was kept with three players: the WHY button -----
for (const d of decisions) {
  assert.equal(lacksWhy(d), true);
  assert.equal(whyLevel(d), THREE_WHY_LEVEL);
  assert.equal(lacksOdds(d) || oldRules(d) || lacksWho(d), false);
  assert.deepEqual(decisionWhys(d, raiser.cards), []);
  assert.match(whyNote(d, true), /Press WHY under the hand to work it out/);
  assert.equal(whyNote(d, false), '', 'nothing is offered that the running server cannot do');
  assert.equal(leftOutNote(d), '');
}

// ----- WHY as the check keeps it: what the two others do, for the user's cards -----
// the seats of the hand by the solve's own order: SB, BB (the user), BTN
const nameOf = p => job.spot.seats[p];
const G = key => GROUPS.findIndex(g => g[0] === key);
const goes = (often, ev, base_ev, over = {}) =>
  ({ often, ev, base_ev, gain: often * (ev - base_ev), raised: 0, ahead: 0, ties: 0, folds_better: 0, kinds: [], ...over });
// (`reach` 0: the solve would not be here with these cards)
const split = (base, target, groups, parts) =>
  ({ base, target, groups, hands: [{ combo: 'KsQs', c1: 47, c2: 43, reach: 0, freq: 0.5, base_freq: 0.5, gain: parts.reduce((s, g) => s + g.gain, 0), groups: parts }] });
const FOUR = [{ folds: [0, 2], stays: [] }, { folds: [0], stays: [2] }, { folds: [2], stays: [0] }, { folds: [], stays: [0, 2] }];
const bets = split(0, 1, FOUR, [
  goes(0.5, 7, 5, { folds_better: 0.1, kinds: [[0, G('underpair'), 1], [2, G('ace_high'), 1]] }),
  goes(0.3, 4, 3, { ahead: 0.7, raised: 0.1, kinds: [[0, G('underpair'), 1], [2, G('top_pair'), 1]] }),
  goes(0.15, 3, 4, { ahead: 0.6, kinds: [[0, G('fd'), 1], [2, G('ace_high'), 1]] }),
  goes(0.05, 1, 2, { ahead: 0.4, kinds: [[0, G('fd'), 1], [2, G('top_pair'), 1]] }),
]);
const LEFT = [{ folds: [2], stays: [] }, { folds: [], stays: [2] }];
const raises = split(1, 2, LEFT, [goes(0.4, 10, 6), goes(0.6, 0, 6, { ahead: 0.3, kinds: [[2, G('set'), 1]] })]);
const overFold = split(0, 2, LEFT, [goes(0.4, 10, 0), goes(0.6, 0, 0, { ahead: 0.3 })]);
const checked = dec({ ...decisions[0], evs: [4, 5.1], loss: 1.1, why: null, whys: [bets] });
const raised = dec({ ...decisions[1], evs: [0, 6, 4], loss: 2, why: null, whys: [overFold, raises] });
for (const d of [checked, raised]) assert.equal(lacksWhy(d) || lacksWho(d) || oldRules(d) || !!whyNote(d) || !!leftOutNote(d), false);
{
  // the check was a mistake: the bet that beats it, by what SB and BTN do
  const [w, ...more] = decisionWhys(checked, raiser.cards, nameOf);
  assert.equal(more.length, 0);
  assert.equal(w.head, 'Bet 3.00 (40%) is best, compared with your check');
  assert.equal(w.foot, 'Betting is better.');
  assert.equal(w.mine, false);
  assert.deepEqual(w.story.ways.map(x => x.label), ['Both fold', 'Heads-up with BTN', 'Heads-up with SB', 'Three-way']);
  near(w.story.net, 1.1);
  near(w.story.ev - w.story.base_ev, checked.evs[1] - checked.evs[0]);
}
{
  // two left: whether BTN folds or stays. The best action first, the fold after it
  const ws = decisionWhys(raised, raiser.cards, nameOf);
  assert.deepEqual(ws.map(w => w.head), ['Call 3.00 is best: your raise compared with a call', 'your raise compared with a fold']);
  assert.deepEqual(ws.map(w => w.foot), ['Calling is better.', 'Raising is better.']);
  assert.deepEqual(ws[0].story.ways.map(x => x.label), ['BTN folds', 'BTN stays']);
  assert.deepEqual(ws.map(w => +w.story.net.toFixed(6)), [-2, 4]);
}
{
  // a call nobody acts behind, made and not made: one way, and the words say so
  const call = split(0, 1, [{ folds: [], stays: [2] }], [goes(1, -1.5, 0, { ahead: 0.2, kinds: [[2, G('set'), 1]] })]);
  const river = chosen => dec({ street: 2, players: 2, actions: FCR.slice(0, 2), freqs: [0.6, 0.4], chosen, evs: [0, -1.5], loss: chosen ? 1.5 : 0, why: null, whys: [call] });
  const [made] = decisionWhys(river(1), raiser.cards, nameOf), [not] = decisionWhys(river(0), raiser.cards, nameOf);
  assert.equal(made.head, 'Fold is best: your call compared with a fold');
  assert.equal(not.head, 'Call compared with your fold');
  for (const w of [made, not]) {
    assert.deepEqual(w.story.ways.map(x => x.label), ['Heads-up with BTN']);
    assert.equal(w.foot, 'Folding is better. Nobody is left to act behind you, so a call always goes this way.');
    // (one way: adding it up would only say the line again)
    assert.doesNotMatch(waysHtml(w.story, nameOf, w.verbs), /Together/);
  }
}
{
  // what the solve hardly does was never solved: said, and only by name
  const rare = (freqs, chosen, over = {}) => leftOutNote({ ...raised, whys: [], freqs, chosen, ...over });
  assert.equal(rare([0.5, 0.48, 0.02], 1), 'WHY leaves out Raise 9.00: the solve hardly ever makes this play here, so nobody was trained on what comes after it.');
  assert.match(rare([0.96, 0.03, 0.01], 0), /^WHY leaves out Call 3\.00 and Raise 9\.00: the solve hardly ever makes these plays here, .* after them\.$/);
  assert.equal(rare([0.02, 0.5, 0.48], 1), '', 'nothing is played behind a fold, so it needs no solve');
  assert.equal(rare([0.5, 0.48, 0.02], 2), '', 'the play of the user was solved on');
  assert.equal(rare([0.5, 0.48, 0.02], 2, { off: true }), '');
  assert.equal(rare([0.5, 0.48, 0.02], 1, { unpriced: true }), '', 'a spot too big for any WHY');
}
{
  // the hand dealt again in practice, and answered another way: the raise it
  // was played with, which the solve hardly makes, is compared all the same
  const again = graded({ ...raised, freqs: [0.3, 0.68, 0.02] }, 1);
  assert.deepEqual(decisionWhys(again, raiser.cards, nameOf).map(w => w.head), ['Raise 9.00 compared with your call']);
  assert.equal(leftOutNote(again), '');
  // (and a hand checked before WHY was kept says so whatever the answer)
  for (const i of [0, 1, 2]) assert.equal(lacksWhy(graded(decisions[1], i)), true);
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
  assert.match(o.rows[1].text, /against SB and BB at once/);
  // the call brings back 0.5 + 4 of the 15.5 the pot is then, of the 30% that is its equity
  assert.equal(o.rows[2].text, '30% equity × 97% = 29% of the pot is what the call gets you');
  assert.match(o.rows[2].tip, /against both other players at once/);
  // a bluff has to make both fold
  const b = dec({ street: 0, players: 3, board: ['Jc', '9c', '4c'], pot: 7.5, actions: CB, freqs: [0.5, 0.5], mine: [0, 1], chosen: 1, evs: [1, 1.2], eq: 0.2, folds: [null, 0.4], path: [] });
  const bets = { ...caller, flop: [{ p: 4, a: 'check' }, { p: 5, a: 'check' }, { p: 3, a: 'bet', to: 3 }], board: ['Jc', '9c', '4c'], turn: [], river: [] };
  const oo = oddsOf(bets, timeline(bets).findIndex(e => e.street === 0), b);
  assert.equal(oo.head, 'how often a bluff has to get a fold from both SB and BB');
  assert.match(oo.rows[0].text, /SB and BB both fold 40%/);
  // the check ended at the bet faced: the equity is against both ranges
  const e = { ...timeline(caller)[k], cut: { street: 0, who: 'other', players: 3, eq: 0.31 } };
  const bare = bareOdds(caller, k, e);
  assert.deepEqual(bare.rows.map(r => r.key), ['odds', 'eq']);
  assert.match(bare.rows[1].text, /the two others have/);
  assert.equal(lacksCutEq(caller, k, e), false);
  // SB can still call or raise behind BTN's call, and has folded on the turn
  assert.deepEqual([k, k + 1].map(i => moneyAt(caller, i).behind), [true, false]);
  // a cut kept with three in says nothing of a decision with two
  assert.deepEqual(bareOdds(caller, k + 1, { ...timeline(caller)[k + 1], cut: { street: 1, who: 'other', players: 3, eq: 0.3 } }).rows.map(r => r.key), ['odds', 'mdf']);
}
// on the river nothing is left once the last of the three has called: all of the equity, less rake
{
  const quiet = { ...caller, flop: [{ p: 4, a: 'check' }, { p: 5, a: 'check' }, { p: 3, a: 'check' }], turn: [{ p: 4, a: 'check' }, { p: 5, a: 'check' }, { p: 3, a: 'check' }], board: [...caller.board, '9h'] };
  const river = after => ({ ...quiet, river: [{ p: 4, a: 'bet', to: 5 }, ...after] });
  const last = river([{ p: 5, a: 'call', to: 5 }, { p: 3, a: 'call', to: 5 }]), k = timeline(last).length - 1, m = moneyAt(last, k);
  assert.deepEqual([m.street, m.players, m.against, m.behind], [2, 3, 2, false]);
  const d = eq => dec({ street: 2, players: 3, board: last.board, pot: m.pot, actions: [FCR[0], { kind: 'call', label: 'Call 5.00', amount: 5 }], freqs: [0.5, 0.5], chosen: 1, evs: [0, eq * (m.pot + 5) * 0.95 - 5], eq, path: [] });
  const eqr = o => o.rows.find(r => r.key === 'eqr');
  assert.match(eqr(oddsOf(last, k, d(0.4), { rake_pct: 5 })).text, /^40% equity × 95% after rake = 38% of the pot/);
  assert.match(eqr(oddsOf(last, k, d(0.4), { rake_pct: 5 })).tip, /No betting is left after this call/);
  // (one behind who can still raise: the betting is not over, and the row does not say it is)
  const first = { ...last, hero: 5, cards: ['Ah', '8h'] }, at = timeline(first).findIndex(e => e.street === 2);
  assert.equal(moneyAt(first, at).behind, true);
  assert.doesNotMatch(eqr(oddsOf(first, at, d(0.4), { rake_pct: 5 })).text, /after rake/);
  assert.match(eqr(oddsOf(first, at, d(0.4), { rake_pct: 5 })).tip, /can still fold or call behind you/);
  // SB all-in for 2 of the 5: what is over it is played against BB alone, so EQR need not be 100%
  const withSb = (stack, line) => ({ ...quiet, seats: quiet.seats.map((s, i) => (i === 4 ? { ...s, stack } : s)), river: line });
  const less = withSb(4.5, [{ p: 4, a: 'bet', to: 2 }, { p: 5, a: 'raise', to: 5 }, { p: 3, a: 'call', to: 5 }]);
  const all = withSb(7.5, [{ p: 4, a: 'bet', to: 5 }, { p: 5, a: 'call', to: 5 }, { p: 3, a: 'call', to: 5 }]);
  const of = hand => { const k = timeline(hand).length - 1, m = moneyAt(hand, k); return [m.short, m.stuck, m.behind, eqr(oddsOf(hand, k, d(0.4), { rake_pct: 5 })).tip]; };
  assert.deepEqual(of(less).slice(0, 3), [true, true, false]);
  assert.match(of(less)[3], /One of them is all-in for less, so a part of the pot is between you and the other one alone/);
  assert.doesNotMatch(of(less)[3], /because of rake/);
  // (all-in for as much as the others: one pot, and nothing is left to come)
  assert.deepEqual(of(all).slice(0, 3), [false, true, false]);
  assert.match(of(all)[3], /No betting is left after this call/);
}
// down to two after a fold: MDF is back for a bet made against one, and it is the one still in
{
  const k = timeline(raiser).findIndex(e => e.a === 'raise');
  assert.equal(moneyAt(raiser, k).players, 2);
  const o = oddsOf(raiser, k, { ...decisions[1] });
  assert.equal(o.rows.some(r => r.key === 'mdf'), moneyAt(raiser, k).against === 1);
  assert.match(o.head, /^BTN bets 3 into 7\.5/);
  // BTN bet into both of them, so SB's fold leaves no MDF for the big blind, solved or not
  assert.deepEqual([moneyAt(raiser, k).against, o.rows.some(r => r.key === 'mdf')], [2, false]);
  assert.deepEqual(bareOdds(raiser, k, { ...timeline(raiser)[k], d: null }).rows.map(r => r.key), ['odds']);
}

// ----- the panel draws it: a verdict, the mix, ODDS, a WHY block each -----
{
  const entries = timeline(raiser), k = entries.findIndex(e => e.a === 'raise');
  const f = replayFrames(raiser).find(x => x.mine === k);
  const draw = (d, level = 99, fold = {}) => handPanel({ level: () => level, fold }).decision(raiser, f, { ...entries[k], d }, { what: 'x' });
  assert.equal(sizedDecision(raised, entries[k]).actions[2].label, 'Raise 9.00 (44%)');
  const p = draw(raised);
  assert.match(p.say, /MISTAKE · LOST 2\.0 bb/);
  assert.doesNotMatch(p.say, /WHY/);
  assert.equal(p.under.match(/class="ways"/g).length, 2);
  const text = p.under.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ');
  // what BTN does after the raise, what the raise and the call make then
  assert.match(text, /Call 3\.00 is best: your raise compared with a call after the raise happens raise makes call makes adds BTN folds 40% 10\.00 6\.00 \+1\.60/);
  assert.match(text, /BTN stays 60% 0\.00 6\.00 −3\.60 Ahead 30% of the time\. BTN has sets\. Together 4\.00 6\.00 −2\.00 Calling is better\./);
  assert.doesNotMatch(text, /value|bluff/i);
  // folded to its band: the one number
  assert.match(draw(raised, 99, { why: true }).under.replace(/<[^>]*>/g, ' '), /raise − call\s+−2\.00/);
  // checked before WHY was kept: no block, and the button only where it works
  assert.equal(draw(decisions[1]).under, '');
  assert.match(draw(decisions[1]).say, /Press WHY under the hand to work it out/);
  assert.doesNotMatch(draw(decisions[1], THREE_WHY_LEVEL - 1).say, /WHY/);
}
console.log('hand three: ok');
