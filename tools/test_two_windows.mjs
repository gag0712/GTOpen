// Another spot is opened outside the page: in a second window, on a phone or by a program. What was meant for the spot on
// screen is not done to that one, and the page goes over to it (web/js/api.js, app.js and browse.js; the server's side is
// crates/server/src/open_spot.rs).
// node tools/test_two_windows.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { El, wait } from './mini_dom.mjs';
import { api, onOpenedElsewhere } from '../web/js/api.js';
import { Browser } from '../web/js/browse.js';

// ----- what goes out with the name of the spot, and what an answer tells (api.js) -----
const MOVED = 'Another spot was opened since then.', spot = { range_oop: 'AA', range_ip: 'KK' };
const server = { open: 'a', builds: 'b', names: true, refuses: 0, slow: 0 };
let asked = [];
globalThis.fetch = async (url, { headers }) => {
  const { open, names, slow } = server, meant = headers['x-spot'];
  const code = names && meant && meant !== open ? 409 : server.refuses || 200;
  asked.push(`${url.replace('/api/', '')}${meant ? ` for ${meant}` : ''}`);
  if (code === 200 && url.endsWith('/spot')) server.open = server.builds;
  await wait(slow);
  return {
    ok: code === 200, status: code, headers: new Headers(names ? { 'x-spot': open } : {}), // (the name from before it was done)
    text: async () => (code === 409 ? MOVED : 'no'), json: async () => ({ state: 'done' }),
  };
};
const out = () => asked.splice(0);
const wrongSpot = { status: 409, detail: MOVED, gone: true };
let told = 0, over = null;
onOpenedElsewhere(() => { told++; return new Promise(done => { over = done; }); });

await api.save('before the first answer');
await api.save('K72');
assert.deepEqual(out(), ['save', 'save for a']);
// another window opens one: the page hears of it before it is told that nothing was saved
server.open = 'their';
await assert.rejects(api.save('K72').catch(e => { assert.equal(told, 1); throw e; }), wrongSpot);
// until the page has gone over to that one, what it asks is still about the spot before
await assert.rejects(api.solve({ max_iterations: 1 }), wrongSpot);
await assert.rejects(api.buildSpot(spot), wrongSpot);
assert.equal((await api.status()).state, 'done', 'what the page looks at on its way there is not refused');
assert.deepEqual([told, out()], [1, ['save for a', 'solve for a', 'spot for a', 'status']]);
over();
await wait(0);
await api.locks();
assert.deepEqual([told, out()], [1, ['locks for their']]);

// a spot that the page opens itself is no news, and nor is an answer to what it had asked before
server.slow = 20;
const late = api.status();
server.slow = 0;
await api.buildSpot(spot);
await api.status();
await late;
await api.exploit([], 0);
assert.deepEqual([told, out()], [1, ['status', 'spot for their', 'status', 'exploit for b']]);
// one that the server refuses leaves the old one open
Object.assign(server, { refuses: 400, builds: 'c' });
await assert.rejects(api.buildSpot(spot), { status: 400, gone: false });
server.refuses = 409; // and so does a lock while a solve runs
await assert.rejects(api.lock([], { kind: 'freeze' }, 'BB'), { status: 409, gone: false });
server.refuses = 0;
await api.stop();
assert.deepEqual([told, out()], [1, ['spot for b', 'lock for b', 'stop for b']]);
// any answer tells, also of something that has to do with no spot
server.open = 'their own again';
await api.presets();
assert.equal(told, 2);
over();
await wait(0);
// what fails for the spot before once the page shows another one: RETRY would do it to that one
Object.assign(server, { refuses: 500, slow: 20 });
const failed = assert.rejects(api.save('K72'), { status: 500, gone: true });
Object.assign(server, { open: 'one more', refuses: 0, slow: 0 });
await api.status();
over();
await failed;
assert.equal(told, 3);
// an older server names nothing (the page was open before GTOpen was started again with it)
server.names = false;
await api.save('K72');
server.refuses = 409;
await assert.rejects(api.lock([], { kind: 'freeze' }, 'BB'), { status: 409 });
assert.equal(told, 3);

