// node tools/test_live_solve.mjs
// Browse while a solve runs: when it opens by itself, the note over the grid,
// and when the node on screen is read again (web/js/live_solve.js, browse.js).
import assert from 'node:assert/strict';
import { openBrowse, shownPct, liveNote, pctText, rereadDue, OPEN_AT } from '../web/js/live_solve.js';
import { Browser } from '../web/js/browse.js';

const run = (pct, state = 'running') => ({ state, exploit_pct: pct ?? 0, shown_pct: pct, history: [] });
const ask = (st, over = {}) => openBrowse({ st, target: 0.3, tab: 'setup', busy: false, ...over });

// it opens at about 1.5% of the pot, from the page the solve was started on
assert.equal(OPEN_AT, 1.5);
assert.equal(ask(run(null)), 'wait', 'nothing measured yet');
assert.equal(ask(run(4)), 'wait');
assert.equal(ask(run(1.5)), 'open');
assert.equal(ask(run(0.29, 'done')), 'open', 'a solve that was done between two looks');
// a coarser aim is met before 1.5%
assert.equal(ask(run(2.9), { target: 3 }), 'open');
assert.equal(ask(run(2.9), { target: NaN }), 'wait');
// ended by its round limit far off, stopped or failed: nothing opens
assert.equal(ask(run(5, 'done')), 'never');
assert.equal(ask(run(1, 'stopped')), 'never');
assert.equal(ask(run(1, 'error')), 'never');
assert.equal(ask(null), 'never');
// somebody on another tab stays there, and is not fetched when they come back
for (const tab of ['reports', 'hands', 'practice', 'preflop']) assert.equal(ask(run(1), { tab }), 'never');
assert.equal(ask(run(4), { tab: 'reports' }), 'wait', 'they may be back before it is close');
assert.equal(ask(run(9), { tab: 'browse' }), 'never', 'been there themselves: no second time');
// somebody using the page is left alone until they are done
assert.equal(ask(run(1), { busy: true }), 'wait');
assert.equal(ask(run(0.2, 'done'), { busy: true }), 'never');

// a new solve carries the last one's exploit_pct until its first check
assert.equal(shownPct({ state: 'running', exploit_pct: 0.2, shown_pct: null, history: [] }), null);
assert.equal(shownPct({ state: 'running', exploit_pct: 0.2, history: [] }), null, 'an older server');
assert.equal(shownPct({ state: 'running', exploit_pct: 1, history: [{ iteration: 10, exploit_pct: 1 }] }), 1);
assert.equal(shownPct(null), null);

assert.equal(pctText(0.843), '0.84%');
assert.equal(pctText(3.27), '3.3%');
assert.equal(pctText(41.8), '42%');
assert.equal(liveNote(run(1.24), 0.3), 'Solved to 1.2% of the pot so far, going on to 0.30%. The numbers still move a little.');
assert.equal(liveNote(run(36), null), 'Solved to 36% of the pot so far. The numbers still move a lot.');
assert.match(liveNote(run(null), 0.3), /just started/);
assert.equal(liveNote(run(0.3, 'done'), 0.3), '');

// read again only after a new measurement, and no more than a twentieth of the time
const due = over => rereadDue({ pct: 1, shown: 2, now: 100000, last: 90000, took: 100, ...over });
assert.ok(due({}));
assert.ok(!due({ pct: 2 }), 'the same measurement');
assert.ok(!due({ pct: null }));
assert.ok(!due({ last: 98000 }), 'just read');
assert.ok(!due({ took: 1000 }), 'a slow node waits longer');
assert.ok(!due({ reading: 1 }), 'one read at a time');
// what is on screen is from the start, or was four times as far off: sooner
assert.ok(due({ took: 1000, shown: 4 }) && due({ took: 1000, shown: null }));
assert.ok(!due({ took: 1300, shown: null }));
// a graphics card goes on while the node is read
assert.ok(due({ took: 4900, shown: 2, gpu: true }) && due({ took: 4900, shown: null, gpu: true }));
assert.ok(!due({ took: 5100, shown: null, gpu: true }));
assert.ok(!due({ took: 1000, shown: 1.9, gpu: true }), 'not much better: a twentieth again');

