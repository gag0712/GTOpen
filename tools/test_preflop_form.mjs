// The Preflop Lab (web/js/preflop_lab.js) on the page's own index.html against
// a small server made up here: a box of the form that is half filled in, for
// the next game, holds up neither the solve that runs nor the ribbon.
// node tools/test_preflop_form.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, until, wait } from './mini_dom.mjs';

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
let status = { state: 'idle', iteration: 0 };
const lists = ['archetypes', 'profiles', 'scenarios', 'saves'].map(x => `/api/preflop/${x}`);
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0];
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (path === '/api/preflop/status') return reply(200, status);
  if (path === '/api/preflop/estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (path.startsWith('/api/preflop/spot')) return reply(200, { nodes: 1000 });
  if (path === '/api/preflop/node') return reply(200, node(JSON.parse(opt.body).path));
  if (path === '/api/preflop/solve') return reply(200, { ok: true });
  if (path === '/api/preflop/capabilities') return reply(200, {});
  if (lists.includes(path)) return reply(200, []);
  return reply(404, { error: 'none' });
};

const { initPreflopLab } = await import('../web/js/preflop_lab.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initPreflopLab({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
const errors = [];
initPreflopLab({ els, onExport() {}, onExport3() {}, toast: (text, bad) => { if (bad) errors.push(text); }, gotoSetup() {} });
await wait(50);
// a browser whose storage is full: what the page cannot note there is no reason to call the game not built
const { setItem } = localStorage;
localStorage.setItem = () => { throw new Error('The quota has been exceeded.'); };
await els.build.click();
await wait(20);
localStorage.setItem = setItem;
assert.deepEqual(errors, []);

// ----- a list that ends in a comma, while the solve runs -----
const later = document.querySelectorAll('#view-preflop input').find(x => (x.getAttribute('aria-label') || '').startsWith('4-bet and later multipliers; empty'));
const running = () => !els.stop.classList.contains('hidden');
status = { state: 'running', iteration: 40, published_iteration: 40, gap_total: 0.5 };
await els.solve.click();
await until('the solve is seen running', running);
later.value = '2.2,';
await later.fire('input');
await wait(1200);
status = { state: 'done', iteration: 700, published_iteration: 700, gap_total: 0.005 };
await until('its end is seen', () => !running());
assert.ok(!els.solve.classList.contains('hidden'));
later.value = '';
await later.fire('input');

// ----- an empty small blind, and a step in the ribbon -----
const steps = () => els.ribbon.children.length;
const before = steps();
els.smallBlind.value = '';
await els.ribbon.children.at(-1).querySelector('.hist-chip').click();   // Fold
await until('the next seat is there', () => steps() > before);

assert.deepEqual(lost, []);
console.log('preflop form: ok');
process.exit(0);
