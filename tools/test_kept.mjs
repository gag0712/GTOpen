// Browse's kept solve (web/js/kept.js): what a hand of the CHANGES grid says,
// how often an action was taken before, and the line above the grid.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { KEPT_LEVEL, readKept, mix, mostChanged, changeText, cellChange, comesHere, keptLine, keptTip } from '../web/js/kept.js';
import { cardFromString, comboIndex } from '../web/js/cards.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';

assert.ok(NEEDS_SERVER_LEVEL >= KEPT_LEVEL, 'an older server is asked to restart');

// "+23", "−8", and nothing where two solves of one spot differ as much
assert.equal(changeText(0.234), '+23');
assert.equal(changeText(-0.08), '\u22128');
assert.equal(changeText(1), '+100');
for (const by of [0, 0.019, -0.0199]) assert.equal(changeText(by), '');
assert.equal(changeText(0.02), '+2');

// a hand counts by how often it gets here
const hand = (reach, ...strategy) => ({ reach, strategy });
assert.deepEqual(mix([hand(1, 1, 0), hand(0.5, 0, 1), hand(0.5, 0, 1)]), [0.5, 0.5]);
assert.equal(mix([]), null);
assert.equal(mix([hand(0, 1, 0)]), null, 'nobody gets here');
assert.equal(mix([{ reach: 1 }]), null, 'nobody acts');

// the action that changed most: check, bet 33, bet 75 in both
const same = [0, 1, 2];
const near = (c, k, by) => {
  assert.equal(c.k, k);
  assert.ok(Math.abs(c.by - by) < 1e-9, `${c.by} for ${by}`);
};
near(mostChanged([0.2, 0.5, 0.3], [0.6, 0.3, 0.1], same), 0, -0.4);
near(mostChanged([0.5, 0.2, 0.3], [0.1, 0.5, 0.4], same), 0, 0.4);
// what one loses the other gains: then it is the one it takes more often
near(mostChanged([0.4, 0.6], [0.7, 0.3], [0, 1]), 1, 0.3);
near(mostChanged([0.7, 0.3], [0.4, 0.6], [0, 1]), 0, 0.3);
near(mostChanged([0.5, 0.49, 0.01], [0.7, 0.3, 0], same), 1, 0.19);
near(mostChanged([0.5, 0.4, 0.1], [0.8, 0.2, 0], same), 0, -0.3);
// other sizes: bet 50 is new here, bet 33 and bet 75 are gone. The size that is
// gone is never what a hand says, not even where it was all the hand did
near(mostChanged([0.4, 0.6], [0.4, 0.35, 0.25], [0, null]), 1, 0.6);
near(mostChanged([0.62, 0.38], [0.3, 0.7, 0], [0, null]), 1, 0.38);
near(mostChanged([0.6, 0.4], [0, 1, 0], [0, null]), 0, 0.6);
near(mostChanged([1, 0], [0.3, 0.6, 0.1], [0, null]), 0, 0.7);
// one action alone, whatever the others did
near(mostChanged([0.2, 0.5, 0.3], [0.6, 0.3, 0.1], same, 2), 2, 0.2);
near(mostChanged([0.4, 0.6], [0.4, 0.35, 0.25], [0, null], 1), 1, 0.6);

// a cell: its combos together, by how often each gets here in either solve
const most = { now: 1, was: 1 };
const pair = (now, was) => ({ now, was });
const cell = (pairs, of = { same: [0, 1] }) => cellChange(pairs, most, of);
assert.equal(cell([pair(hand(1, 0.5, 0.5), hand(1, 1, 0)), pair(hand(1, 0.5, 0.5), hand(0, 0, 1))]).text, '+50');
assert.equal(cell([pair(hand(1, 1, 0), hand(1, 0.99, 0.01))]).text, '', 'about the same');
// a hand that hardly gets here has no play worth comparing
assert.equal(cell([pair(hand(1, 1, 0), hand(0.01, 0, 1))]).text, 'new');
assert.equal(cell([pair(hand(1, 1, 0), null)]).text, 'new');
assert.equal(cell([pair(hand(0.01, 1, 0), hand(1, 0, 1))]).text, 'gone');
assert.equal(cell([pair(null, hand(1, 0, 1))]).text, 'gone');
assert.equal(cell([pair(hand(0.01, 1, 0), hand(0.01, 0, 1))]), null);
assert.equal(cell([]), null, 'all its combos are filtered out');
assert.ok(comesHere(0.02, 1) && !comesHere(0.019, 1) && !comesHere(0, 0));
// the player who does not act: how often the hand gets here
const flat = reach => ({ reach });
assert.equal(cell([pair(flat(0.9), flat(0.4)), pair(flat(0.5), flat(0.4))], {}).text, '+30');
assert.equal(cell([pair(flat(0), flat(0.4)), pair(flat(0), null)], {}).text, '\u221220');
assert.equal(cell([pair(flat(0.001), flat(0.002))], {}), null);

// the server's answer: hands by combo, the busiest hand, the actions only it has
const combo = (a, b, reach) => ({ c1: cardFromString(a), c2: cardFromString(b), reach, strategy: [1, 0] });
const at = readKept({
  id: 1, note: '', same: [0, null],
  view: { players: [{ hands: [combo('As', 'Kd', 0.4), combo('7h', '7c', 0.8)] }, { hands: [] }], actions: [{ label: 'Check' }, { label: 'Bet 5' }] },
});
assert.equal(at.at[0].get(comboIndex(cardFromString('Kd'), cardFromString('As'))).reach, 0.4);
assert.deepEqual([at.most, at.gone], [[0.8, 0], [1]]);
const none = { id: 1, note: 'why', view: null, same: [] };
assert.equal(readKept(none), none);

