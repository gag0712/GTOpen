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
const grid = new El('div'), box = new El('div'), toggle = new El('button'), bar = new El('div'), stale = new El('div');
grid.append(...cells);
document.body.append(stale, toggle, bar, grid, box, Object.assign(new El('div'), { id: 'toast' }));
let running = false, drift = false, solves = 0;
const lock = createPreflopLock({
  grid, cells, box, toggle, bar, stale, game: () => 'one-1', seatName: p => p, solve: () => ({ label: 'RE-SOLVE', running, drift }),
  resolve() { solves++; }, go() {}, changed() {}, fail: e => assert.fail(e),
});
const hidden = e => e.classList.contains('hidden');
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

// the button above the chart opens the box and closes it, and keeps that for the next visit
lock.show(view([0.8, 0.05, 0.15]));
assert.ok(hidden(box) && !hidden(toggle));
assert.deepEqual([words(toggle), toggle.getAttribute('aria-expanded')], ['node locking', 'false']);
await toggle.click();
assert.ok(!hidden(box));
assert.equal(toggle.getAttribute('aria-expanded'), 'true');
assert.equal(localStorage.getItem('gtopen.lockOpen'), '1');
// its heading closes it too, and the keyboard is on the button then: the heading is gone
await box.querySelector('.lock-toggle').click();
assert.ok(hidden(box));
assert.equal(document.activeElement, toggle);
assert.equal(localStorage.getItem('gtopen.lockOpen'), '0');
// a pick opens nothing, for the chart would move from under the mouse: the button names it
const pick = k => grid.fire('mousedown', { target: cells[k], button: 0 });
pick(0);
assert.ok(hidden(box));
assert.equal(words(toggle), 'node locking AA picked');
pick(1);
assert.equal(words(toggle), 'node locking 2 hands picked');
await toggle.click();
assert.equal(words(toggle), 'node locking', 'the open box says it');
assert.match(words(box), /plays AA, AKs here/);
pick(0);
pick(1);
await toggle.click();
// a link that leads to the box opens it, which is no choice to keep
lock.open();
assert.ok(!hidden(box));
assert.equal(localStorage.getItem('gtopen.lockOpen'), '0');
assert.deepEqual(boxes(), [80, 5, 15]);
// after the hand there is nothing to lock, so no button either
lock.show({ ...view([0.8, 0.05, 0.15]), kind: 'fold_win' });
assert.ok(hidden(box) && hidden(toggle));
lock.show(view([0.8, 0.05, 0.15]));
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
const steps = () => bar.querySelectorAll('.lock-step').map(b => [words(b), b.disabled]);
assert.deepEqual(steps(), [['\u21b6 Undo', false], ['\u21b7 Redo', true]]);
// the button says the decision is locked, and its tip how; the tag that nobody has adjusted yet, with what to press
assert.equal(words(toggle), 'node locking locked');
assert.match(toggle.dataset.tip, /^UTG is locked here: 90% Fold/);
const [tag] = stale.children;
assert.ok(!hidden(stale));
assert.equal(words(stale), 'OLD SOLVE RE-SOLVE');
assert.match(tag.dataset.tip, /nobody has adjusted to it yet\. Press RE-SOLVE\.$/);
await stale.querySelector('button').click();
assert.equal(solves, 1);
assert.ok(stale.querySelector('button').classList.contains('due'));
drift = true;
lock.render();
assert.ok(!stale.querySelector('button').classList.contains('due'), 'another setup: solving would drop the locks');
drift = false;
// while it solves the tag says so, with nothing to press. It is the same element: its tip stays open
running = true;
lock.render();
assert.equal(words(stale), 'RE-SOLVING');
assert.equal(stale.children[0], tag);
running = false;
lock.render();
assert.equal(words(stale), 'OLD SOLVE RE-SOLVE');
const press = (key, more = {}, target = document.body) => {
  const e = { type: 'keydown', key, target, preventDefault() { this.defaultPrevented = true; }, ...more };
  document.on.keydown.forEach(f => f(e));
  return !!e.defaultPrevented;
};
await bar.querySelectorAll('.lock-step')[0].click();
await wait(10);
assert.equal(sent.at(-1).url, '/api/preflop/locks/undo?game=one-1');
assert.match(toast(), /^undone: UTG · first to act · unlocked$/);
assert.deepEqual(steps(), [['\u21b6 Undo', true], ['\u21b7 Redo', false]], 'no lock is left, but there is one to bring back');
assert.ok(!hidden(bar) && hidden(stale), 'the solve is of this game again');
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

// a server from before tells nothing of steps, and shows no buttons for them. With no lock and no step
// there is no line for the locks at all
lock.show(null);
assert.ok([bar, stale, toggle, box].every(hidden));
lock.show(view([0.9, 0.02, 0.08]));
assert.deepEqual(steps(), []);
assert.ok(hidden(bar) && hidden(stale) && !hidden(toggle));

console.log('preflop lock box: ok');
process.exit(0);
