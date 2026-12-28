// The range editor of Setup (web/js/range_editor.js): what undo takes back, and what it does not.
// node tools/test_range_editor.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { RangeEditor } from '../web/js/range_editor.js';

const N = 1326, all = w => new Float32Array(N).fill(w);
const only = (...at) => { const r = all(0); for (const i of at) r[i] = 1; return r; };
/** The editor without its page: a stroke is what the mouse does to `ranges`. */
function editor(...ranges) {
  const ed = Object.assign(Object.create(RangeEditor.prototype), {
    ranges, past: ranges.map(() => []), future: ranges.map(() => []), player: 0, stroke: null, stepped: 0,
    undoEl: {}, redoEl: {}, countEl: {}, textEl: { value: '' }, errorEl: { hidden: true }, renderCell() {}, onStep() { ed.stepped++; },
  });
  ed.render();
  return ed;
}
const paint = (ed, i) => { const was = ed.weights.slice(); ed.weights[i] = 1; ed.changed(ed.player, was); };
const can = ed => [!ed.undoEl.disabled, !ed.redoEl.disabled];
const at = ed => [...ed.weights.keys()].filter(i => ed.weights[i]).join();
globalThis.fetch = async (_, { body }) => {
  const w = JSON.parse(body).text === 'AA' ? only(9) : all(0.5);
  return { ok: true, status: 200, headers: { get: () => 'application/json' }, json: async () => ({ weights: [...w] }), text: async () => JSON.stringify({ weights: [...w] }) };
};

// strokes, clear and fill, back and forth
let ed = editor(all(0), all(0));
assert.deepEqual(can(ed), [false, false]);
assert.equal(ed.step('undo'), false);
paint(ed, 3); paint(ed, 4);
ed.changed(0, ed.weights.slice());
assert.equal(ed.past[0].length, 2, 'a stroke that changed nothing is no step');
ed.clear();
assert.equal(at(ed), '');
assert.equal(ed.countEl.textContent, '0.0 combos · 0.0%');
assert.ok(ed.step('undo'));
assert.equal(at(ed), '3,4', 'clear is taken back');
assert.ok(ed.step('undo') && ed.step('undo'));
assert.equal(at(ed), '', 'also the first stroke in an empty grid');
assert.deepEqual(can(ed), [false, true]);
assert.ok(ed.step('redo') && ed.step('redo') && ed.step('redo'));
assert.deepEqual([at(ed), can(ed)], ['', [true, false]]);
assert.equal(ed.stepped, 6, 'the page hears of every step');
ed.step('undo');
ed.fillAll();
assert.deepEqual([ed.countEl.textContent, can(ed)], ['1326.0 combos · 100.0%', [true, false]], 'a new change ends what could be made again');
ed.step('undo');
assert.equal(at(ed), '3,4');
ed.stroke = { slot: 0, was: ed.weights };
assert.equal(ed.step('undo'), false, 'not in the middle of a stroke');

// each player's range has its own steps
ed = editor(only(1), only(2));
paint(ed, 5);
ed.setPlayer(1);
assert.deepEqual(can(ed), [false, false]);
paint(ed, 6);
ed.step('undo');
assert.equal(at(ed), '2');
ed.setPlayer(0);
assert.deepEqual([at(ed), can(ed)], ['1,5', [true, false]]);

// text, and the ranges that come with a spot
ed = editor(all(0), all(0));
await ed.setRangeText(0, 'AA');
await ed.setRangeText(1, 'KK');
assert.deepEqual([can(ed), ed.past[1].length], [[false, false], 0], 'the ranges the page starts with take no step');
ed.textEl.value = 'KK';
await ed.applyText();
assert.equal(ed.weights[0], 0.5);
assert.ok(ed.step('undo'));
assert.equal(at(ed), '9');
await ed.setRangeText(1, '');
assert.equal(ed.past[1].length, 1, 'a spot without a range for a player: the one before can be had back');
await ed.setRangeText(1, '');
assert.equal(ed.past[1].length, 1);

// a page that opens on the spot the server holds puts its ranges over the starting ones: that is no step
// either, or undo would change the spot that is open
ed = editor(all(0), all(0));
await ed.setRangeText(0, 'AA');
await ed.setRangeText(0, 'KK');
ed.begin();
assert.deepEqual([can(ed), ed.step('undo'), ed.weights[0]], [[false, false], false, 0.5]);
paint(ed, 7);
assert.deepEqual(can(ed), [true, false]);
const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
for (const fill of ['fillMultiwayForm(held)', 'applySpotToSetup(held)']) {
  assert.ok(app.split(`await ${fill}.catch(() => {});\n`)[1]?.trimStart().startsWith('editor.begin();'), fill);
}

// the mouse on the grid itself: its main button paints, the one for the menu does not, and a stroke whose
// end went to a menu stops when the mouse comes back with no button down
const { El } = await import('./mini_dom.mjs');
let release;
globalThis.addEventListener = (_, listener) => { release = listener; };
const part = tag => new El(tag), grid = part('div'), brushEl = Object.assign(part('input'), { value: '100' });
ed = new RangeEditor(grid, { textEl: part('textarea'), countEl: part('span'), brushEl, brushValEl: part('span'), undoEl: part('button'), redoEl: part('button') });
const mouse = (type, cell, buttons, button = 0) => grid.children[cell].fire(type, { button, buttons });
mouse('mousedown', 0, 2, 2);
mouse('mouseover', 1, 2);
assert.deepEqual([ed.weights.some(w => w > 0), ed.stroke, can(ed)], [false, null, [false, false]], 'the right button paints nothing');
mouse('mousedown', 0, 1);
mouse('mouseover', 1, 1);
mouse('mouseover', 2, 0);
mouse('mouseover', 3, 1);
assert.deepEqual([ed.textEl.value, ed.stroke, can(ed)], ['AA,AKs', null, [true, false]]);
release();
mouse('mousedown', 2, 1);
release();
assert.deepEqual([ed.textEl.value, ed.past[0].length], ['AA,AKs,AQs', 2]);

// Ctrl+Z on a button of a window over the page (the one for a PioSOLVER tree) does nothing to the range behind it
document.body.append(grid);
const over = document.createElement('dialog');
over.setAttribute('open', '');
document.body.append(over);
const undo = () => { over.fire('keydown', { key: 'z', ctrlKey: true }); return ed.textEl.value; };
assert.equal(undo(), 'AA,AKs,AQs');
over.removeAttribute('open');
assert.equal(undo(), 'AA,AKs');

// an error under the box is about the text it was found in, and goes with it
globalThis.fetch = async () => reply(400, 'no such hand');
await ed.setWeightsFromText('A?');
assert.equal(ed.errorEl.hidden, false);
ed.setPlayer(1);
assert.equal(ed.errorEl.hidden, true);

console.log('range editor ok');
