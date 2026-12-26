// The SPEED box of a solve nobody watched: the average over the solve.
import assert from 'node:assert/strict';
import { averageSpeed, speedText } from '../web/js/solve_speed.js';

// two players: a river that took a fifth of a second
assert.equal(speedText(averageSpeed({ iteration: 70, elapsed_secs: 0.2, solves: 1 })), '350');
// a second solve goes on counting: 70 of these rounds are the first one's
assert.equal(averageSpeed({ iteration: 120, elapsed_secs: 0.1, solves: 2 }), 0);
// three players: the server knows where the solve began
assert.equal(speedText(averageSpeed({ iteration: 120, elapsed_secs: 5, iters_per_sec: 6.52 })), '6.5');
// built or loaded, not solved
assert.equal(averageSpeed({ iteration: 0, elapsed_secs: 0, solves: 0 }), 0);
assert.equal(averageSpeed({ iteration: 300, elapsed_secs: 0, solves: 1 }), 0);
assert.equal(averageSpeed({}), 0, 'an older server');

console.log('speed of a finished solve: ok');
