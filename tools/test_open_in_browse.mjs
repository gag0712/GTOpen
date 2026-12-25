// A report's flop and a hand of My Hands on their way into SETUP and Browse
// (openReportSpot and openHandSpot of web/js/app.js): what fails on the way is
// said, with a RETRY that goes the whole way again.
// node tools/test_open_in_browse.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8');
const from = app.indexOf('async function openReportSpot'), to = app.indexOf('const reports = initReports(');
assert.ok(from > 0 && to > from);

let did = [], failing = '', said = null;
const step = name => async () => {
  if (failing === name) throw new Error(`${name} failed`);
  did.push(name);
  return name === 'browsePath' ? ['its place'] : true;
};
const page = {
  applySpot: step('applySpot'), buildTree: step('buildTree'), browsePath: step('browsePath'),
  startSolve: () => did.push('startSolve'), showTab: tab => did.push(tab), refreshSession() {}, toast() {},
  roomFor: () => true, state: {}, api: {}, browser: {},
  reportError: (e, retry) => { said = { message: e.message, retry }; },
};
const { openReportSpot, openHandSpot } = new Function('page', `with (page) { ${app.slice(from, to)}; return { openReportSpot, openHandSpot }; }`)(page);

const hand = { spot: { starting_pot: 6 }, board: 'AhKd2c', menus: [{}], steps: [], player: 1, cell: 'AA' };
for (const [open, stops] of [
  [() => openReportSpot({ starting_pot: 6 }, 'AhKd2c', [1]), ['applySpot']],
  [() => openHandSpot(hand), ['applySpot', 'browsePath']],
]) {
  for (const at of stops) {
    did = []; said = null; failing = at;
    await open();
    assert.equal(said?.message, `${at} failed`);
    assert.ok(!did.includes('startSolve') && !did.includes('browse'), 'nothing is solved or shown');
    did = []; failing = '';
    await said.retry();
    assert.deepEqual(did.slice(-2), ['startSolve', 'browse']);
  }
}
assert.deepEqual([page.browser.path, page.browser.player, page.browser.selectedCell], [['its place'], 1, 'AA']);
console.log('open in browse: ok');