// ----- the page (app.js): parts of it, where what a part names and this test does not is a function that does nothing -----
const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const part = (from, end = '\n}\n') => { const at = app.indexOf(from), to = app.indexOf(end, at) + end.length; assert.ok(at > 0 && to > at, from); return app.slice(at, to); };
const run = (page, code) => new Function('page', `with (page) { ${code} }`)(new Proxy(page, {
  has: (_, name) => name in page || !(name in globalThis),
  get: (_, name) => (name in page ? page[name] : name === Symbol.unscopables ? undefined : () => {}),
}));
const box = { classList: { contains: () => true, add() {}, toggle() {} }, dataset: {}, style: {}, set textContent(_) {}, get textContent() { return ''; } };
const did = [];
const gone = Object.assign(new Error(MOVED), { status: 409, gone: true });
const browser = { reset: () => did.push('reset'), reread: () => did.push('read again'), refresh: () => did.push('read'), onScreen: () => true, outdated: () => false, followSolve() {}, setPositions() {} };
const retry = { hidden: false, classList: { add: what => { retry.hidden = what === 'hidden'; } } };
const page = {
  $: id => (id === 'error-retry' ? retry : box), browser, document: { hidden: false }, serverLevel: 99, statusPollEpoch: 5, firstPoll: false, serverKeepsPositions: false,
  labCheckedFor: 'a flop', browseOpener: { target: 0.3 }, solveTarget: 0.3, trustDial: { update() {} }, state: { solved: true, saved: true, polling: null }, serverSays: null,
  api: { detectSpot: async () => { did.push('players'); }, status: async () => page.serverSays, locks: async () => { throw gone; } },
  toast: text => did.push(text), startPolling: () => did.push('status'), solveLeft: () => null, handsBusy: () => '', currentSpotRequest: () => spot,
  reportError: e => did.push(`not done: ${e.message}`), confirm: text => assert.fail(`asked: ${text}`),
};
const went = () => did.splice(0);

{
  let go;
  page.onOpenedElsewhere = f => { go = f; };
  run(page, part('onOpenedElsewhere(async', '\n});\n'));
  const way = async says => {
    Object.assign(page.state, { solved: true, saved: true });
    page.serverSays = says;
    const going = go();
    assert.deepEqual([did[0], page.statusPollEpoch > 5, browser.waiting], ['reset', true, true], 'at once: a status on its way is dropped, and so is a decision');
    page.lastFailure = { message: 'the disk is full', retry: () => assert.fail('saved the other spot') };
    retry.hidden = false;
    await going;
    assert.deepEqual([page.lastFailure, retry.hidden], [{ message: 'the disk is full', retry: null }, true], 'an error stays, without RETRY');
    return went();
  };
  const news = 'Another spot was opened in another window or by a program. Browse shows that one now.';
  assert.deepEqual(await way({ tree: {}, state: 'done', iteration: 300 }), ['reset', 'players', news, 'status']);
  assert.deepEqual([page.state.solved, page.state.saved], [true, false], 'solved there: no "solve done" here, and BUILD asks');
  assert.deepEqual([page.labCheckedFor, page.browseOpener, page.solveTarget], [null, null, null]);
  await way({ tree: {}, state: 'running', iteration: 20 });
  assert.equal(page.state.solved, false, 'followed to its end');
  await way({ tree: {}, state: 'ready', iteration: 0 });
  assert.equal(page.state.solved, false);
  // GTOpen was started again: nothing is open, and Browse says so itself
  assert.deepEqual(await way({ state: 'idle', iteration: 0 }), ['reset', 'players', 'status']);
}

// whoever comes back to this window looks once, unless the page asks already or opens something itself
{
  const look = run(page, `${part('function lookAgain()')} return lookAgain;`);
  const looks = more => { Object.assign(page, more.page); Object.assign(page.state, { polling: null, building: false, loading: false }, more.state); look(); return went().length; };
  assert.equal(looks({}), 1);
  for (const state of [{ polling: 7 }, { building: true }, { loading: true }]) assert.equal(looks({ state }), 0);
  assert.equal(looks({ page: { firstPoll: true } }), 0, 'the page is still finding out what is open');
  assert.equal(looks({ page: { firstPoll: false, document: { hidden: true } } }), 0);
  Object.assign(page.state, { polling: null, loading: false });
}

