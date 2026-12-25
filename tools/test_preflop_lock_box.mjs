// The Preflop Lab's lock box (createPreflopLock in web/js/preflop_lock.js) as
// it is, on the small page of mini_dom.mjs: what was typed and picked stays
// while the user looks at the game, and goes with the game.
// node tools/test_preflop_lock_box.mjs
import assert from 'node:assert/strict';
import { El, reply, wait, words } from './mini_dom.mjs';

const sent = [];
globalThis.fetch = async (url, opt = {}) => { const b = JSON.parse(opt.body); sent.push(b); return reply(200, { locks: [{ path: b.path, kind: b.mode.kind }] }); };
const { createPreflopLock } = await import('../web/js/preflop_lock.js');

const cells = Array.from({ length: 169 }, () => Object.assign(new El('div'), { className: 'cell' }));
const grid = new El('div'), box = new El('div');
grid.append(...cells);
document.body.append(grid, box, Object.assign(new El('div'), { id: 'toast' }));
const lock = createPreflopLock({
  grid, cells, box, seatName: p => p, solve: () => ({ label: 'RE-SOLVE', running: false, drift: false }),
  resolve() {}, go() {}, changed() {}, fail: e => assert.fail(e),
});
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

console.log('preflop lock box: ok');
process.exit(0);
