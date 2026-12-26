// The numbers before the flop in the Preflop Lab's model editor
// (web/js/preflop_lab.js) on the page's own index.html against a small server
// made up here. An empty box shows the number it stands for, and none where
// the answer goes by the size; a number that is not used says what it needs.
// node tools/test_lab_editor.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { El, reply, until, wait } from './mini_dom.mjs';

El.prototype.showModal = function () { this.open = true; };
El.prototype.close = function () { this.open = false; };
const lost = [];   // rejections nobody caught, and errors the page told of
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

const SEATS = ['BTN', 'SB', 'BB'];
const acts = [{ kind: 'fold', label: 'Fold', freq: 0.8 }, { kind: 'raise', label: 'Raise 2.5 bb', to: 2.5, freq: 0.2 }];
const first = { kind: 'action', actor: 0, actor_pos: 'BTN', pot: 1.5, actions: acts };
const view = {
  ...first, positions: SEATS, live: [true, true, true], invested: [0, 0.5, 1], reach: Array(169).fill(1), reach_prob: 1,
  strategy: acts.flatMap(a => Array(169).fill(a.freq)), locks: [], locks_moved: false, publication: { published_iteration: 700 },
  history: [{ ...first, chosen: null }],
};
const some = share => Array(169).fill(share);
const chart = () => ({ call: some(0.1), raise: some(0.1), jam: some(0), raise_size: 'min' });
const TAG = { name: 'TAG', stats: { vpip: 24, pfr: 19, threebet: 8, fold_to_3bet: 55, squeeze: 6, fourbet: null, flatten: 0.2, raise_size: 'min', cont_vs_raise: null } };
let status = { state: 'idle', iteration: 0 };
const asked = []; // the numbers ranges were asked for
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0], sent = opt.body ? JSON.parse(opt.body) : null;
  if (path === '/api/version') return reply(200, { version: '1', server_level: 0 });
  if (path === '/api/preflop/status') return reply(200, status);
  if (path === '/api/preflop/estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (path.startsWith('/api/preflop/spot')) return reply(200, { nodes: 1000 });
  if (path === '/api/preflop/node') return reply(200, view);
  if (path === '/api/preflop/solve') { status = { state: 'running', iteration: 0, published_iteration: 0, gap_total: 0.01 }; return reply(200, { ok: true }); }
  if (path === '/api/preflop/capabilities') return reply(200, {});
  if (path === '/api/preflop/archetypes') return reply(200, [TAG]);
  if (path === '/api/preflop/generate') {
    asked.push(sent.stats);
    return reply(200, {
      profile: { name: sent.name, buckets: Array.from({ length: 5 }, chart), response: { source_stats: sent.stats, usual_prices: { raise: 0.38 } } },
      implied: { vpip: 24, pfr: 19, threebet: 8, cont_vs_raise: 16, cont_vs_3bet: 45 },
    });
  }
  if (path.startsWith('/api/preflop/')) return reply(200, []);
  return reply(404, { error: 'none' });
};

const { initPreflopLab } = await import('../web/js/preflop_lab.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initPreflopLab({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
initPreflopLab({ els, onExport() {}, onExport3() {}, toast(text, bad) { if (bad) lost.push(text); }, gotoSetup() {} });
await wait(50);
await els.solve.click();
await until('the solve is seen running', () => !els.stop.classList.contains('hidden'));
status = { state: 'done', iteration: 700, published_iteration: 700, accuracy_iteration: 700, gap_total: 0.004 };
await until('its end is seen', () => els.stop.classList.contains('hidden'));

const seat = els.modelBox.querySelector('select');
seat.value = 'arch:0';
await seat.fire('change');
await els.modelBox.querySelectorAll('button').find(b => b.textContent === 'edit').click();
const box = id => document.getElementById(id);
const line = () => document.querySelector('.pfl-model-manager-status').textContent;
/** Types in a box and leaves it; what the ranges are then made from. */
async function type(id, value) {
  const before = asked.length;
  box(id).value = value;
  box(id).fire('input');
  box(id).fire('change');
  await until('new ranges', () => asked.length > before);
  return asked.at(-1);
}
// ----- empty boxes -----
const derived = id => !box(id).closest('label').querySelector('.pfe-derived')?.hidden;
assert.match(box('pfe-fvr').placeholder, /84\.4/, '100 - 0.65 x 24');
assert.ok(derived('pfe-fvr') && derived('pfe-fsq'));
assert.ok(!box('pfe-fvrb').placeholder, 'they fold more to a big raise, how much more goes by the size');
assert.doesNotMatch(box('pfe-buckets').querySelector('[data-b="2"]').dataset.tip, /every open size/);
await type('pfe-fsq', '80');
assert.ok(!derived('pfe-fsq'), 'a typed number is not a derived one');

// ----- a number for big raises: with its size, and beside one for the others -----
const needs = box('pfe-fvrb-needs');
assert.ok(needs.hidden);
let stats = await type('pfe-fvrb', '90');
assert.equal(stats.cont_vs_raise_bands, null);
assert.equal(needs.textContent, 'not used without its size');
assert.ok(!needs.hidden);
stats = await type('pfe-fvrthr', '5');
assert.equal(stats.cont_vs_raise_bands, null);
assert.equal(needs.textContent, 'not used without \u201cfold vs raise\u201d');
stats = await type('pfe-fvr', '85');
assert.deepEqual(stats.cont_vs_raise_bands, [[4.99, 15], [999, 10]]);
assert.ok(needs.hidden);
stats = await type('pfe-fvr', '');
assert.equal(stats.cont_vs_raise_bands, null);
assert.ok(!needs.hidden);
stats = await type('pfe-fvrb', '');
assert.ok(needs.hidden, 'empty again: they react to the size like most do');

assert.deepEqual(lost, []);
console.log('lab editor: ok');
process.exit(0);
