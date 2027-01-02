// Browse's kept solve (web/js/kept.js): what a hand of the CHANGES grid says,
// how often an action was taken before, and the line above the grid; then what
// Browse does with it on its own page, against a small server made up here.
// node tools/test_kept.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, wait } from './mini_dom.mjs';
import { KEPT_LEVEL, readKept, mix, mostChanged, changeText, cellChange, comesHere, keptLine, keptTip } from '../web/js/kept.js';
import { cardFromString, comboIndex } from '../web/js/cards.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';

assert.ok(NEEDS_SERVER_LEVEL >= KEPT_LEVEL, 'an older server is asked to restart');

// "+23", "−8", and nothing where two solves of one spot differ as much
assert.equal(changeText(0.234), '+23');
assert.equal(changeText(-0.08), '\u22128');
assert.equal(changeText(1), '+100');
for (const by of [0, 0.019, -0.0199]) assert.equal(changeText(by), '');
assert.equal(changeText(0.02), '+2');

// a hand counts by how often it gets here
const hand = (reach, ...strategy) => ({ reach, strategy });
assert.deepEqual(mix([hand(1, 1, 0), hand(0.5, 0, 1), hand(0.5, 0, 1)]), [0.5, 0.5]);
assert.equal(mix([]), null);
assert.equal(mix([hand(0, 1, 0)]), null, 'nobody gets here');
assert.equal(mix([{ reach: 1 }]), null, 'nobody acts');

// the action that changed most: check, bet 33, bet 75 in both
const same = [0, 1, 2];
const near = (c, k, by) => {
  assert.equal(c.k, k);
  assert.ok(Math.abs(c.by - by) < 1e-9, `${c.by} for ${by}`);
};
near(mostChanged([0.2, 0.5, 0.3], [0.6, 0.3, 0.1], same), 0, -0.4);
near(mostChanged([0.5, 0.2, 0.3], [0.1, 0.5, 0.4], same), 0, 0.4);
// what one loses the other gains: then it is the one it takes more often
near(mostChanged([0.4, 0.6], [0.7, 0.3], [0, 1]), 1, 0.3);
near(mostChanged([0.7, 0.3], [0.4, 0.6], [0, 1]), 0, 0.3);
near(mostChanged([0.5, 0.49, 0.01], [0.7, 0.3, 0], same), 1, 0.19);
near(mostChanged([0.5, 0.4, 0.1], [0.8, 0.2, 0], same), 0, -0.3);
// other sizes: bet 50 is new here, bet 33 and bet 75 are gone. The size that is
// gone is never what a hand says, not even where it was all the hand did
near(mostChanged([0.4, 0.6], [0.4, 0.35, 0.25], [0, null]), 1, 0.6);
near(mostChanged([0.62, 0.38], [0.3, 0.7, 0], [0, null]), 1, 0.38);
near(mostChanged([0.6, 0.4], [0, 1, 0], [0, null]), 0, 0.6);
near(mostChanged([1, 0], [0.3, 0.6, 0.1], [0, null]), 0, 0.7);
// one action alone, whatever the others did
near(mostChanged([0.2, 0.5, 0.3], [0.6, 0.3, 0.1], same, 2), 2, 0.2);
near(mostChanged([0.4, 0.6], [0.4, 0.35, 0.25], [0, null], 1), 1, 0.6);

