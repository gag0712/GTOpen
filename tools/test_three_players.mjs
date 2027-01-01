// Two or three players on the postflop pages: the page calls one set of
// functions and web/js/api.js sends them to the kind of spot that is loaded.
import assert from 'node:assert/strict';
import { api, isThreeWay, spotPlayers, setSpotPlayers } from '../web/js/api.js';

const calls = [];
let replies = {};
globalThis.fetch = async (url, opts = {}) => {
  calls.push(`${opts.method || 'GET'} ${url}`);
  const body = url in replies ? replies[url] : {};
  if (body instanceof Error) return { ok: false, status: 404, text: async () => 'Not Found' };
  return { ok: true, status: 200, json: async () => body, text: async () => JSON.stringify(body) };
};
const last = () => calls[calls.length - 1];

const HU = { board: 'Ks7h2d', range_oop: 'AA', range_ip: 'KK' };
const THREE = { board: 'Ks7h2d', ranges: ['AA', 'KK', 'QQ'], stacks: [100, 100, 100] };

// the request's shape says which kind it is
assert.equal(isThreeWay(THREE), true);
assert.equal(isThreeWay(HU), false);
assert.equal(isThreeWay(null), false);

// a heads-up spot uses the heads-up calls
await api.buildSpot(HU);
assert.equal(last(), 'POST /api/spot');
assert.equal(spotPlayers(), 2);
await api.node([]);
assert.equal(last(), 'POST /api/node');
await api.locks();
assert.equal(last(), 'GET /api/locks');
await api.solve({ max_iterations: 10, engine: 'gpu', algorithm: 'dcfr' });
assert.equal(last(), 'POST /api/solve');

// a three-player spot uses its own
await api.buildSpot(THREE);
assert.equal(last(), 'POST /api/mw/spot');
assert.equal(spotPlayers(), 3);
for (const [fn, url] of [
  [() => api.node([]), 'POST /api/mw/node'],
  [() => api.node([], true), 'POST /api/mw/node'],
  [() => api.runouts([]), 'POST /api/mw/runouts'],
  [() => api.exploit([], 1), 'POST /api/mw/exploit'],
  [() => api.why([], 1, [[], [], []]), 'POST /api/mw/why'],
  [() => api.whyProgress(), 'GET /api/mw/why/progress'],
  [() => api.solve({ max_iterations: 10, engine: 'cpu' }), 'POST /api/mw/solve'],
  [() => api.stop(), 'POST /api/mw/stop'],
  [() => api.status(), 'GET /api/mw/status'],
  [() => api.save('x'), 'POST /api/mw/save'],
  [() => api.lock([], { kind: 'freeze' }, '', 'own'), 'POST /api/mw/lock'],
  [() => api.unlock([]), 'POST /api/mw/unlock'],
  [() => api.locks(), 'GET /api/mw/locks'],
  [() => api.locksList(), 'GET /api/mw/locks/list'],
  [() => api.locksClear(), 'POST /api/mw/locks/clear'],
  [() => api.lockHistory(), 'GET /api/mw/locks/history'],
  [() => api.profileLocks(2, {}, 1, null, 'Nit'), 'POST /api/mw/profile_locks'],
  [() => api.profileLocksClear(2), 'DELETE /api/mw/profile_locks?player=2'],
  [() => api.profileLocksClear(), 'DELETE /api/mw/profile_locks'],
  [() => api.lockUndo(), 'POST /api/mw/locks/undo'],
  [() => api.lockRedo(), 'POST /api/mw/locks/redo'],
  [() => api.practiceDeal({}), 'POST /api/mw/practice/deal'],
  [() => api.practiceAct({ cards: ['AsKs', 'QdQc', '7h7d'] }), 'POST /api/mw/practice/act'],
  // a hand from a two-player solve that is gone by now
  [() => api.practiceAct({ cards: ['AsKs', 'QdQc'] }), 'POST /api/practice/act'],
]) {
  await fn();
  assert.equal(last(), url);
}

// a server from before it could lock three players has no locks to lose, so BUILD and LOAD need not ask; any other
// failure leaves that open
replies = { '/api/mw/locks': new Error('gone') };
assert.deepEqual(await api.locks(), []);
{
  const quick = globalThis.fetch;
  globalThis.fetch = async () => ({ ok: false, status: 500, text: async () => 'broken' });
  await assert.rejects(api.locks(), /500/);
  globalThis.fetch = quick;
}

