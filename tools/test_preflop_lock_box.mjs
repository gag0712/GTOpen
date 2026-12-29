// The Preflop Lab's lock box (createPreflopLock in web/js/preflop_lock.js) as
// it is, on the small page of mini_dom.mjs: what was typed and picked stays
// while the user looks at the game, and goes with the game.
// node tools/test_preflop_lock_box.mjs
import assert from 'node:assert/strict';
import { El, reply, wait, words } from './mini_dom.mjs';

const sent = [];
// the server's locks: one at the first decision or none, and one change back
let locked = null;
const listed = () => (locked ? [{ path: [], kind: locked, history: [{ actor_pos: 'UTG', actions: view([0.9, 0.02, 0.08]).actions }] }] : []);
globalThis.fetch = async (url, opt = {}) => {
  sent.push({ url, ...JSON.parse(opt.body || '{}') });
  if (/undo/.test(url)) locked = null; else locked = sent.at(-1).mode?.kind || 'range';
  return reply(200, { locks: listed(), locks_moved: !!locked, can_undo: !!locked, can_redo: !locked });
};
const { createPreflopLock } = await import('../web/js/preflop_lock.js');

const cells = Array.from({ length: 169 }, () => Object.assign(new El('div'), { className: 'cell' }));
const grid = new El('div'), box = new El('div');
grid.append(...cells);
document.body.append(grid, box, Object.assign(new El('div'), { id: 'toast' }));
let running = false;
const lock = createPreflopLock({
  grid, cells, box, game: () => 'one-1', seatName: p => p, solve: () => ({ label: 'RE-SOLVE', running, drift: false }),
  resolve() {}, go() {}, changed() {}, fail: e => assert.fail(e),
});
document.body.append(lock.bar);
/** The decision after `path` of a game that plays `freqs` there. */
const view = (freqs, path = []) => {
  const actions = [{ kind: 'fold', label: 'Fold' }, { kind: 'call', label: 'Call 1 bb' }, { kind: 'raise', label: 'Raise 2.5 bb' }].map((a, k) => ({ ...a, freq: freqs[k] }));
  return {
    kind: 'action', actor_pos: 'UTG', locks: [], locks_moved: false, actions, reach: Array(169).fill(1),
    history: [...path, null].map(chosen => ({ kind: 'action', actor_pos: 'UTG', actions, chosen })),
    strategy: actions.flatMap(a => Array(169).fill(a.freq)),
  };
};
const boxes = () => box.querySelectorAll('input').map(i => +i.value);
const type = freqs => box.querySelectorAll('input').forEach((i, k) => { i.value = String(freqs[k]); i.fire('input'); });

lock.show(view([0.8, 0.05, 0.15]));
lock.open();
assert.deepEqual(boxes(), [80, 5, 15]);
type([30, 0, 70]);
// another decision of this game and back: what was typed is still there
lock.show(view([0.5, 0.2, 0.3], [2]));
assert.deepEqual(boxes(), [50, 20, 30]);
lock.show(view([0.8, 0.05, 0.15]));
assert.deepEqual(boxes(), [30, 0, 70]);

// another game is built or opened: its first decision shows its own numbers
lock.show(null);
lock.show(view([0.9, 0.02, 0.08]));
assert.deepEqual(boxes(), [90, 2, 8]);
await box.querySelectorAll('button').find(b => /WHOLE RANGE/.test(words(b))).click();
await wait(10);
assert.deepEqual(sent.at(-1).mode.freqs.map(f => Math.round(f)), [90, 2, 8]);
assert.equal(sent.at(-1).url, '/api/preflop/lock?game=one-1', 'about the game on the page');

// the list of locks changes at once, with a step back and one to make again
const toast = () => words(document.getElementById('toast'));
const steps = () => lock.bar.querySelectorAll('.lock-step').map(b => [words(b), b.disabled]);
assert.deepEqual(steps(), [['\u21b6 Undo', false], ['\u21b7 Redo', true]]);
const press = (key, more = {}, target = document.body) => {
  const e = { type: 'keydown', key, target, preventDefault() { this.defaultPrevented = true; }, ...more };
  document.on.keydown.forEach(f => f(e));
  return !!e.defaultPrevented;
};
await lock.bar.querySelectorAll('.lock-step')[0].click();
await wait(10);
assert.equal(sent.at(-1).url, '/api/preflop/locks/undo?game=one-1');
assert.match(toast(), /^undone: UTG · first to act · unlocked$/);
assert.deepEqual(steps(), [['\u21b6 Undo', true], ['\u21b7 Redo', false]], 'no lock is left, but there is one to bring back');
// the same by key, whatever the keyboard writes; the step there is none of asks for nothing
assert.ok(press('ㅋ', { code: 'KeyZ', metaKey: true, shiftKey: true }));
await wait(10);
assert.equal(sent.at(-1).url, '/api/preflop/locks/redo?game=one-1');
assert.match(toast(), /^done again: UTG · first to act · locked, 90% Fold/);
const asked = sent.length;
assert.ok(press('y', { ctrlKey: true }));
// in a box Ctrl+Z is the box's own, and while a solve runs the locks stay
assert.ok(!press('z', { ctrlKey: true }, box.querySelector('input')));
running = true;
lock.render();
assert.deepEqual(steps(), []);
press('z', { ctrlKey: true });
running = false;
lock.render();
await wait(10);
assert.equal(sent.length, asked);

// Escape drops the hands picked in the chart
grid.fire('mousedown', { target: cells[0], button: 0 });
assert.ok(cells[0].classList.contains('picked'));
press('Escape');
assert.ok(!cells[0].classList.contains('picked'));

// a server from before tells nothing of steps, and shows no buttons for them
lock.show(null);
lock.show(view([0.9, 0.02, 0.08]));
assert.deepEqual(steps(), []);

console.log('preflop lock box: ok');
process.exit(0);