// a cell: its combos together, by how often each gets here in either solve
const most = { now: 1, was: 1 };
const pair = (now, was) => ({ now, was });
const cell = (pairs, of = { same: [0, 1] }) => cellChange(pairs, most, of);
assert.equal(cell([pair(hand(1, 0.5, 0.5), hand(1, 1, 0)), pair(hand(1, 0.5, 0.5), hand(0, 0, 1))]).text, '+50');
assert.equal(cell([pair(hand(1, 1, 0), hand(1, 0.99, 0.01))]).text, '', 'about the same');
// a hand that hardly gets here has no play worth comparing
assert.equal(cell([pair(hand(1, 1, 0), hand(0.01, 0, 1))]).text, 'new');
assert.equal(cell([pair(hand(1, 1, 0), null)]).text, 'new');
assert.equal(cell([pair(hand(0.01, 1, 0), hand(1, 0, 1))]).text, 'gone');
assert.equal(cell([pair(null, hand(1, 0, 1))]).text, 'gone');
assert.equal(cell([pair(hand(0.01, 1, 0), hand(0.01, 0, 1))]), null);
assert.equal(cell([]), null, 'all its combos are filtered out');
assert.ok(comesHere(0.02, 1) && !comesHere(0.019, 1) && !comesHere(0, 0));
// the player who does not act: how often the hand gets here
const flat = reach => ({ reach });
assert.equal(cell([pair(flat(0.9), flat(0.4)), pair(flat(0.5), flat(0.4))], {}).text, '+30');
assert.equal(cell([pair(flat(0), flat(0.4)), pair(flat(0), null)], {}).text, '\u221220');
assert.equal(cell([pair(flat(0.001), flat(0.002))], {}), null);

// the server's answer: hands by combo, the busiest hand, the actions only it has
const combo = (a, b, reach) => ({ c1: cardFromString(a), c2: cardFromString(b), reach, strategy: [1, 0] });
const at = readKept({
  id: 1, note: '', same: [0, null],
  view: { players: [{ hands: [combo('As', 'Kd', 0.4), combo('7h', '7c', 0.8)] }, { hands: [] }], actions: [{ label: 'Check' }, { label: 'Bet 5' }] },
});
assert.equal(at.at[0].get(comboIndex(cardFromString('Kd'), cardFromString('As'))).reach, 0.4);
assert.deepEqual([at.most, at.gone], [[0.8, 0], [1]]);
const none = { id: 1, note: 'why', view: null, same: [] };
assert.equal(readKept(none), none);

// the line above the grid
const kept = {
  id: 3, save: '', players: 2, board: 'Ks8s4d', pot: 20, stacks: [90], seats: ['BB', 'BTN'],
  sizes: ['flop 50, raise 3x'], locks: 1, rounds: 80, exploit_pct: 0.2512, mb: 0.3,
};
const saved = { ...kept, save: 'mine' };
const line = (at, how) => keptLine(kept, at, how);
assert.match(line(null, { on: false }), /Press SHOW/);
assert.equal(line({ differences: ['pot 24, was 20'] }, { back: 'Go back to the solve' }), 'Go back to the solve to compare with the kept solve again.');
assert.match(line({ unchanged: true, differences: [] }), /^This solve is kept\. Change something/);
assert.equal(line({ note: 'The kept solve has no bet here.', differences: ['pot 24, was 20'] }), 'The kept solve has no bet here.');
assert.equal(line({ waiting: true }), 'Reading the kept solve\u2026');
assert.equal(line({ waiting: true, differences: ['pot 24, was 20'] }), 'Different from the kept solve: pot 24, was 20.', 'no other text at every step');
assert.equal(keptLine(saved, { differences: ['1 lock, was none', 'pot 24, was 20'] }),
  'Different from the save \u201cmine\u201d: 1 lock, was none \u00b7 pot 24, was 20.');
const five = ['a', 'b', 'c', 'd', 'e'];
assert.equal(line({ differences: five }), 'Different from the kept solve: a \u00b7 b \u00b7 c \u00b7 2 more.');
assert.match(line({ differences: [] }), /^The same spot as the kept solve/);

// its tip: what the kept solve is, and what did not fit on the line
const tip = keptTip(kept, { differences: ['a'] });
for (const say of ['The kept solve:', 'K\u2660 8\u2660 4\u2666, BB and BTN', 'pot 20, stack 90', 'flop 50, raise 3x', '1 lock\n', 'solved to 0.25% of the pot', 'under 1 MB', 'It is not a save.']) {
  assert.ok(tip.includes(say), say);
}
assert.ok(!tip.includes('Different now'), 'the line says it all');
assert.match(keptTip(kept, { differences: five }), /^Different now:\na\nb\nc\nd\ne\n/);
const three = keptTip({ ...saved, seats: ['SB', 'BB', 'BTN'], stacks: [60, 45, 90.5], locks: 0, exploit_pct: null, mb: 41.6 }, null);
for (const say of ['The save \u201cmine\u201d:', 'SB, BB and BTN', 'stacks 60, 45, 90.5', 'no locks', '42 MB']) assert.ok(three.includes(say), say);
assert.doesNotMatch(three, /solved to/, 'an accuracy that was not measured is not made up');
// a spot whose players have no position names
assert.ok(keptTip({ ...kept, seats: ['', ''] }, null).includes('K\u2660 8\u2660 4\u2666\npot 20'));

