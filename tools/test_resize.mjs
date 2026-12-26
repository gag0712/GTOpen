// Browse's "other bet sizes" box and "closer from here" above it
// (web/js/resize.js): what typed sizes mean, what the comparison and the
// closer solve say, and the step to a solved menu and back.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

globalThis.document = globalThis.document || {
  addEventListener() {}, createElement: () => ({ style: {}, classList: { add() {}, remove() {}, toggle() {} } }),
  getElementById: () => null, querySelector: () => null, querySelectorAll: () => [], documentElement: { style: {} },
};
globalThis.localStorage = globalThis.localStorage || { getItem: () => null, setItem() {} };
const { readMenus, menuName, against, verdict, closeness, closer, initResize, USUAL } = await import('../web/js/resize.js');

// one solve per word; a plus puts sizes in one menu
assert.deepEqual(readMenus(USUAL), ['25', '33', '50', '75', '125']);
assert.deepEqual(readMenus('33, 75%  33 + 75'), ['33', '75', '33 75']);
assert.deepEqual(readMenus('50 50 a 2.5x'), ['50', 'a', '2.5x']);
for (const bad of ['', '  ', 'abc', '-5', '0', '33+', '5..5', '<b>']) assert.equal(readMenus(bad), null, bad);
assert.equal(menuName('33 75'), '33% + 75%');
assert.equal(menuName('a'), 'all-in');
assert.equal(menuName('50 a300'), '50% + all-in up to 300%');
assert.equal(menuName('2.5x'), '2.5x');
assert.deepEqual(readMenus('E 2e 33+3e150'), ['e', '2e', '33 3e150']);
for (const bad of ['4e', 'e0', '2.5e', 'e-20']) assert.equal(readMenus(bad), null, bad);
assert.deepEqual(readMenus('A300 50+a150%'), ['a300', '50 a150'], 'as in Setup');
for (const bad of ['a0', 'a-5', 'a3x']) assert.equal(readMenus(bad), null, bad);
assert.equal(menuName('e'), 'geometric');
assert.equal(menuName('33 2e150'), '33% + geometric over 2 streets up to 150%');

// against the solve: a gap the two solves cannot tell is not a number
const st = { ev: 10, gap: 0.02, running: false, best: 1, rows: [
  { menu: '33', ev: 10.01, gap: 0.01, tie: false },
  { menu: '75', ev: 10.5, gap: 0.01, tie: false },
] };
assert.deepEqual(against(st, st.rows[0]), { text: 'about the same', level: true });
assert.deepEqual(against(st, st.rows[1]), { text: '+0.50', level: false });
assert.equal(against(st, { ev: 9, gap: 0.01 }).text, '\u22121.00');

assert.equal(verdict(st, 'BB'), 'Best here: 75%, 0.50 better for BB than the sizes in the solve.');
assert.equal(verdict({ ...st, running: true }, 'BB'), '', 'nothing is best before all are done');
const tied = { ...st, rows: [{ ...st.rows[0], ev: 10.495, tie: true }, st.rows[1], { menu: '125', ev: 9, gap: 0.01 }] };
assert.match(verdict(tied, 'BB'), /Best here: 75% \(33% too close to tell apart from it\)/);
assert.match(verdict({ ...tied, rows: tied.rows.slice(0, 2) }, 'BB'), /too close to tell apart/);
assert.match(verdict({ ...st, best: 0, rows: [st.rows[0]] }, 'BB'), /^33% is no better than/);
for (const s of [verdict(st, 'BB'), verdict(tied, 'BB')]) assert.doesNotMatch(s, /exploit/i);

// closer: how far the play is from perfect, in % of the pot here
const far = pct => closeness({ gap: pct, pot: 100 });
assert.equal(far(8.27), 'The play here is rough: 8.3% of the pot from perfect play.');
assert.equal(far(0.42), 'The play here is 0.42% of the pot from perfect play.');
assert.equal(far(0.16), 'The play here is fine: 0.16% of the pot from perfect play.');
assert.equal(far(0.001), 'The play here is fine: under 0.01% of the pot from perfect play.');
const done = { pot: 200, ev: 41.9, gap: 16.6, closer: true, rows: [{ menu: '', ev: 52.39, gap: 0.09 }] };
assert.equal(closer(done, 'BTN'), "Now 0.04% of the pot from perfect play, was 8.3%. BTN's EV here is 52.39, was 41.90.");
// an EV the closer solve cannot tell from the old one is not news
assert.equal(closer({ ...done, ev: 52.31 }, 'BTN'), 'Now 0.04% of the pot from perfect play, was 8.3%.');

