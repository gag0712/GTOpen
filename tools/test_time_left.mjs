// How long a running solve still takes, in words (web/js/time_left.js) and
// where the Preflop Lab says it. Run: node tools/test_time_left.mjs
import assert from 'node:assert/strict';
import { andLeft, solveLeft } from '../web/js/time_left.js';
import { runningLabel } from '../web/js/preflop_status.js';

const running = left_secs => ({ state: 'running', left_secs });
const say = s => solveLeft(running(s));

// round words, and nothing when it is nearly done
assert.deepEqual([0, 9.9, 10, 44, 45, 89].map(say),
  ['', '', 'less than a minute left', 'less than a minute left', 'about a minute left', 'about a minute left']);
assert.deepEqual([90, 200, 569].map(say), ['about 2 min left', 'about 3 min left', 'about 9 min left']);
// from ten minutes on in steps of five: the guess is no better than that
assert.deepEqual([600, 740, 760, 1700, 3300].map(say),
  ['about 10 min left', 'about 10 min left', 'about 15 min left', 'about 30 min left', 'about 55 min left']);
assert.deepEqual([3600, 5400, 7000, 9000, 36000, 36e4].map(say),
  ['about an hour left', 'about 1.5 hours left', 'about 2 hours left', 'about 2.5 hours left', 'about 10 hours left', 'days left']);

// nobody can say: the first check, an older server, a solve that has ended
for (const st of [running(null), running(undefined), running(NaN), { state: 'done', left_secs: 100 }, { state: 'stopped' }, {}, null, undefined])
  assert.equal(solveLeft(st), '');
assert.equal(solveLeft(running(300), true), '', 'a solve that is being stopped ends at once');
assert.equal(andLeft(running(300)), ' \u00b7 about 5 min left');
assert.equal(andLeft(running(null)), '');

// the Preflop Lab's bar: only beside a gap it was read from
const lab = { state: 'running', iteration: 400, gap_total: 0.0123, left_secs: 130 };
assert.equal(runningLabel(lab, { clock: '1:20' }), 'solving \u00b7 iter 400 \u00b7 1:20 \u00b7 gap 0.0123 \u2192 0.0050 \u00b7 about 2 min left');
assert.ok(!/left/.test(runningLabel(lab, { clock: '1:20', stopping: true })));
assert.ok(!/left/.test(runningLabel({ ...lab, left_secs: null }, { clock: '1:20' })));

console.log('time left: ok');