// the note says how old the numbers on screen are, when that matters
const at = (pct, shown) => liveNote({ state: 'running', shown_pct: pct }, 0.3, shown);
assert.match(at(5.5, null), /5\.5% of the pot so far, going on to 0\.30%\. The numbers on screen are from its start/);
assert.match(at(1.1, 17), /1\.1% .*The numbers on screen are from when it was at 17%\./);
assert.match(at(1.1, 1.3), /still move a little/);
assert.match(at(3.4, undefined), /still move a lot/);
assert.match(at(null, null), /just started/);
// on a graphics card the solve is ahead of the last copy there is to read
const ahead = (copied, shown) => liveNote({ state: 'running', shown_pct: copied, history: [{ exploit_pct: 45 }, { exploit_pct: 1.9 }] }, 0.5, shown);
assert.equal(ahead(null, null), 'Solved to 1.9% of the pot so far, going on to 0.50%. The numbers on screen are from its start and mean little yet.');
assert.equal(ahead(7, null), ahead(null, null), 'read again soon');
assert.equal(ahead(7, 7), 'Solved to 1.9% of the pot so far, going on to 0.50%. The numbers on screen are from when it was at 7.0%.');
assert.match(ahead(1.9, 1.9), /still move a lot/);
// SOLVE once more for a finer answer: what is on screen is the last one's
const on = (history, shown) => liveNote({ state: 'running', shown_pct: null, history }, 0.1, shown);
for (const history of [[], [{ exploit_pct: 0.42 }]]) {
  assert.equal(on(history, 0.42), 'Solved to 0.42% of the pot so far, going on to 0.10%. The numbers still move a little.');
}
assert.equal(on([], null), at(null, null));
assert.equal(on([], undefined), at(null, null));

