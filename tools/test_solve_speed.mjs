// The SPEED box of a solve nobody watched: the average over the solve.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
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

// a new tree does not keep the speed of the solve before: REBUILD & SOLVE on a river is done before the page looks
// again, and the status it asked for after the build is dropped when the solve has started by then
const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const part = name => { const at = app.indexOf(name), end = app.indexOf('\n}\n', at) + 3; assert.ok(at > 0 && end > at, name); return app.slice(at, end); };
const box = { textContent: '2400' }, other = { classList: { contains: () => false } };
const page = {
  $: id => (id === 'ips-now' ? box : other), state: {}, browser: { reset() {}, setPositions() {} }, editor: { settle() {} }, firstSlot: () => 0, spotPlayerCount: () => 2, localStorage: { setItem() {} },
  api: { buildSpot: async () => ({}) }, currentSpotRequest: () => ({ range_oop: 'AA', range_ip: 'KK' }),
  positionsReady: null, ipsPrev: null, ipsEma: null, labCheckedFor: null, averageSpeed, speedText,
};
for (const name of ['refreshSession', 'clearError', 'toast', 'pollStatus', 'isThreeWay', 'spotFingerprint', 'positionNames']) page[name] = () => {};
page.reportError = e => { throw e; };
const { buildTree, updateIps } = new Function('page', `with (page) { ${part('function updateIps')} ${part('async function buildTree')} return { buildTree, updateIps }; }`)(page);
assert.equal(await buildTree(), true);
assert.equal(box.textContent, '—');
updateIps({ state: 'done', iteration: 70, elapsed_secs: 0.2, solves: 1 });
assert.equal(box.textContent, '350');

console.log('speed of a finished solve: ok');