// the line above the grid
const kept = {
  id: 3, save: '', players: 2, board: 'Ks8s4d', pot: 20, stacks: [90], seats: ['BB', 'BTN'],
  sizes: ['flop 50, raise 3x'], locks: 1, rounds: 80, exploit_pct: 0.2512, mb: 0.3,
};
const saved = { ...kept, save: 'mine' };
const line = (at, how) => keptLine(kept, at, how);
assert.match(line(null, { on: false }), /Press SHOW/);
assert.match(line({ differences: ['pot 24, was 20'] }, { paused: true }), /^Back at the solve/);
assert.match(line({ unchanged: true, differences: [] }), /^This solve is kept\. Change something/);
assert.equal(line({ note: 'The kept solve has no bet here.', differences: ['pot 24, was 20'] }), 'The kept solve has no bet here.');
assert.equal(line({ waiting: true }), 'Reading the kept solve\u2026');
assert.equal(line({ waiting: true, differences: ['pot 24, was 20'] }), 'Different from the kept solve: pot 24, was 20.', 'no other text at every step');
assert.equal(keptLine(saved, { differences: ['1 lock, was none', 'pot 24, was 20'] }),
  'Different from the save \u201cmine\u201d: 1 lock, was none \u00b7 pot 24, was 20.');
const five = ['a', 'b', 'c', 'd', 'e'];
assert.equal(line({ differences: five }), 'Different from the kept solve: a \u00b7 b \u00b7 c \u00b7 2 more.');
assert.match(line({ differences: [] }), /^The same spot as the kept solve/);

// its tip: what the kept solve is, and what did not fit on the line
const tip = keptTip(kept, { differences: ['a'] });
for (const say of ['The kept solve:', 'K\u2660 8\u2660 4\u2666, BB and BTN', 'pot 20, stack 90', 'flop 50, raise 3x', '1 lock\n', 'solved to 0.25% of the pot', 'under 1 MB', 'It is not a save.']) {
  assert.ok(tip.includes(say), say);
}
assert.ok(!tip.includes('Different now'), 'the line says it all');
assert.match(keptTip(kept, { differences: five }), /^Different now:\na\nb\nc\nd\ne\n/);
const three = keptTip({ ...saved, seats: ['SB', 'BB', 'BTN'], stacks: [60, 45, 90.5], locks: 0, exploit_pct: null, mb: 41.6 }, null);
for (const say of ['The save \u201cmine\u201d:', 'SB, BB and BTN', 'stacks 60, 45, 90.5', 'no locks', '42 MB']) assert.ok(three.includes(say), say);
assert.doesNotMatch(three, /solved to/, 'an accuracy that was not measured is not made up');
// a spot whose players have no position names
assert.ok(keptTip({ ...kept, seats: ['', ''] }, null).includes('K\u2660 8\u2660 4\u2666\npot 20'));

// a step to the next decision, before its answer is there: what was said about
// the two solves stays, what was said about the last decision goes
const { Browser } = await import('../web/js/browse.js');
const step = (was, running = false) => {
  const b = Object.create(Browser.prototype);
  Object.assign(b, { kept, keptOn: true, sizes: null, was, solveInfo: () => ({ running }) });
  b.was = b.waitWas();
  return { line: keptLine(kept, b.was), waits: b.awaitsWas(), changes: b.canChange(), was: b.was };
};
const pot = ['pot 24, was 20'];
assert.deepEqual(step(null), { line: 'Reading the kept solve\u2026', waits: true, changes: true, was: { unchanged: undefined, differences: undefined, waiting: true } });
for (const was of [{ why: '', differences: pot, view: {} }, { why: 'missing', note: 'No such bet.', differences: pot }]) {
  assert.match(step(was).line, /^Different from the kept solve: pot 24/);
  assert.ok(step(was).waits);
}
const apart = { why: 'apart', note: 'The kept solve is of another board.', differences: [] };
assert.equal(step(apart).line, apart.note);
assert.ok(!step(apart).waits && !step(apart).changes, 'another board: no CHANGES, and no "was" on its way');
for (const why of ['memory', 'unsolved']) assert.equal(step({ why, note: 'Say so.', differences: pot }).line, 'Say so.');
const later = { why: 'later', note: 'Compared again when this solve is done.', differences: [] };
assert.equal(step(later, true).line, later.note);
assert.ok(step(later, true).changes, 'a solve does not end CHANGES');
assert.equal(step(later).line, 'Reading the kept solve\u2026', 'the solve is done');
assert.ok(!step({ unchanged: true, differences: [] }).waits, 'it is the open solve');

// plain words
const src = readFileSync(new URL('../web/js/kept.js', import.meta.url), 'utf8');
const words = [...src.matchAll(/(['`])((?:(?!\1).)*)\1/g)].map(m => m[2]).join(' ');
assert.doesNotMatch(words, /\bexploitab|\bnode\b|\biteration|\breach\b|\btree\b/i);

console.log('kept ok');
