// REPORTS (web/js/reports.js) on the page's own index.html against a small
// server made up here: Compare is open on two reports, and one of another
// number of players is opened from the library. Equity where a report keeps
// none. And what the last one was sorted by goes when the next one has no such
// column. And what the players' EVs add up to.
// node tools/test_report_compare.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { El, reply, until, wait, words } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught
process.on('unhandledRejection', e => lost.push(e));
// what this page needs beyond the small one
El.prototype.insertAdjacentElement = function (where, e) { if (where === 'beforebegin') this.before(e); else this.after(e); return e; };
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');
const $ = id => document.getElementById(id);

const BOARDS = ['AhKd2c', '7s6s5h', 'QdQh3c', 'Jc8d4s'];
const size = { bet: '33,75', raise: '60' }, menu = [size, size, size];
const two = { board: 'AhKd2c', starting_pot: 6, effective_stack: 97, rake_pct: 0, rake_cap: 0, max_raises: 3, range_oop: 'AA', range_ip: 'KK', oop: menu, ip: menu, positions: ['BB', 'BTN'] };
const three = { board: 'AhKd2c', starting_pot: 9, stacks: [97, 97, 97], ranges: ['AA', 'KK', 'QQ'], seats: ['BB', 'CO', 'BTN'], rake_pct: 0, rake_cap: 0, max_raises: 3, sizes: menu };
const icm = { payouts: [50, 30, 20], field: [97] };
const uneven = { ...three, stacks: [97, 20, 20] };
const spots = { A: two, B: { ...two, effective_stack: 60 }, T: three, U: { ...three, starting_pot: 12 }, raked: { ...two, rake_pct: 5, rake_cap: 3 }, prizes: { ...three, icm }, older: uneven, newer: uneven,
  paid: { ...two, starting_pot: 10, icm: { payouts: [50, 50] } }, paid2: { ...two, icm: { payouts: [70, 30] } }, winner: { ...two, starting_pot: 10, icm: { payouts: [1, 0] } },
  side: { ...two, side_gains: [[3, -3], [-3, 3]] }, seven: { ...two, seven_deuce: { gain: 5, pay: 5 } } };
const players = name => (spots[name].ranges ? 3 : 2);
const kind = name => (players(name) === 3 ? { kind: 'three', ...(name === 'newer' ? { rules: { growing_limit: true } } : {}) } : {});
const bets = { kind: 'action', actor: 0, street: 0, pot: 6, actions: ['Check', 'Bet 2 (33%)'], kinds: ['check', 'bet'] };
// at the first decision a report has each player's equity, at a later one of the turn or river it has not
const equity = line => (line ? {} : { eq: 0.4, eqr: 1 });
const routes = {
  '/api/version': () => ({ version: '1', server_level: 99 }),
  '/api/reports': () => Object.keys(spots).map(name => ({ name, created: 1766000000, lines: true, complete: true, n_flops: 4, ...kind(name), summary: { title: `report ${name}` } })),
  '/api/reports/get': b => ({ name: b.name, spot: spots[b.name], created: 1766000000, lines: true, complete: true, target_pct: 0.35, ...kind(b.name), flops: BOARDS.map(board => ({ board, weight: 12, exploit_pct: 0.3 })) }),
  '/api/reports/lines': b => ({
    history: Array(b.line ? 2 : 1).fill({ ...bets, freqs: [0.6, 0.4], ev: Array(players(b.name)).fill(2), n_flops: 4 }),
    rows: BOARDS.map((board, i) => ({ board, weight: 12, exploit_pct: 0.3, s: { ...bets, freqs: [0.6 - i / 10, 0.4 + i / 10], players: Array.from({ length: players(b.name) }, () => ({ w: 1, ev: 2, ...equity(b.line) })) } })),
  }),
  '/api/reports/status': () => ({ running: false, queue: [] }),
};
globalThis.fetch = async (url, opt = {}) => {
  const got = await routes[String(url).split('?')[0]]?.(opt.body ? JSON.parse(opt.body) : {});
  return got ? reply(200, got) : reply(404, { error: 'none' });
};

