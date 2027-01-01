// Which scenario the Preflop Lab's list names (web/js/preflop_lab.js) on the
// page's own index.html against a small server made up here: the one a game was
// built from, also a tournament's, whose settings an opened game writes in
// another way. A cash game of the same numbers is not that tournament. The seats
// that may limp or cold call are part of it, and go to the engine as they are lit.
// So is a table where nobody posts a blind.
// node tools/test_lab_scenarios.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, wait, words } from './mini_dom.mjs';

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
const load = async () => { await set(els.savedSel, 'a game'); await els.loadGame.click(); await wait(20); };
/** BUILD GAME, then the page as a refresh or an opened save leaves it. */
const again = async () => { await els.build.click(); await wait(20); await load(); };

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

// ----- the seats that may limp or call a raise cold -----
const six = '6-max 100bb low-stakes: limps + 5% rake';
const pickScenario = name => set(els.preset, els.preset.options.find(o => o.textContent === name).value);
const seat = (row, name) => row.querySelectorAll('button').find(b => b.textContent === name);
const lit = row => row.querySelectorAll('button').filter(b => b.classList.contains('active')).map(b => b.textContent).join(' ');
/** A click on a tick box, which ends the dash of "some of them" too. */
const tick = async (e, on) => { Object.assign(e, { checked: on, indeterminate: false }); await e.fire('change'); };
await pickScenario(six);
await again();
assert.equal(named(), six);
assert.deepEqual([built.limp, built.no_limp_seats, built.no_cold_call_seats, built.limper_extra], [true, undefined, undefined, 1]);
const blockers = () => [built.card_removal, built.folded_cards, words(document.getElementById('pfl-model-strip')).match(/(no )?blockers( \+ folded cards)?/)?.[0]];
assert.deepEqual(blockers(), [true, true, 'blockers + folded cards']);
await tick(els.limps, false);
for (const name of ['HJ', 'CO']) await seat(els.coldCallSeats, name).click();
await save('nobody limps');
assert.equal(named(), 'nobody limps');
await again();
assert.deepEqual([built.limp, built.no_limp_seats, built.no_cold_call_seats, built.limper_extra], [false, undefined, [1, 2], undefined]);
assert.equal(named(), 'nobody limps', 'what a raise over a limper adds does not count without limps');
await seat(els.limpSeats, 'SB').click();
await save('only the small blind limps');
await again();
assert.deepEqual([built.limp, built.no_limp_seats, built.no_cold_call_seats], [true, [0, 1, 2, 3], [1, 2]]);
assert.equal(named(), 'only the small blind limps');
// the form says what the opened game has, whatever was lit before
await seat(els.limpSeats, 'BTN').click();
await seat(els.coldCallSeats, 'CO').click();
assert.deepEqual([lit(els.limpSeats), lit(els.coldCallSeats)], ['BTN SB', 'CO BTN SB BB']);
await load();
assert.deepEqual([lit(els.limpSeats), lit(els.coldCallSeats)], ['SB', 'BTN SB BB']);
assert.equal(named(), 'only the small blind limps');
// so does a scenario that is picked, one from before the seats too
await pickScenario(six);
assert.deepEqual([lit(els.limpSeats), lit(els.coldCallSeats)], ['UTG HJ CO BTN SB', 'HJ CO BTN SB BB']);
await pickScenario('only the small blind limps');
assert.deepEqual([lit(els.limpSeats), lit(els.coldCallSeats)], ['SB', 'BTN SB BB']);
for (const row of [els.limpSeats, els.coldCallSeats]) {
  await seat(row, 'CO').click();
  await again();
  assert.match(named(), /^Current game/, 'another seat may call');
  await seat(row, 'CO').click();
  await again();
  assert.equal(named(), 'only the small blind limps');
}

// who can at all follows the blinds and a straddle as they are typed
const names = row => row.querySelectorAll('button').map(b => b.textContent).join(' ');
await set(els.smallBlind, '1');
assert.equal(names(els.limpSeats), 'UTG HJ CO BTN', 'a small blind of 1 bb has nothing to call');
await set(els.smallBlind, '0.5');
await set(els.straddleType, 'utg');
assert.deepEqual([names(els.limpSeats), names(els.coldCallSeats)], ['HJ CO BTN SB BB', 'UTG CO BTN SB BB']);
await set(els.straddleType, 'none');
assert.deepEqual([names(els.limpSeats), names(els.coldCallSeats)], ['UTG HJ CO BTN SB', 'HJ CO BTN SB BB']);
// no limps, no limpers: the box with what a raise over one adds is grey
const perLimper = document.querySelectorAll('input').find(e => /for each limper/.test(e.getAttribute('aria-label')));
await tick(els.limps, false);
assert.ok(perLimper.disabled);
await tick(els.limps, true);
assert.ok(!perLimper.disabled);

