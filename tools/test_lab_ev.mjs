// The EVs on the Preflop Lab's chart (web/js/preflop_lab.js) on the page's own
// index.html against a small server made up here: they are kept while one walks
// the line, and asked for again once another window has locked or solved on.
// (Their numbers and words: tools/test_preflop_ev.mjs.)
// node tools/test_lab_ev.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, until, wait } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught, and errors the page told of
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

const SEATS = ['BTN', 'SB', 'BB'];
let status = { state: 'idle', iteration: 0 };
const game = { gap: 0.004, locks: [], raises: 0.2, ev: 1 }; // what both windows see
const asked = []; // the decisions whose EVs were asked for
function node(path) {
  const acts = [{ kind: 'fold', label: 'Fold', freq: 1 - game.raises }, { kind: 'raise', label: 'Raise 2.5 bb', to: 2.5, freq: game.raises }];
  const at = k => ({ kind: 'action', actor: k, actor_pos: SEATS[k], pot: 1.5, actions: acts });
  return {
    ...at(path.length), positions: SEATS, live: [true, true, true], invested: [0, 0.5, 1], reach: Array(169).fill(1), reach_prob: 1,
    strategy: acts.flatMap(a => Array(169).fill(a.freq)), locks: game.locks, locks_moved: false,
    publication: { published_iteration: 700, accuracy_iteration: 700, gap_total: game.gap },
    history: SEATS.slice(0, path.length + 1).map((_, k) => ({ ...at(k), chosen: path[k] ?? null })),
  };
}
const lists = ['archetypes', 'profiles', 'scenarios', 'saves'].map(x => `/api/preflop/${x}`);
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0];
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (path === '/api/preflop/status') return reply(200, status);
  if (path === '/api/preflop/estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (path.startsWith('/api/preflop/spot')) return reply(200, { nodes: 1000 });
  if (path === '/api/preflop/node') return reply(200, node(JSON.parse(opt.body).path));
  if (path === '/api/preflop/solve') { status = { state: 'running', iteration: 0, published_iteration: 0, gap_total: 0.01 }; return reply(200, { ok: true }); }
  if (path === '/api/preflop/capabilities') return reply(200, {});
  if (path === '/api/preflop/action-evs') {
    asked.push(JSON.parse(opt.body).path.join());
    return reply(200, { evs: [0, game.ev].flatMap(ev => Array(169).fill(ev)), zero: Array(169).fill(0), iteration: 700 });
  }
  if (lists.includes(path)) return reply(200, []);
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
status = { state: 'done', iteration: 700, published_iteration: 700, accuracy_iteration: 700, gap_total: game.gap };

const aces = () => els.grid.querySelector('.cell')?.dataset.tip || '';
const reads = (percent, ev) => until(`aces raise ${percent} for ${ev}`, () => aces().includes(`${percent}  ${ev} bb`));
/** To the next decision and back to the first. */
async function thereAndBack() {
  await els.ribbon.querySelectorAll('.hist-chip')[1].click();
  await until('the next decision', () => asked.includes('1'));
  await els.ribbon.querySelector('.hist-seg').click();
}
await reads('20.0%', '+1.00');
await thereAndBack();
await reads('20.0%', '+1.00');
assert.deepEqual(asked, ['', '1'], 'kept while the game is the same');

// ----- another window solves on -----
Object.assign(game, { gap: 0.002, raises: 0.3, ev: 2 });
await thereAndBack();
await reads('30.0%', '+2.00');

// ----- and locks a decision -----
Object.assign(game, { locks: [{ path: [1], seat: 1, kind: 'range', history: node([1]).history }], ev: 3 });
await thereAndBack();
await reads('30.0%', '+3.00');

assert.deepEqual(lost, []);
console.log('lab EV: ok');
process.exit(0);
