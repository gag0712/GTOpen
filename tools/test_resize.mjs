// Browse's "other bet sizes" box (web/js/resize.js): what typed sizes mean,
// what the comparison says, and the step to a solved menu and back.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

globalThis.document = globalThis.document || {
  addEventListener() {}, createElement: () => ({ style: {}, classList: { add() {}, remove() {}, toggle() {} } }),
  getElementById: () => null, querySelector: () => null, querySelectorAll: () => [], documentElement: { style: {} },
};
globalThis.localStorage = globalThis.localStorage || { getItem: () => null, setItem() {} };
const { readMenus, menuName, against, verdict, USUAL } = await import('../web/js/resize.js');

// one solve per word; a plus puts sizes in one menu
assert.deepEqual(readMenus(USUAL), ['25', '33', '50', '75', '125']);
assert.deepEqual(readMenus('33, 75%  33 + 75'), ['33', '75', '33 75']);
assert.deepEqual(readMenus('50 50 a 2.5x'), ['50', 'a', '2.5x']);
for (const bad of ['', '  ', 'abc', '-5', '0', '33+', '5..5', '<b>']) assert.equal(readMenus(bad), null, bad);
assert.equal(menuName('33 75'), '33% + 75%');
assert.equal(menuName('a'), 'all-in');
assert.equal(menuName('2.5x'), '2.5x');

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

// a card of a report and a hand of Practice are lines of the loaded solve: they
// open there, whatever sizes were on the page (`openLine` in app.js)
{
  const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8');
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
