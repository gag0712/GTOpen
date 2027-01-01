// The EV view of the Preflop Lab's chart (web/js/preflop_ev.js): its numbers, words and colors, when
// there is one, and the values it keeps.
import assert from 'node:assert/strict';
import { EV_LEVEL, EV_WAIT, bestText, createEvStore, evColor, evLegend, evSigned, evState, evText, handEv, isRough } from '../web/js/preflop_ev.js';
import { contrast, parseColor } from '../web/js/cell_text.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';

assert.ok(NEEDS_SERVER_LEVEL >= EV_LEVEL, 'the header asks for a restart when the server has no EV for the chart');

// numbers: a cell is narrow, a tip has room
assert.deepEqual([0, 0.004, -0.004, 0.005, 0.421, -0.35, 5.934, 9.996, 12.34, -12.34, 99.96, 187.2].map(evText),
  ['0', '0', '0', '0.01', '0.42', '-0.35', '5.93', '10.0', '12.3', '-12.3', '100', '187']);
assert.deepEqual([0, -0.004, 0.42, -0.35, 12.34, 187.2].map(evSigned), ['0', '0', '+0.42', '-0.35', '+12.34', '+187.20']);
for (let ev = -400; ev < 400; ev += 0.37) assert.ok(evText(ev).length <= 5, `${evText(ev)} fits a cell on a phone`);

// SB: a hand's value is measured from the fold, which loses the small blind
const actions = [{ label: 'Fold', kind: 'fold', freq: 0.5 }, { label: 'Call 0.5 bb', kind: 'call', freq: 0.2 },
  { label: 'Raise 3 bb', kind: 'raise', freq: 0.2995 }, { label: 'All-in 100 bb', kind: 'jam', freq: 0.0005 }];
const all = f => actions.flatMap((_, a) => Array.from({ length: 169 }, (_, h) => f(a, h)));
const view = { kind: 'action', actions, strategy: all(a => [0, 0.25, 0.75, 0][a]) };
const values = { evs: all((a, h) => (h === 7 ? null : [-0.5, -0.15, -0.08, 0.4][a])), zero: Array.from({ length: 169 }, (_, h) => (h === 7 ? null : -0.5)) };
const hand = handEv(view, values, 168);
assert.deepEqual(hand.acts.map(evSigned), ['0', '+0.35', '+0.42', '+0.90']);
assert.ok(Math.abs(hand.ev - (0.25 * 0.35 + 0.75 * 0.42)) < 1e-9, 'the way the hand plays here');
assert.equal(handEv(view, values, 7), null, 'a hand the others leave no room for');

// how close the best two are; an action hardly ever taken has nothing solved behind it
const label = a => a.label;
assert.deepEqual(actions.map(isRough), [false, false, false, true]);
assert.equal(bestText(actions, hand.acts, label), 'Raise 3 bb is best, 0.07 better than Call 0.5 bb');
assert.equal(bestText(actions, [0, -0.2, -0.31, 0], label), 'Fold is best, 0.20 better than Call 0.5 bb');
assert.equal(bestText(actions, [0, 0.201, 0.199, 0], label), 'Call 0.5 bb and Raise 3 bb make the same');
assert.equal(bestText(actions, [0, 0.2049, 0.3052, 0], label), 'Raise 3 bb is best, 0.11 better than Call 0.5 bb', 'as 0.20 and 0.31 read');
assert.equal(bestText([{ ...actions[0], freq: 1 }, actions[3]], [0, 0.1], label), '', 'nothing to compare');

// colors: grey for nothing, then away from it; the name and the number read on every one of them
const hue = ev => Number(/hsl\((\d+)/.exec(evColor(ev, 6))[1]);
assert.equal(evColor(0.004, 6), evColor(0, 6));
assert.ok(hue(0.01) < hue(0.5) && hue(0.5) < hue(6) && hue(6) === hue(9), 'greener the more it makes');
assert.ok(hue(-0.01) > hue(-1) && hue(-1) > hue(-6) && hue(-0.01) < hue(0.01), 'redder the more it loses');
for (let ev = -6; ev <= 6; ev += 0.05) {
  const rgb = parseColor(evColor(ev, 6));
  assert.ok(Math.max(contrast(true, rgb), contrast(false, rgb)) >= 45, `text on ${evColor(ev, 6)}`);
}

// when there is an EV view, and what stands in for it
const at = (more = {}, v = view) => evState(v, { level: EV_LEVEL, charts: false, solving: false, unsolved: false, values: null, failed: false, ...more });
assert.equal(at({ level: EV_LEVEL - 1 }), 'none', 'an older server');
assert.equal(at({ charts: true }), 'none', 'the ready-made charts');
assert.equal(at({}, { kind: 'pot_share' }), 'none', 'a flop');
assert.equal(at({}, null), 'none');
assert.equal(at(), 'waiting');
assert.equal(at({ failed: true }), 'failed');
assert.equal(at({ values }), 'ready');
assert.equal(at({ values, unsolved: true }), 'unsolved');
assert.equal(at({ values, solving: true, unsolved: true }), 'solving');
for (const state of ['waiting', 'failed', 'unsolved', 'solving']) assert.ok(EV_WAIT[state], state);
assert.equal(EV_WAIT.ready, undefined);

// the legend says what 0 is
const words = (v, hands, more) => evLegend(v, hands, more).map(([, text]) => text).join(' ');
assert.match(words(view, [hand, null]), /from here on, in bb: 0 = folding now a little the most · bar height/);
assert.match(words({ actions: [{ kind: 'check' }, actions[2]] }, [hand]), /0 = giving the hand up/);
assert.match(words(view, [hand], { icm: { payouts: [1] } }), /in bb of prize money:/);
assert.match(words(view, [hand], { side: { kind: 'squid' } }), /in bb, the side game included:/);
assert.match(words(view, [hand, { acts: [], ev: -0.2 }]), /the most loses/);
assert.match(words(view, [hand], { atReads: true }), /against your reads, as if they were fully right/);

// the values of the last few decisions: asked for once, kept while the game stays as it is
let asked = [];
const store = createEvStore(path => new Promise((ok, no) => asked.push({ path: String(path), ok, no })), 2);
const first = store.get([]);
assert.equal(store.get([]), first);
assert.equal(asked.length, 1);
assert.equal(store.at([]), undefined, 'on its way');
asked[0].ok(values);
await first;
assert.equal(store.at([]), values);

const broken = store.get([1]);
asked[1].ok(null);
assert.equal(await broken, null, 'the server had something else to do');
store.get([1]);
assert.equal(asked.length, 3, 'so it is asked again');
const lost = store.get([2]);
asked[3].no(new Error('no reply'));
await assert.rejects(lost);
assert.equal(store.at([]), undefined, 'the oldest goes');

const late = store.get([1]);
store.clear();
asked[2].ok(values);
await late;
assert.equal(store.at([1]), undefined, 'an answer about the game before the change');

console.log('preflop EV ok');
