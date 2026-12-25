// REPORTS "as CSV" (web/js/report_csv.js): node tools/test_report_csv.mjs
import assert from 'node:assert/strict';
import { flopsCsv, classesCsv, hasClasses, csvName } from '../web/js/report_csv.js';
import { MADE_ORDER, DRAW_ORDER, EQA_LABELS } from '../web/js/classify.js';

/** A plain CSV reader, so the test does not trust the writer's own quoting. */
function read(text) {
  const rows = [[]];
  let at = '', quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) { if (c !== '"') at += c; else if (text[i + 1] === '"') { at += '"'; i++; } else quoted = false; }
    else if (c === '"') quoted = true;
    else if (c === ',') { rows.at(-1).push(at); at = ''; }
    else if (c === '\n') { rows.at(-1).push(at.replace(/\r$/, '')); at = ''; rows.push([]); }
    else at += c;
  }
  assert.deepEqual(rows.pop(), [], 'the file ends with a line break');
  const [head, ...lines] = rows;
  for (const l of lines) assert.equal(l.length, head.length, 'every line has every column');
  return { head, lines: lines.map(l => Object.fromEntries(head.map((h, i) => [h, l[i]]))) };
}

const cats = (order, held) => order.map(key => held[key] || { w: 0, ev: 0, eq: 0, freqs: [0, 0, 0] });
const hands = held => ({ made: cats(MADE_ORDER, held), draw: cats(DRAW_ORDER, {}), eqa: cats(Object.keys(EQA_LABELS), {}) });
const actions = ['Check', 'Bet 3.3 (33%)', 'Bet 7.5 (75%)'];
const rows = [
  { board: 'AcKd4h', weight: 24, pot: 10, exploit_pct: 0.31, strat: { actor: 0, actions, freqs: [0.5, 0.3, 0.2], w: 1 },
    players: [{ ev: 6, eq: 0.55, eqr: 1.09, w: 1, hasEq: true, cats: hands({ set: { w: 1, ev: 9, eq: 0.9, freqs: [0, 0, 1] }, no_made: { w: 3, ev: 2, eq: 0.3, freqs: [1, 0, 0] } }) },
      { ev: 4, eq: 0.45, eqr: 0.89, w: 1, hasEq: true, cats: hands({ set: { w: 2, ev: 8, eq: 0.8, freqs: [] } }) }] },
  { board: '7c7d2h', weight: 12, pot: 10, exploit_pct: 0.2, strat: { actor: 0, actions, freqs: [0.8, 0.2, 0], w: 0.5 },
    players: [{ ev: 3, eq: 0.4, eqr: 0.75, w: 0.5, hasEq: true, cats: hands({ set: { w: 1, ev: 5, eq: 0.7, freqs: [1, 0, 0] } }) },
      { ev: 7, eq: 0.6, eqr: 1.17, w: 0.5, hasEq: true, cats: null }] },
];

// ----- a line per flop -----
let t = read(flopsCsv(rows, ['BB', 'BTN']));
assert.deepEqual(t.head, ['Flop', 'Weight', 'Pot', 'BB equity %', 'BB EV', 'BB EQR %', 'BTN equity %', 'BTN EV', 'BTN EQR %',
  'Bet 7.5 (75%) freq %', 'Bet 3.3 (33%) freq %', 'Check freq %', 'Solved to % of pot']);
assert.deepEqual(t.lines.map(l => l.Flop), ['All 2 flops', 'Ac Kd 4h', '7c 7d 2h'], 'in the order given');
assert.equal(t.lines[1]['BB equity %'], '55');
assert.equal(t.lines[1]['Check freq %'], '50');
assert.equal(t.lines[2]['Bet 7.5 (75%) freq %'], '0', 'an action never taken is a 0');
assert.equal(t.lines[1]['Solved to % of pot'], '0.31');
// pooled as the page does it: 24 x 1 against 12 x 0.5
assert.equal(+t.lines[0]['Check freq %'], 56);
assert.equal(+t.lines[0]['BB EV'], 5.4);
assert.equal(t.lines[0].Weight, '36');

