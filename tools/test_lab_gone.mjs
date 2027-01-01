// The Preflop Lab when the game it shows is no longer open, on the page's own
// index.html against a small server made up here: GTOpen was started again, or
// another window opened a game. The page says which in the chart's place,
// keeps the setup and the players on the seats, and builds the game again with
// SOLVE. It never does anything to the other window's game unasked.
// node tools/test_lab_gone.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, until, wait, words } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
const page = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

const SEATS = ['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
const acts = [{ kind: 'fold', label: 'Fold', freq: 0.8 }, { kind: 'raise', label: 'Raise 2.5 bb', to: 2.5, freq: 0.2 }];
function node(path) {
  const i = path.length, at = k => ({ kind: 'action', actor: k, actor_pos: SEATS[k], pot: 1.5, actions: acts });
  return {
    ...at(i), positions: SEATS, live: SEATS.map((_, k) => k >= i), invested: [0, 0, 0, 0, 0.5, 1], reach: Array(169).fill(1), reach_prob: 1,
    strategy: acts.flatMap(a => Array(169).fill(a.freq)), locks: [], locks_moved: false, can_undo: false, can_redo: false,
    publication: { state: 'final', iteration: 500 }, history: SEATS.slice(0, i + 1).map((_, k) => ({ ...at(k), chosen: path[k] ?? null })),
  };
}

// ----- the server: one game, or none -----
const FISH = { name: 'Fish', stats: { vpip: 50 }, rules: [] };
let open = null, config = null, games = 0;
const status = () => (open ? { ...open.status, game: open.id } : { state: '', game: '' });
const begin = (cfg, more = {}) => {
  open = { id: `run-${++games}`, cfg, status: { state: 'idle', iteration: 0, published_iteration: 0, hero: null, frozen: SEATS.map(() => false), ...more } };
};
const asked = [];  // [what, the game it names, its body]
globalThis.fetch = async (url, opt = {}) => {
  const [path, query = ''] = String(url).split('?'), what = path.replace('/api/preflop/', '');
  const meant = /(?:^|&)game=([^&]*)/.exec(query)?.[1], body = opt.body ? JSON.parse(opt.body) : null;
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (what === 'status') return reply(200, status());
  if (what === 'estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (what === 'capabilities') return reply(200, {});
  if (what === 'saves') return reply(200, ['mine']);
  if (what === 'saves/delete') return reply(200, { ok: true, freed: 1000 });
  if (what === 'profiles') return reply(200, ['Fish']);
  if (what === 'profiles/get') return reply(200, FISH);
  if (['archetypes', 'scenarios'].includes(what)) return reply(200, []);
  if (!path.startsWith('/api/preflop/')) return reply(404, { error: 'none' });
  const refuse = (code, text) => ({ ok: false, status: code, text: async () => text });
  if (what === 'action-evs') return refuse(404, 'none');
  if (what !== 'node') asked.push([what, meant, body]);
  if (meant !== undefined && meant !== (open?.id ?? 'none')) return refuse(410, 'the game on this page is no longer open');
  if (what === 'spot') { config = body; begin(body); return reply(200, { game: open.id, nodes: 1000 }); }
  if (!open) return refuse(400, 'no preflop game built yet');
  if (what === 'session') {
    return reply(200, { game: open.id, config: { ...open.cfg, positions: SEATS, posts: [0, 0, 0, 0, 0.5, 1] }, iteration: open.status.iteration, state: open.status.state,
      seats: SEATS.map((_, i) => ({ frozen: open.status.frozen[i], profile: null })), table_frozen: open.held || open.status.frozen });
  }
  if (what === 'node') return reply(200, node(body.path));
  if (what === 'solve') { open.status = { ...open.status, state: 'running' }; return reply(200, { ok: true }); }
  if (what === 'hero') {
    if (!open.status.iteration) return refuse(400, 'solve the table first');
    open.status.hero = body.seat;
    return reply(200, { ok: true });
  }
  if (what === 'save') return reply(200, { ok: true, iteration: open.status.iteration });
  return reply(200, { ok: true });
};
const over = iteration => { open.status = { ...open.status, state: 'done', iteration, published_iteration: iteration, gap_total: 0.004 }; };

const asks = [], said = [];
let answer = true;
globalThis.confirm = text => { asks.push(text); return answer; };
globalThis.prompt = () => 'mine';

const { initPreflopLab } = await import('../web/js/preflop_lab.js');
/** The page in a new window. */
async function start() {
  document.body.innerHTML = page;
  // the same boxes as app.js gives it
  const app = web('js/app.js'), from = app.indexOf('initPreflopLab({');
  const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
  const lab = initPreflopLab({ els, onExport() {}, onExport3() {}, toast: text => said.push(text), gotoSetup() {} });
  await wait(60);
  return { els, lab };
}
let { els, lab } = await start();
const told = () => (els.empty.classList.contains('hidden') ? '' : words(els.empty));
const button = () => els.empty.querySelector('button');
const seat = pos => els.modelBox.querySelectorAll('select')[SEATS.indexOf(pos)];
const last = what => asked.filter(a => a[0] === what).at(-1);
async function solve(rounds) {
  await els.solve.click();
  await until('the solve is seen running', () => !els.stop.classList.contains('hidden'));
  over(rounds);
  await until('its end is seen', () => els.stop.classList.contains('hidden'));
}

// ----- a game with a player on a seat and a hero -----
assert.match(told(), /^No game yet/);
els.players.value = '6';
await els.players.fire('change');
await els.build.click();
await wait(30);
assert.deepEqual(last('spot').slice(0, 2), ['spot', 'none'], 'nothing was open, as far as the page knows');
seat('BTN').value = 'saved:Fish';
await seat('BTN').fire('change');
seat('CO').value = 'frozen';
await wait(20);
els.hero.value = '5';
await els.hero.fire('change');
await solve(700);
await until('the hero follows the solve', () => last('hero')?.[2].seat === 5 && open.status.hero === 5);
for (const what of ['table', 'solve', 'hero']) assert.equal(last(what)[1], 'run-1', what);
await until('its chart is there', () => !els.grid.classList.contains('hidden'));

// ----- GTOpen is started again, and the user comes back to the page -----
const stack = els.stack.value;
open = null;
document.fire('visibilitychange');
await until('the page notices', () => /^GTOpen was started again/.test(told()));
assert.match(told(), /Press SOLVE to build and solve it again\.$/, 'it was not saved');
assert.ok(button().classList.contains('hidden') && els.grid.classList.contains('hidden'));
assert.equal(words(els.solve), 'SOLVE');
assert.ok(els.saveGame.disabled && els.applyBtn.disabled);
assert.match(words(document.getElementById('pfl-save-state')), /nothing built yet/);
assert.equal(els.stack.value, stack, 'the setup is still there');
asked.length = asks.length = 0;
await solve(400);
assert.equal(asks.length, 0, 'nothing is lost by it');
assert.deepEqual(asked.map(a => a[0]), ['spot', 'table', 'hero', 'solve', 'hero'], 'the hero has to wait for a solve again');
assert.deepEqual(asked[1][2].seats.map(s => s.profile?.name ?? null), [null, null, null, 'Fish', null, null]);
assert.ok(asked.slice(1).every(a => a[1] === open.id));
await until('the chart is back', () => !els.grid.classList.contains('hidden') && !told());

// started again behind the page's back: BUILD simply goes on
open = null;
answer = true;
asked.length = 0;
await els.build.click();
await wait(30);
assert.deepEqual(asked.filter(a => a[0] === 'spot').map(a => a[1]), ['run-2', 'none']);
assert.equal(open.id, 'run-3');

// a saved game can be opened again
await solve(300);
await els.saveGame.click();
await until('it is on disk', () => /saved$/.test(words(document.getElementById('pfl-save-state'))) && !/unsaved/.test(words(document.getElementById('pfl-save-state'))));
open = null;
lab.shown();
await until('the page notices', () => /or open your save “mine”\.\s*OPEN THE SAVE$/.test(told()));
// … as long as it is there
els.savedSel.value = 'mine';
await els.savedSel.fire('change');
await els.deleteGame.click();
await until('it is not offered any more', () => /build and solve it again\.$/.test(told()));

// ----- another window opens a game -----
await solve(300);
begin({ ...config, stack: 42 }, { state: 'done', iteration: 900, published_iteration: 900, gap_total: 0.003 });
const theirs = open.id;
await els.ribbon.querySelectorAll('.hist-chip')[1].click();
await until('the page notices', () => /^Another window opened a game/.test(told()));
// what the page is asked to do next leaves that game alone until the user agrees
answer = false;
asked.length = asks.length = 0;
await els.solve.click();
await wait(30);
assert.match(asks[0], /^Another window has a game open/);
assert.deepEqual([asked.length, open.id], [0, theirs]);
// it can be shown here
await button().click();
await until('it is shown', () => els.stack.value === '42' && !told() && !els.grid.classList.contains('hidden'));
assert.equal(open.id, theirs);

// ----- a window that never had a game, while another one opens one -----
open = null;
({ els, lab } = await start());
assert.match(told(), /^No game yet/);
begin({ ...config, stack: 43 }, { state: 'running', iteration: 5 });
const running = open.id;
answer = true;
await els.build.click();
await until('it says so', () => /^Another window has a game open/.test(told()));
assert.equal(open.id, running, 'the solve over there goes on');
asks.length = 0;
await els.build.click();
await until('built after all', () => open.id !== running);
assert.equal(asks.length, 1);

// ----- a reload in hero mode: the seat the user froze is told apart from those the hero holds -----
begin(config, { state: 'done', iteration: 900, published_iteration: 900, hero: 5, frozen: SEATS.map((_, i) => i !== 5) });
open.held = SEATS.map(pos => pos === 'CO');
({ els, lab } = await start());
await until('the seats are there', () => seat('CO')?.value === 'frozen');
assert.deepEqual(SEATS.map(pos => seat(pos).value), ['live', 'live', 'frozen', 'live', 'live', 'live']);

assert.deepEqual(lost, []);
console.log('lab game gone: ok');
process.exit(0);
