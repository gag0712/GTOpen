// Pages that go on reading the open solve while the user moves on: a turn
// report (web/js/street_report_view.js) and a round of Practice
// (web/js/practice.js), run as they are against a small server made up here.
// What was read for one decision or solve is never shown or kept as another's.
// node tools/test_page_solves.mjs
import assert from 'node:assert/strict';
import { El, reply, until, wait, words } from './mini_dom.mjs';
import { cardFromString } from '../web/js/cards.js';

let other = [];   // rejections nobody caught
process.on('unhandledRejection', e => other.push(e));

// ----- a small solve: the flop went check, check; the BB bets the turn or checks -----
const FLOP = ['7h', '2c', '2d'], TURN = ['Ks', '5d'];
const SPOT = { board: '7h2c2d', starting_pot: 10, effective_stack: 95, range_oop: 'AA', range_ip: 'KK', oop: [], ip: [], positions: ['BB', 'BTN'] };
const ELSE = { ...SPOT, board: 'AhKd5s', starting_pot: 22, effective_stack: 40, positions: ['SB', 'CO'] };
let open = SPOT, slow = 0, raises = false, ask = null;
const HELD = ['AsAc', 'QsQc', 'JsTs'].map(t => [t.slice(0, 2), t.slice(2)].map(cardFromString));
const CHECK = { kind: 'check', label: 'Check', amount: 0 }, FOLD = { kind: 'fold', label: 'Fold', amount: 0 }, CALL = { kind: 'call', label: 'Call 5', amount: 5 };
const RAISE = { kind: 'raise', label: 'Raise 15', amount: 15 };
const bet = (amount, pct = 50) => ({ kind: 'bet', label: `Bet ${amount} (${pct}%)`, amount });
const act = index => ({ type: 'action', index });

function decision(board, street, player, actions, freqs, pot = 10) {
  const dead = board.map(cardFromString);
  if (open !== SPOT) freqs = freqs.slice().reverse();   // the other solve plays it the other way round
  const hands = f => HELD.filter(h => !h.some(c => dead.includes(c))).map(([c1, c2]) => ({ c1, c2, combo: '', reach: 1, valid: 1, weight: 1, ev: 1, eq: 0.5, strategy: f }));
  return { node_type: 'action', street, board, player, actions, pot, put: [pot / 2, pot / 2], players: [0, 1].map(p => ({ hands: hands(p === player ? freqs : null) })), history: [] };
}
/** Ways to the river: after bet, call the BB bets nine times in ten; after check, bet, call once in ten. */
const RIVER = { '1,1': 0.9, '0,1,1': 0.1 };
function node(path) {
  const at = path.findIndex(s => s.type === 'card');
  if (at < 0 && path.length === 1 && path[0].index === 1) return decision(FLOP, 0, 1, [FOLD, CALL], [0.5, 0.5], 15);
  if (at < 0 && path.length < 2) return decision(FLOP, 0, path.length, [CHECK, bet(5)], [0.7, 0.3]);
  if (at < 0) {
    const pot = path[0].index ? 20 : 10;
    const step = player => ({ kind: 'action', player, street: 0, pot: 10, actions: [CHECK, bet(5)], chosen: path[player].index });
    return { node_type: 'chance', street: 1, board: FLOP, pot, available_cards: TURN, history: [step(0), step(1)], players: [{ hands: [] }, { hands: [] }] };
  }
  const pot = path[0].index ? 20 : 10, board = [...FLOP, path[at].card], rest = path.slice(at + 1), river = rest.findIndex(s => s.type === 'card');
  const line = (river < 0 ? rest : rest.slice(0, river)).map(s => s.index).join(',');
  if (river >= 0) return decision([...board, rest[river].card], 2, 0, [CHECK, bet(10)], [1 - RIVER[line], RIVER[line]], 20);
  if (line === '') return decision(board, 1, 0, [CHECK, bet(5)], [0.5, 0.5], pot);
  if (line === '0') return decision(board, 1, 1, [CHECK, bet(5)], [0.5, 0.5], pot);
  if (line === '1' && raises) return decision(board, 1, 1, [FOLD, CALL, RAISE], [0.5, 0.4, 0.1], pot + 5);
  return decision(board, 1, line === '1' ? 1 : 0, [FOLD, CALL], [0.5, 0.5], pot + 5);
}

