// The words and numbers of the Preflop Lab's lock box and list of locks (web/js/preflop_lock.js).
import assert from 'node:assert/strict';
import { pathOf, lockAt, lockSpot, lockDoes, lockHow, lockMiss, playOf, wasText, staleText, staleTag } from '../web/js/preflop_lock.js';
import { formatPreflopView } from '../web/js/preflop_actions.js';

// 3-handed 40 bb as the server sends it: BTN opens, SB folds, BB is locked to fold 70%
const step = (actor_pos, chosen, ...actions) => ({ kind: 'action', actor_pos, chosen,
  actions: actions.map(([label, kind, to, freq, was]) => ({ label, kind, to, freq, was })) });
const btn = chosen => step('BTN', chosen, ['Fold', 'fold', 0, 0.63, 0.63], ['Raise 2.5', 'raise', 2.5, 0.37, 0.37]);
const sb = chosen => step('SB', chosen, ['Fold', 'fold', 0, 0.82, 0.82], ['Call 2.5', 'call', 2.5, 0.01, 0.01], ['3-bet 7.5', 'raise', 7.5, 0.17, 0.17]);
const bb = chosen => step('BB', chosen, ['Fold', 'fold', 0, 0.7, 0.51], ['Call 2.5', 'call', 2.5, 0.2, 0.32],
  ['3-bet 7.5', 'raise', 7.5, 0.07, 0.14], ['All-in 40', 'jam', 40, 0.03, 0.03]);
const facingOpen = [btn(1), sb(0), bb(null)];
const lock = { path: [1, 0], seat: 2, kind: 'range', asked: [0.7, 0.2, 0.07, 0.03], history: facingOpen };
const show = (history, more = {}) => formatPreflopView({ kind: 'action', positions: ['BTN', 'SB', 'BB'], history,
  locks: [lock], locks_moved: true, ...more }, { posts: [0, 0.5, 1] });
const view = show(facingOpen);
const [made] = view.locks;

// the line to a lock is written in the words of the strip, whatever spot is on screen
assert.deepEqual(made.history.at(-1).actions.map(a => a.label), ['Fold', 'Call 1.5 bb', '3-bet 7.5 bb', 'All-in 40 bb']);
assert.deepEqual(show([btn(null)]).locks, view.locks);
assert.equal(show(facingOpen, { locks: undefined }).locks, undefined, 'an older server sends none, and the page makes none up');

assert.deepEqual(pathOf(view), [1, 0]);
assert.deepEqual(pathOf(show([btn(null)])), []);
assert.equal(lockAt(view.locks, [1, 0]), made);
assert.equal(lockAt(view.locks, [1]), undefined);
assert.equal(lockAt(undefined, []), undefined);

// where a lock sits: folds are left out
const at = history => ({ ...lock, history });
assert.equal(lockSpot(made), 'after BTN Raise 2.5 bb');
assert.equal(lockSpot(made, pos => `${pos} (str)`), 'after BTN (str) Raise 2.5 bb');
assert.equal(lockSpot(at([btn(null)])), 'first to act');
assert.equal(lockSpot(at([btn(0), sb(null)])), 'after folds');
assert.equal(lockSpot(at([btn(1), sb(1), bb(2), btn(1), sb(null)])), 'after … › SB Call 2.5 › BB 3-bet 7.5 › BTN Raise 2.5',
  'a long line keeps its last three steps');

