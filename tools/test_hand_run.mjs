// My Hands, a check from start to end on the real page code (web/js/my_hands.js)
// against a small server that is made up here: whatever the user looks at
// meanwhile, and whichever page started it, what the check found is kept. So
// are the hands of two files dropped at once, and those typed in on two pages.
// node tools/test_hand_run.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { El, reply, until, wait, words } from './mini_dom.mjs';
import { readHistory } from '../web/js/hand_history.js';
import { act, newDraft, play, toHand } from '../web/js/live_hand.js';
import { flopJob } from '../web/js/hand_check.js';

// ----- the server: two sessions, a preflop game, and a worker that is told when it is done -----
const read = f => readHistory(readFileSync(new URL(`./fixtures/${f}.txt`, import.meta.url), 'utf8')).hands;
const SEATS = ['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
/** A game in which the first call of a raise ends the betting. */
function node(path) {
  const did = path.map(k => ['fold', 'call', 'raise'][k]), raised = did.indexOf('raise');
  const live = SEATS.map((_, i) => did[i] !== 'fold');
  if (raised >= 0 && did.at(-1) === 'call') {
    const two = SEATS.map((_, i) => i === raised || i === did.length - 1);
    return { kind: 'pot_share', live: two, exportable: true, reaches_all: two.map(x => (x ? Array(169).fill(0.4) : [])), actions: [] };
  }
  if (path.length >= 6) return { kind: 'fold_win', live, actions: [] };
  const actions = [{ kind: 'fold', to: 0, label: 'Fold' }, { kind: 'call', to: raised >= 0 ? 2.5 : 1, label: 'Call' }, { kind: 'raise', to: raised >= 0 ? 8 : 2.5, label: 'Raise' }];
  return {
    kind: 'action', actor: path.length, actor_pos: SEATS[path.length], pot: 1.5, branch_probability: 0.1,
    actions: actions.map(a => ({ ...a, freq: 1 / 3 })), strategy: Array(3 * 169).fill(1 / 3),
  };
}
const db = new Map(), asked = [], failing = new Set();   // `failing`: paths whose next request does not get through
const opened = [];   // what OPEN IN BROWSE gave to Setup and Browse
let running = null, done = 0, slow = 0, ran = null, shares = false;
let walked = () => {};   // told of every decision of the Lab that is asked for
let late = null;   // the results of a running check are on their way until this promise is kept
let config = { positions: SEATS, stack: 100, posts: [0, 0, 0, 0, 0.5, 1], ante: 0 };
const routes = {
  '/api/version': () => ({ version: '1', server_level: 99 }),
  '/api/hands': () => ({ card: true, sessions: [...db].map(([name, s]) => ({ name, summary: s.doc.summary })) }),
  '/api/hands/get': async b => {
    const { doc, results, notes = {} } = structuredClone(db.get(b.name));
    if (b.results_only) await late;
    return b.results_only ? { results, notes } : { doc, results, notes };
  },
  '/api/hands/save': b => { const was = db.get(b.name); db.set(b.name, { ...was, doc: b.doc, results: b.fresh ? {} : was?.results || {} }); return { ok: true }; },
  '/api/hands/note': b => { const s = db.get(b.name); s.notes = { ...s.notes, [b.id]: { note: b.note } }; return { ok: true }; },
  '/api/hands/run': b => { running = b.name; ran = b; return { ok: true }; },
  '/api/hands/status': () => (running ? { running: true, name: running, done, total: 9, seconds: 0 } : { running: false }),
  '/api/share': () => ({ on: true, hands: true }),
  '/api/preflop/session': () => ({ config, state: 'done', iteration: 500, seats: [] }),
  '/api/preflop/node': async b => { walked(); await wait(slow); return node(b.path || []); },
  '/api/preflop/action-evs': () => ({ evs: Array.from({ length: 3 * 169 }, (_, i) => Math.floor(i / 169)) }),
  '/api/preflop/export': () => ({ range_oop: 'AA,AQo,KJo', range_ip: 'AA,AQo,KJo', pot_bb: 5.5, eff_stack_bb: 97.5, positions: ['BB', 'BTN'] }),
};
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0], said = opt.body ? JSON.parse(opt.body) : {};
  asked.push(path);
  if (failing.delete(path)) throw new TypeError('Failed to fetch');
  if (path === '/api/hands/get' && !db.has(said.name)) return reply(404, 'no such session of hands');
  return routes[path] ? reply(200, await routes[path](said)) : reply(400, { error: 'none' });
};