const library = new Map(), whys = [], dealt = [], asked = [];
/** A hand of Practice from the solve that is open: the user is second to act, after a check. */
const deal = () => ({
  solve: open.board, hero: 1, cards: open === SPOT ? ['QsQc', 'AhJh'] : ['8s8c', 'KcTc'], board: open.board.match(/../g), stack: open.effective_stack, start: open.starting_pot,
  history: [{ kind: 'action', street: 0, player: 0, chosen: 0, actions: [CHECK, bet(5)] }],
  decision: { street: 0, board: open.board.match(/../g), pot: open.starting_pot, path: [act(0)], actions: [CHECK, bet(5)], freqs: [0.5, 0.5], mine: [1, 0], held: 1, evs: [3, 2], eq: 0.5, ends: [true, false], folds: [null, 0.3] },
});
/** The game open in the Preflop Lab, and a decision of Practice in it. */
let game = null;
const table = (positions, stack) => ({ positions, stack, posts: positions.map(p => ({ SB: 0.5, BB: 1 })[p] || 0), ante: 0 });
const first = seat => ({
  seat, cards: 'AhKh', config: game, history: [],
  decision: { street: 'pre', pos: game.positions[seat], pot: 1.5, path: [], actions: [{ kind: 'fold', label: 'Fold', to: 0 }, { kind: 'raise', label: 'Raise 2.5', to: 2.5 }], freqs: [0.5, 0.5], mine: [0, 1], held: 1, evs: [0, 1] },
});
const routes = {
  '/api/preflop/status': () => game && { state: 'done' },
  '/api/preflop/session': () => game && { config: game, iteration: 300, seats: [] },
  '/api/practice/preflop': b => first(b.seat),
  '/api/version': () => ({ version: '1', server_level: 40 }),
  '/api/status': () => ({ state: 'done', iteration: 300, exploit_pct: 0.3, tree: {}, spot_request: open }),
  '/api/locks/list': () => ({ locks: [], profile: [0, 0] }),
  '/api/locks/history': () => ({ undo: [], redo: [] }),
  '/api/node': async b => { ask?.(b.path); await wait(slow); return node(b.path); },
  '/api/why': async b => {
    await wait(30);
    const v = node(b.path), gain = v.player === 0 ? 1 : 9;   // tells whose decision it was asked for
    whys.push(b.path.map(s => s.card || s.index).join(' '));
    return { base: 0, target: b.target, aside: false, groups: [], hands: v.players[v.player].hands.map(h => ({ c1: h.c1, c2: h.c2, reach: 1, freq: 0.5, gain, parts: [gain, 0, 0, 0] })), parts: ['a', 'b', 'c', 'd'] };
  },
  '/api/reports/run': b => { library.set(b.name, { name: b.name, spot: b.spot, flops: [{ board: b.spot.board, points: [{ size: 50, ev: [1, 1], bet_freq: 0.5 }], verdict: { best: 50 } }] }); return { ok: true }; },
  '/api/reports/status': () => ({ running: false }),
  '/api/reports/get': b => library.get(b.name),
  '/api/hands': () => ({ sessions: [] }),
  '/api/practice': () => ({ rounds: [] }),
  '/api/practice/deal': async () => { await wait(slow); dealt.push(open.board); return deal(); },
  '/api/practice/act': async b => { await wait(slow); return b.solve === open.board ? { history: [], end: { kind: 'blind' } } : null; },
  '/api/practice/why': b => { asked.push(b.chosen); return {}; },
};
let waiting = 0;   // requests without an answer yet
globalThis.fetch = async (url, opt = {}) => {
  waiting += 1;
  const got = await routes[String(url).split('?')[0]]?.(opt.body ? JSON.parse(opt.body) : {});
  waiting -= 1;
  return got ? reply(200, got) : reply(400, { error: 'none' });
};
/** The page has all its answers and has drawn them, however busy this computer is. */
const settled = async () => { do await wait(20); while (waiting); await wait(20); };

const { initStreetReports } = await import('../web/js/street_report_view.js');
/** A turn report of the flop that went `line`, on a page of its own. */
async function report(line = [0, 0]) {
  const el = new El('div'), sent = [], said = [];
  document.body.append(el);
  const view = initStreetReports(el, { toast: t => said.push(t), onChange() {}, openInBrowse: path => sent.push(path), openReport() {}, refreshReports() {} });
  await view.build({ path: line.map(act) });
  await until('the report is there', () => el.querySelector('#sr-tabs'));
  return {
    el, sent, said, view,
    tab: async k => { await el.querySelector(`#sr-tabs [data-k="${k}"]`).click(); await wait(30); },
    /** The buttons of the line above the report: the decision it is at. */
    here: () => el.querySelectorAll('.hist-seg.current button.hist-chip'),
    back: async () => { await el.querySelectorAll('.hist-seg').at(-2).querySelector('button.hist-chip').click(); await wait(60); },
    river: () => words(el.querySelector('.sr-path')).replace(/^.*RIVER/, 'RIVER'),
  };
}