// reading the node again moves nothing the user set
const node = freq => ({
  node_type: 'action', player: 1, street: 0, board: ['Qs', '7h', '2d'], pot: 6, put: [0, 0],
  actions: [{ kind: 'check', label: 'Check' }, { kind: 'bet', label: 'Bet 3 (50%)' }],
  history: [{ kind: 'action', chosen: 0, actions: [{ kind: 'check', label: 'Check' }] }],
  players: [0, 1].map(() => ({ hands: [{ combo: 'AhAd', c1: 50, c2: 49, reach: 1, valid: 1, ev: 1, eq: 0.8, strategy: [1 - freq, freq] }] })),
});
globalThis.document = {
  activeElement: null, scrollingElement: { scrollTop: 420, scrollLeft: 0 },
  getElementById: () => ({ classList: { contains: () => true } }),
};
const calls = [];
globalThis.fetch = async url => {
  calls.push(url);
  const body = url === '/api/node' ? node(0.7) : url === '/api/locks/list' ? { locks: [], profile: [0, 0] }
    : url === '/api/locks/history' ? { undo: [], redo: [] } : [];
  return { ok: true, json: async () => body };
};
const browser = () => {
  const b = Object.create(Browser.prototype);
  Object.assign(b, {
    els: { matrix: { style: {} }, pot: { textContent: 'pot 6' }, history: { scrollTop: 0, scrollLeft: 90 } },
    live: { text: '', pct: 1.2, shown: 3, last: 0, took: 0, reading: 0, timer: null },
    path: [{ type: 'action', index: 0 }], line: [{ type: 'action', index: 0 }], lineHistory: [],
    walk: { ready() {}, forget() {} },
    view: node(0.2), _refreshGen: 0, _exploitGen: 0, lockSel: new Set(['0,0']), lockLabels: [], lockCells: new Map(),
    player: 0, mode: 'ev', actionFilter: 1, blockerSort: { col: 1, dir: 1 }, selectedCell: [0, 0],
    filterCats: new Set(['tp']), filterSuits: new Set(), handsTab: 'filters', pendingLockEdits: 0, pathLabels: ['Check'],
  });
  b.lockSelAt = b.lockNodeLabel();
  // the painting needs a page: tools/ checks it in a real browser
  for (const f of ['renderEmptyState', 'renderLocksBar', 'renderHistory', 'renderVillainLocks', 'renderActions', 'renderMatrix',
    'renderLegend', 'renderHandsPanel', 'buildEqCurves', 'renderEqStats', 'drawEquityChart', 'syncSegs', 'saveLockCells',
    'hideHandPop', 'setLockHistory', 'dropWhy', 'clearPendingAfterSolve']) b[f] = () => { if (f === 'renderActions') b.painted = true; };
  return b;
};
{
  const b = browser();
  b.renderHistory = () => { b.els.history.scrollLeft = 0; document.scrollingElement.scrollTop = 0; };
  await b.refresh({ still: true });
  assert.equal(b.view.players[1].hands[0].strategy[1], 0.7, 'the new numbers are in');
  assert.deepEqual([b.player, b.mode, b.actionFilter, b.handsTab], [0, 'ev', 1, 'filters']);
  assert.deepEqual([b.blockerSort, b.selectedCell, [...b.filterCats], [...b.lockSel]], [{ col: 1, dir: 1 }, [0, 0], ['tp'], ['0,0']]);
  assert.deepEqual(b.path, [{ type: 'action', index: 0 }]);
  assert.deepEqual([b.els.history.scrollLeft, document.scrollingElement.scrollTop], [90, 420], 'scroll put back');
  assert.equal(b.live.shown, 1.2);
  // moving along the line starts afresh, as before
  await b.refresh();
  assert.deepEqual([b.player, b.actionFilter, b.blockerSort], [1, null, null]);
}
{
  // typing in the lock box: the node is not read under it
  const b = browser();
  document.activeElement = { tagName: 'INPUT', closest: q => (q === '#view-browse' ? {} : null), matches: () => true };
  calls.length = 0;
  b.reread();
  assert.equal(calls.length, 0);
  assert.ok(b.live.timer, 'asked again later');
  clearTimeout(b.live.timer);
  // started typing while it was being read: what was read is left out
  document.activeElement = null;
  const going = b.refresh({ still: true });
  b._pressed = true;
  await going;
  assert.ok(!b.painted && b.view.players[1].hands[0].strategy[1] === 0.2);
  clearTimeout(b.live.timer);
}
{
  // a node of a big flop takes longer than the next status: it is not asked for
  // again meanwhile (every such read made the one before it worthless, so
  // nothing new was shown and the solve hardly went on)
  const b = browser(), quick = globalThis.fetch;
  let asked = 0, answer;
  const slow = new Promise(done => { answer = done; });
  globalThis.fetch = async url => { if (url === '/api/node') { asked++; await slow; } return quick(url); };
  for (const pct of [1.2, 0.6, 0.35]) {
    b.followSolve({ state: 'running', shown_pct: pct }, 0.3);
    await new Promise(done => setTimeout(done));
  }
  assert.deepEqual([asked, b.live.reading], [1, 1]);
  answer();
  await new Promise(done => setTimeout(done, 5));
  assert.equal(b.view.players[1].hands[0].strategy[1], 0.7);
  assert.deepEqual([b.live.shown, b.live.reading], [1.2, 0], 'shown: as far as the solve was when it was asked');
  globalThis.fetch = quick;
}
{
  // another solve is opened while a decision is read: nothing of the old one
  // is taken over, also not its boxes above the chart
  const b = browser(), before = b.view;
  const going = b.navigate([{ type: 'action', index: 1 }]);
  b.reset();
  await going;
  assert.ok(!b.painted && b.view === before);
  assert.deepEqual([b.path, b.line, b.lineHistory], [[], [], null]);
}
{
  // moved on while it was being read: the new node wins, and a failed read is silent
  const b = browser();
  const going = b.refresh({ still: true });
  b._refreshGen++;
  await going;
  assert.ok(!b.painted);
  globalThis.fetch = async () => { throw new Error('gone'); };
  b.fail = () => assert.fail('a failed re-read is not an error on screen');
  await b.refresh({ still: true });
  assert.equal(b.view.players[1].hands[0].strategy[1], 0.2);
  assert.equal(b.live.reading, 0);
}
console.log('test_live_solve: ok');
