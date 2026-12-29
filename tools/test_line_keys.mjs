// The keys that walk a line of play (web/js/line_keys.js, and what Browse does with them):
// node tools/test_line_keys.mjs
import assert from 'node:assert/strict';
import { pressed, actionKeys, nextCard, otherCard, walkByKeys } from '../web/js/line_keys.js';
import { Browser } from '../web/js/browse.js';

// ------------------------------------------------ which key was pressed --
const press = (key, code = '') => pressed({ key, code });
assert.equal(press('f', 'KeyF'), 'F');
assert.equal(press('ㄹ', 'KeyF'), 'F', 'Korean letters are on');
assert.equal(press('а', 'KeyF'), 'F', 'Russian ones');
assert.equal(press('Process', 'KeyC'), 'C');
assert.equal(press('q', 'KeyA'), 'Q', 'a French keyboard has its Q where others have the A');
assert.equal(press('&', 'Digit1'), '1', '... and its 1 without Shift');
assert.equal(press('3', 'Numpad3'), '3');
for (const [key, code] of [['ArrowLeft', 'Numpad4'], ['ArrowRight', 'Numpad6'], ['ArrowUp', 'Numpad8'], ['End', 'Numpad1'], ['PageDown', 'Numpad3'], ['Insert', 'Numpad0']]) {
  assert.equal(press(key, code), key, 'the number pad with Num Lock off');
}
assert.equal(press('Process', 'Numpad1'), '1');
assert.equal(press('=', 'Equal'), '+', 'the + key without Shift');
assert.equal(press('+', 'Digit1'), '+', 'where a Swiss keyboard has it');
assert.equal(press('-', 'Minus'), '-');
for (const key of ['Enter', ' ', 'Backspace', 'ArrowLeft', '?']) assert.equal(press(key), key);

// ------------------------------------------------- the key of an action --
const acts = (...labels) => labels.map(label => ({ label, kind: { Fold: 'fold', Check: 'check', Call: 'call' }[label] || 'bet' }));
assert.deepEqual(actionKeys(acts('Check', 'Bet 1.82 (33%)', 'Bet 4.12 (75%)')), ['C', '1', '2']);
assert.deepEqual(actionKeys(acts('Fold', 'Call', 'Raise 12', 'All-in 97')), ['F', 'C', 'R', 'A'], 'all in is no size of its own');
assert.deepEqual(actionKeys(acts('Check', 'All-in 26')), ['C', 'A']);
assert.deepEqual(actionKeys([{ kind: 'fold', label: 'Fold' }, { kind: 'call', label: 'Complete 0.5 bb' }, { kind: 'raise', label: 'Raise 2.5 bb' },
  { kind: 'raise', label: 'Raise 4 bb' }, { kind: 'jam', label: 'All-in 100 bb' }]), ['F', 'C', '1', '2', 'A'], 'before the flop');

// ------------------------------------------------------ the next card up --
assert.equal(nextCard('7h', 1, ['8h']), '9h', 'the 8 is on the board');
assert.equal(nextCard('7h', -1, []), '6h');
assert.equal(nextCard('As', 1, []), '2h');
assert.equal(nextCard('2s', -1, ['Ac']), 'Kc');
assert.equal(nextCard(undefined, 1, []), '2s');
assert.equal(nextCard(undefined, -1, []), 'Ac');
const all = new Set();
for (let card = nextCard(undefined, 1, ['Qs', 'Th', '6h']); !all.has(card); card = nextCard(card, 1, ['Qs', 'Th', '6h'])) all.add(card);
assert.equal(all.size, 49, 'every card comes by once');

// --------------------------------------- the same line on another card --
const go = index => ({ type: 'action', index }), deal = card => ({ type: 'card', card });
const act = chosen => ({ kind: 'action', chosen }), box = card => ({ kind: 'card', card });
// check, bet, call, the turn, check, check, the river, check
const line = [go(0), go(1), go(1), deal('7h'), go(0), go(0), deal('2c'), go(0)];
const boxes = [act(0), act(1), act(1), box('7h'), act(0), act(0), box('2c'), act(0), act(null)];
let other = otherCard(line, boxes, 3, '8h');
assert.deepEqual(other.line, [...line.slice(0, 3), deal('8h'), ...line.slice(4)], 'all that was played after it stays');
assert.deepEqual(other.history, [...boxes.slice(0, 3), box('8h'), ...boxes.slice(4)]);
assert.deepEqual([line[3], boxes[3]], [deal('7h'), box('7h')], 'the line before is left alone');
other = otherCard(line, boxes, 3, '2c');
assert.deepEqual(other.line, [...line.slice(0, 3), deal('2c'), go(0), go(0)], 'the river cannot be the same card');
assert.deepEqual(other.history.slice(3), [box('2c'), act(0), act(0), box(null)], 'it has to be picked again');