// ----- a solve with the seven-deuce prize: the report names it, and EQR goes by what winning is worth on each card -----
{
  const plain = node, prized = { ...SPOT, seven_deuce: { gain: 25, pay: 5 } };
  const tips = r => r.el.querySelectorAll('[data-tip]').map(e => e.dataset.tip).filter(t => t.startsWith('EQR')).join(' ');
  const without = await report();
  assert.doesNotMatch(words(without.el) + tips(without), /7-2 prize/);
  routes['/api/node'] = async b => ({ ...plain(b.path), prize: true, worth: b.path.some(s => s.card === 'Ks') ? [20, 20] : [12.5, 12.5] });
  open = Object.assign(SPOT, prized);
  const r = await report();
  assert.match(words(r.el), /7-2 prize 25/);
  assert.match(tips(r), /what winning the pot is worth, the 7-2 prize included/);
  // every hand makes 1 with half the pot's equity: of 20 on the king, of 12.5 on the five
  await r.tab('table');
  assert.deepEqual(r.el.querySelectorAll('.sr-table tr[data-card]').map(tr => tr.querySelectorAll('td').slice(-6).map(words)),
    [['1.00', '50%', '10%', '1.00', '50%', '10%'], ['1.00', '50%', '16%', '1.00', '50%', '16%']]);
  delete SPOT.seven_deuce;
  routes['/api/node'] = async b => { ask?.(b.path); await wait(slow); return node(b.path); };
}

// ----- READ THE RIVERS, and on to another decision while it reads -----
{
  const stay = await report();
  await stay.tab('paths');
  await stay.el.querySelector('#sr-rivers').click();
  await until('the rivers are read', () => stay.el.querySelector('#sr-busy')?.classList.contains('hidden') !== false);
  const right = stay.river();
  assert.match(right, /90%/);

  const r = await report();
  await r.tab('paths');
  slow = 4;
  r.el.querySelector('#sr-rivers').click();
  await wait(60);
  await r.here()[0].click();   // "Check": the other player's decision
  await wait(900);
  slow = 0;
  await r.back();
  if (!r.el.querySelector('.sr-path')) await r.tab('paths');
  assert.doesNotMatch(r.river(), /[1-8]\d%/, 'no rivers of the other decision are mixed in');
  await r.el.querySelector('#sr-rivers')?.click();   // it goes on where it stopped
  await wait(600);
  assert.equal(r.river(), right);
}

// ----- why hands bet, and on to another decision while it is worked out -----
{
  const r = await report();
  await r.tab('grids');
  whys.length = 0;
  r.el.querySelector('#sr-mode [data-k="why"]').click();
  await wait(20);
  await r.here()[0].click();
  await until('the other decision is worked out', () => whys.filter(x => x === '0 0 5d 0').length);
  await wait(100);
  await r.back();
  await until('the first one is worked out to its end', () => whys.includes('0 0 5d'));
  assert.deepEqual(whys.slice().sort(), ['0 0 5d', '0 0 5d 0', '0 0 Ks', '0 0 Ks 0'], 'each card of each decision once, and none in place of another');
}

// ----- a card of a report is opened in Browse only while its own solve is open -----
{
  const r = await report();
  await r.tab('chart');
  await r.el.querySelector('.sr-col').click();
  await wait(20);
  assert.equal(r.sent.length, 1);
  open = ELSE;
  await r.el.querySelector('.sr-col').click();
  await wait(20);
  assert.equal(r.sent.length, 1, 'the line of this report means nothing in the other solve');
  assert.match(r.said.join(), /no longer open/);
  open = SPOT;
}

// ----- the table, sorted by an action the next decision does not have -----
{
  raises = true;
  const r = await report();
  const table = () => r.el.querySelectorAll('.sr-table tr[data-card]').length;
  await r.here()[1].click(); await wait(60);   // "Bet 5": fold, call or raise
  await r.tab('table');
  await r.el.querySelector('th[data-sort="a2"]').click(); await wait(20);
  assert.equal(table(), 2);
  await r.back();
  await r.tab('table');
  assert.equal(table(), 2, 'every card is still in it');
  assert.match(words(r.el.querySelector('th.on')), /CARD/);
  raises = false;
}

