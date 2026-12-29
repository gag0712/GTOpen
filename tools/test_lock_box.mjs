// The lock box of Browse (web/js/browse.js), run as it is against a small server made up here: which decision its
// buttons lock, and when the page says that the solve on screen is from before the last lock change. Then the other
// buttons of the decision on screen while the next one is read.
// node tools/test_lock_box.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reply, wait, words } from './mini_dom.mjs';
import { setSpotPlayers } from '../web/js/api.js';
import { cardFromString } from '../web/js/cards.js';

const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');
const { Browser } = await import('../web/js/browse.js');

// ----- a small server with one solve open: the players check or bet in turn, the board is 7s 5d 2c -----
const ACTIONS = [{ kind: 'check', label: 'Check' }, { kind: 'bet', label: 'Bet 30 (50%)', amount: 30 }];
const HELD = ['AhKh', 'AdKd', 'AsKs', 'QdQc'].map(t => [t.slice(0, 2), t.slice(2)].map(cardFromString));
const act = index => ({ type: 'action', index });
let open, reading = null, counting = null, edits = [];
/** Another solve is open now. `more.says`: whether this server tells if its locks moved since the last round. */
const opens = (players, more = {}) => { open = { players, locks: [], moved: false, solves: 1, says: true, ...more }; setSpotPlayers(players); };
const where = path => `7s5d2c ${path.map(s => s.card || ACTIONS[s.index].label).join(' > ') || 'root'}`;
const actor = path => (path.length - 1 - path.findLastIndex(s => s.card)) % open.players;

function decision(path) {
  const player = actor(path), cards = path.filter(s => s.card).map(s => s.card), deals = open.deals === where(path);
  const hands = p => HELD.map(([c1, c2]) => ({ c1, c2, weight: 1, reach: 1, valid: 1, eq: 0.5, ev: 30, strategy: p === player ? [0.5, 0.5] : null }));
  return {
    ...(deals ? { node_type: 'chance', street: cards.length + 1, available_cards: ['Ah', 'Kc'] } : { node_type: 'action', street: cards.length, drill: true, solve: 'one' }),
    player, board: ['7s', '5d', '2c', ...cards], pot: 60, put: Array(open.players).fill(0),
    actions: ACTIONS, locked: open.locks.includes(where(path)), players: Array.from({ length: open.players }, (_, p) => ({ hands: hands(p) })),
    history: path.map((s, i) => (s.card ? { kind: 'card', street: 1, pot: 60, card: s.card }
      : { kind: 'action', street: 0, player: actor(path.slice(0, i)), pot: 60, stack: 100, actions: ACTIONS, chosen: s.index })),
  };
}
const history = () => ({ undo: [], redo: [], profile_players: [], locked_nodes: open.locks.length, ...(open.says ? { locks_moved: open.moved } : {}) });
globalThis.fetch = async (url, opt = {}) => {
  const what = String(url).replace(/^\/api\/(mw\/)?/, ''), body = opt.body ? JSON.parse(opt.body) : {};
  if (what === 'version') return reply(200, { version: '1', server_level: 99 });
  if (what === 'node' || what === 'resize/node') {
    const at = decision(body.path);
    await reading;
    return reply(200, at);
  }
  if (what === 'lock' || what === 'unlock') {
    edits.push([what, where(body.path), body.label, !!body.lock_path_own, body.mode?.edits?.map(e => e.combo)]);
    open.locks = open.locks.filter(at => at !== where(body.path)).concat(what === 'lock' ? [where(body.path)] : []);
    open.moved = true;
    return reply(200, { ok: true, frozen: 0, history: history() });
  }
  if (what === 'locks') return reply(200, open.locks);
  if (what === 'locks/history') return reply(200, history());
  if (what === 'status') {
    const { solves } = open;
    await counting;
    return reply(200, { state: 'done', iteration: 100, solves });
  }
  return reply(404, 'none');
};

