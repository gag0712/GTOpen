// A Preflop Lab game where nobody posts a blind and everyone antes: its seats, what the engine is told, and how a
// loaded game reads back. The form itself is tested in tools/test_lab_scenarios.mjs.
// node tools/test_preflop_no_blinds.mjs
import assert from 'node:assert/strict';
import { blindPosts, gameWithoutBlinds, noBlinds, smallBlindBb } from '../web/js/preflop_blinds.js';
import { coldCallConfig } from '../web/js/preflop_cold_calls.js';
import { limpConfig, sameLimps } from '../web/js/preflop_limps.js';
import { straddleChoices, straddleConfig } from '../web/js/preflop_straddle.js';
import { hasOldSeatName, positionsFor, readSeatScenario } from '../web/js/seat_names.js';

// ----- the seats: the button is the last to act, and nobody is a blind -----
assert.deepEqual(positionsFor(3, false), ['HJ', 'CO', 'BTN']);
assert.deepEqual(positionsFor(6, false), ['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BTN']);
assert.deepEqual(positionsFor(9, false), ['UTG', 'UTG1', 'UTG2', 'UTG3', 'MP', 'LJ', 'HJ', 'CO', 'BTN']);
for (let n = 3; n <= 9; n++) {
  const seats = positionsFor(n, false);
  assert.equal(new Set(seats).size, n, 'every seat has its own name');
  assert.equal(seats.at(-1), 'BTN');
  assert.ok(!seats.includes('SB') && !seats.includes('BB') && !hasOldSeatName(seats));
  assert.deepEqual(blindPosts(seats, { smallBlind: 0, bigBlind: 0 }), seats.map(() => 0));
  assert.deepEqual(straddleChoices(seats).map(c => c.value), ['none'], 'no blind to raise');
}
assert.throws(() => blindPosts(['SB', 'BB'], { smallBlind: 0, bigBlind: 0 }), /3 or more players/);

// ----- the game -----
const boot = { players: 6, smallBlind: 0, bigBlind: 0, limp: true, coldCalls: 'pick', noColdCall: ['CO'] };
/** The parts of a game that the blinds decide, as the form puts them together. */
const gameOf = s => {
  const seats = positionsFor(s.players, !noBlinds(s));
  return { positions: seats, posts: blindPosts(seats, s), ...straddleConfig(seats, s), ...limpConfig(seats, s), ...coldCallConfig(seats, s) };
};
const cfg = gameOf(boot);
assert.deepEqual(cfg, { positions: ['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BTN'], posts: [0, 0, 0, 0, 0, 0], limp: false, no_cold_call_seats: [4] });
assert.ok(noBlinds(boot) && gameWithoutBlinds(cfg));
// what the greyed boxes hold makes no other game of it
assert.deepEqual(gameOf({ ...boot, limp: false, straddle: 2 }), cfg);
assert.ok(sameLimps({ ...boot, limp: false }, boot, cfg.positions));
// one blind at 0 is no such game: the page says what to do
for (const half of [{ smallBlind: 0, bigBlind: 1 }, { smallBlind: 0.5, bigBlind: 0 }]) {
  assert.ok(!noBlinds(half));
  assert.throws(() => blindPosts(['CO', 'BTN', 'SB', 'BB'], half), /set both blinds to 0/);
}
assert.deepEqual([smallBlindBb(boot), smallBlindBb({ smallBlind: 2, bigBlind: 5 })], [0, 0.4]);

// ----- a game with blinds, and an old scenario that names none, are what they were -----
const before = { ...boot, smallBlind: 0.5, bigBlind: 1 };
assert.ok(!noBlinds(before) && !noBlinds({}) && !noBlinds(undefined));
assert.deepEqual([gameOf(before).posts, gameOf(before).limp], [[0, 0, 0, 0, 0.5, 1], true]);
assert.ok(!gameWithoutBlinds(gameOf(before)) && !gameWithoutBlinds({}) && !gameWithoutBlinds({ posts: [0, 0] }));

// ----- MP is a seat of its own at seven players without blinds, not an older name of LJ -----
const rows = { ...boot, players: 7, seatStacks: { MP: '80' } };
assert.deepEqual(readSeatScenario(rows).seatStacks, { MP: '80' });
assert.deepEqual(readSeatScenario({ ...rows, smallBlind: 0.5, bigBlind: 1 }).seatStacks, { LJ: '80' });

console.log('no blinds: ok');
