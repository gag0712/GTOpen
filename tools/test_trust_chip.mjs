// What the player model's chip in the Browse LOCKS list says about trust the read (web/js/trust.js):
// also in a page that was just opened, and after LOAD, where no game of the Preflop Lab says which model it is.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, wait, words } from './mini_dom.mjs';

const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');
const { trustChipLabel, initTrust } = await import('../web/js/trust.js');
const { Browser } = await import('../web/js/browse.js');

assert.equal(trustChipLabel(null, null), 'trust 100%', 'an unset dial plays as 100%');
assert.equal(trustChipLabel(0, null), 'trust 0%');
assert.equal(trustChipLabel(0.4, null), 'trust 40%');
assert.equal(trustChipLabel(0.4, { running: false, current: 6, levels: [1, 0.9, 0.8, 0.7, 0.5, 0.25, 0], points: [] }), 'trust 40%',
  'a finished sweep shows the level again');
assert.equal(trustChipLabel(1, { running: true, current: 2, levels: [1, 0.9, 0.8, 0.7, 0.5, 0.25, 0], points: [] }), 'sweeping 3/7');

// ----- the server holds a solve with a model on for IP, from a save with the dial at 50% -----
let profile = [0, 14];
const hands = (c1, c2) => ({ hands: [{ c1, c2, weight: 1, reach: 1, eq: 0.5, ev: 30, strategy: [0.5, 0.5], evs: [30, 30] }], equity: 0.5, ev: 30, eqr: 1 });
const root = {
  node_type: 'action', street: 0, player: 0, board: ['Ks', '7h', '2d'], pot: 60, put: [0, 0], locked: false, history: [],
  actions: [{ kind: 'check', label: 'Check' }, { kind: 'bet', label: 'Bet 30', amount: 30 }], players: [hands(0, 1), hands(4, 5)],
};
globalThis.fetch = async url => {
  const path = String(url).split('?')[0];
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  if (path === '/api/node') return reply(200, root);
  if (path === '/api/locks') return reply(200, profile[1] ? ['profile: river c-bet 40%'] : []);
  if (path === '/api/locks/list') return reply(200, { locks: [], profile });
  if (path === '/api/locks/history') return reply(200, { undo: [], redo: [], profile_players: profile[1] ? [1] : [] });
  return reply(404, { error: 'none' });
};
// Browse and the dial, as app.js puts them together
const app = web('js/app.js'), from = app.indexOf('new Browser({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('}, {', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
delete els.eqCanvas; // (there is nothing to draw on here)
const b = new Browser(els, { onError: e => { throw e; } });
const panel = document.getElementById('trust-panel');
const dial = initTrust(panel, {
  toast() {}, startSweep() {}, villain: () => b.villainLocked, posLabel: p => b.posLabel(p),
  anchor: () => document.querySelector('.lb-chip.model'), onChange: () => b.renderLocksBar(),
});
b.onVillainLocksChange = () => dial.refresh();
b.modelDial = () => dial.chip();
b.onModelChip = () => dial.toggle();
const bar = () => words(b.locksBar), read = async () => { await b.refresh(); await wait(10); };

const readout = { trust: 0.5, hero: 0, villain: 1, hero_ev_vs_read: 41.23, hero_ev_vs_mixture: 38, villain_best_response_ev: 33.5, hero_worst_case_ev: 26.5, exploitability: 0.1 };
const loaded = { state: 'done', iteration: 120, trust: 0.5, trust_readout: readout, trust_sweep: null, spot_request: { starting_pot: 60 } };
dial.update(loaded);
await read();
assert.match(bar(), /IP · every decision · plays like a player model · trust 50% ▾/, 'the level is there with the first decision a page reads, without the model\'s name');
const chip = () => document.querySelector('.lb-chip.model .lb-go');
await chip().click();
assert.equal(chip().getAttribute('aria-expanded'), 'true');
assert.equal(panel.querySelector('.trust-slider').value, '50');
assert.match(words(panel), /EV vs the read 41\.2 · worst case 26\.5 chips at 50%, pot 60\.0/, 'and so is what it buys and costs');
// it says what the EVs are counted in: with payouts prize money, and the same numbers can come from another spot
for (const [game, says] of [[{ icm: { payouts: [50, 50] } }, /41\.23 · worst case 26\.50 bb of prize money at 50%/], [{ side_gains: [[1, -1], [-1, 1]] }, /41\.23 .* bb, with the side game at 50%/],
  [{ seven_deuce: { gain: 15, pay: 5 } }, /41\.23 .* bb, with the 7-2 prize at 50%/], [{ icm: { payouts: [1] } }, /41\.2 .* chips at 50%/], [{}, /41\.2 .* chips at 50%/]]) {
  dial.update({ ...loaded, spot_request: { starting_pot: 60, ...game } });
  assert.match(words(panel), says);
}
await chip().click();
assert.ok(panel.classList.contains('hidden'));

// where the Lab knows the model, it has its name
b.preflop = { villains: { oop: null, ip: { name: 'Nit' } } };
b.renderLocksBar();
assert.match(bar(), /IP = Nit · trust 50% ▾/);

// another save is loaded in this page, without the dial, and one with it again
for (const [trust, says] of [[null, /plays like a player model · trust 100% ▾/], [0.25, /plays like a player model · trust 25% ▾/]]) {
  b.reset();
  dial.update({ ...loaded, trust, trust_readout: null });
  await read();
  assert.match(bar(), says);
}
// and one without a model
profile = [0, 0];
b.reset();
dial.update({ ...loaded, trust: null, trust_readout: null });
await read();
assert.equal(bar(), '');
assert.equal(dial.chip(), null);

console.log('test_trust_chip: ok');
process.exit(0);