// plain words
const src = readFileSync(new URL('../web/js/kept.js', import.meta.url), 'utf8');
const words = [...src.matchAll(/(['`])((?:(?!\1).)*)\1/g)].map(m => m[2]).join(' ');
assert.doesNotMatch(words, /\bexploitab|\bnode\b|\biteration|\breach\b|\btree\b/i);

// ------------------------------------------------- Browse, with its page --
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');
const { Browser } = await import('../web/js/browse.js');
const { setSpotPlayers } = await import('../web/js/api.js');

// a step to the next decision, before its answer is there: what was said about
// the two solves stays, what was said about the last decision goes
const step = (keptHere, running = false) => {
  const b = Object.create(Browser.prototype);
  Object.assign(b, { kept, keptOn: true, sizes: null, locksOff: false, keptHere, solveInfo: () => ({ running }) });
  b.keptHere = b.waitWas();
  return { line: keptLine(kept, b.was), waits: b.awaitsWas(), changes: b.canChange(), was: b.was };
};
const pot = ['pot 24, was 20'];
assert.deepEqual(step(null), { line: 'Reading the kept solve\u2026', waits: true, changes: true, was: { unchanged: undefined, differences: undefined, waiting: true } });
for (const was of [{ why: '', differences: pot, view: {} }, { why: 'missing', note: 'No such bet.', differences: pot }]) {
  assert.match(step(was).line, /^Different from the kept solve: pot 24/);
  assert.ok(step(was).waits);
}
const apart = { why: 'apart', note: 'The kept solve is of another board.', differences: [] };
assert.equal(step(apart).line, apart.note);
assert.ok(!step(apart).waits && !step(apart).changes, 'another board: no CHANGES, and no old number on its way');
for (const why of ['memory', 'unsolved']) assert.equal(step({ why, note: 'Say so.', differences: pot }).line, 'Say so.');
const later = { why: 'later', note: 'Compared again when this solve is done.', differences: [] };
assert.equal(step(later, true).line, later.note);
assert.ok(step(later, true).changes, 'a solve does not end CHANGES');
assert.equal(step(later).line, 'Reading the kept solve\u2026', 'the solve is done');
assert.ok(!step({ unchanged: true, differences: [] }).waits, 'it is the open solve');

const HANDS = ['AhKh', 'AdKd', 'QdQc'].map(t => [t.slice(0, 2), t.slice(2)].map(cardFromString));
const check = { kind: 'check', label: 'Check' }, half = { kind: 'bet', label: 'Bet 30 (50%)', amount: 30 }, big = { kind: 'bet', label: 'Bet 45 (75%)', amount: 45 };
/** A decision of BB, whose hands all play `mix` and earn `ev`. */
const play = (players, actions, mix, ev) => ({
  node_type: 'action', street: 0, player: 0, board: ['7s', '5d', '2c'], dead: [], pot: 60, put: Array(players).fill(0), actions, drill: false, locked: false,
  history: [{ kind: 'action', street: 0, player: 0, pot: 60, stack: 100, actions, chosen: null }], available_cards: null,
  players: Array.from({ length: players }, (_, p) => ({ hands: HANDS.map(([c1, c2]) => ({
    c1, c2, weight: 1, reach: 1, valid: 1, eq: 0.5, ev, strategy: p === 0 ? mix : null })) })),
});
const server = { level: 99, players: 2, kept: null, asked: [], node: null, answers: [], locks: null };
globalThis.fetch = async (url, opt = {}) => {
  const what = String(url).replace(/^\/api\/(mw4?\/)?/, ''), body = opt.body ? JSON.parse(opt.body) : {};
  if (what.startsWith('kept')) server.asked.push([what, body]);
  if (what === 'version') return reply(200, { version: '1', server_level: server.level });
  if (what === 'kept' && opt.method === 'POST') return reply(200, server.kept = { ...kept, id: (server.kept?.id || 0) + 1, save: body.save || '' });
  if (what === 'kept') return reply(200, server.kept);
  if (what === 'kept/drop') { server.kept = null; return reply(200, {}); }
  if (what === 'kept/node') {
    const next = server.answers.length > 1 ? server.answers.shift() : server.answers[0];
    const { status = 200, slow, ...at } = typeof next === 'function' ? next() : next;
    if (slow) await slow;
    return reply(status, status === 200 ? { id: server.kept?.id, unchanged: false, differences: ['1 lock, was none'], why: '', note: '', view: null, same: [], ...at } : at);
  }
  if (what === 'node') return reply(200, { ...server.node, ...(body.also_without_locks && server.before && { without_locks: server.before }) });
  if (what === 'locks') return reply(200, []);
  if (what === 'locks/list') return reply(200, server.locks);
  if (what === 'locks/history') return reply(200, { undo: [], redo: [], profile_players: [], locked_nodes: 0 });
  return reply(404, 'none');
};
// the elements app.js gives it
const app = web('js/app.js'), from = app.indexOf('new Browser({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('}, {', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
delete els.eqCanvas; // (there is nothing to draw on here)
const errors = [], tab = document.getElementById('view-browse');
tab.classList.add('active');
const plainText = el => el.textContent.replace(/\s+/g, ' ').trim();
/** A page of its own: what the server holds is asked for when it opens. */
async function open(level = 99) {
  server.level = level;
  server.asked = [];
  for (const el of [...tab.querySelectorAll('.stale-note'), ...tab.querySelectorAll('.locks-bar'), ...[...tab.querySelectorAll('.view-menu-btn')].filter(b => b.textContent === 'KEEP TO COMPARE')]) el.remove();
  const b = new Browser(els, { onError: e => errors.push(e.message) });
  await wait(5);
  setSpotPlayers(server.players);
  return b;
}
const done = { state: 'done', iteration: 100, tree: {} };
const shares = () => [...els.actionList.querySelectorAll('.at-pct')].map(plainText);
const evs = () => [...els.eqStats.querySelectorAll('.eqstat-grid')].map(g => plainText(g.querySelector('div')));
const gone = () => els.actionList.querySelector('.act-gone').textContent;
const changes = () => els.segMode.querySelector('[data-v="change"]');
const shown = el => el.style.display !== 'none';
const buttons = b => [...b.keptNote.querySelectorAll('.btn')].map(x => x.textContent);
const press = (b, label) => [...b.keptNote.querySelectorAll('.btn')].find(x => x.textContent === label).click();
const inGrid = (b, i, j) => b.cells[i * 13 + j].querySelector('.sub').textContent;

{ // an older server: no button, and nothing is asked
  server.node = play(2, [check, half], [0.2, 0.8], 12);
  const b = await open(98);
  b.followSolve(done, 0.3);
  await b.refresh();
  b.renderLocksBar();
  assert.ok(!shown(b.keepBtn) && !shown(b.keptNote));
  assert.deepEqual(server.asked, []);
}

for (const players of [2, 3]) {
  Object.assign(server, { players, kept: null, locks: null, before: null, node: play(players, [check, half], [0.2, 0.8], 12) });
  const b = await open();
  let running = false;
  b.solveInfo = () => ({ label: 'SOLVE', drift: false, running });
  assert.deepEqual(server.asked.splice(0), [['kept', {}]], 'a page that opens asks what is kept');

  // the button: a solve that has ended
  await b.refresh();
  assert.ok(!shown(b.keepBtn), 'nobody knows yet whether it is solved');
  for (const [st, there] of [[{ ...done, iteration: 0 }, false], [{ ...done, state: 'running' }, false], [done, true]]) {
    b.followSolve(st, 0.3);
    b.renderLocksBar();
    assert.equal(shown(b.keepBtn), there);
  }

  // kept: the line says what to do, and the page is as it was
  server.answers = [{ unchanged: true, differences: [] }];
  b.keepBtn.click();
  await wait(5);
  assert.deepEqual(server.asked.splice(0), [['kept', {}], ['kept/node', { path: [] }]]);
  assert.ok(!shown(b.keepBtn) && shown(b.keptNote));
  assert.match(plainText(b.keptNote), /^KEPT ?This solve is kept\. Change something/);
  assert.deepEqual(buttons(b), ['HIDE', 'DROP']);
  assert.deepEqual(shares(), ['20.0%', '80.0%']);
  assert.ok(changes().classList.contains('hidden'), 'nothing has changed');

  // another solve, where a bet has another size: the decision is drawn at once
  // and the old numbers are added to the tiles that stand there
  const was = { view: play(players, [check, big], [0.5, 0.5], 10), same: [0, null] };
  let come;
  server.answers = [{ ...was, slow: new Promise(there => { come = there; }) }];
  b.keptHere = null;
  await b.refresh();
  await wait(5); // (with three players the decision is read twice, first without the equities)
  const tile = els.actionList.querySelectorAll('.act-tile')[0];
  assert.deepEqual(shares(), ['\u2026 \u2192 20.0%', '\u2026 \u2192 80.0%']);
  come();
  await wait(5);
  assert.deepEqual(shares(), ['50.0% \u2192 20.0%', 'new 80.0%']);
  assert.equal(els.actionList.querySelectorAll('.act-tile')[0], tile, 'a click may be under way on it');
  assert.match(tile.dataset.tip, /Taken 50\.0% of the time in the kept solve, 20\.0% now\./);
  assert.equal(gone(), 'Gone: Bet 45 (75%), was 50.0%');
  assert.deepEqual(evs(), Array(players).fill('10.0 \u2192 12.0'));
  assert.match(plainText(b.keptNote), /Different from the kept solve: 1 lock, was none\./);
  assert.deepEqual(buttons(b), ['HIDE', 'KEEP THIS INSTEAD', 'DROP']);

  // CHANGES: the action whose share moved most, and nothing for a hand that is not there
  assert.ok(!changes().classList.contains('hidden'));
  b.mode = 'change';
  b.renderMatrix();
  b.renderLegend();
  assert.equal(inGrid(b, 0, 1), '+80', 'AKs bets a size it did not have');
  assert.equal(inGrid(b, 2, 2), '+80');
  assert.equal(inGrid(b, 5, 5), '');
  assert.match(plainText(els.legend), /Bet 30 \(50%\).*\+23 = 52% now, was 29%/);
  b.mode = 'strategy';

  // a combo and its hand
  b.hoverCell = null;
  b.selectedCell = [0, 1];
  b.handsTab = 'hands';
  b.renderHandsPanel();
  assert.match(plainText(els.handsContent), /how often ?was ?EV.*80\.0% ?new.*20\.0% ?50\.0%.*gone ?50\.0%/);
  b.handsTab = 'summary';
  b.renderHandsPanel();
  assert.match(plainText(els.handsContent), /avg EV ?10\.0 \u2192 12\.0.*Check ?50\.0% \u2192 20\.0%.*new 80\.0%.*gone, was 50\.0%/);

  // EXPLOIT shows the best reply, which was never solved
  b.mode = 'exploit';
  assert.equal(b.oldShares(), null);
  b.mode = 'strategy';

  // other bet sizes on screen: compared is the solve
  b.sizes = { id: 1, row: 0, path: [], name: 'bet 20%' };
  b.renderStaleNote();
  assert.equal(b.was, null);
  assert.match(plainText(b.keptNote), /Go back to the solve to compare with the kept solve again\./);
  b.sizes = null;

  // a decision is left before its answer: that one is not shown on the next
  let late;
  server.answers = [{ ...was, slow: new Promise(there => { late = there; }) }, { why: 'missing', note: 'The kept solve has no such bet.' }];
  await b.refresh();
  await b.refresh();
  await wait(5);
  late();
  await wait(5);
  assert.deepEqual(shares(), ['20.0%', '80.0%']);
  assert.match(plainText(b.keptNote), /The kept solve has no such bet\./);

  // while a solve runs nothing is compared, and the end of it asks again
  running = true;
  server.answers = [{ why: 'later', note: 'Compared again when this solve is done.', differences: [] }, was];
  await b.refresh();
  await wait(5);
  assert.match(plainText(b.keptNote), /Compared again when this solve is done\./);
  running = false;
  await b.refresh({ still: true });
  await wait(5);
  assert.deepEqual(shares(), ['50.0% \u2192 20.0%', 'new 80.0%']);

  // the same decision read again: its old numbers stay until the new ones come
  let again;
  server.answers = [{ ...was, slow: new Promise(there => { again = there; }) }, was];
  await b.refresh({ still: true });
  await wait(5);
  assert.deepEqual(shares(), ['50.0% \u2192 20.0%', 'new 80.0%']);
  again();
  await wait(5);

  // with locks there are two old plays: the kept one is the one to read, and
  // the one from before the locks comes back with HIDE
  Object.assign(server, { locks: { locks: [{ label: 'BB root', path: [], player: 0, cells: null }], profile: Array(players).fill(0) }, before: play(players, [check, half], [0.6, 0.4], 11) });
  b.followSolve({ ...done, without_locks: { kept: { pct: 0.3 } } }, 0.3);
  await b.refresh();
  await wait(5);
  assert.deepEqual(shares(), ['50.0% \u2192 20.0%', 'new 80.0%']);
  press(b, 'HIDE');
  assert.deepEqual(shares(), ['60.0% \u2192 20.0%', '40.0% \u2192 80.0%']);
  assert.match(els.actionList.querySelector('.act-tile').dataset.tip, /60\.0% of the time before your locks, 20\.0% with them/);
  assert.deepEqual([gone(), ...evs()], ['', ...Array(players).fill('11.0 \u2192 12.0')]);
  assert.match(plainText(b.keptNote), /Press SHOW to see what changed/);
  assert.ok(changes().classList.contains('hidden'));
  press(b, 'SHOW');
  await wait(5);
  assert.deepEqual(shares(), ['50.0% \u2192 20.0%', 'new 80.0%']);

  // LOCKS OFF: the play from before the locks, with nothing beside it
  b.mode = 'change';
  server.asked = [];
  b.switchLocks(true);
  assert.deepEqual([...shares(), gone(), b.mode], ['60.0%', '40.0%', '', 'strategy']);
  assert.ok(changes().disabled && !changes().classList.contains('hidden'));
  assert.match(plainText(b.keptNote), /Switch LOCKS back to ON to compare with the kept solve again\./);
  assert.deepEqual(buttons(b), ['HIDE', 'DROP'], 'what is on screen is not the solve');
  b.switchLocks(false);
  assert.deepEqual([...shares(), b.mode], ['50.0% \u2192 20.0%', 'new 80.0%', 'change']);
  assert.deepEqual(server.asked, [], 'all of it was there');

  // another page kept another one
  server.kept = { ...kept, id: 77, save: 'mine' };
  await b.refresh();
  await wait(10);
  assert.equal(b.kept.id, 77);
  assert.match(plainText(b.keptNote), /Different from the save \u201cmine\u201d/);

  // a newer question from another page came between: asked again
  server.answers = [{ status: 409, error: 'a newer request replaced this one' }, was];
  server.asked = [];
  await b.refresh();
  await wait(620);
  assert.equal(server.asked.length, 2);
  assert.deepEqual(shares(), ['50.0% \u2192 20.0%', 'new 80.0%']);

  // dropped: the page as it was before this came
  press(b, 'DROP');
  await wait(5);
  assert.ok(shown(b.keepBtn) && !shown(b.keptNote));
  assert.deepEqual([b.mode, gone()], ['strategy', '']);
  assert.deepEqual(shares(), ['60.0% \u2192 20.0%', '40.0% \u2192 80.0%']);
  assert.ok(changes().classList.contains('hidden'));
  assert.deepEqual(errors, []);
}

console.log('kept ok');