const { initMyHands } = await import('../web/js/my_hands.js');
/** One open page, with the clicks the test needs. */
async function page() {
  const els = Object.fromEntries(['main', 'sessions', 'drop', 'file', 'liveOpen', 'live', 'addNote', 'count'].map(k => [k, new El('div')]));
  document.body.append(...Object.values(els));
  const app = initMyHands({ els, toast: text => assert.fail(text), openHand: h => opened.push(h), namesLab: () => shares });
  await app.show();
  await until('the sessions are listed', () => els.sessions.querySelector('.mh-lib'));
  return {
    app, els, text: () => words(els.main),
    open: async name => { await els.sessions.querySelector(`.mh-lib[data-name="${name}"]`).click(); await wait(30); },
    check: () => { els.main.querySelector('[data-act="check"]').click(); },
  };
}
const saved = name => { const { doc, results } = db.get(name); return { hands: doc.hands.length, checked: Object.keys(doc.pre || {}).length, flops: Object.keys(doc.jobs || {}).length, solved: Object.keys(results).length, lost: doc.summary?.lost }; };
const LOST = { street: 0, pos: 'BB', pot: 10, actions: [{ label: 'Check', kind: 'check' }, { label: 'Bet 5', kind: 'bet', amount: 5 }], freqs: [0.5, 0.5], mine: [1, 0], evs: [6, 3.5], chosen: 1, loss: 2.5, path: [] };
/** The worker solves every flop of the session, each with a loss of 2.5 bb. */
const solveAll = name => { const s = db.get(name); for (const id of Object.keys(s.doc.jobs)) s.results[id] = { ok: true, decisions: [LOST], cut: null }; running = null; };

const A = read('hands_sample').filter(h => !h.tour), B = read('hands_coinpoker').filter(h => h.board.length >= 3 && h.flop.some(s => s.p === h.hero)).slice(0, 2);
assert.ok(A.length >= 3 && B.length === 2);
// B was checked before: two flops, 2.5 bb lost on each
const job = h => ({ id: h.id, hero: 0, combo: 'AsKd', steps: [], spot: { board: h.board.slice(0, 3).join(''), range_oop: '#0', range_ip: '#0', oop: [], ip: [] } });
const doneB = () => ({
  doc: {
    v: 1, name: 'B', bb: 1, hands: B, skips: {}, ranges: ['AA'], game: { text: 'a game', positions: [] }, summary: { checked: true, hands: 2, lost: 5 },
    pre: Object.fromEntries(B.map(h => [h.id, { decisions: [], cut: null, end: { kind: 'pot_share', two: true, live: [], held: [] } }])),
    jobs: Object.fromEntries(B.map(h => [h.id, job(h)])),
  },
  results: Object.fromEntries(B.map(h => [h.id, { ok: true, decisions: [LOST], cut: null }])),
});
const startA = () => db.set('A', { doc: { v: 1, name: 'A', bb: 1, hands: A, summary: { hands: A.length } }, results: {} });

// ----- another session is looked at while the hands are walked, then the first one again -----
{
  db.set('B', doneB()); startA();
  slow = 5;
  const pc = await page();
  await pc.open('A');
  pc.check();
  await pc.open('B'); await pc.open('A');
  await until('the flops are being solved', () => asked.includes('/api/hands/run'));
  const { checked, flops } = saved('A');
  assert.equal(checked, A.length);
  assert.ok(flops > 0, 'the sample has flops');
  solveAll('A');
  await until('the check has ended', () => !pc.app.busy());
  await wait(60);
  const end = saved('A');
  assert.equal(end.checked, A.length, 'the check before the flop is kept');
  assert.equal(end.solved, flops, 'and so is every solved flop');
  assert.ok(end.lost >= 2.5 * flops, `${end.lost}`);
  assert.doesNotMatch(pc.text(), /CHECK \d+ HANDS/, 'the page does not offer the check again');
}

