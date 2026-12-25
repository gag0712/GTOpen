// A report's flop and a hand of My Hands on their way into SETUP and Browse
// (openReportSpot and openHandSpot of web/js/app.js): what fails on the way is
// said, with a RETRY that goes the whole way again. And the ranges of any spot
// put into SETUP (putRanges): all of them, or none. And a save (loadSolve), for a
// Browse page that was opened before the save was there.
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

// ----- a range that cannot be read leaves none of the spot before -----
const at = app.indexOf('async function putRanges'), end = app.indexOf('\n}\n', at) + 3;
assert.ok(at > 0 && end > at);
const tabs = ['old OOP', 'old IP', 'old 1', 'old 2', 'old 3'];
let open = 1;
const put = async (slot, text) => { if (text === '??') throw new Error('server unreachable'); tabs[slot] = text || ''; };
const putRanges = new Function('editor', 'putRange', 'selectRangeTab', `${app.slice(at, end)}; return putRanges;`)({ setRangeText: put }, put, slot => { open = slot; });
await putRanges(0, ['AA', 'KK']);
assert.deepEqual([tabs, open], [['AA', 'KK', 'old 1', 'old 2', 'old 3'], 0]);
await putRanges(2, ['QQ', undefined, 'JJ']);
assert.deepEqual([tabs, open], [['AA', 'KK', 'QQ', '', 'JJ'], 2], 'a seat without a range is an empty one');
await assert.rejects(putRanges(0, ['TT', '??']), /server unreachable/);
assert.deepEqual([tabs, open], [['', '', 'QQ', '', 'JJ'], 0], 'BUILD TREE then says that a range is empty');

// ----- a big save takes seconds to open: Browse, opened meanwhile, shows it then -----
{
  const at = app.indexOf('async function loadSolve'), end = app.indexOf('\n}\n', at) + 3;
  assert.ok(at > 0 && end > at);
  let tab = 'setup', did = [];
  const page = {
    $: id => (id === 'load-select' ? { value: '0' } : { classList: { contains: () => id === `view-${tab}` } }),
    savedSolves: [{ name: 'a flop', players: 2 }], state: {}, labCheckedFor: '', localStorage: { setItem() {} },
    api: { load: async name => { did.push(name); tab = clicked; }, status: async () => ({ spot_request: {} }), locks: async () => [] },
    browser: { reset: () => did.push('reset'), setPositions() {}, refresh: () => did.push('read again') },
    isThreeWay: () => false, applySpotToSetup: async () => did.push('SETUP'), pollStatus: async () => did.push('status'),
    clearError() {}, toast() {}, reportError: e => { throw e; },
  };
  let clicked = 'setup';
  const loadSolve = new Function('page', `with (page) { ${app.slice(at, end)}; return loadSolve; }`)(page);
  await loadSolve();
  assert.deepEqual(did.splice(0), ['a flop', 'reset', 'SETUP', 'status'], 'still in SETUP: the tab reads it when it is opened');
  clicked = 'browse';
  await loadSolve();
  assert.deepEqual(did, ['a flop', 'reset', 'SETUP', 'status', 'read again']);
}
console.log('open in browse: ok');