// ----- Browse, with the elements app.js gives it -----
const app = web('js/app.js'), from = app.indexOf('new Browser({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('}, {', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
delete els.eqCanvas; // (there is nothing to draw on here)
const b = new Browser(els, { onError: e => { throw e; } });
const read = async () => { await b.refresh(); await wait(5); };
/** The next decision is not there until what this gives is called. */
const slowly = () => { let there; reading = new Promise(go => { there = go; }); return () => { reading = null; there(); }; };
const box = () => els.actionList.querySelector('.lock-panel');
/** Press a button of the lock box: what the server was asked to change then. */
const press = async text => {
  edits = [];
  await els.actionList.querySelectorAll('.lock-panel button').find(x => x.textContent === text)?.click();
  await wait(5);
  return edits.map(e => e.slice(0, 4));
};
const LOCKS = ['LOCK WHOLE RANGE', 'LOCK AS SOLVED', 'unlock this decision'];
await wait(5);

for (const players of [2, 3]) {
  // the decision on screen, locked and with an earlier one of the same player on the line
  const line = Array(players).fill(act(0)), here = where(line);
  opens(players, { locks: [here] });
  b.reset();
  await b.navigate(line);

  // while the next one is read, the box on screen is still for this one
  for (const text of LOCKS) {
    const there = slowly(), next = b.navigate([]);
    const what = text.startsWith('unlock') ? 'unlock' : 'lock';
    assert.deepEqual(await press(text), [[what, here, ...(what === 'lock' ? [here, true] : [undefined, false])]], `${players} players: ${text}`);
    there();
    await next;
    await wait(5);
    open.locks = [here];
    await b.navigate(line);
  }
  await b.navigate([]);
  assert.deepEqual(await press('LOCK AS SOLVED'), [['lock', where([]), where([]), false]], 'and now for the next one');

  // another solve is open: what is still on screen is none of its decisions
  await b.navigate(line);
  opens(players, { locks: [where([])] });
  b.reset();
  assert.equal(box(), null, `${players} players, after BUILD or LOAD`);
  b.renderActions();
  assert.equal(box(), null, 'drawn again before the new one is there');
  await read();
  assert.deepEqual(await press('LOCK AS SOLVED'), [['lock', where([]), where([]), false]]);

  // nor is one that was solved again with other sizes, also not while the way back is read
  b.showSizes({ id: 1, row: 0, path: line, name: 'other sizes' });
  await wait(5);
  assert.equal(box(), null);
  const there = slowly();
  b.backToSolve();
  b.renderActions();
  assert.equal(box(), null);
  there();
  await wait(5);
  assert.deepEqual(await press('LOCK AS SOLVED'), [['lock', here, here, false]], 'the root is locked already');

  // picked hands: those that hold a card of the board are not there to lock
  await b.navigate([...line, { type: 'card', card: 'Ah' }]);
  b.pickCell(0, 1, true);
  assert.match(words(els.actionList), /AKs picked.* 2 combos\./);
  await press('LOCK AKs');
  assert.deepEqual(edits[0][4], ['AdKd', 'AsKs']);
}

// the words for three players
await read();
const tips = [...els.actionList.querySelectorAll('.lock-panel [data-tip]')].map(e => e.dataset.tip).join('\n');
assert.match(tips, /RE-SOLVE lets all three players adjust/);
assert.doesNotMatch(tips, /both players|the other player/);

// ----- is the solve on screen from before the last lock change? The server says so -----
const old = () => (b.staleNote.style.display === 'none' ? '' : words(b.staleNote));
for (const players of [2, 3]) {
  // a save whose locks nobody has solved with yet, and one that was solved with them
  for (const moved of [true, false]) {
    opens(players, { locks: [where([])], moved });
    b.reset();
    await read();
    assert.equal(!!old(), moved, `${players} players, loaded`);
  }
  // a lock set here, or in another window; a solve that was stopped before it played a round with it
  await press('LOCK AS SOLVED');
  assert.match(old(), /^OLD SOLVE .*Press RE-SOLVE/);
  open.solves++;
  await read();
  assert.match(old(), /^OLD SOLVE/, 'stopped too early');
  // a solve that has taken it up: said once it has ended
  open.moved = false;
  b.solveInfo = () => ({ label: 'SOLVE', drift: false, running: true });
  await read();
  assert.match(old(), /^SOLVING Solving again with your locks in place/);
  b.solveInfo = null;
  await read();
  assert.equal(old(), '');
  open.moved = true;
  await read();
  assert.match(old(), /^OLD SOLVE/, 'another window');

  // an older server does not say: a solve that has ended since is what counts
  opens(players, { says: false });
  b.reset();
  await read();
  await press('LOCK AS SOLVED');
  await read();
  assert.match(old(), /^OLD SOLVE/);
  open.solves++;
  await read();
  assert.equal(old(), '');
  // and not those of the solve before, when that count comes after BUILD or LOAD
  open.solves = 3;
  let count;
  counting = new Promise(go => { count = go; });
  await press('LOCK AS SOLVED');
  opens(players, { says: false });
  b.reset();
  counting = null;
  count();
  await read();
  await press('LOCK AS SOLVED');
  open.solves++;
  await read();
  assert.equal(old(), '', `${players} players, solved with the lock`);
}

// ----- the other buttons of the decision on screen, while the next one is read -----
let went = [];
b.onDrill = (path, history, solve) => went.push(['drill', where(path), solve]);
b.onStreetReport = path => went.push(['report', where(path)]);
const button = sel => els.actionList.querySelector(sel);
const card = rank => els.cardPicker.querySelectorAll('.pick').find(x => !x.classList.contains('used') && words(x).includes(rank));
for (const players of [2, 3]) {
  const line = Array(players).fill(act(0));
  opens(players, { deals: where(line) });
  b.reset();
  await read();

  // the arrow of an action: a double click is one step, as a slower second click is
  let there = slowly();
  const arrow = () => els.actionList.querySelectorAll('.at-go')[1];
  arrow().click();
  arrow().click();
  assert.deepEqual(b.path, [act(1)], `${players} players: a double click`);
  there();
  await wait(5);
  assert.deepEqual(b.view.history.map(h => h.chosen), [1]);
  arrow().click();
  await wait(5);
  assert.deepEqual(b.path, [act(1), act(1)]);

  // DRILL HERE, also when it is drawn again meanwhile (HANDS OF, a filter)
  await b.navigate([act(1)]);
  there = slowly();
  b.navigate([]);
  b.renderActions();
  went = [];
  button('.drill-here').click();
  assert.deepEqual(went, [['drill', where([act(1)]), 'one']], 'in the solve this decision was read from');
  there();
  await wait(5);

  // a card for the turn, and the report of every turn card
  await b.navigate(line);
  there = slowly();
  b.navigate([]);
  b.renderActions();
  went = [];
  button('.street-report').click();
  assert.deepEqual(went, [['report', where(line)]]);
  card('K').click();
  assert.deepEqual(b.path, [...line, { type: 'card', card: 'Kc' }], `${players} players: a card`);
  there();
  await wait(5);
  assert.deepEqual(b.view.board, ['7s', '5d', '2c', 'Kc']);

  // another solve is open: nothing on screen goes anywhere in it before its first decision is there
  await b.navigate([act(1)]);
  opens(players);
  b.reset();
  assert.equal(button('.drill-here'), null);
  arrow().click();
  assert.deepEqual(b.path, []);
  await read();
  arrow().click();
  await wait(5);
  assert.deepEqual(b.path, [act(1)]);
}

console.log('test_lock_box: ok');
process.exit(0);