// ----- another session stays open: it keeps what it shows -----
{
  db.clear(); asked.length = 0;
  startA(); db.set('B', doneB());
  const pc = await page();
  await pc.open('B');
  const before = pc.text();
  assert.match(before, /5\.0|2\.50/);
  await pc.open('A');
  pc.check();
  await pc.open('B');
  await until('the flops are being solved', () => asked.includes('/api/hands/run'));
  await wait(60);
  assert.doesNotMatch(pc.text(), /Nothing given up|flop not solved yet/, 'the other session is not emptied');
  solveAll('A');
  await until('the check has ended', () => !pc.app.busy());
  await wait(60);
  assert.ok(saved('A').lost > 0);
  assert.deepEqual(saved('B'), { hands: 2, checked: 2, flops: 2, solved: 2, lost: 5 });
}

// ----- another game is opened in the Preflop Lab while the hands are walked: no session of two games -----
{
  db.clear(); asked.length = 0;
  startA();
  const pc = await page(), lab = config;
  await pc.open('A');
  let steps = 0;
  walked = () => { if (++steps === 7) config = { ...lab, stack: 40 }; };   // in the middle of it, however busy this computer is
  pc.check();
  await until('some hands are walked', () => steps > 6);
  walked = () => {};
  await until('the check has ended', () => !pc.app.busy());
  assert.match(pc.text(), /The game in the Preflop Lab changed/);
  assert.deepEqual(saved('A'), { hands: A.length, checked: 0, flops: 0, solved: 0, lost: undefined });
  assert.ok(!asked.includes('/api/hands/run'));
  pc.check();
  await until('the flops are being solved', () => asked.includes('/api/hands/run'));
  assert.equal(db.get('A').doc.game.stack, 40, 'the next check is against that game');
  solveAll('A');
  await until('the second check has ended', () => !pc.app.busy());
  config = lab;
}

// ----- another session is opened while the flops solved so far are on their way -----
{
  db.clear(); asked.length = 0;
  startA(); db.set('B', { ...doneB(), notes: { [B[0].id]: { note: 'mine' } } });
  const pc = await page();
  await pc.open('A');
  pc.check();
  await until('the flops are being solved', () => asked.includes('/api/hands/run'));
  await wait(60);
  let arrive;
  late = new Promise(ok => { arrive = ok; });
  asked.length = 0; done = 4;
  await until('the page asks for them', () => asked.includes('/api/hands/get'));
  await pc.open('B');
  const before = pc.els.main.innerHTML;
  assert.match(before, /data-tip="mine"/);
  arrive(); late = null;
  await wait(60);
  assert.equal(pc.els.main.innerHTML, before, 'the session that is open keeps its own flops and notes');

  // the same moment, and the user has written a note: it is sent, and not in what arrives
  await pc.open('A');
  const mark = () => pc.els.main.querySelector(`.mh-row[data-id="${A[0].id}"] .mh-mk`), at = El.prototype.getBoundingClientRect;
  El.prototype.getBoundingClientRect = () => ({ top: 10, bottom: 30, left: 10, right: 30, width: 20, height: 20 });   // (the box closes when its mark is nowhere)
  mark().click();
  const box = document.querySelector('.mh-markbox textarea');
  late = new Promise(ok => { arrive = ok; });
  asked.length = 0; done = 8;
  await until('the page asks once more', () => asked.includes('/api/hands/get'));
  box.value = 'he always calls'; box.fire('input', { target: box });
  await until('the note is sent', () => db.get('A').notes);
  await wait(20);
  arrive(); late = null;
  await wait(60);
  assert.equal(mark().dataset.tip, 'he always calls');
  // what another window writes later is not hidden by it
  db.get('A').notes = { [A[0].id]: { note: 'from the phone' } };
  await pc.open('B'); await pc.open('A');
  assert.equal(mark().dataset.tip, 'from the phone');
  El.prototype.getBoundingClientRect = at;

  running = null; done = 0;
  await until('the check has ended', () => !pc.app.busy());
}

// ----- a page that had the session open before another one checked it again -----
{
  db.clear();
  db.set('B', doneB());
  const phone = await page();
  await phone.open('B');
  const newer = doneB();
  newer.doc.game.text = 'a newer game';
  newer.doc.hands = B.map((h, i) => (i ? h : { ...h, mark: { note: 'mine' } }));
  db.set('B', newer);
  running = 'B';
  await until('the phone follows', () => phone.app.busy());
  running = null;
  await until('the phone sees the end', () => !phone.app.busy());
  await wait(60);
  assert.equal(db.get('B').doc.game.text, 'a newer game');
  assert.deepEqual(db.get('B').doc.hands[0].mark, { note: 'mine' });
}

