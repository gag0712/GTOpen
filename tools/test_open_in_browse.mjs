// A report's flop and a hand of My Hands on their way into SETUP and Browse
// (openReportSpot and openHandSpot of web/js/app.js): what fails on the way is
// said, with a RETRY that goes the whole way again. And the ranges of any spot
// put into SETUP (putRanges): all of them, or none. And a save (saveSolve,
// loadSolve, loadPicked): what it asks first, what waits for it, and an open
// Browse page.
// node tools/test_open_in_browse.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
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
  const at = app.indexOf('async function loadPicked'), end = app.indexOf('\n}\n', at) + 3;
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
  const loadPicked = new Function('page', `with (page) { ${app.slice(at, end)}; return loadPicked; }`)(page);
  await loadPicked();
  assert.deepEqual(did.splice(0), ['a flop', 'reset', 'SETUP', 'status'], 'still in SETUP: the tab reads it when it is opened');
  clicked = 'browse';
  await loadPicked();
  assert.deepEqual(did, ['a flop', 'reset', 'SETUP', 'status', 'read again']);

  // what it asks before the open solve goes: its locks go with it, also when they cannot be read
  let asked = '';
  Object.assign(page, { confirm: text => { asked = text; return false; }, keptNote: () => ' What you kept to compare stays.' });
  const solved = { built: true, solved: true, saved: true };
  for (const [state, locks, question] of [
    [solved, [], /^$/],
    [solved, ['one', 'two'], /^The current spot has 2 node locks — loading a save discards them/],
    [solved, null, /^Could not check whether the current spot has node locks/],
    [{ ...solved, saved: false }, ['one'], /has not been saved.* throws away your 1 locked decision\. What you kept to compare stays\./],
    [{ ...solved, saved: false }, null, /has not been saved.* Node locks could not be checked/],
    [{ built: true, running: true }, ['one'], /^A solve is RUNNING.* 1 locked decision\./],
    [{}, null, /^$/],
  ]) {
    asked = ''; did = [];
    page.state = { ...state };
    page.api.locks = async () => { if (!locks) throw new Error('server unreachable'); return locks; };
    await loadPicked();
    assert.match(asked, question);
    assert.equal(did.includes('a flop'), !asked, 'a no leaves the open solve alone');
  }

  // SETUP cannot be filled: that is said, and a refreshed page still opens with the spot that is loaded
  const kept = [], said = [];
  Object.assign(page, {
    state: {}, applySpotToSetup: async () => { throw new Error('no answer'); }, localStorage: { setItem: key => kept.push(key) },
    reportError: (e, retry, what) => said.push(`${what}: ${e.message}`),
  });
  await loadPicked();
  assert.deepEqual([said, kept], [['SETUP not updated: no answer'], ['gtopen-last-spot']]);
}
// ----- what is built or solved while a big save is still being written is not saved by it -----
{
  const at = app.indexOf('async function saveSolve('), end = app.indexOf('\n}\n', at) + 3;
  const state = {};
  let written;
  const page = {
    state, $: () => ({ value: 'a flop' }), sanitizeSaveName: s => s, savedSolves: [], writtenOver: () => null, spotPlayers: () => 2,
    api: { save: () => new Promise(done => { written = done; }) }, whileBusy: (button, words, work) => work(),
    clearError() {}, toast() {}, refreshSaves() {}, reportError: e => { throw e; },
  };
  const saveSolve = new Function('page', `with (page) { ${app.slice(at, end)}; return saveSolve; }`)(page);
  for (const [meanwhile, saved] of [[{}, true], [{ builtFingerprint: 'another flop' }, false], [{ running: true }, false]]) {
    Object.assign(state, { saved: false, running: false, builtFingerprint: 'this flop' });
    const saving = saveSolve();
    Object.assign(state, meanwhile);
    written();
    await saving;
    assert.equal(state.saved, saved, JSON.stringify(meanwhile));
  }
}
// ----- a save being opened takes the place of what is open, as a build does: neither starts while the other is at work -----
{
  const cut = name => { const at = app.search(new RegExp(`(async )?function ${name}\\(`)); return app.slice(at, app.indexOf('\n}\n', at) + 3); };
  const state = {}, button = { textContent: 'LOAD' };
  let loads = 0, opened;
  const page = {
    state, $: () => button, refreshSession() {},
    loadPicked: () => { loads++; return new Promise(done => { opened = done; }); },
  };
  const names = ['whileBusy', 'loadSolve', 'buildTree', 'startSolve'];
  const [, load, build, solve] = new Function('page', `with (page) { ${names.map(cut).join('')}; return [${names}]; }`)(page);
  const opening = load();
  assert.deepEqual([state.loading, button.disabled, button.textContent], [true, true, 'loading…']);
  // (any of these would go on to what this page does not have)
  assert.equal(await build(), false);
  await solve();
  await load();
  opened();
  await opening;
  assert.deepEqual([state.loading, button.disabled, button.textContent], [false, false, 'LOAD']);
  state.building = true;
  await load();
  assert.equal(loads, 1);
  // four players: a spot too big for this computer keeps BUILD TREE shut as well, and SOLVE only when it would build
  const off = (now, players = 4) => {
    const buttons = {}, $ = id => (buttons[id] ??= { classList: { toggle() {} } });
    new Function('state', 'setupPlayers', '$', `${cut('syncSolveActions')}; syncSolveActions();`)(now, players, $);
    return Object.keys(buttons).filter(id => buttons[id].disabled && !id.startsWith('btn-stop')).join(' ');
  };
  const all = 'btn-build btn-load btn-solve btn-solve-top';
  assert.equal(off({ built: true }), '');
  assert.equal(off({ built: true, loading: true }), all);
  assert.equal(off({ building: true }), all);
  assert.equal(off({ built: true, loading: true, fourBlocked: true }), all);
  assert.equal(off({ built: true, fourBlocked: true }), 'btn-build');
  assert.equal(off({ built: true, drift: true, fourBlocked: true }), 'btn-build btn-solve btn-solve-top');
  assert.equal(off({ built: true, drift: true, fourBlocked: true }, 2), '');
}
// ----- a solve from solve-cli can have a raise cap that SETUP does not show, and write a range in a way of its own:
// ----- untouched, neither is an edit -----
{
  const from = app.indexOf('function currentSpotRequest('), to = app.indexOf('\n}\n', app.indexOf('function spotFingerprint(', from)) + 3;
  assert.ok(from > 0 && to > from);
  const state = { board: ['Ah', '2h', '3s'] };
  const page = {
    state, setupPlayers: 2, serverKeepsPositions: false,
    postflopIcm: { request() {} }, postflopSide: { request() {} },
    isThreeWay: () => false, isMultiway: () => false, collectSizes: () => [], editor: { textFor: i => (i ? 'KK' : 'AA') },
    $: () => ({ value: '10', checked: true }), allinThresholdRequest: Number, allinThresholdPercent: Number,
    icmFingerprint: () => null, sideFingerprint: () => null, editorWords: new Map([['KsKc,KsKd,KsKh,KcKd,KcKh,KdKh', 'KK']]),
  };
  const [request, key] = new Function('page',
    `with (page) { ${app.slice(from, to)}; return [currentSpotRequest, spotFingerprint]; }`)(page);
  assert.equal(request().max_raises, 10);
  Object.assign(state, { built: true, builtSpot: { ...request(), max_raises: 1, range_ip: 'KsKc,KsKd,KsKh,KcKd,KcKh,KdKh' } });
  state.builtFingerprint = key(state.builtSpot);
  assert.equal(key(request()), state.builtFingerprint);
  state.board.push('4s');
  assert.notEqual(key(request()), state.builtFingerprint);
  assert.equal(request().max_raises, 10, 'a new spot gets the usual cap');
}
console.log('open in browse: ok');