// with all three players in there is no one perfect play to be close to: the
// same number is what a player could still gain
const far3 = pct => closeness({ gap: pct, pot: 100 }, true);
assert.equal(far3(8.27), 'The play here is rough: a player could still gain 8.3% of the pot by playing differently.');
assert.equal(far3(0.42), 'Here a player could still gain 0.42% of the pot by playing differently.');
assert.equal(far3(0.16), 'The play here is fine: a player could still gain 0.16% of the pot by playing differently.');
assert.equal(closer({ ...done, ev: 52.31 }, 'BTN', true), 'Now a player could still gain 0.04% of the pot by playing differently, was 8.3%.');

// closer: after a rest the row says how rough the play is, its one button
// solves, stops and shows, and nothing is solved without it
{
  const sent = [];
  let job = { id: 0, rows: [] }, rough = 16.6, measuring = 0, unasked = 'too much';
  globalThis.fetch = async (url, { method, body }) => {
    const ask = body ? JSON.parse(body) : null;
    if (method === 'POST') sent.push([url, ask]);
    const base = { pot: 200, ev: 41.9, gap: rough, hands: rough > 1 ? 'OOP <b>hardly</b> bets' : '', rows: [] };
    let reply = job;
    if (url === '/api/resize/loaded') { await rest(measuring); reply = { ...base, id: 0 }; }
    else if (url === '/api/resize/stop') { job = { id: 0, rows: [] }; reply = job; }
    else if (ask?.by_itself && unasked === 'too much') reply = { id: 0, rows: [] };
    else if (method === 'POST') reply = job = { ...base, id: 7, running: true, closer: ask.closer, menus: ask.menus || [''], target_pct: 0.05 };
    return { ok: true, status: 200, json: async () => reply };
  };
  const on = {};
  const el = { innerHTML: '', classList: { add() {}, remove() {}, toggle() {} }, querySelectorAll: () => [],
    querySelector: q => (q !== '.rz-toggle' && !el.innerHTML.includes(`id="${q.slice(1)}"`) ? null
      : { addEventListener: (type, f) => { on[`${q} ${type}`] = f; }, focus() {} }) };
  const shown = [];
  const box = initResize(el, { posLabel: p => ['BB', 'BTN'][p], running: () => false, onScreen: () => true, solve: () => '1', show: at => shown.push(at), back: () => shown.push('back') });
  const view = { node_type: 'action', street: 1, board: ['Ks'], player: 1, actions: [{ kind: 'fold' }, { kind: 'call' }, { kind: 'raise' }],
    players: [{ hands: [] }, { hands: [{ reach: 1, strategy: [0, 1, 0] }] }] };
  const rest = ms => new Promise(r => setTimeout(r, ms));
  const button = () => /id="rz-closer"[^>]*>([^<]*)</.exec(el.innerHTML)?.[1];
  const at = [{ type: 'action', index: 1 }];

  box.update(view, []);
  assert.equal(button(), undefined, 'at the start of the spot it is the solve itself that goes on');
  box.update(view, at);
  assert.equal(button(), 'SOLVE CLOSER');
  assert.equal(sent.length, 0, 'not before a rest');
  await rest(800);
  assert.deepEqual(sent.splice(0), [['/api/resize/loaded', { path: at }]]);
  assert.match(el.innerHTML, /The play here is rough: 8\.3% of the pot/);
  assert.match(el.innerHTML, /OOP &lt;b&gt;hardly&lt;\/b&gt; bets/, 'why the hands are not reliable');
  // there and back: said at once, not measured again
  box.update(view, [{ type: 'action', index: 0 }]);
  box.update(view, at);
  assert.match(el.innerHTML, /The play here is rough/);
  await rest(800);
  assert.deepEqual(sent.splice(0), []);

  on['#rz-closer click']();
  await rest(20);
  assert.deepEqual(sent.splice(0), [['/api/resize', { path: at, closer: true }]]);
  assert.equal(button(), 'STOP');
  Object.assign(job, { exploit_pct: 0.31 });
  await rest(450);
  assert.match(el.innerHTML, /Solving: 0\.31% of the pot from perfect play, going to 0\.05%\.</);
  Object.assign(job, { left_secs: 190 });
  await rest(450);
  assert.match(el.innerHTML, /going to 0\.05%\. About 3 min left\.</);
  Object.assign(job, { running: false, exploit_pct: null, left_secs: null, rows: [{ menu: '', ev: 52.39, gap: 0.09, actions: [], freqs: [], kept: true }] });
  await rest(450);
  assert.equal(button(), 'SHOW');
  assert.match(el.innerHTML, /Now 0\.04% of the pot from perfect play, was 8\.3%\. BTN&#39;s EV here is 52\.39, was 41\.90\./);
  on['#rz-closer click']();
  assert.deepEqual(shown.splice(0), [{ id: 7, row: 0, path: at, closer: true, name: 'The same sizes' }]);
  box.showing(0);
  assert.equal(button(), undefined);
  assert.match(el.innerHTML, />shown</);
  box.showing(0, true);
  assert.equal(el.innerHTML, '', 'further down that tree there is no box');
  box.showing(null);
  assert.equal(button(), 'SHOW', 'back at the solve it can be shown again');
  const next = [{ type: 'action', index: 2 }];
  box.update(view, next);
  assert.equal(button(), 'SOLVE CLOSER');
  box.update(view, at);
  assert.equal(button(), 'SHOW', 'a step away and back loses nothing');
  // nor does it when the button was pressed before the play there was measured
  const slow = [{ type: 'action', index: 0 }];
  measuring = 300;
  box.update(view, [...slow, ...at]);
  await rest(800);
  on['#rz-closer click']();
  await rest(20);
  Object.assign(job, { running: false, rows: [{ menu: '', ev: 52.39, gap: 0.09, actions: [], freqs: [], kept: true }] });
  await rest(450);
  assert.equal(button(), 'SHOW');
  box.update(view, at);
  box.update(view, [...slow, ...at]);
  assert.equal(button(), 'SHOW', 'pressed while it was being measured');
  measuring = 0;
  // the open box asks for its sizes by itself where the user rests: only when
  // that starts are the answers from before gone
  on['.rz-toggle click']();
  for (const [starts, left] of [['too much', 'SHOW'], ['a moment', 'SOLVE CLOSER']]) {
    unasked = starts;
    sent.length = 0;
    box.update(view, next);
    await rest(800);
    assert.equal(sent.at(-1)[1].by_itself, true);
    box.update(view, [...slow, ...at]);
    assert.equal(button(), left, `${starts}: a step back to the closer answer`);
  }
  on['.rz-toggle click']();

  // another window asks for another decision: its rows are not shown here
  box.update(view, next);
  on['#rz-closer click']();
  await rest(20);
  job = { ...job, id: 8, running: false, rows: [{ menu: '', ev: 77.7, gap: 0.09, actions: [], freqs: [], kept: true }] };
  await rest(450);
  assert.doesNotMatch(el.innerHTML, /77\.70/);
  assert.match(el.innerHTML, /Another window asked for something else, so this ended\./);
  assert.equal(button(), 'SOLVE CLOSER');
  box.update(view, at);

  // walking on ends what runs, and the server holds the newest answers only
  box.update(view, next);
  on['#rz-closer click']();
  await rest(20);
  box.update(view, at);
  assert.equal(button(), 'SOLVE CLOSER');
  box.update(view, next);
  on['#rz-closer click']();
  await rest(20);
  sent.length = 0;
  rough = 0.1; // of 200: 0.05%
  box.update(view, [...at, { type: 'action', index: 1 }]);
  assert.deepEqual(sent.splice(0), [['/api/resize/stop', null]]);
  await rest(800);
  assert.match(el.innerHTML, /The play here is fine: 0\.05% of the pot/);
  assert.equal(button(), undefined, 'nothing left to solve closer');
  assert.deepEqual(sent.map(x => x[0]), ['/api/resize/loaded'], 'no solve starts by itself');

  // three players: the same box, in the words for three while nobody has
  // folded; the ranges it keeps are those of all three either way
  const three = live => ({ ...view, live, players: [...view.players, { hands: [] }] });
  const words = () => el.innerHTML.replace(/&#39;/g, "'");
  rough = 1;
  box.update(three([true, true, true]), at);
  on['#rz-closer click']();
  await rest(20);
  assert.match(words(), /Solving\./);
  Object.assign(job, { exploit_pct: 0.31 });
  await rest(450);
  assert.match(words(), /Solving: a player could still gain 0\.31% of the pot by playing differently, going to 0\.05%\./);
  assert.match(words(), /With three players there is more than one equilibrium/);
  assert.match(words(), /All three players keep the ranges they bring here in the solve, and your solve stays as it is/);
  assert.doesNotMatch(words(), /perfect play/);
  box.update(three([true, true, false]), next);
  on['#rz-closer click']();
  await rest(450);
  assert.match(words(), /within about 0\.05% of the pot of perfect play/);
  assert.match(words(), /All three players keep the ranges/);
  assert.doesNotMatch(words(), /more than one equilibrium/, 'the two who are left play a two-player game');
  box.update(null, []);
}

// the page: to a solved menu, down its tree, and back to the same line
const { Browser } = await import('../web/js/browse.js');
const path = i => i.map(index => ({ type: 'action', index }));
const b = Object.create(Browser.prototype);
const went = [];
Object.assign(b, { sizes: null, mode: 'why', line: path([0, 1, 1]), lineHistory: ['kept'], lockSel: new Set(['AA']),
  navigate(p) { this.path = p; went.push(p.length); } });
b.showSizes({ id: 3, row: 1, path: path([0]), name: 'BB bets 75%' });
assert.equal(b.mode, 'strategy', 'WHY reads the loaded solve');
assert.equal(b.lockSel.size, 0);
assert.deepEqual(b.line, path([0]));
// another menu from there keeps the first line to go back to
b.showSizes({ id: 3, row: 0, path: path([0]), name: 'BB bets 33%' });
b.path = path([0, 1]);
b.backToSolve();
assert.equal(b.sizes, null);
assert.deepEqual([b.path, b.line, b.lineHistory], [path([0]), path([0, 1, 1]), ['kept']]);
b.backToSolve();
assert.deepEqual(went, [1, 1, 1], 'a second step back does nothing');

// the line above the grid says which of the two is on screen
b.sizesNote = { style: {}, innerHTML: '', querySelector: () => null };
const note = at => { b.sizes = at; b.renderSizesNote(); return b.sizesNote.innerHTML.replace(/<[^>]*>/g, ' '); };
assert.match(note({ name: 'BB bets 75%' }), /OTHER SIZES +BB bets 75%, solved again from that decision/);
assert.match(note({ name: 'The same sizes', closer: true }), /CLOSER +The same sizes, solved closer from that decision/);
assert.equal(note(null), '');
b.view = { players: [{}, {}, {}] };
assert.match(note({ name: 'The same sizes', closer: true }), /with the ranges all three players bring there/);

// three players need a server that can; one that has not said yet counts as old
const can = (players, serverLevel) => {
  const b = Object.create(Browser.prototype);
  Object.assign(b, { view: { players: Array(players).fill({}) }, serverLevel });
  return b.canSolveOn;
};
assert.deepEqual([can(2, null), can(2, 40), can(3, null), can(3, 58), can(3, 59)], [true, true, false, false, true]);

// a card of a report and a hand of Practice are lines of the loaded solve: they
// open there, whatever sizes were on the page (`openLine` in app.js)
{
  const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
  const open = [...app.matchAll(/^  openLine: ([\s\S]*?\}),\n/gm)].map(m => m[1]);
  assert.equal(open.length, 2);
  for (const text of open) {
    b.showSizes({ id: 3, row: 0, path: path([0]), name: 'BB bets 33%' });
    new Function('browser', 'showTab', 'browseCell', `return (${text})`)(b, () => {}, () => null)(path([0, 1, 1]), 0, null);
    assert.equal(b.sizes, null);
    assert.deepEqual(b.path, path([0, 1, 1]));
  }
}

console.log('other bet sizes: ok');