const { initReports } = await import('../web/js/reports.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initReports({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], $(m[2])]));
const failed = [], opened = [];
initReports({ els, toast() {}, onError: e => failed.push(e), currentSpot: () => two, villains: () => null, openInBrowse: (...to) => opened.push(to), openLine() {} });
await until('the library is there', () => els.library.querySelector('.report-item'));
const open = async name => { await els.library.querySelectorAll('.report-item').find(r => r.dataset.name === name).click(); await wait(40); };
const compare = async name => {
  await document.querySelectorAll('#rep-display button').find(b => b.dataset.display === 'compare').click(); await wait(40);
  if (!name) return;
  const pick = $('rep-compare-select');
  pick.value = name;
  await pick.fire('change'); await wait(40);
};
const shown = () => words(els.compare);

for (const [first, other, next, last] of [['A', 'B', 'T', 'U'], ['T', 'U', 'A', 'B']]) {
  await open(first);
  await compare(other);
  assert.match(shown(), /EV/, `${first} beside ${other}`);
  const both = shown();
  await open(next);
  assert.deepEqual(failed, []);
  assert.notEqual(shown(), both, `${next} is open: nothing of ${first} and ${other} is left`);
  // and Compare works on, with a report of the same number of players
  await compare(last);
  assert.deepEqual(failed, []);
  assert.match(shown(), /EV/, `${next} beside ${last}`);
  await compare('');
}

// ----- a decision the report keeps no equity for: none is shown, not 0% -----
for (const [first, other] of [['A', 'B'], ['T', 'U']]) {
  await open(first);
  const seen = async (view, el) => { await document.querySelectorAll('#rep-display button').find(b => b.dataset.display === view).click(); await wait(40); return `${words(el)} ${el.querySelectorAll('[data-tip]').map(e => e.dataset.tip).join(' ')}`; };
  const all = async () => {
    const table = await seen('table', els.table), textures = await seen('textures', els.textures), overall = words(els.aggregate);
    await compare(other);
    return { table, textures, overall, both: shown() };
  };
  const there = await all();
  for (const [view, text] of Object.entries(there)) assert.match(text, view === 'both' ? /EQR 100%/ : /40\.0/, `${first}: ${view}`);
  await compare('');
  await els.ribbon.querySelectorAll('.hist-chip').find(c => /Check/.test(c.textContent)).click(); await wait(40);
  const none = await all();
  for (const [view, text] of Object.entries(none)) {
    assert.doesNotMatch(text, /(?<![\d.±])0(\.0+)?%?(?![\d.])|NaN/, `${first}: ${view}`);
    assert.match(text, /2\.00|33\.3%/, `${first}: ${view} has the EV`);
  }
  assert.match(none.overall, first === 'A' ? /BB equity — BB EQR —/ : /equity — · EQR —/);
  assert.match(none.table, /Equity: BB — · /);
  assert.doesNotMatch(none.both, /equity \d|EQR \d/, `${first} beside ${other}: no line for a number that is not there`);
  await compare('');
}
assert.deepEqual(failed, []);

// a report sorted by the third seat, then one of two players: the menu says how the flops are sorted
{
  const display = async name => { await document.querySelectorAll('#rep-display button').find(b => b.dataset.display === name).click(); await wait(40); };
  const picked = () => $('rep-sort').querySelectorAll('option').find(o => o.getAttribute('selected') != null)?.value;
  const sortBy = async key => { $('rep-sort').value = key; await $('rep-sort').fire('change'); await wait(40); };
  await open('T');
  for (const [view, key] of [['compare', 'dev2'], ['textures', 'eq2'], ['table', 'ev2']]) {
    if (view === 'compare') await compare('U'); else await display(view);
    await sortBy(key);
    assert.equal(picked(), key, `${view}: ${key}`);
  }
  await open('A');
  assert.equal(picked(), 'rank');
  assert.deepEqual(els.table.querySelectorAll('.rep-board').map(words), ['7♠ 6♠ 5♥', 'J♣ 8♦ 4♠', 'Q♦ Q♥ 3♣', 'A♥ K♦ 2♣']);
  await display('textures');
  assert.equal(picked(), 'name');
  await compare('B');
  assert.equal(picked(), 'adbet');
  await sortBy('deqr0');
  await open('T');
  await compare('U');
  assert.equal(picked(), 'adbet', 'three players have no such column');
}

// OPEN IN BROWSE at a later decision. With different stacks a report that names no rules had other
// trees than Browse builds, so its action numbers are not used, and Compare says what differs
{
  const check = () => els.ribbon.querySelectorAll('.hist-chip').find(c => /Check/.test(c.textContent));
  for (const [name, steps] of [['T', [0]], ['newer', [0]], ['older', []]]) {
    await open(name);
    await document.querySelectorAll('#rep-display button').find(b => b.dataset.display === 'table').click(); await wait(40);
    await check().click(); await wait(40);
    await els.table.querySelectorAll('.combo-row').find(r => /7♠ 6♠ 5♥/.test(words(r))).click(); await wait(40);
    const button = els.detail.querySelector('#rep-open');
    assert.equal(/at this point of the hand/.test(button.dataset.tip), steps.length > 0, name);
    opened.length = 0;
    await button.click();
    assert.deepEqual(opened, [[spots[name], BOARDS[1], steps]], name);
  }
  const differs = () => words(els.compare.querySelector('.rep-compare-diff'));
  await compare('newer');
  assert.equal(differs(), 'Differs: all-in rules old vs new');
  await compare('');
  await open('T');
  await compare('newer');
  assert.equal(differs(), 'Differs: stacks 97/97/97 vs 97/20/20');
  await compare('');
}

// ----- prize money less chips is nothing: Compare then has no EV change, but EQR, the share of what winning is worth -----
for (const [first, other, unit] of [['paid', 'A', null], ['A', 'paid', null], ['prizes', 'T', null], ['paid', 'paid2', 'ICM EV'], ['side', 'A', 'EV'], ['A', 'seven', 'EV'], ['A', 'winner', 'EV % pot']]) {
  await open(first); await compare(other);
  const sum = words(els.compare.querySelector('.rep-cmp-stats')), sorts = $('rep-sort').querySelectorAll('option').map(o => o.getAttribute('value'));
  const flops = els.compare.querySelectorAll('.rep-cmp-table .combo-row').slice(1).map(r => r.querySelectorAll('.cnum').slice(1).map(words));
  const tip = els.compare.querySelector('h3 .info-dot').dataset.tip, says = `${first} beside ${other}`;
  assert.match(sum, /EQR 100% 100% ±0/, says);
  assert.equal(flops.length, BOARDS.length, says);
  if (unit) assert.ok(sum.includes(`BB ${unit} `) && sorts.includes('dev0') && flops.every(f => /^[±+−]\d/.test(f[0])), `${says}: ${sum}`);
  else assert.ok(!/ EV/.test(sum) && !sorts.some(k => k.startsWith('dev')) && flops.every(f => f[0] === '—'), `${says}: ${sum}`);
  assert.equal(/prize money and the other in chips/.test(tip), !unit, `${says}: ${tip}`);
  assert.equal(/mirrors/.test(tip), unit === 'EV % pot', `${says}: ${tip}`);
  await compare('');
}
// sorted by an EV change there is none of now
await open('A'); await compare('B');
$('rep-sort').value = 'dev0'; await $('rep-sort').fire('change'); await wait(40);
await compare('paid');
assert.equal($('rep-sort').querySelectorAll('option').find(o => o.getAttribute('selected') != null).getAttribute('value'), 'adbet');
await compare('');

// what the EVs of the players add up to: rake, prizes and a side game's money take from the pot or add to it
await document.querySelectorAll('#rep-display button').find(b => b.dataset.display === 'table').click(); await wait(40);
for (const [name, sum] of [['A', "the two players' EVs add up to the pot."], ['T', "the three players' EVs add up to the pot."], ['raked', "the two players' EVs add up to the pot less the rake."], ['winner', "the two players' EVs add up to the pot."],
  ['prizes', "EV is prize money counted in chips, so the three players' EVs do not add up to the pot."], ['side', "EV has the side game's money in it, so the two players' EVs do not add up to the pot."], ['seven', "EV has the seven-deuce prize in it, so the two players' EVs do not add up to the pot."]]) {
  await open(name);
  const tip = els.legend.querySelector('.info-dot').dataset.tip;
  assert.ok(tip.endsWith(sum), `${name}: ${tip}`);
}
assert.deepEqual(failed, []);

assert.deepEqual(lost, []);
console.log('report compare: ok');
process.exit(0);
