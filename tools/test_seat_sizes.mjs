// Three and four players: one menu of bet sizes for all, or one for each seat.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { menusDiffer, multiwaySummary, seatMenus, sizeFields, SEAT_SIZES_LEVEL } from '../web/js/seat_sizes.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';

const menu = (bet, raise) => [0, 1, 2].map(() => ({ bet, raise }));
const A = menu('33', 'a'), B = menu('50 100', '2.5x');

// both forms read as a menu per seat
assert.deepEqual(seatMenus({ sizes: A }), [A, A, A]);
assert.deepEqual(seatMenus({ seat_sizes: [A, B, A] }), [A, B, A]);
// a request over the API may leave streets out, or go on after the river
const none = { bet: '', raise: '' };
assert.deepEqual(seatMenus(null), [0, 1, 2].map(() => [none, none, none]));
assert.deepEqual(seatMenus({ sizes: [{ bet: ' 33 ' }] })[2], [{ bet: '33', raise: '' }, none, none]);
assert.deepEqual(seatMenus({ seat_sizes: [A, [...B, none], []] }), [A, B, [none, none, none]]);
assert.equal(menusDiffer({ sizes: A }), false);
assert.equal(menusDiffer({ seat_sizes: [A, A, A] }), false);
assert.equal(menusDiffer({ seat_sizes: [A, A, B] }), true);
// four players send both forms as `sizes`
const ranges = ['AA', 'KK', 'QQ', 'JJ'];
assert.deepEqual(seatMenus({ ranges, sizes: A }), [A, A, A, A]);
assert.deepEqual(seatMenus({ ranges, sizes: [A, B, A, B] }), [A, B, A, B]);
assert.equal(menusDiffer({ ranges, sizes: [A, A, A, A] }), false);
assert.equal(menusDiffer({ ranges, sizes: [A, A, A, B] }), true, 'the fourth counts');

// equal menus go out as the shared one, which older servers take too; the
// donk box of the two-player form is no part of it
assert.deepEqual(sizeFields([A, A, A].map(m => m.map(r => ({ ...r, donk: '' })))), { sizes: A });
assert.deepEqual(sizeFields([A, B, A]), { seat_sizes: [A, B, A] });
const river = A.map((r, st) => (st === 2 ? { ...r, raise: '' } : r));
assert.deepEqual(Object.keys(sizeFields([A, A, river])), ['seat_sizes'], 'one box is enough');

// the strip
const seq = (rows, kind) => rows[0][kind].replace(/ /g, '/');
const seats = ['SB', 'BB', 'BTN'];
assert.equal(multiwaySummary({ sizes: A, max_raises: 1 }, seats, seq), 'bet 33 · raise a · max 1 raise');
assert.equal(multiwaySummary({ seat_sizes: [A, A, A], max_raises: 2 }, seats, seq), 'bet 33 · raise a · max 2 raises');
assert.equal(multiwaySummary({ seat_sizes: [A, B, menu('', '')], max_raises: 2 }, seats, seq),
  'SB b 33 r a · BB b 50/100 r 2.5x · BTN no bets · max 2 raises');
assert.equal(multiwaySummary({ ranges, sizes: [A, A, B, A], max_raises: 1 }, ['SB', 'BB', 'CO', 'BTN'], seq),
  'SB b 33 r a · BB b 33 r a · CO b 50/100 r 2.5x · BTN b 33 r a · max 1 raise');

// the page asks for the server that knows the new form
assert.ok(NEEDS_SERVER_LEVEL >= SEAT_SIZES_LEVEL);
const rust = readFileSync(new URL('../crates/server/src/version.rs', import.meta.url), 'utf8');
assert.ok(+/SERVER_LEVEL: u32 = (\d+)/.exec(rust)[1] >= SEAT_SIZES_LEVEL);
const page = readFileSync(new URL('../web/index.html', import.meta.url), 'utf8');
assert.match(page, /id="seg-sizes"[\s\S]*data-v="all" class="active"/, 'one shared menu is the default');

console.log('sizes per seat: ok');