// one list of saved solves holds both kinds
replies = { '/api/saves': ['btn-vs-bb'], '/api/mw/saves': [{ name: 'three', board: 'Ks7h2d9h', iteration: 100 }] };
assert.deepEqual(await api.saves(), [{ name: 'btn-vs-bb', players: 2 }, { name: 'three', players: 3 }]);
// a server from before three-player saves still lists the others
replies['/api/mw/saves'] = new Error('gone');
assert.deepEqual(await api.saves(), [{ name: 'btn-vs-bb', players: 2 }]);

// loading says which kind it is, and later calls follow it
await api.load('btn-vs-bb', 2);
assert.equal(last(), 'POST /api/load');
assert.equal(spotPlayers(), 2);
await api.load('three', 3);
assert.equal(last(), 'POST /api/mw/load');
assert.equal(spotPlayers(), 3);

// on page load the page asks which kind the server holds
replies = { '/api/mw/status': { state: 'idle', tree: null } };
assert.equal(await api.detectSpot(), 2);
replies = { '/api/mw/status': { state: 'done', tree: { nodes: 10 } } };
assert.equal(await api.detectSpot(), 3);
replies = { '/api/mw/status': new Error('no such page') };
assert.equal(await api.detectSpot(), 2, 'a server without three-player spots');

// a status from a server older than the merged pages reads the same way
setSpotPlayers(3);
replies = { '/api/mw/status': { state: 'running', iteration: 20, exploit_pct: 1.5, elapsed: 12, engine: 'gpu',
  history: [[10, 4.2], [20, 1.5]], tree: { nodes: 5, arena_mb_compressed: 40, gpu_mb: 300 } } };
const st = await api.status();
assert.equal(st.elapsed_secs, 12);
assert.equal(st.gpu, true);
assert.deepEqual(st.history, [{ iteration: 10, exploit_pct: 4.2 }, { iteration: 20, exploit_pct: 1.5 }]);
assert.equal(st.tree.arena_mb, 40);
assert.equal(st.tree.vram_mb, 300);
// a current status passes through untouched
replies = { '/api/mw/status': { state: 'done', elapsed_secs: 3, gpu: false, history: [], tree: { arena_mb: 7 } } };
assert.deepEqual(await api.status(), replies['/api/mw/status']);