// ----- CHECK THE REST on a page that has the session as it was before another one changed it -----
{
  // one flop is left to solve. Another page has checked the hands against another game since, or added one
  const stale = async change => {
    db.clear();
    const half = doneB();
    delete half.results[B[1].id];
    db.set('B', half);
    const pc = await page();
    await pc.open('B');
    db.set('B', change(structuredClone(half)));
    ran = null;
    return pc;
  };
  const game2 = s => { s.doc.game.text = 'a newer game'; s.doc.ranges = ['KK']; s.results = {}; return s; };
  let pc = await stale(game2);
  pc.els.main.querySelector('[data-act="rest"]').click();
  await until('the rest is being solved', () => ran);
  assert.deepEqual(ran.jobs.map(j => j.spot.range_oop), ['KK', 'KK'], 'the flops of the check the session has now');
  running = null;
  await until('the check has ended', () => !pc.app.busy());
  // the same for one hand whose flop is solved again (two clicks are one run)
  pc = await stale(game2);
  await pc.els.main.querySelector(`.mh-row[data-id="${B[0].id}"]`).click(); await wait(20);
  const again = pc.els.main.querySelector('[data-act="why"]');
  asked.length = 0;
  again.click(); again.click();
  await until('that flop is being solved', () => ran);
  assert.deepEqual(ran.jobs.map(j => [j.id, j.spot.range_oop]), [[B[0].id, 'KK']]);
  assert.equal(asked.filter(path => path === '/api/hands/run').length, 1);
  running = null;
  await until('the check has ended', () => !pc.app.busy());

  // with SHARE SOLVES on the page writes the session before it solves the rest (a check from before 1.35 names no Lab export)
  shares = true;
  const own = { hands: A, pre: Object.fromEntries(A.map(h => [h.id, { decisions: [], cut: null, end: { kind: 'pot_share', two: true, live: [], held: [] } }])) };
  const named = A.find(h => h.board.length >= 3 && h.flop.some(s => s.p === h.hero));
  pc = await stale(() => ({ doc: { ...doneB().doc, ...own, game: { text: '6 seats, 100 bb', positions: SEATS }, jobs: { [named.id]: job(named) } }, results: {} }));
  const phone = id => { const more = structuredClone(db.get('B')); more.doc.hands.push({ ...B[0], id }); db.set('B', more); };
  phone('before');
  asked.length = 0;
  pc.els.main.querySelector('[data-act="rest"]').click();
  await until('the exports are being named', () => asked.includes('/api/preflop/node'));
  phone('meanwhile');
  await until('the rest is being solved', () => ran);
  assert.ok(db.get('B').doc.jobs[named.id].lab?.oop, 'the export was named');
  assert.deepEqual(db.get('B').doc.hands.slice(-2).map(h => h.id), ['before', 'meanwhile'], 'the hands added on the phone are kept');
  shares = false; running = null;
  await until('the check has ended', () => !pc.app.busy());
}

