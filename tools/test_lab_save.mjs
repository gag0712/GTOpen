// The Preflop Lab's SAVE (web/js/preflop_lab.js) on the page's own index.html
// against a small server made up here: a solve that is begun while the file is
// still being written is not in it, so the game is not called saved and
// loading another one asks first. Its name is that of the solved game, not of
// what the form holds.
// node tools/test_lab_save.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, until, wait, words } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

const SEATS = ['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
const acts = [{ kind: 'fold', label: 'Fold', freq: 0.8 }, { kind: 'raise', label: 'Raise 2.5 bb', to: 2.5, freq: 0.2 }];
function node(path) {
  const i = path.length, at = k => ({ kind: 'action', actor: k, actor_pos: SEATS[k], pot: 1.5, actions: acts });
  return {
    ...at(i), positions: SEATS, live: SEATS.map((_, k) => k >= i), invested: [0, 0, 0, 0, 0.5, 1], reach: Array(169).fill(1), reach_prob: 1,
    strategy: acts.flatMap(a => Array(169).fill(a.freq)), locks: [], locks_moved: false, publication: { state: 'final', iteration: 500 },
    history: SEATS.slice(0, i + 1).map((_, k) => ({ ...at(k), chosen: path[k] ?? null })),
  };
}
let status = { state: 'idle', iteration: 0 }, write = 0;
const over = (iteration, gap_total) => ({ state: 'done', iteration, published_iteration: iteration, gap_total });
const lists = ['archetypes', 'profiles', 'scenarios'].map(x => `/api/preflop/${x}`);
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0];
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (path === '/api/preflop/status') return reply(200, status);
  if (path === '/api/preflop/estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (path.startsWith('/api/preflop/spot')) return reply(200, { nodes: 1000 });
  if (path === '/api/preflop/node') return reply(200, node(JSON.parse(opt.body).path));
  if (path === '/api/preflop/solve') { status = { state: 'running', iteration: status.iteration, published_iteration: status.iteration, gap_total: 0.01 }; return reply(200, { ok: true }); }
  if (path === '/api/preflop/save') { const { iteration } = status; await wait(write); return reply(200, { ok: true, iteration }); }
  if (path === '/api/preflop/saves') return reply(200, ['old game']);
  if (path === '/api/preflop/capabilities') return reply(200, {});
  if (lists.includes(path)) return reply(200, []);
  return reply(404, { error: 'none' });
};
const asks = [];
globalThis.confirm = text => { asks.push(text); return false; };
let offered = '';
globalThis.prompt = (text, name) => { offered = name; return 'mine'; };

const { initPreflopLab } = await import('../web/js/preflop_lab.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initPreflopLab({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
initPreflopLab({ els, onExport() {}, onExport3() {}, toast() {}, gotoSetup() {} });
await wait(50);
const stack = els.stack.value, built = `${els.players.value}-max ${stack}bb`;
await els.build.click();
await wait(20);
const running = () => !els.stop.classList.contains('hidden');
/** SOLVE, and its end after `rounds` rounds in all. */
async function solve(rounds) {
  await els.solve.click();
  await until('the solve is seen running', running);
  status = over(rounds, 0.005);
  await until('its end is seen', () => !running());
}
const chip = () => words(document.getElementById('pfl-save-state'));
const loadAnother = async () => { asks.length = 0; els.savedSel.value = 'old game'; await els.savedSel.fire('change'); await wait(20); return asks.length; };

// ----- saved, and nothing happened since -----
await solve(700);
assert.match(chip(), /unsaved/);
els.stack.value = '77'; // a game nobody has built yet
await els.stack.fire('input');
await els.saveGame.click();
await until('it is on disk', () => /^mine · iter 700 · saved/.test(chip()));
assert.equal(offered, `${built} iter700`, 'the name is of the game that was solved');
els.stack.value = stack;
await els.stack.fire('input');

// ----- solved on while the file is written -----
write = 600;
els.saveGame.click();
await wait(50);
await solve(1400);
await wait(700);
assert.equal(chip(), `${built} · iter 1400 · unsaved`, 'the rounds since are not in the file');
assert.equal(await loadAnother(), 1, 'loading another game asks before it drops them');

assert.deepEqual(lost, []);
console.log('lab save: ok');
process.exit(0);
