// Which scenario the Preflop Lab's list names (web/js/preflop_lab.js) on the
// page's own index.html against a small server made up here: the one a game was
// built from, also a tournament's, whose settings an opened game writes in
// another way. A cash game of the same numbers is not that tournament.
// node tools/test_lab_scenarios.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, wait } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught, and errors the page told of
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

const acts = [{ kind: 'fold', label: 'Fold', freq: 0.8 }, { kind: 'raise', label: 'Raise 2 bb', to: 2, freq: 0.2 }];
const first = { kind: 'action', actor: 0, actor_pos: 'SB', pot: 1.5, actions: acts };
const view = {
  ...first, positions: ['SB', 'BB'], live: [true, true], invested: [0.5, 1], reach: Array(169).fill(1), reach_prob: 1,
  strategy: acts.flatMap(a => Array(169).fill(a.freq)), locks: [], locks_moved: false, publication: { state: 'final', iteration: 0 },
  history: [{ ...first, chosen: null }],
};
const scenarios = [];
let built = null; // the game on the server
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0], sent = opt.body ? JSON.parse(opt.body) : null;
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (path === '/api/preflop/status') return reply(200, { state: 'idle', iteration: 0 });
  if (path === '/api/preflop/estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (path === '/api/preflop/spot') { built = sent; return reply(200, { nodes: 1000 }); }
  if (path === '/api/preflop/node') return reply(200, view);
  // (the engine writes the usual rate out)
  if (path === '/api/preflop/load') return reply(200, { config: { ...built, ...(built.icm ? { icm: { stack_off: 0.4, ...built.icm } } : {}) }, seats: built.positions.map(() => ({})), iteration: 0 });
  if (path === '/api/preflop/saves') return reply(200, ['a game']);
  if (path === '/api/preflop/capabilities') return reply(200, {});
  if (path === '/api/preflop/scenarios') return reply(200, scenarios);
  if (path === '/api/preflop/scenarios/save') { scenarios.push({ ...sent.scenario, name: sent.name }); return reply(200, { ok: true }); }
  if (path.startsWith('/api/preflop/')) return reply(200, []);
  return reply(404, { error: 'none' });
};
globalThis.confirm = () => true;

const { initPreflopLab } = await import('../web/js/preflop_lab.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initPreflopLab({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
initPreflopLab({ els, onExport() {}, onExport3() {}, toast(text, bad) { if (bad) lost.push(text); }, gotoSetup() {} });
await wait(50);

const panel = document.querySelector('.pfl-icm');
const set = async (e, value) => { e.value = value; await e.fire('input'); await e.fire('change'); };
const box = panel.querySelectorAll('input').find(e => e.type === 'checkbox');
const prizes = async on => { box.checked = on; await box.fire('change'); };
const pick = async (list, id) => set(panel.querySelectorAll('select')[list], id);
const named = () => els.preset.options.find(o => o.value === els.preset.value)?.textContent;
const save = async name => { globalThis.prompt = () => name; await els.scnSave.click(); await wait(20); };
/** BUILD GAME, then the page as a refresh or an opened save leaves it. */
const again = async () => { await els.build.click(); await wait(20); await set(els.savedSel, 'a game'); await els.loadGame.click(); await wait(20); };

// ----- a tournament -----
await again(); // (some game is there: the list goes by it from now on)
await set(els.stack, '20');
await set(els.rakePct, '5');
await prizes(true);
await save('final table');
assert.equal(named(), 'final table', 'the scenario just saved');
assert.ok(!els.scnDel.classList.contains('hidden'), 'which can be deleted');
await again();
assert.equal(named(), 'final table');

// ----- with bounties, one of them typed -----
await pick(1, 'pko');
await set(document.querySelector('.pfl-seat-stacks').querySelectorAll('input').at(-1), '3');
await save('final table with bounties');
await again();
assert.equal(named(), 'final table with bounties');

// ----- other prizes: another tournament -----
await set(panel.querySelector('textarea'), '60, 40');
await again();
assert.match(named(), /^Current game/);

// ----- the same table for chips -----
await prizes(false);
await set(els.rakePct, '5');
await again();
assert.match(named(), /^Current game/, 'no tournament');
await save('cash');
await again();
assert.equal(named(), 'cash');

assert.deepEqual(lost, []);
console.log('lab scenarios: ok');
process.exit(0);