// Three-player seat sanitization, HTML escaping at innerHTML sinks, and
// folded-player EXPLOIT guard (web/js/browse.js).
{
  const { Browser } = await import('../web/js/browse.js');
  const prevDoc = globalThis.document;
  globalThis.matchMedia ??= () => ({ matches: false }); // no phone
  const mkEl = tag => ({
    tag, className: '', _html: '', textContent: '', dataset: {}, attrs: {},
    get innerHTML() { return this._html; },
    set innerHTML(v) { this._html = v; if (!v) this.children = []; },
    setAttribute(k, v) { this.attrs[k] = v; },
    style: {}, children: [], _listeners: {},
    addEventListener(k, f) { this._listeners[k] = f; },
    append(...nodes) { this.children.push(...nodes); },
    classList: {
      _s: new Set(),
      toggle(k, v) {
        if (v === undefined) { if (this._s.has(k)) this._s.delete(k); else this._s.add(k); }
        else if (v) this._s.add(k);
        else this._s.delete(k);
      },
      contains(k) { return this._s.has(k); },
    },
    appendChild(c) { this.children.push(c); return c; },
    contains() { return false; },
    querySelector() { return null; },
    querySelectorAll() { return []; },
  });
  globalThis.document = {
    getElementById: id => id === 'toast' ? mkEl('div') : null,
    activeElement: null,
    createElement: mkEl,
  };
  try {
    const mkCell = () => {
      const bars = { innerHTML: '', style: {} };
      const fill = { style: {} };
      const sub = { textContent: '' };
      const classes = new Set();
      return {
        classList: {
          toggle(k, v) { if (v) classes.add(k); else classes.delete(k); },
          contains(k) { return classes.has(k); },
        },
        querySelector(s) { return s === '.bars' ? bars : s === '.fill' ? fill : s === '.sub' ? sub : null; },
        setAttribute() {},
      };
    };
    const emptyHands = [];
    const mkBrowser = (over = {}) => Object.assign(Object.create(Browser.prototype), {
      seats: ['BB', 'CO', 'BTN'],
      positions: null,
      player: 1,
      mode: 'exploit',
      path: [],
      exploit: null,
      _exploitLoading: false,
      _exploitGen: 0,
      view: {
        node_type: 'action',
        player: 0,
        pot: 10,
        board: ['Ks', '7h', '2d'],
        actions: [{ kind: 'check', label: 'Check' }],
        players: [{ hands: emptyHands }, { hands: emptyHands }, { hands: emptyHands }],
        live: [true, false, true],
      },
      els: {
        matrix: { style: { opacity: '.45' }, classList: { contains: () => false, toggle: () => {} }, children: [] },
        legend: mkEl('div'),
        eqStats: mkEl('div'),
      },
      cells: Array.from({ length: 169 }, mkCell),
      handIdx: [new Map(), new Map(), new Map()],
      boardSet: new Set(),
      filterPreview: null,
      filterMode: 'include',
      filterCats: new Set(),
      filterSuits: new Set(),
      lockSel: new Set(),
      actionColors: () => ['#5ca75f'],
      renderStaleNote() {},
      renderFilterState() {},
      lockNodeLabel: () => '',
      lockSummary: () => null,
      lockedCellsAt: () => new Set(),
      live: {},
      ...over,
    });

    // 3-way posLabel sanitizes raw seat names via cleanName
    const xss = mkBrowser({ seats: ['<img src=x onerror=alert(1)>', '<b>CO</b>', '<>"\'`'] });
    assert.equal(xss.posLabel(0), 'img src=x on');
    assert.equal(xss.posLabel(1), 'bCO/b');
    assert.equal(xss.posLabel(2), 'P3', 'markup-only seat falls back to default label');

    // innerHTML sinks escape even if a label somehow carries raw HTML characters
    const raw = mkBrowser({ posLabel: () => '<img src=x onerror=alert(1)>' });
    const bannerHost = mkEl('div');
    raw.renderExploitBanner(bannerHost);
    assert.doesNotMatch(bannerHost.children[0].innerHTML, /<img\b/i);
    assert.match(bannerHost.children[0].innerHTML, /&lt;img src=x onerror=alert\(1\)&gt;/);

    raw.renderEqStats();
    assert.doesNotMatch(raw.els.eqStats.innerHTML, /<img\b/i);
    assert.match(raw.els.eqStats.innerHTML, /&lt;img src=x onerror=alert\(1\)&gt;/);

    const cmpHost = mkEl('div');
    raw.renderComparePanel(cmpHost);
    assert.doesNotMatch(cmpHost.innerHTML, /<img\b/i);
    assert.match(cmpHost.innerHTML, /&lt;img src=x onerror=alert\(1\)&gt;/);

    const blk = mkBrowser({
      player: 0,
      posLabel: () => '<img src=x onerror=alert(1)>',
      view: {
        node_type: 'action',
        player: 0,
        pot: 10,
        board: ['Ks', '7h', '2d'],
        actions: [{ kind: 'check', label: '<b>Check</b>' }],
        players: [{ hands: [{ c1: 0, c2: 4, reach: 1, strategy: [1] }] }, { hands: emptyHands }, { hands: emptyHands }],
        live: [true, false, true],
      },
    });
    const blkHost = mkEl('div');
    blk.renderBlockersPanel(blkHost);
    assert.doesNotMatch(blkHost.innerHTML, /<img\b|<b>Check<\/b>/i);
    assert.match(blkHost.innerHTML, /&lt;img src=x onerror=alert\(1\)&gt;/);
    assert.match(blkHost.innerHTML, /&lt;b&gt;Check&lt;\/b&gt;/);

    const liveLegend = mkBrowser({
      player: 2,
      posLabel: p => (p === 0 ? '<script>0</script>' : '<img src=x>'),
    });
    liveLegend.renderLegend();
    assert.doesNotMatch(liveLegend.els.legend.children[0].innerHTML, /<script|<img/i);
    assert.match(liveLegend.els.legend.children[0].innerHTML, /<b style="color:var\(--ink\)">&lt;script&gt;0&lt;\/script&gt; acts here<\/b>/);

    // Folded player in 3-way EXPLOIT mode: never calls /api/mw/exploit, clears opacity, concise legend
    let exploitLoads = 0;
    const folded = mkBrowser({
      player: 1, // live[1] === false
      loadExploit() { exploitLoads++; },
    });
    assert.equal(folded.exploitUnavailable(), true);
    folded.renderMatrix();
    assert.equal(exploitLoads, 0, 'folded player must not trigger loadExploit');
    assert.equal(folded.els.matrix.style.opacity, '', 'matrix opacity cleared for folded player');

    const beforeFetch = calls.length;
    await Browser.prototype.loadExploit.call(folded);
    assert.equal(calls.length, beforeFetch, 'loadExploit itself is a no-op for a folded player');

    folded.renderLegend();
    assert.equal(folded.els.legend.children.length, 1);
    assert.equal(folded.els.legend.children[0].textContent,
      'EXPLOIT: CO has folded on this line, so there is no reply to work out.');
    assert.doesNotMatch(folded.els.legend.children[0].textContent, /best reply gains/i);

    const foldedBanner = mkEl('div');
    folded.renderExploitBanner(foldedBanner);
    assert.equal(foldedBanner.children[0].innerHTML,
      '<b>EXPLOIT</b> CO has folded on this line, so there is no reply to work out.');

    // Live player in 3-way EXPLOIT mode still triggers loadExploit and dims while loading
    const live = mkBrowser({
      player: 2, // live[2] === true
      loadExploit() { exploitLoads++; },
    });
    assert.equal(live.exploitUnavailable(), false);
    live.renderMatrix();
    assert.equal(exploitLoads, 1, 'live player still loads exploit');
    assert.equal(live.els.matrix.style.opacity, '.45');

    // 2-player spot is never marked exploitUnavailable
    const hu = mkBrowser({
      seats: null,
      player: 1,
      view: {
        node_type: 'action', player: 0, pot: 10, board: ['Ks', '7h', '2d'],
        actions: [{ kind: 'check', label: 'Check' }],
        players: [{ hands: emptyHands }, { hands: emptyHands }],
      },
    });
    assert.equal(hu.exploitUnavailable(), false);

    // 3-way LOCKS bar renders seat 2 models cleanly, never shows HU trust dial,
    // and removes a single player's model via DELETE /api/mw/profile_locks?player=2.
    setSpotPlayers(3);
    const bar3 = mkEl('div');
    const barTop = mkEl('div');
    let dialCalled = 0;
    const barBrowser = mkBrowser({
      locksBar: bar3,
      browseTop: barTop,
      staleNote: null,
      locksView: { locks: [], profile: [0, 0, 12] },
      lockLabels: [],
      lockCells: new Map(),
      pendingLockEdits: 0,
      path: [],
      player: 0,
      villainLocked: null,
      modelDial: () => { dialCalled++; return { label: 'trust 100%', open: false }; },
      renderStaleNote: () => {},
      renderVillainLocks: () => {},
      setLockHistory: () => {},
      noteLockEdit: () => {},
      refresh: async () => {},
      fail: e => { throw e; },
      view: {
        node_type: 'action',
        player: 0,
        pot: 10,
        board: ['Ks', '7h', '2d'],
        actions: [{ kind: 'check', label: 'Check' }],
        players: [{ hands: emptyHands }, { hands: emptyHands }, { hands: emptyHands }],
        live: [true, true, true],
        history: [],
      },
    });
    barBrowser.syncVillainLocked({ profile_players: [2] });
    assert.equal(barBrowser.villainLocked, null, '3-way never arms HU villainLocked');
    barBrowser.renderLocksBar();
    assert.equal(bar3.style.display, 'flex', 'seat 2 profile alone keeps LOCKS bar visible');
    assert.equal(dialCalled, 0, '3-way never opens HU trust dial');
    const chips3 = bar3.children.filter(c => c.className.includes('lb-chip'));
    assert.equal(chips3.length, 1);
    assert.match(chips3[0].children[0].textContent, /^BTN · every decision/);
    assert.ok(!bar3.children.some(c => c.className === 'lb-note' && c.textContent === 'none'), 'no bogus none badge');
    // Removing P3 model calls 3-way endpoint with ?player=2
    replies = { '/api/mw/profile_locks?player=2': { cleared: 12, history: { undo: [], redo: [], profile_players: [] } } };
    const xBtn = chips3[0].children.find(c => c.className === 'lb-x');
    assert.ok(xBtn);
    await xBtn._listeners.click();
    assert.equal(last(), 'DELETE /api/mw/profile_locks?player=2');
    // Two models (P1 + P3) count as 2 and show clear all
    barBrowser.locksView = { locks: [], profile: [8, 0, 12] };
    barBrowser.renderLocksBar();
    assert.equal(bar3.children.filter(c => c.className.includes('lb-chip')).length, 2);
    assert.ok(bar3.children.some(c => c.textContent === 'clear all'), 'clear all shown for two 3-way models');

    // The models the Preflop Lab hand brings along: a button for each player
    // that has one, and a chip with its name while it is on.
    const box = mkEl('div');
    const prevById = globalThis.document.getElementById;
    globalThis.document.getElementById = id => (id === 'villain-locks' ? box : prevById?.(id) ?? null);
    const stats = { cbet: [50, 45, 40], fold_to_bet: [40, 45, 50], raise_bet: 8 };
    delete barBrowser.renderVillainLocks;
    Object.assign(barBrowser, { serverLevel: 80, villainLockTask: null, onVillainLocksChange: null, updateVillainLockElapsed: () => {},
      preflop: { villains: [{ name: 'Nit', stats }, null, { name: 'Whale', stats }], aggressor: 2, pot_type: 'single_raised' },
      locksView: { locks: [], profile: [0, 0, 12] } });
    const buttons = () => box.children.filter(c => c.className.includes('vlock')).map(c => c.textContent);
    barBrowser.renderLocksBar();
    assert.deepEqual(buttons(), ['BB = Nit'], 'the model that is on is a chip, not a button');
    const whale = bar3.children.find(c => c.className.includes('lb-chip'));
    assert.match(whale.children[0].textContent, /BTN = Whale$/);
    assert.match(box.children[0].dataset.tip, /Each player can have one/);
    assert.match(box.children[1].dataset.tip, /more while all three are in/);
    // on: with the seat, who raised last and the kind of pot
    let sent;
    const wasFetch = globalThis.fetch;
    globalThis.fetch = (url, opts) => { sent = JSON.parse(opts?.body || 'null'); return wasFetch(url, opts); };
    replies = { '/api/mw/profile_locks': { locked: 7, rows: [], history: { undo: [], redo: [], profile_players: [0, 2] } } };
    barBrowser.refresh = async () => { barBrowser.locksView = { locks: [], profile: [7, 0, 12] }; barBrowser.renderLocksBar(); };
    await box.children[1]._listeners.click();
    assert.equal(last(), 'POST /api/mw/profile_locks');
    assert.deepEqual([sent.player, sent.aggressor, sent.pot_type, sent.name], [0, 2, 'single_raised', 'Nit']);
    assert.deepEqual(buttons(), []);
    assert.equal(barBrowser.villainLocked, null, 'trust the read stays for two players');
    // off: that player's alone
    replies = { '/api/mw/profile_locks?player=2': { cleared: 12, history: { undo: [], redo: [], profile_players: [0] } } };
    barBrowser.refresh = async () => { barBrowser.locksView = { locks: [], profile: [7, 0, 0] }; barBrowser.renderLocksBar(); };
    await bar3.children.filter(c => c.className.includes('lb-chip'))[1].children.find(c => c.className === 'lb-x')._listeners.click();
    assert.equal(last(), 'DELETE /api/mw/profile_locks?player=2');
    assert.deepEqual(buttons(), ['BTN = Whale']);
    // an older server has no models for three
    barBrowser.serverLevel = 79;
    barBrowser.renderVillainLocks();
    assert.deepEqual(box.children, []);
    globalThis.fetch = wasFetch;
    globalThis.document.getElementById = prevById;

  } finally {
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
  }
}

console.log('two or three players: ok');