// ----- a flop three players took, kept by a GTOpen whose tree took a big stack's bet for all-in later -----
{
  db.clear();
  const [was] = read('hands_three'), hand = { ...was, river: was.river.map(s => (s.a === 'bet' ? { ...s, to: 20 } : s)) };
  const exp = { ranges: ['99', 'KQs', 'AA'], rake_pct: 5, rake_cap: 3 };
  const now = flopJob(hand, exp, { held: Array(6).fill(1), three: true });
  assert.equal(now.spot.allin_threshold, 100);
  const doc = {
    v: 1, name: 'Three', bb: 1, hands: [hand], skips: {}, ranges: ['99', 'KQs', 'AA'], game: { text: 'a game', positions: [] }, summary: { checked: true, hands: 1, lost: 0 },
    pre: { [hand.id]: { decisions: [], cut: null, end: { kind: 'pot_share', two: false, live: [], held: [] } } },
    jobs: { [hand.id]: { ...now, spot: { ...now.spot, ranges: ['#0', '#1', '#2'], allin_threshold: 67 } } },
  };
  // that it is left to solve stays so where the flops of three are left out: nothing to write when the session is opened
  db.set('Three', { doc: { ...doc, summary: { ...doc.summary, waiting: 1 } }, results: {} });
  localStorage.setItem('gtopen-hands-opts', '{"three":false}');
  asked.length = 0;
  await (await page()).open('Three');
  localStorage.removeItem('gtopen-hands-opts');
  assert.ok(!asked.includes('/api/hands/save'));

  // the flop is solved with the rule as it is now, in the rest of a check and alone
  db.set('Three', { doc, results: {} });
  let pc = await page();
  await pc.open('Three');
  ran = null;
  pc.els.main.querySelector('[data-act="rest"]').click();
  await until('the flop is being solved', () => ran);
  assert.deepEqual([ran.jobs[0].spot.allin_threshold, ran.jobs[0].spot.ranges], [100, exp.ranges]);
  running = null;
  await until('the check has ended', () => !pc.app.busy());

  // BROWSE builds today's tree. A result that names the rules of its tree says where in it the decision is; for an older one the hand's steps do
  const path = [...'001012'].map(i => ({ type: 'action', index: +i }));
  const result = { ok: true, players: 3, menu: 0, exploit_pct: 0.3, cut: null, decisions: [{ ...LOST, players: 2, path: path.slice(0, 4) }] };
  for (const rules of [undefined, { growing_limit: true }]) {
    db.set('Three', { doc, results: { [hand.id]: { ...result, rules } } });
    pc = await page();
    await pc.open('Three');
    await pc.els.main.querySelector(`.mh-row[data-id="${hand.id}"]`).click(); await wait(20);
    opened.length = 0;
    pc.els.main.querySelector('[data-act="browse"]').click();
    const [to] = opened;
    assert.equal(to.spot.allin_threshold, 100);
    assert.deepEqual(to.steps, now.steps.slice(0, 4));
    assert.deepEqual(to.path, rules && path.slice(0, 4));
  }
  // (and WHY, which solves that one flop again)
  ran = null;
  pc.els.main.querySelector('[data-act="why"]').click();
  await until('that flop is being solved', () => ran);
  assert.equal(ran.jobs[0].spot.allin_threshold, 100);
  running = null;
  await until('the check has ended', () => !pc.app.busy());
}

// ----- a check that ended while no page was open: the list gets its numbers -----
{
  db.clear();
  const left = doneB();
  left.doc.summary = { checked: true, hands: 2, lost: 0, per100: 0, waiting: 2 };
  db.set('B', left);
  running = 'B';
  const early = await page();
  await early.open('B');
  assert.equal(saved('B').lost, 0, 'not while it still runs');
  running = null;
  await until('that page sees the end', () => !early.app.busy());
  db.set('B', { ...left, doc: { ...left.doc, summary: { ...left.doc.summary, waiting: 2, lost: 0 } } });
  let pc = await page();
  await pc.open('B');
  await until('the list is right', () => saved('B').lost === 5);
  assert.equal(db.get('B').doc.summary.waiting, 0);

  // one hand's flop solved alone, with nothing left to solve before
  const kept = summary => db.set('B', { ...left, doc: { ...left.doc, summary: { checked: true, hands: 2, per100: 250, waiting: 0, ...summary } } });
  kept({ lost: 0, per100: 0 });
  pc = await page();
  await pc.open('B');
  await until('the list is right', () => saved('B').lost === 5);
  // a hair off the last digit, as the server can hand a number back: nothing to write, or it would be written at every opening
  kept({ lost: 5.000000000000001 });
  asked.length = 0;
  await (await page()).open('B');
  assert.ok(!asked.includes('/api/hands/save'));
}