// ------------------------------------------------- what Browse does then --
/** Browse at `depth` of that line, without its page. */
function browse(depth, view) {
  const b = Object.assign(Object.create(Browser.prototype), { line, lineHistory: boxes, path: line.slice(0, depth), view, read: [] });
  b.refresh = () => { b.read.push(b.path); };
  return b;
}
const after = (depth, view, key) => { const b = browse(depth, view); return b.pressKey(key) ? b : null; };
const flop = ['Qs', 'Th', '6h'], turn = [...flop, '7h'], decision = { node_type: 'action', board: turn, actions: acts('Check', 'Bet 4 (50%)') };
assert.deepEqual(after(5, decision, 'Backspace').path, line.slice(0, 4));
assert.deepEqual(after(5, decision, 'ArrowRight').path, line.slice(0, 6), 'on along the line');
assert.equal(after(8, decision, 'ArrowRight'), null, 'the line ends here');
assert.equal(after(0, { ...decision, board: flop }, 'ArrowLeft'), null);
assert.deepEqual(after(5, decision, 'R').path, [...line.slice(0, 5), go(1)]);
assert.equal(after(5, decision, 'F'), null, 'nothing to fold to');
let b = after(5, decision, '+');
assert.deepEqual(b.path, [...line.slice(0, 3), deal('8h'), go(0)], 'the same decision, one card higher');
assert.deepEqual(b.line.slice(5), line.slice(5), '... and what comes after it is still there');
assert.equal(b.read.length, 1, 'one look at the server');
assert.deepEqual(after(5, decision, '-').path[3], deal('5h'), 'the 6 is on the board');
assert.equal(after(2, { ...decision, board: flop }, '+'), null, 'no card was dealt yet');
const toCome = { node_type: 'chance', board: flop, actions: [] };
assert.deepEqual(after(3, toCome, '+').path, [...line.slice(0, 3), deal('8h')], 'at the card itself');
b = browse(3, toCome);
b.line = b.path;
assert.ok(b.pressKey('+'));
assert.deepEqual(b.path, [...line.slice(0, 3), deal('2s')], 'none was picked yet');
// a click on a card does the same
b = browse(3, toCome);
b.dealCard(3, 'Kd');
assert.deepEqual([b.path, b.line], [[...line.slice(0, 3), deal('Kd')], [...line.slice(0, 3), deal('Kd'), ...line.slice(4)]]);

// a decision solved again with other sizes holds for the card there was: with another one it is the solve's again
b = Object.assign(browse(6, decision), { line: [...line.slice(0, 5), go(2)], lineHistory: null, sizes: { path: line.slice(0, 5), line, lineHistory: boxes } });
b.path = b.line;
b.dealCard(3, '8h');
assert.deepEqual([b.sizes, b.path], [null, [...line.slice(0, 3), deal('8h'), go(0)]]);
assert.deepEqual(b.line.slice(5), line.slice(5), 'the line of the solve goes on');
b = Object.assign(browse(5, decision), { sizes: { path: line.slice(0, 5), line: [go(1)], lineHistory: [act(1), act(null)] } });
b.dealCard(3, '8h');
assert.deepEqual([b.path, b.line], [[...line.slice(0, 3), deal('8h'), go(0)], [...line.slice(0, 3), deal('8h'), go(0)]], 'the solve was left elsewhere');
b = Object.assign(browse(8, decision), { sizes: { path: line.slice(0, 5), line, lineHistory: boxes } });
b.dealCard(6, 'Kd');
assert.ok(b.sizes, 'a river card behind that decision is part of what was solved again');
assert.deepEqual(b.path, [...line.slice(0, 6), deal('Kd'), go(0)]);

// -------------------------------------------------------- when they count --
let listen, dialog = null, on = true, reading = false;
globalThis.document = { addEventListener: (_, fn) => { listen = fn; }, querySelector: () => dialog };
const did = [];
const walk = walkByKeys({ shown: () => on, busy: () => reading, press: key => { did.push(key); return key !== 'X'; } });
/** Presses a key, and says whether the page took it. */
function type(key, more = {}) {
  let taken = false;
  listen({ key, code: '', target: { closest: () => null }, preventDefault() { taken = true; }, ...more });
  return taken;
}
const count = () => did.splice(0).join('');
assert.ok(type('c'));
assert.equal(type('x'), false, 'what does nothing is left to the browser');
assert.equal(count(), 'CX');
type('c', { metaKey: true }); type('c', { defaultPrevented: true }); type('c', { target: { closest: () => ({}) } });
dialog = {}; type('c'); dialog = null;
on = false; type('c'); on = true;
type('Escape'); type('ArrowUp'); type('Tab');
assert.equal(count(), '', 'copying, the grid, typing, a window over the page, another tab, other keys');
reading = true;
assert.ok(type('c') && type('1'));
type('+', { repeat: true });
assert.equal(count(), '', 'the decision they mean is not there yet');
reading = false;
walk.ready();
assert.equal(count(), 'C1');
reading = true; type('c'); walk.forget(); reading = false; walk.ready();
assert.equal(count(), '');

console.log('line keys ok');