// ----- another spot is opened while a report is read: nothing of that one is in it -----
{
  /** The other spot opens as soon as the page asks for a line that `wanted` picks. */
  const otherAt = async (wanted, press, ended) => {
    ask = path => { if (wanted(path.map(s => s.card || s.index).join(' '))) { open = ELSE; ask = null; } };
    await press();
    await until('that has ended', ended);
    assert.equal(ask, null);
    open = SPOT;
  };
  const GONE = /that solve has changed or is no longer open/;
  // the cards
  const el = new El('div');
  document.body.append(el);
  const view = initStreetReports(el, { toast() {}, onChange() {}, openInBrowse() {}, openReport() {}, refreshReports() {} });
  await otherAt(at => at === '0 0 5d', () => view.build({ path: [0, 0].map(act) }), () => el.querySelector('.sr-error'));
  assert.match(words(el), GONE);
  assert.ok(!el.querySelector('#sr-tabs'), 'no cards of the other solve are shown');
  assert.deepEqual(view.list(), [], 'and none are kept');
  // the flop, for the paths
  const r = await report(), flop = () => words(r.el.querySelector('.sr-pcol') || new El('i'));
  await otherAt(at => at === '', () => r.tab('paths'), () => r.el.querySelector('#sr-error-top'));
  assert.match(words(r.el), GONE);
  await r.tab('paths');
  await until('the flop is read again', flop);
  assert.match(flop(), /Check 70%/);
  // the rivers
  let rivers = 0;
  const press = () => r.el.querySelector('#sr-rivers').click();
  await otherAt(at => at.split(' ').length > 5 && ++rivers === 10, press, () => r.el.querySelector('#sr-error-here'));
  assert.match(words(r.el), GONE);
  await press();
  await until('the rivers are read', () => !r.el.querySelector('#sr-rivers') && !r.el.querySelector('#sr-busy-here'));
  assert.deepEqual([...new Set(r.river().match(/again \d+%/g))], ['again 90%'], 'no rivers of the other solve are mixed in');
  // why hands bet, card by card
  await r.tab('grids');
  whys.length = 0;
  await otherAt(at => at === '0 0 5d', () => r.el.querySelector('#sr-mode [data-k="why"]').click(), () => r.el.querySelector('.sr-error'));
  await r.tab('grids');
  await until('the rest is worked out', () => whys.length === 3);
  assert.deepEqual(whys, ['0 0 Ks', '0 0 5d', '0 0 5d'], 'what the other solve answered is asked again');
  await wait(60);
}

// ----- back to a decision while the next one's cards are read: "Reading the turn cards…" goes with it -----
{
  const r = await report();
  await r.here()[0].click(); await wait(60);
  const first = what => r.el.querySelectorAll('.hist-seg').at(-2).querySelectorAll('.hist-chip').find(c => what.test(words(c)));
  const busy = () => { const e = r.el.querySelector('#sr-busy'); return e.classList.contains('hidden') ? '' : words(e); };
  let read = 0;
  slow = 60; ask = () => { read += 1; };
  first(/Bet/).click();
  await until('its cards are asked for', () => read === 2);
  await first(/Check/).click();
  await wait(400);
  slow = 0; ask = null;
  assert.equal(busy(), '');
}

// ----- a report that is left while it is still being read -----
{
  const r = await report();
  r.view.close();
  slow = 30;
  const left = r.view.build({ path: [1, 1].map(act) });
  await wait(45);
  r.view.close();
  await left; await wait(400);
  slow = 0;
  const kept = r.view.list().map(m => m.name);
  assert.ok(kept.length, 'the first one is kept');
  for (const name of kept) assert.ok(await r.view.open(name), `${name} opens from the list`);
  assert.deepEqual(r.said, []);
}

// ----- the best size on one card, after two ways to play the flop -----
{
  for (const line of [[0, 0], [1, 1], [0, 0]]) {
    const r = await report(line);
    await r.tab('sizes');
    await r.el.querySelector('#sr-sweep').click();
    await until('the sizes are solved', () => r.el.querySelector('#sr-sweep-open'));
  }
  assert.deepEqual([...library].map(([name, x]) => [name, x.spot.starting_pot]), [['Best size 7h2c2dKs BB, pot 10', 10], ['Best size 7h2c2dKs BB, pot 20', 20]]);
}

