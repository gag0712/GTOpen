// node tools/test_report_form.mjs
import assert from 'node:assert/strict';
import { spotLine, durationWords, estimateLine, queueLine, timeLeft, canQueue, cardWarning } from '../web/js/report_form.js';

// the spot line names the seats when the spot knows them
assert.equal(spotLine({ positions: ['BB', 'BTN'], starting_pot: 20.5, effective_stack: 89.75, rake_pct: 5 }),
  'BB vs BTN · pot 20.5 · stack 89.75 · 5% rake');
assert.equal(spotLine({ starting_pot: 60, effective_stack: 970, rake_pct: 0 }), 'OOP vs IP · pot 60 · stack 970');
assert.equal(spotLine({ starting_pot: 5.5, effective_stack: 37.5, rake_pct: 0, seven_deuce: { gain: 15, pay: 5 } }),
  'OOP vs IP · pot 5.5 · stack 37.5 · 7-2 prize 15');
assert.equal(spotLine(null), '');
// a side game is part of the spot: every EV of the report will count it
assert.equal(spotLine({ positions: ['BB', 'BTN'], starting_pot: 5.5, effective_stack: 97.5, rake_pct: 5, side_gains: [[1, -1], [-1, 1]] }),
  'BB vs BTN · pot 5.5 · stack 97.5 · 5% rake · side game');

// times read like a person says them
assert.equal(durationWords(20), 'under a minute');
assert.equal(durationWords(60 * 12 + 10), '12 min');
assert.equal(durationWords(60 * 59.4), '59 min');
assert.equal(durationWords(60 * 62), '1 h');
assert.equal(durationWords(60 * 78), '1 h 20 min');
assert.equal(durationWords(60 * 60 * 9.4), '9 h 25 min');
assert.equal(durationWords(60 * 60 * 14.6), '15 hours');
assert.equal(durationWords(NaN), '');
assert.equal(durationWords(-1), '');

// the estimate says how far to trust it
const same = estimateLine({ flops: 47, estimate: { seconds: 1500, basis: 'same', from: 'BB 3-bets BTN' } });
assert.equal(same.text, 'Takes about 25 min');
assert.match(same.tip, /“BB 3-bets BTN”.*same spot/);
const other = estimateLine({ flops: 47, estimate: { seconds: 5000, basis: 'other', from: 'x' } });
assert.equal(other.text, 'Takes roughly 1 h 25 min');
assert.match(other.tip, /rough guide/);
assert.equal(estimateLine({ flops: 47, estimate: null }), null);
assert.equal(estimateLine({ flops: 47 }), null);
assert.equal(estimateLine(null), null);

// three players: their seats and stacks, and no word from two-player reports
const spot3 = { ranges: ['AA', 'KK', 'QQ'], starting_pot: 7.5, stacks: [97.5, 97.5, 97.5], rake_pct: 0, seats: ['BB', 'CO', 'BTN'] };
assert.equal(spotLine(spot3), 'BB · CO · BTN · pot 7.5 · stack 97.5');
assert.equal(spotLine({ ...spot3, stacks: [97.5, 40, 97.5], rake_pct: 5 }), 'BB · CO · BTN · pot 7.5 · stacks 97.5 / 40 · 5% rake');
assert.equal(spotLine({ ...spot3, side_gains: [[1, -1, 0], [-1, 1, 0], [0, 0, 0]] }), 'BB · CO · BTN · pot 7.5 · stack 97.5 · side game');
assert.match(estimateLine({ flops: 47, estimate: null }, { three: true }).text, /No earlier three-player report/);
assert.equal(estimateLine({ flops: 47, estimate: { seconds: 1500, basis: 'same' } }, { three: true }).text, 'Takes about 25 min');
assert.equal(estimateLine(null, { three: true }), null);

// the queue
assert.equal(queueLine({ name: 'SRP', flops: 95, kind: 'report', estimate: { seconds: 2400, basis: 'same' } }, 0),
  '1 · SRP · 95 flops · about 40 min');
assert.equal(queueLine({ name: 'Sizes', flops: 1, kind: 'sweep' }, 1), '2 · Sizes · 1 flop · best size');
assert.equal(queueLine({ name: 'x', flops: 47, kind: 'report', estimate: { seconds: 600, basis: 'other' } }, 2),
  '3 · x · 47 flops · roughly 10 min');

// time left on the running report
assert.equal(timeLeft({ done: 10, total: 30, seconds: 600 }), '20 min left');
assert.equal(timeLeft({ done: 0, total: 30, seconds: 5 }), '');
assert.equal(timeLeft({ done: 30, total: 30, seconds: 600 }), '');

// an older server's status has no queue
assert.equal(canQueue({ running: false }), false);
assert.equal(canQueue({ running: false, queue: [] }), true);

// flops the graphics card cannot hold
const big = { over: 31, flops: 95, need_gb: 25.3, card_gb: 22.9, free: true };
assert.equal(cardWarning({ short: big }), '31 of 95 flops are too big for your graphics card and will be solved on the processor, which takes many times longer. ' +
  "Those need about 25.3 GB of the card's memory; 22.9 GB is free. Fewer bet sizes make a flop smaller.");
assert.match(cardWarning({ short: { ...big, over: 95 } }), /^All 95 flops are too big .* They need about 25\.3 GB/);
assert.match(cardWarning({ short: { ...big, over: 1, flops: 1 } }), /^This flop is too big .* It needs about/);
assert.match(cardWarning({ short: { ...big, over: 1 } }), /^1 of 95 flops is too big .* It needs about/);
assert.match(cardWarning({ short: { ...big, card_gb: 24, free: false } }), /; it has 24 GB\./, 'while a solve is on the card, what is free says nothing');
for (const fits of [{ short: null }, {}, null, undefined, { short: { ...big, over: 0 } }]) assert.equal(cardWarning(fits), '');

console.log('report_form ok');