// ----- nobody posts a blind and everyone pays an ante: both blinds at 0 -----
const lines = () => [els.anteBy.value, els.straddleType.value, lit(els.limpSeats), lit(els.coldCallSeats)];
await pickScenario(six);
await set(els.ante, '1');
await set(els.anteBy, 'bb');
await tick(els.limps, false);
await seat(els.limpSeats, 'SB').click();
await tick(els.coldCalls, false);
await seat(els.coldCallSeats, 'BB').click();
// one blind at 0 changes nothing yet, and BUILD says what is missing
await set(els.smallBlind, '0');
assert.deepEqual(lines(), ['bb', 'none', 'SB', 'BB']);
await els.build.click();
assert.match(lost.pop(), /set both blinds to 0/);
await set(els.bigBlind, '0');
// everyone pays the ante, no seat has anything to limp for, and there is no big blind to call
assert.deepEqual(lines(), ['each', 'none', '', '']);
assert.ok([els.anteBy, els.limps, els.straddleType].every(e => e.disabled) && !els.coldCalls.disabled);
assert.equal(els.limpSeats.querySelectorAll('span').length, 6);
const grey = () => els.anteBy.closest('label').classList.contains('pfl-off');
assert.ok(grey(), 'nobody to choose');
// the lists of stacks and of sizes by seat have the other names too
const lists = () => ['pfl-position-sizes pfl-seat-stacks', 'pfl-position-sizes'].map(c => {
  const text = ` ${words([...document.querySelectorAll('.pfl-position-sizes')].find(e => e.className === c))} `;
  return [' UTG1 ', ' SB '].map(name => text.includes(name));
});
assert.deepEqual(lists(), [[true, false], [true, false]]);
// the small blind first and then the big one: all is as it was, and the box is 1 whatever is typed
await set(els.smallBlind, '0.5');
await set(els.bigBlind, '2');
assert.deepEqual([els.bigBlind.value, ...lines()].map(String), ['1', 'bb', 'none', 'SB', 'BB']);
assert.ok(![els.anteBy, els.limps, els.straddleType].some(e => e.disabled) && !grey());
assert.deepEqual(lists(), [[false, true], [false, true]]);

await set(els.smallBlind, '0');
await set(els.bigBlind, '0');
await tick(els.coldCalls, true);
await save('boot game');
assert.equal(named(), 'boot game');
await again();
assert.deepEqual([built.positions, built.posts, built.ante], [['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BTN'], [0, 0, 0, 0, 0, 0], 1]);
assert.deepEqual([built.limp, built.bb_ante, built.limper_extra, built.utg_straddle, built.no_cold_call_seats], [false, undefined, undefined, undefined, undefined]);
assert.deepEqual([named(), els.smallBlind.value, els.bigBlind.value].map(String), ['boot game', '0', '0']);
assert.ok(els.anteBy.disabled && els.limps.disabled);
// a seat that only this table has counts too
await seat(els.coldCallSeats, 'UTG1').click();
await again();
assert.deepEqual([built.no_cold_call_seats, /^Current game/.test(named())], [[1], true]);
await seat(els.coldCallSeats, 'UTG1').click();
await again();
assert.equal(named(), 'boot game');
// another scenario has its blinds, and this one has none again
await pickScenario('HU 25bb: limp, raise, jam');
assert.deepEqual([els.smallBlind.value, els.bigBlind.value].map(Number), [0.5, 1]);
assert.ok(!els.limps.disabled);
await again();
assert.equal(named(), 'HU 25bb: limp, raise, jam');
assert.deepEqual(blockers(), [true, undefined, 'blockers'], 'nobody but the two of them');
// (who paid the ante before is of that table, not of the one picked now)
await set(els.anteBy, 'bb');
await set(els.smallBlind, '0');
await set(els.bigBlind, '0');
await pickScenario('boot game');
assert.deepEqual([els.smallBlind.value, els.bigBlind.value].map(Number), [0, 0]);
await set(els.bigBlind, '1');
await set(els.smallBlind, '0.5');
assert.equal(els.anteBy.value, 'each');
await pickScenario('boot game');
assert.deepEqual(names(els.coldCallSeats), 'UTG1 LJ HJ CO BTN');
// what is set for one seat is for the seat of that name at this table: a side game's, and a tournament's bounties
await set(els.sideGame, 'seat_prize');
await set(els.sideGameBox.querySelector('select'), 'UTG1');
await again();
assert.equal(built.side_game.seat, 1);
await set(els.sideGame, '');
await prizes(true);
await pick(1, 'pko');
await set(document.querySelector('.pfl-seat-stacks').querySelectorAll('tbody tr')[1].querySelectorAll('input').at(-1), '3');
await again();
assert.equal(built.icm.bounties.seats[1], 0.3, 'three starting bounties');
await prizes(false);
// the same table with another small blind is another game
await pickScenario(six);
await set(els.smallBlind, '0.4');
await again();
assert.match(named(), /^Current game/);
// two players always have blinds
await set(els.smallBlind, '0');
await set(els.bigBlind, '0');
await set(els.players, '2');
await els.build.click();
assert.match(lost.pop(), /3 or more players/);

assert.deepEqual(lost, []);
console.log('lab scenarios: ok');
process.exit(0);