// ----- a round of Practice, and another spot is opened meanwhile -----
{
  const { initPractice } = await import('../web/js/practice.js');
  const el = new El('div');
  document.body.append(el);
  const app = initPractice({ el, toast: t => assert.fail(t), openInMyHands() {}, openLine() {}, goTab() {} });
  const press = async what => { await el.querySelector(`[data-p="${what}"]`).click(); await settled(); };
  await app.show();
  await until('the open solve is offered', () => el.querySelector('[data-p="deal"]'));
  await press('deal');
  assert.match(words(el), /BTN vs BB/);
  await press('act');
  open = ELSE;
  app.hide();
  await app.show();
  await press('go');           // this one was dealt ahead, from the first solve
  await press('act');
  await press('go');
  assert.match(words(el), /Another spot was opened since this round began/);
  assert.ok(!el.querySelector('[data-p="act"]'), 'no hand of the other solve under the first one\'s name');
  await press('end');
  await press('more');         // DEAL MORE is more of the same round
  assert.match(words(el), /Another spot was opened/);
  await press('end');
  await until('the page for picking is back', () => el.querySelector('[data-p="deal"]'));
  await press('deal');
  assert.match(words(el), /CO vs SB/);
  assert.ok(el.querySelector('[data-p="act"]'));
}

// ----- DEAL on picks drawn before a phone opened another spot, and another game in the Preflop Lab -----
{
  const { initPractice } = await import('../web/js/practice.js');
  const six = table(['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'], 100), eight = table(['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'], 200);
  open = SPOT; game = six;
  localStorage.setItem('gtopen-practice-form', JSON.stringify({ pseat: 'CO' }));
  const el = new El('div');
  document.body.append(el);
  const app = initPractice({ el, toast: t => assert.fail(t), openInMyHands() {}, openLine() {}, goTab() {} });
  const press = async what => { await el.querySelector(`[data-p="${what}"]`).click(); await settled(); };
  await app.show();
  await until('both are offered', () => el.querySelector('[data-p="deal"]') && el.querySelector('[data-p="predeal"]'));
  assert.match(words(el), /BTN vs BB 7♥ 2♣ 2♦.*6 seats, 100 bb/);
  open = ELSE; game = eight;
  await press('deal');
  assert.match(words(el), /^CO vs SB A♥ K♦ 5♠ You play CO/);
  open = SPOT; game = six;
  await press('end');
  await until('the picks are drawn again', () => /BTN vs BB.*6 seats, 100 bb/.test(words(el)));
  game = eight;
  await press('predeal');
  assert.match(words(el), /8 seats, 200 bb · you play CO/);
  assert.match(words(el), /YOUR MOVE A♥ K♥ CO/, 'and that is the seat the hands are dealt to');
  game = six;
  await press('skip');
  assert.match(words(el), /Another game was opened in the Preflop Lab since this round began/);
  localStorage.removeItem('gtopen-practice-form');
  game = null;
}

// ----- END while a hand is being dealt, TRY IT AGAIN before the solve answers, and a miss looked at later -----
{
  const { initPractice } = await import('../web/js/practice.js');
  open = SPOT;
  const el = new El('div'), said = [], shown = [];
  document.body.append(el);
  const app = initPractice({ el, toast: t => said.push(t), openInMyHands() {}, openLine: path => shown.push(path), goTab() {} });
  const press = async (what, ms = 40) => { await el.querySelector(`[data-p="${what}"]`).click(); await (slow ? wait(ms) : settled()); };
  const answer = async kind => { await el.querySelectorAll('[data-p="act"]').find(b => new RegExp(kind, 'i').test(words(b))).click(); };
  await app.show();
  await until('the open solve is offered', () => el.querySelector('[data-p="deal"]'));
  await press('deal');
  asked.length = 0;
  // the first answer is a miss, and the one that counts: its WHY is asked for although it is taken back at once
  slow = 60;
  await answer('bet'); await wait(10);
  await press('again', 10);
  await answer('check');
  await until('both answers have their WHY', () => asked.length === 2);
  assert.deepEqual([...asked].sort(), [0, 1]);
  await wait(100);
  // the hand after the next one is still being dealt when the round is ended
  await press('go');
  slow = 250;
  await answer('check');
  await until('the second hand is over', () => asked.length === 3);
  await press('go');
  assert.match(words(el), /Dealing/);
  await press('end');
  await press('misses');
  assert.doesNotMatch(words(el), /Dealing/, 'the missed hand is on the table at once');
  assert.ok(el.querySelector('[data-p="act"]'));
  await answer('bet');
  await wait(300);
  slow = 0;
  await press('end');
  await press('why');
  await press('browse');
  assert.equal(shown.length, 1);
  open = ELSE;
  await press('browse');
  assert.equal(shown.length, 1, 'the line of this hand means nothing in the other spot');
  assert.match(said.join(), /another spot/);
  open = { ...SPOT, positions: ['SB', 'CO'] };
  await press('browse');
  assert.equal(shown.length, 2, 'other names for the seats are the same spot');
  open = SPOT;
}

assert.deepEqual(other, []);
console.log('page solves: ok');
process.exit(0);
