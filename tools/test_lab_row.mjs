// The row between the Preflop Lab's strip and its chart (web/js/preflop_lab.js) on the page's own
// index.html against a small server made up here: what stands in it at each kind of spot, and that a
// spot says one thing at a time about how far its numbers can be trusted.
// node tools/test_lab_row.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, until, wait, words } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught, and errors the page told of
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

const SEATS = ['BTN', 'SB', 'BB'];
const game = { converged: false, locks: [], moved: false, undo: false, limps: 0.1, note: null };
function node(path) {
  const acts = [['fold', 'Fold', 0.7 - game.limps], ['call', 'Call 1', game.limps], ['raise', 'Raise 2.5', 0.3]].map(([kind, label, freq]) => ({ kind, label, freq, to: kind === 'raise' ? 2.5 : 1 }));
  const at = k => ({ kind: 'action', actor: k, actor_pos: SEATS[k], pot: 1.5, actions: acts });
  const history = SEATS.slice(0, path.length + 1).map((_, k) => ({ ...at(k), chosen: path[k] ?? null }));
  const all = {
    positions: SEATS, live: [true, true, true], invested: [0, 0.5, 1], locks: game.locks, locks_moved: game.moved, can_undo: game.undo, can_redo: false,
    publication: { published_iteration: 60, accuracy_iteration: 50, gap_total: 0.02, converged: game.converged }, history,
    model_evidence: { kind: 'measured', label: 'a sample', summary: 'as counted', details: [] },
  };
  if (path.length === 3) {
    return { ...all, kind: 'pot_share', pot: 7.5, spr: 13, exportable3: true, reaches_all: SEATS.map(() => Array(169).fill(1)),
      history: [...history, { kind: 'pot_share', pot: 7.5, actions: [], chosen: null }] };
  }
  return { ...at(path.length), ...all, reach: Array(169).fill(1), reach_prob: 1, strategy: acts.flatMap(a => Array(169).fill(a.freq)), ...(game.note && { strategy_note: game.note }) };
}
const status = { game: 'g-1', state: 'done', iteration: 60, published_iteration: 60, accuracy_iteration: 50, gap_total: 0.02 };
const config = { positions: SEATS, stack: 40, posts: [0, 0.5, 1], ante: 0, limp: true, open_raises: [2.5], raise_mults: [3], max_raises: 3, add_allin: false,
  rake_pct: 0, rake_cap: 0, no_flop_no_drop: true, realization: 'leafnet' };
const lists = ['archetypes', 'profiles', 'scenarios', 'saves'].map(x => `/api/preflop/${x}`);
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0];
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (path === '/api/preflop/session') return reply(200, { game: 'g-1', config, seats: SEATS.map(() => ({ frozen: false, profile: null })), iteration: 60, state: 'done', locks: game.locks });
  if (path === '/api/preflop/status') return reply(200, status);
  if (path === '/api/preflop/estimate') return reply(200, { ok: true, nodes: 1000, mem_bytes: 1e6 });
  if (path === '/api/preflop/node') return reply(200, node(JSON.parse(opt.body).path));
  if (path === '/api/preflop/capabilities') return reply(200, {});
  if (path === '/api/preflop/action-evs') return reply(200, { evs: Array(3 * 169).fill(0.1), zero: Array(169).fill(0), iteration: 60 });
  if (lists.includes(path)) return reply(200, []);
  return reply(404, { error: 'none' });
};

const { initPreflopLab } = await import('../web/js/preflop_lab.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initPreflopLab({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
initPreflopLab({ els, onExport() {}, onExport3() {}, toast(text, bad) { if (bad) lost.push(text); }, gotoSetup() {} });

const main = document.querySelector('.pfl-main'), row = main.querySelector('.pfl-nodehead');
const seen = e => { for (let n = e; n && n !== main; n = n.parentElement) if (n.classList.contains('hidden')) return false; return true; };
/** What a reader sees in the row, from the left: the names of its buttons and tags. */
const inRow = () => row.querySelectorAll('button, .pfl-state').filter(e => seen(e) && !e.closest('.view-menu')).map(e => (e.className.includes('warning') ? '!' : words(e)));
const shows = (what, ...list) => until(what, () => JSON.stringify(inRow()) === JSON.stringify(list)).catch(e => { assert.deepEqual(inRow(), list, e.message); });
const TOOLS = ['node locking', '⧉ copy range ▾'];
/** To a decision of the line, and there anew. */
const go = async (k, action) => { await els.ribbon.querySelectorAll('.hist-seg')[k].querySelectorAll('.hist-chip')[action].click(); await wait(30); };

// ----- a decision of a solve that has not reached its target -----
await shows('the first decision', 'STRAT', 'EV', 'PREVIEW', 'Evidence', ...TOOLS);
assert.match(els.preview.dataset.tip, /can still move.*\nPreview · iteration 60 · gap 0\.0200 bb measured at iteration 50\.$/);
assert.equal(words(els.nodeTitle), 'BTN to act — first to act', 'who acts stands over the row, with what each seat has in');
assert.equal(words(els.seats), 'BTN 0.0 SB 0.5 BB 1.0');
// nothing between the row and the chart while there is neither a lock nor a step back
assert.ok(els.locks.classList.contains('hidden'));

// ----- at its target: no word is needed -----
game.converged = true;
await go(0, 2);
await shows('a finished solve', 'STRAT', 'EV', 'Evidence', ...TOOLS);

// ----- a line that is not solved: the warning and its steps, which open under the row -----
game.limps = 0.0002;
await go(1, 1);
await shows('a line nobody takes', 'STRAT', 'EV', '!', 'How to study this line', 'Evidence', ...TOOLS);
await row.querySelector('.pfl-study-open').click();
assert.equal(row.nextElementSibling.id, 'pfl-study');
assert.ok(seen(row.nextElementSibling));
game.limps = 0.1;

// ----- after a change of the locks OLD SOLVE stands there instead of PREVIEW -----
Object.assign(game, { converged: false, locks: [{ path: [], seat: 0, kind: 'range', history: node([]).history }], moved: true, undo: true });
await go(0, 0);
await shows('locks that nobody has adjusted to', 'STRAT', 'EV', 'OLD SOLVE', 'RE-SOLVE', 'Evidence', ...TOOLS);
assert.ok(!els.locks.classList.contains('hidden'));
await els.ribbon.querySelector('.hist-seg').click();
await shows('the locked decision', 'STRAT', 'EV', 'OLD SOLVE', 'RE-SOLVE', 'Evidence', 'node locking locked', TOOLS[1]);
Object.assign(game, { locks: [], moved: false, undo: false });

// ----- the flop: whose range it is, and nothing to lock -----
await go(0, 2);
await go(1, 1);
await go(2, 1);
await shows('the flop', 'BTN', 'SB', 'BB', 'PREVIEW', 'Evidence', TOOLS[1]);
assert.match(words(els.nodeTitle), /^FLOP: BTN vs SB vs BB · pot 7\.5 bb · SPR 13\.0$/);
assert.ok(els.modeSeg.classList.contains('hidden'));

// ----- no chart: nothing that belongs to one -----
game.note = 'No strategy was solved here.';
await go(0, 0);
await shows('a spot without a chart', 'PREVIEW', 'Evidence');
assert.ok(els.grid.classList.contains('hidden'));

assert.deepEqual(lost, []);
console.log('lab row: ok');
process.exit(0);