// another window goes on with the solve this page shows
{
  const poll = run(page, `${part('async function pollStatus(')} return pollStatus;`);
  const status = async (st, more) => { page.serverSays = { tree: {}, elapsed_secs: 1, exploit_pct: 0.2, history: [], ...st }; Object.assign(browser, more); await poll(page.statusPollEpoch); return went(); };
  browser.waiting = false;
  Object.assign(page.state, { solved: true, saved: true });
  assert.deepEqual(await status({ state: 'done', iteration: 300 }), [], 'as this page knows it');
  await status({ state: 'running', iteration: 20 });
  assert.deepEqual([page.state.solved, page.state.saved, page.solveTarget], [false, false, null]);
  assert.deepEqual(await status({ state: 'done', iteration: 500 }), ['solve done — exploitability 0.200% pot', 'read again']);
  // it began and ended between two looks
  assert.deepEqual(await status({ state: 'done', iteration: 700 }, { outdated: () => true }), ['read again']);
  browser.outdated = () => false;
  // a decision that was refused is read as soon as the page knows what is open
  assert.deepEqual(await status({ state: 'done', iteration: 700 }, { waiting: true }), ['read']);
}

// BUILD and LOAD ask about what they let go of: not about the spot before
{
  Object.assign(page.state, { built: true, solved: false, saved: false, running: false });
  const [buildTree, mayGo] = run(page, `${part('async function buildTree(')} ${part('async function mayGo(')} return [buildTree, mayGo];`);
  for (const ask of [buildTree, () => mayGo('loading a save')]) assert.deepEqual([await ask(), went()], [false, [`not done: ${MOVED}`]]);
}
// and RETRY is not offered: SAVE once more would write the other spot
{
  const at = { 'error-text': {}, 'error-retry': { classList: { toggle: (_, off) => { at.retry = !off; } } }, 'error-bar': { classList: { remove() {} } } };
  const report = run({ $: id => at[id], normalizeError: e => e, lastFailure: null }, `${part('function reportError(')} return reportError;`);
  report(new Error('the disk is full'), () => {});
  assert.equal(at.retry, true);
  report(gone, () => {});
  assert.deepEqual([at.retry, at['error-text'].textContent], [false, MOVED]);
}

// ----- Browse: a decision, and the best reply, that are not there any more are no errors (browse.js) -----
{
  const tab = new El('main');
  tab.id = 'view-browse';
  document.body.append(tab);
  const b = Object.assign(Object.create(Browser.prototype), {
    els: { matrix: { style: {} }, pot: {} }, path: [{ type: 'action', index: 0 }], line: [], view: null, _refreshGen: 0, _exploitGen: 0, live: {}, mode: 'exploit', player: 0,
    fail: e => did.push(e.message), recheck: () => did.push('what is open?'), renderEmptyState() {}, hideHandPop() {},
  });
  globalThis.fetch = async () => ({ ok: false, status: 409, headers: new Headers({ 'x-spot': 'new' }), text: async () => MOVED });
  onOpenedElsewhere(async () => {});
  Object.assign(server, { names: true, refuses: 0 });
  await b.refresh();
  assert.deepEqual([went(), b.waiting, b.loadingNode, b.path.length], [['what is open?'], true, false, 1]);
  await wait(0);
  globalThis.fetch = async () => ({ ok: false, status: 409, headers: new Headers({ 'x-spot': 'newer' }), text: async () => MOVED });
  await b.loadExploit();
  assert.deepEqual(went(), []);
  // a solve that has ended since the numbers on screen were read
  const since = (st, ended) => Browser.prototype.outdated.call({ live: { st, ended } });
  assert.deepEqual([since({ state: 'done', solves: 2 }, 1), since({ state: 'done', solves: 2 }, 2), since({ state: 'running', solves: 2 }, 1), since(null, 1), since({ state: 'done', solves: 2 }, null)],
    [true, false, false, false, false]);
}

console.log('two windows: ok');