// three players: three columns each, empty for one who has folded by then
{
  const p = (eq, w = 1) => ({ ev: 10 * eq, eq, eqr: 1, w, out: false, hasEq: true, cats: hands({ set: { w: 1, ev: 9, eq: 0.9, freqs: [0, 0, 1] } }) });
  const gone = { ev: 0, eq: 0, eqr: 0, w: 0, out: true, hasEq: true, cats: null };
  const three = [{ ...rows[0], players: [p(0.5), p(0.3), p(0.2)] }, { ...rows[1], strat: { ...rows[1].strat, w: 1 }, players: [p(0.6), gone, p(0.4)] }];
  const at = read(flopsCsv(three, ['BB', 'HJ', 'BTN']));
  assert.deepEqual(at.head.filter(h => / EV$/.test(h)), ['BB EV', 'HJ EV', 'BTN EV']);
  assert.deepEqual(at.lines.map(l => [l['HJ equity %'], l['HJ EV'], l['HJ EQR %']]), [['30', '3', '100'], ['30', '3', '100'], ['', '', '']]);
  assert.deepEqual(at.lines.map(l => l['BTN equity %']), ['26.67', '20', '40']);
  assert.ok(classesCsv(three.slice(0, 1), ['BB', 'HJ', 'BTN']).split('\r\n').filter(l => /Set/.test(l)).some(l => /BTN/.test(l)));
}

// no decision, no equity: empty fields, not zeros
t = read(flopsCsv([{ board: 'AcKd4h', weight: 1, pot: 20, exploit_pct: null, strat: null, players: [{ ev: 11, eq: 0, eqr: 0, w: 1, hasEq: false }, { ev: 9, eq: 0, eqr: 0, w: 1, hasEq: false }] }], ['BB', 'BTN']));
assert.deepEqual(Object.values(t.lines[1]), ['Ac Kd 4h', '1', '20', '', '11', '', '', '9', '', '']);
assert.ok(!t.head.some(h => /freq/.test(h)));

// a report from before the line summaries has neither the pot nor the players' weights
t = read(flopsCsv(rows.map(r => ({ board: r.board, weight: r.weight, strat: { actions, freqs: r.strat.freqs }, players: r.players.map(({ ev, eq, eqr }) => ({ ev, eq, eqr })) })), ['OOP', 'IP']));
assert.equal(t.lines[1].Pot, '');
assert.equal(+t.lines[0]['OOP EV'], 5);

// a comma or a quote in a name stays in its column
t = read(flopsCsv(rows, ['B"B, x', 'BTN']));
assert.ok(t.head.includes('B"B, x EV'));

// ----- a line per kind of hand -----
assert.ok(hasClasses(rows));
assert.ok(!hasClasses([{ players: [{ cats: null }, { cats: null }] }]));
t = read(classesCsv(rows, ['BB', 'BTN']));
const line = (flop, player, name) => t.lines.find(l => l.Flop === flop && l.Player === player && l['Hand class'] === name);
assert.equal(line('Ac Kd 4h', 'BB', 'Set')['Share of range %'], '25');
assert.equal(line('Ac Kd 4h', 'BB', 'Set')['Bet 7.5 (75%) freq %'], '100');
assert.equal(line('Ac Kd 4h', 'BTN', 'Set')['Check freq %'], '', 'the player who does not act has no actions');
assert.equal(line('Ac Kd 4h', 'BB', 'Quads'), undefined, 'a class nobody holds has no line');
assert.equal(line('Ac Kd 4h', 'BB', 'Set').Grouping, 'Made hands');
// sets: 24 x 1 bet and 12 x 1 checked, of 24 x 4 + 12 x 1 in the range
assert.equal(line('All 2 flops', 'BB', 'Set')['Check freq %'], '33.33');
assert.equal(line('All 2 flops', 'BB', 'Set')['Share of range %'], '33.33');
assert.deepEqual(t.lines.slice(0, 3).map(l => [l.Flop, l.Player, l['Hand class']]),
  [['All 2 flops', 'BB', 'Set'], ['All 2 flops', 'BB', 'No made hand'], ['All 2 flops', 'BTN', 'Set']]);

// ----- the file's name -----
assert.equal(csvName('BTN vs BB SRP', 'Check, Bet 3.3 (33%)', 'flops'), 'BTN vs BB SRP - Check, Bet 3.3 33% - flops.csv');
assert.equal(csvName('a/b:c?', '', 'flops'), 'a b c - flops.csv');
assert.equal(csvName('', '', 'hand classes'), 'report - hand classes.csv');
assert.ok(csvName('x'.repeat(300), 'y'.repeat(300), 'flops').length < 200);
console.log('report csv tests passed');