// ----- a second file while the first one is still being read: two sessions, no hand lost -----
{
  db.clear();
  db.set('B', doneB());
  const pc = await page();
  const text = readFileSync(new URL('./fixtures/hands_sample.txt', import.meta.url), 'utf8'), ids = read('hands_sample').map(h => h.id);
  // another table of the same stakes on the same day: only the hands' numbers differ
  const table2 = text.replace(/(Hand #\D*)(\d+)/g, (_, a, n) => a + String(9e12 + Number(n.slice(-6))));
  const ids2 = readHistory(table2).hands.map(h => h.id);
  assert.equal(new Set([...ids, ...ids2]).size, ids.length + ids2.length);
  const file = (name, t, ms) => ({ name, text: async () => { await wait(ms); return t; }, arrayBuffer: async () => { await wait(ms); return new TextEncoder().encode(t).buffer; } });
  const drop = f => { pc.els.drop.fire('drop', { dataTransfer: { files: [f] } }); };
  drop(file('table1.txt', text, 60));
  await wait(10);
  drop(file('table2.txt', table2, 0));
  const held = () => [...db].filter(([n]) => n !== 'B').map(([, s]) => s.doc);
  await until('both are read in', () => held().length === 2);
  assert.deepEqual(held().map(d => [d.file, d.hands.length]), [['table1.txt', ids.length], ['table2.txt', ids2.length]]);

  // dropped once more while the request for the list does not get through: the session the
  // file became before is not written over, nor does it leave the list
  const name = held()[0].name, listed = () => pc.els.sessions.querySelectorAll('.mh-lib').length;
  db.get(name).results = { solved: 1 };
  failing.add('/api/hands');
  drop(file('table1.txt', text, 0));
  await until('the page has said something', () => /is not answering/.test(words(pc.els.addNote)));
  assert.deepEqual([db.get(name).results, db.size, listed()], [{ solved: 1 }, 3, 3]);
}

// ----- hands typed in on a phone and on a PC that has the same session open -----
{
  db.clear();
  globalThis.confirm = () => true;
  const G = { seats: 6, sb: 1, bb: 2, stack: 200 };
  /** Folded round to the user's raise on the button, and everybody folds. */
  const draft = cards => {
    let d = { ...newDraft(G, 3), cards };
    for (let i = 0; i < 12 && play(d).turn >= 0; i++) { const s = play(d); d = act(d, s.turn === 3 ? 'raise' : 'fold', 6); }
    return d;
  };
  const typed = (id, cards) => toHand(draft(cards), { id, date: '2026-12-26 20:00' });
  const live = { game: G, unit: '$' };
  db.set('Live', { doc: { v: 1, name: 'Live', title: 'Live', bb: 2, live, hands: [typed('one', ['Ah', 'Kh']), typed('two', ['Qs', 'Qd'])], summary: { typed: true, hands: 2, last: '2026-12-26 20:00', live } }, results: {} });
  const now = () => db.get('Live').doc.hands.map(h => h.cards.join(''));
  const type = async (p, cards, session = 'Live') => {
    await p.els.live.querySelector('[data-l="close"]')?.click(); await wait(20);
    localStorage.setItem('gtopen-live-hand', JSON.stringify({ d: draft(cards), unit: '$', session, title: 'Live', at: Date.now() }));
    await p.els.liveOpen.click(); await wait(20);
    await p.els.live.querySelector('[data-l="save"]').click(); await wait(60);
  };
  const pc = await page(), phone = await page(), tablet = await page();
  await pc.open('Live');
  await type(phone, ['Jc', 'Jd']);
  await type(pc, ['Ts', '9s']);
  assert.deepEqual(now(), ['AhKh', 'QsQd', 'JcJd', 'Ts9s'], 'a hand typed on the PC keeps the one typed on the phone');
  await type(tablet, ['8c', '8d']);
  await pc.els.main.querySelector('.mh-row[data-id="two"]').click(); await wait(20);
  // (one more comes in while the question stands there)
  const sure = globalThis.confirm;
  globalThis.confirm = () => { const more = structuredClone(db.get('Live')); more.doc.hands.push(typed('late', ['3c', '3d'])); db.set('Live', more); return true; };
  await pc.els.main.querySelector('[data-act="tdel"]').click(); await wait(60);
  globalThis.confirm = sure;
  assert.deepEqual(now(), ['AhKh', 'JcJd', 'Ts9s', '8c8d', '3c3d'], 'and so does one deleted there');
  assert.equal(db.get('Live').doc.summary.hands, 5);
  assert.equal(pc.els.main.querySelectorAll('.mh-row').length, 5, 'the PC shows what is there now');
  // each begins a session of its own, and the PC does not know yet of the phone's
  await type(phone, ['5c', '5d'], null);
  await type(pc, ['4c', '4d'], null);
  assert.deepEqual([...db].slice(1).map(([name, s]) => [name, s.doc.title, s.doc.hands.map(h => h.cards.join(''))]),
    [['Live 2', 'Live (2)', ['5c5d']], ['Live 3', 'Live (3)', ['4c4d']]], 'the PC takes a name that is free now');

  // CHECK THE NEW HAND: the others keep their check, unless the Lab holds another game by then
  const press = async act => {
    const p = await page();
    await p.open('Live');
    await p.els.main.querySelector(`[data-act="${act}"]`).click();
    await until('the hands are checked', () => !p.app.busy());
    await wait(60);
  };
  const add = (id, cards) => db.get('Live').doc.hands.push(typed(id, cards));
  const checked = () => Object.values(db.get('Live').doc.pre), lab = config;
  await press('check');
  for (const x of checked()) x.first = true;
  add('five', ['7c', '7d']);
  await press('new');
  assert.deepEqual([checked().length, checked().filter(x => x.first).length], [6, 5]);
  add('six', ['6c', '6d']);
  config = { ...lab, open_raises: [3] };   // as many seats and as deep, but another raise size
  await press('new');
  assert.deepEqual([checked().length, checked().filter(x => x.first).length], [7, 0], 'no hand keeps a check against the other game');
  config = lab;
}

// ----- a session that is deleted in another window while this one shows it -----
{
  const G = { seats: 6, sb: 1, bb: 2, stack: 200 }, live = { game: G, unit: '$' };
  let d = { ...newDraft(G, 3), cards: ['Ah', 'Kh'] };
  for (let i = 0; i < 12 && play(d).turn >= 0; i++) d = act(d, play(d).turn === 3 ? 'raise' : 'fold', 6);
  const hands = ['one', 'two'].map(id => toHand(d, { id, date: '2026-12-26 20:00' }));
  const show = async () => {
    db.clear();
    db.set('B', doneB());
    db.set('Live', { doc: { v: 1, name: 'Live', title: 'Live', bb: 2, live, hands, summary: { typed: true, hands: 2, live } }, results: {} });
    const pc = await page();
    await pc.open('Live');
    return pc;
  };
  const gone = (pc, how) => {
    assert.match(pc.text(), /This session is not there any more: it was deleted in another window\./, how);
    assert.deepEqual([...pc.els.sessions.querySelectorAll('.mh-lib')].map(e => e.dataset.name), ['B'], how);
  };
  let pc = await show();
  await pc.open('B');
  db.delete('Live');
  await pc.open('Live'); gone(pc, 'opened from the list');
  pc = await show();
  db.delete('Live');
  pc.check(); await wait(60); gone(pc, 'checked');
  assert.ok(!pc.app.busy());
  pc = await show();
  await pc.els.main.querySelector('.mh-row[data-id="two"]').click(); await wait(20);
  db.delete('Live');
  await pc.els.main.querySelector('[data-act="tdel"]').click(); await wait(60); gone(pc, 'one of its hands deleted');
  // a hand typed in for it is not lost: the next SAVE begins a session with it
  pc = await show();
  localStorage.setItem('gtopen-live-hand', JSON.stringify({ d, unit: '$', session: 'Live', title: 'Live', at: Date.now() }));
  await pc.els.liveOpen.click(); await wait(20);
  db.delete('Live');
  const save = async () => { await pc.els.live.querySelector('[data-l="save"]').click(); await wait(60); };
  await save();
  assert.match(words(pc.els.live), /deleted in another window\. Save the hand once more and it goes into a new one\./);
  await save();
  const [name, made] = [...db].at(-1);
  assert.deepEqual([db.size, /^Live 1-2/.test(name), made.doc.hands.map(h => h.cards.join(''))], [2, true, ['AhKh']]);
}

// ----- a hand is typed in on the phone while the PC checks that session -----
{
  db.clear(); asked.length = 0;
  startA();
  const pc = await page(), ids = () => db.get('A').doc.hands.slice(A.length).map(h => h.id);
  const phone = id => { const more = structuredClone(db.get('A')); more.doc.hands.push({ ...B[0], id }); db.set('A', more); };
  await pc.open('A');
  let steps = 0;
  walked = () => { if (++steps === 7) phone('while they are walked'); };
  pc.check();
  await until('the flops are being solved', () => asked.includes('/api/hands/run'));
  walked = () => {};
  assert.deepEqual(ids(), ['while they are walked']);
  phone('while the flops are solved');
  solveAll('A');
  await until('the check has ended', () => !pc.app.busy());
  await wait(60);
  assert.deepEqual(ids(), ['while they are walked', 'while the flops are solved'], 'both are still there');
  assert.equal(saved('A').checked, A.length, 'and wait for their check');
  assert.ok(saved('A').lost > 0);
}

console.log('hand run: ok');
process.exit(0);