// what it does and how it was made
const mix = '70% Fold, 20% Call 1.5 bb, 7% 3-bet 7.5 bb, 3% All-in 40 bb';
assert.equal(lockDoes(made), mix);
assert.equal(lockDoes({ ...made, kind: 'freeze' }), `as solved · ${mix}`);
assert.equal(lockDoes({ ...made, kind: 'hands', hands: ['AA'] }), `1 hand set · ${mix}`);
assert.equal(lockDoes({ ...made, kind: 'hands', hands: ['AA', 'AKs'] }), `2 hands set · ${mix}`);
assert.match(lockHow(made, 'BB'), /every hand's mix was scaled/);
assert.match(lockHow({ ...made, kind: 'fit' }, 'BB'), /lose the least by switching were moved to get to your numbers\.$/);
assert.match(lockHow({ ...made, kind: 'fit', guessed: [3] }, 'BB'), /hardly ever takes All-in 40 bb here, so which hands do it now is a guess\./);
assert.match(lockHow({ kind: 'freeze' }, 'BB'), /the way it was solved/);
assert.equal(lockHow({ kind: 'hands', hands: ['AA', 'AKs'] }, 'BB'), 'You set AA, AKs. BB\'s other hands play as they did then.');
assert.equal(lockHow({ kind: 'policy' }, 'BB'), 'Locked hand by hand.', 'over the API, or in an older save');

// it says so when it does not come to what was typed: the seat got there with other hands
assert.equal(lockMiss(made), '');
assert.equal(lockMiss({ ...made, asked: [0.705, 0.2, 0.065, 0.03] }), '', 'under a point is what was typed');
assert.equal(lockMiss({ ...made, asked: [0.9, 0.1, 0, 0] }),
  `You asked for 90% Fold, 10% Call 1.5 bb. With the hands that get here now it comes to ${mix}.`);
assert.equal(lockMiss({ ...made, asked: undefined }), '');

// the numbers the box starts from for picked hands: by combos, and by how much of each hand gets here
const [AA, AKs, AKo] = [0, 1, 13]; // cells of the chart, row by row
const strategy = new Array(2 * 169).fill(0), reach = new Array(169).fill(0);
for (const [cell, action, gets] of [[AA, 0, 1], [AKs, 1, 0.5], [AKo, 1, 0]]) {
  strategy[action * 169 + 168 - cell] = 1;
  reach[168 - cell] = gets;
}
const spot = { actions: [{}, {}], strategy, reach };
assert.deepEqual(playOf(spot, [AA, AKs, AKo]), [6, 2]);
assert.deepEqual(playOf(spot, [AKo]), [0, 1], 'a hand that does not get here still has its play');

// "was 37%" beside a frequency: only where the locks moved it
assert.equal(wasText({ freq: 0.52, was: 0.37 }), '37%');
assert.equal(wasText({ freq: 0.01, was: 0.0004 }), '<0.1%');
assert.equal(wasText({ freq: 0.374, was: 0.37 }), '');
assert.equal(wasText({ freq: 0.3749, was: 0.365 }), '', 'the same number on screen');
assert.equal(wasText({ freq: 0.52 }), '', 'no lock, or an older server');

// the line over a chart that is older than the locks
const solve = { label: 'RE-SOLVE', running: false, drift: false };
assert.match(staleText(view, solve), /^The locked play shows here, but nobody has adjusted to it yet\. Press <b>RE-SOLVE<\/b>\.$/);
assert.match(staleText(show([btn(null)]), solve), /^This is how it was solved before your last lock change\. Press/);
assert.match(staleText(show([btn(null)], { locks: [] }), solve), /^Your locks are off, but this was solved with them\. Press/);
assert.match(staleText(view, { ...solve, drift: true }), /<b>RE-SOLVE<\/b> would build a new game without them\. Put the setup back/);
assert.equal(staleText(view, { ...solve, running: true }), '', 'the solve that runs is adjusting');
assert.equal(staleText(show(facingOpen, { locks_moved: false }), solve), '');
assert.equal(staleText(null, solve), '');
// one word above the chart, and that line is its tip
assert.deepEqual(staleTag(view, solve), { word: 'OLD SOLVE', tip: staleText(view, solve) });
assert.equal(staleTag(show(facingOpen, { locks_moved: false }), solve), null);
assert.equal(staleTag(show(facingOpen, { locks_moved: false }), { ...solve, running: true }), null, 'a solve that has nothing to do with the locks');
assert.equal(staleTag(null, { ...solve, running: true }), null);
const again = staleTag(view, { ...solve, running: true, drift: true });
assert.equal(again.word, 'RE-SOLVING');
assert.match(again.tip, /with your locks as they are now\. The chart changes as soon as/);

console.log('test_preflop_lock: ok');
