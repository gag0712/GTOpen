// Thin API layer.

import { readSeatGame, readSeatLibrary, readSeatScenario, readSeatView } from './seat_names.js';

/** Longest error detail the UI will show: GTOpen's own are a sentence or two
 *  that end with what to do, so they are shown whole. Of an HTML error page
 *  only the start of its first line. */
const MAX_DETAIL = 500;
const MAX_PAGE_DETAIL = 180;

/** Plain text out of an HTML error page. */
function stripMarkup(text) {
  try {
    const doc = new DOMParser().parseFromString(text, 'text/html');
    return doc.body ? (doc.body.textContent || '') : '';
  } catch {
    return text.replace(/<[^>]*>/g, ' ');
  }
}

/** First non-empty line of an error body, whitespace collapsed and clamped. */
function summarize(text) {
  const page = /<[a-z!/]/i.test(text || '');
  const most = page ? MAX_PAGE_DETAIL : MAX_DETAIL;
  const first = (page ? stripMarkup(text) : text || '')
    .split(/\r?\n/)
    .map(line => line.trim())
    .find(Boolean) || '';
  const clean = first.replace(/\s+/g, ' ').trim();
  if (!clean) return '';
  return clean.length > most ? `${clean.slice(0, most - 1).trimEnd()}…` : clean;
}

/** A failed API call: HTTP status (0 = no response) plus a clamped detail. */
export class ApiError extends Error {
  constructor(status, detail, url) {
    super(status ? `${status} — ${detail || 'request failed'}` : (detail || 'server unreachable'));
    this.name = 'ApiError';
    this.detail = detail;
    this.status = status;
    this.url = url;
  }
}

/** Coerce anything thrown into an Error with a presentation-ready message. */
export function normalizeError(e) {
  if (e instanceof Error) return e;
  return new Error(summarize(String(e)) || 'unknown error');
}

async function req(method, url, body, { binary, ...more } = {}) {
  const opts = { method, headers: {}, ...more };
  if (body !== undefined) {
    opts.headers['Content-Type'] = 'application/json';
    opts.body = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch(url, opts);
  } catch {
    throw new ApiError(0, 'server unreachable', url);
  }
  if (!res.ok) {
    const text = await res.text().catch(() => '');
    throw new ApiError(res.status, summarize(text), url);
  }
  try {
    if (binary) return await res.arrayBuffer();
    return await res.json();
  } catch {
    throw new ApiError(res.status, binary ? 'incomplete combo data' : 'invalid JSON response', url);
  }
}

/** The request fields for "also keep the earlier play on this line". */
function keepLine(keep) {
  if (keep === 'own') return { lock_path_own: true };
  return { lock_path: !!keep };
}

// The draft in Setup can differ from the loaded spot until a build succeeds.
let players = 2;
let fourSupported = false;
let fourGpuAvailable = false;
export const spotPlayers = () => players;
export const hasFourPlayers = () => fourSupported;
export const hasFourGpu = () => fourGpuAvailable;
export function setSpotPlayers(n) { players = n === 3 || n === 4 ? n : 2; }
/** A spot request for three or four players carries `ranges`, one for two
 *  `range_oop` / `range_ip`. */
export const spotPlayerCount = spot => Array.isArray(spot?.ranges) ? spot.ranges.length : 2;
export const isThreeWay = spot => spotPlayerCount(spot) === 3;
export const isMultiway = spot => spotPlayerCount(spot) > 2;
/** The address of a request about a spot of `n` players: the open one's. */
const postflop = (route, n = players) => (n === 4 ? '/api/mw4/' : n === 3 ? '/api/mw/' : '/api/') + route;
/** What four players do not have goes to these two: they never ask for it. */
const mw = () => players === 3;

// Early on a four-player flop one decision can take long to price. Going on to
// another one hangs up on it, so the server drops it instead of finishing it first.
let fourAsked = null;
function fourNode(path) {
  fourAsked?.abort();
  fourAsked = new AbortController();
  return req('POST', postflop('node', 4), { path }, { signal: fourAsked.signal });
}

// Three-player spots predate the lock routes. Only those older servers may lack them.
async function readLocks(route, fallback) {
  const n = players;
  try { return await req('GET', postflop(route, n)); }
  catch (e) { if (n === 3 && e?.status === 404) return fallback; throw e; }
}

/** A three-player status from a server older than the merged pages (it used
 *  other field names), read into the names the pages expect. */
function mwStatus(st) {
  if (!st || 'elapsed_secs' in st) return st;
  return {
    ...st,
    elapsed_secs: st.elapsed || 0,
    gpu: st.engine === 'gpu',
    gpu_note: '',
    history: (st.history || []).map(h => Array.isArray(h) ? { iteration: h[0], exploit_pct: h[1] } : h),
    tree: st.tree ? { arena_mb: st.tree.arena_mb_compressed, vram_mb: st.tree.gpu_mb, ...st.tree } : st.tree,
  };
}

/** The address of a request about the preflop game named `game`. */
const ofGame = (path, game) => (game ? `${path}?game=${game}` : path);

/** A request whose reply stays the same: asked once, and again only after it failed. */
function once(ask) {
  let got = null;
  return () => (got ||= ask().catch(e => { got = null; throw e; }));
}

export const api = {
  /** Which kind of spot the server holds right now (asked once, on page load). */
  async detectSpot(level = 48) {
    // Another build may advertise the same level. Check the actual route too.
    const four = level >= 48 ? await req('GET', postflop('status', 4)).catch(() => null) : null;
    fourSupported = !!four?.state || !!four?.tree;
    fourGpuAvailable = !!four?.gpu_available;
    if (four?.tree) setSpotPlayers(4);
    else {
      const three = await req('GET', postflop('status', 3)).catch(() => null);
      setSpotPlayers(three?.tree ? 3 : 2);
    }
    return players;
  },
  estimateFour: cfg => req('POST', postflop('estimate', 4), cfg),
  async buildSpot(cfg) {
    const n = spotPlayerCount(cfg);
    const info = await req('POST', postflop('spot', n), cfg);
    setSpotPlayers(n);
    return info;
  },
  solve: ({ engine, algorithm, ...opts }) => req('POST', postflop('solve'), {
    ...opts,
    ...(players > 2 && engine ? { engine } : {}),
    ...(players > 2 && algorithm ? { algorithm } : {}),
  }),
  stop: () => req('POST', postflop('stop')),
  subgameSolve: opts => req('POST', '/api/subgame/solve', opts),
  subgameLook: (path, signal) => req('POST', '/api/subgame/look', { path }, { signal, priority: 'low' }),
  subgameStatus: () => req('GET', '/api/subgame/status'),
  subgameStop: () => req('POST', '/api/subgame/stop'),
  subgameUndo: () => req('POST', '/api/subgame/undo'),
  status: () => players === 3 ? req('GET', postflop('status')).then(mwStatus) : req('GET', postflop('status')),
  version: () => req('GET', '/api/version'),
  /** Name the two players of the loaded two-player spot (labels only, no rebuild). */
  setPositions: positions => req('POST', '/api/spot/positions', { positions }),
  // `light`: only the strategy is wanted. A three-player node can then leave
  // out its EVs, which take minutes at the flop of a big solve.
  node: (path, light = false) => (players === 4 ? fourNode(path)
    : req('POST', postflop('node'), mw() && light ? { path, strategy_only: true } : { path })),
  exploit: (path, exploiter) => req('POST', postflop('exploit'), { path, exploiter }),
  /** Why a bet (action `target`) gains over the check, hand by hand; `groups`
   *  labels the other player's hands, with three players every player's. */
  why: (path, target, groups) => req('POST', mw() ? '/api/mw/why' : '/api/why', { path, target, groups }),
  whyProgress: () => req('GET', mw() ? '/api/mw/why/progress' : '/api/why/progress'),
  /** Which of the other player's hands each part of some hands' splits comes
   *  from (two players); `groups` as they were sent to `why`. */
  whyAgainst: (path, target, hands, groups) => req('POST', '/api/why/against', { path, target, hands, groups }),
  /** Solve on from a decision with other sizes, one solve per menu ("33 75");
   *  `itself`: the page asks unasked, so only what takes a moment starts. */
  resize: (path, menus, itself = false) => req('POST', '/api/resize', { path, menus, by_itself: itself }),
  /** The same with the sizes the solve has, closer than it plays there. */
  resizeCloser: path => req('POST', '/api/resize', { path, closer: true }),
  /** How close the loaded solve plays a decision: a status with nothing solved. */
  resizeLoaded: path => req('POST', '/api/resize/loaded', { path }),
  resizeStatus: () => req('GET', '/api/resize'),
  resizeStop: () => req('POST', '/api/resize/stop'),
  /** A node of one of those solves, in the shape of `node`. */
  resizeNode: (id, row, path) => req('POST', '/api/resize/node', { id, row, path }),
  /** The kept solve (kept.js): what it is, null when none is. */
  kept: () => req('GET', '/api/kept'),
  /** Keep the open solve, or a save: `{ save, players }`. */
  keep: (save = {}) => req('POST', '/api/kept', save),
  keptDrop: () => req('POST', '/api/kept/drop'),
  /** A decision of the open solve in the kept one: `view` in the shape of `node`. */
  keptNode: path => req('POST', '/api/kept/node', { path }),
  // `game` is the preflop game a request means (its name in the replies, server level 68): the server
  // refuses it with 410 while another one is open. Without it a request means the open one.
  pfBuild: (cfg, game) => req('POST', ofGame('/api/preflop/spot', game), cfg),
  pfEstimate: cfg => req('POST', '/api/preflop/estimate', cfg),
  pfSolve: (opts, game) => req('POST', ofGame('/api/preflop/solve', game), opts || {}),
  pfStop: game => req('POST', ofGame('/api/preflop/stop', game)),
  pfCapabilities: () => req('GET', '/api/preflop/capabilities'),
  pfLeafNets: () => req('GET', '/api/preflop/leafnets'),
  pfStatus: () => req('GET', '/api/preflop/status'),
  pfSession: () => req('GET', '/api/preflop/session').then(readSeatGame),
  pfNode: (path, game) => req('POST', ofGame('/api/preflop/node', game), { path }).then(readSeatView),
  pfExport: (path, game) => req('POST', ofGame('/api/preflop/export', game), { path }),
  pfExport3: (path, game) => req('POST', ofGame('/api/preflop/export3', game), { path }),
  // what each action is worth to each hand class (My Hands). The Preflop Lab's chart asks on the
  // side (`giveWay`): the server drops it for any other request, and then answers null
  pfActionEvs: (path, giveWay = false, game) => req('POST', ofGame('/api/preflop/action-evs', game), { path, give_way: giveWay }),
  // My Hands: sessions of played hands and the worker that solves their flops
  handsList: () => req('GET', '/api/hands'),
  handsGet: (name, resultsOnly = false) => req('POST', '/api/hands/get', resultsOnly ? { name, results_only: true } : { name }),
  handsSave: (name, doc, fresh = false) => req('POST', '/api/hands/save', { name, doc, fresh }),
  // the user's tag or note on a hand: sent to the end even when the page is being closed
  handsNote: (name, id, change) => req('POST', '/api/hands/note', { name, id, ...change }, { keepalive: true }),
  handsDelete: name => req('POST', '/api/hands/delete', { name }),
  handsRun: (name, jobs, opts = {}) => req('POST', '/api/hands/run', { name, jobs, ...opts }),
  handsStatus: () => req('GET', '/api/hands/status'),
  handsStop: () => req('POST', '/api/hands/stop'),
  // Practice: hands dealt from the open solves, and the rounds played
  practiceRounds: () => req('GET', '/api/practice'),
  practiceKeep: round => req('POST', '/api/practice', { round }),
  /** The two-player flops of the Preflop Lab's game, and rounds with a new flop
   *  every hand: start one, end it, open a hand's flop in Browse (server level 80). */
  practiceLines: () => req('GET', '/api/practice/lines'),
  practiceFlops: spot => req('POST', '/api/practice/flops', { spot }),
  practiceFlopsEnd: round => req('POST', '/api/practice/flops/end', { round }),
  async practiceFlopsOpen(solve) {
    const out = await req('POST', '/api/practice/flops/open', { solve });
    setSpotPlayers(2);
    return out;
  },
  practiceDeal: body => req('POST', !body.round && mw() ? '/api/mw/practice/deal' : '/api/practice/deal', body),
  // a hand goes on in the kind of solve it was dealt from
  practiceAct: body => req('POST', body.cards.length === 3 ? '/api/mw/practice/act' : '/api/practice/act', body),
  practiceWhy: ({ hero, cards, ...body }) => req('POST', cards.length === 3 ? '/api/mw/practice/why' : '/api/practice/why', { ...body, cards: cards[hero] }),
  practicePreflop: body => req('POST', '/api/practice/preflop', body),
  share: () => req('GET', '/api/share'),
  shareSet: body => req('POST', '/api/share', body),
  shareSent: () => req('GET', '/api/share/sent'),
  pfTable: (seats, game) => req('POST', ofGame('/api/preflop/table', game), { seats }),
  pfGenerate: (seat, stats, name, adaptive_from = 0.25) => req('POST', '/api/preflop/generate', { seat, stats, name, adaptive_from }),
  pfContextualPreview: (version, cfg, seat, context) => req('POST', '/api/preflop/contextual-preview', { version, cfg, seat, context }),
  pfModelEvidence: body => req('POST', '/api/preflop/model-evidence', body),
  // several MB and always the same: one load for the Preflop Lab and Practice
  pfArchetypes: once(() => req('GET', '/api/preflop/archetypes')),
  rangeLab: () => req('GET', '/api/preflop/rangelab').then(readSeatLibrary),
  rangeLabNode: request => req('POST', '/api/preflop/rangelab/node', request).then(readSeatView),
  rangeLabExport: request => req('POST', '/api/preflop/rangelab/export', request),
  pfHero: (seat, game) => req('POST', ofGame('/api/preflop/hero', game), { seat }),
  // one decision of the preflop game locked (server level 41): `mode` as for `lock`, a hand by its name ("AKs")
  pfLock: (path, mode, game) => req('POST', ofGame('/api/preflop/lock', game), { path, mode }),
  pfUnlock: (path, game) => req('POST', ofGame('/api/preflop/unlock', game), { path }),
  pfClearLocks: game => req('POST', ofGame('/api/preflop/locks/clear', game)),
  /** Take the last change of the locks back ('undo'), or make it again ('redo'; server level 68). */
  pfStepLocks: (dir, game) => req('POST', ofGame(`/api/preflop/locks/${dir}`, game)),
  pfTrust: (trust, game) => req('POST', ofGame('/api/preflop/trust', game), { trust }),
  pfProfiles: () => req('GET', '/api/preflop/profiles'),
  pfProfileSave: (name, profile) => req('POST', '/api/preflop/profiles/save', { name, profile }),
  pfProfileGet: name => req('POST', '/api/preflop/profiles/get', { name }),
  pfScenarios: () => req('GET', '/api/preflop/scenarios').then(list => Array.isArray(list) ? list.map(readSeatScenario) : list),
  pfScenarioSave: (name, scenario) => req('POST', '/api/preflop/scenarios/save', { name, scenario }),
  pfScenarioDelete: name => req('POST', '/api/preflop/scenarios/delete', { name }),
  pfSaveGame: (name, game) => req('POST', ofGame('/api/preflop/save', game), { name }),
  pfLoadGame: (name, game) => req('POST', ofGame('/api/preflop/load', game), { name }).then(readSeatGame),
  /** The saved games, the newest first. An older server lists the names alone. */
  pfSavedGames: async () => (await req('GET', '/api/preflop/saves')).map(g => (typeof g === 'string' ? { name: g } : g)),
  pfDeleteGame: name => req('POST', '/api/preflop/saves/delete', { name }),
  // keep: false = lock this decision only; 'own' = also keep the locked
  // player's earlier decisions on the line as solved; 'all' = both players'
  // (all an older server knows)
  lock: (path, mode, label, keep = false) =>
    req('POST', postflop('lock'), { path, mode, label, ...keepLine(keep) }),
  fit: (path, freqs, label, keep = false) => req('POST', '/api/fit', { path, freqs, label, ...keepLine(keep) }),
  fitCancel: (path = null) => req('POST', '/api/fit/cancel', { path }),
  fits: () => req('GET', '/api/fits'),
  lockHistory: () => readLocks('locks/history', { undo: [], redo: [] }),
  lockUndo: () => req('POST', postflop('locks/undo')),
  lockRedo: () => req('POST', postflop('locks/redo')),
  profileLocks: (player, stats, aggressor, pot_type = null, name = null) =>
    req('POST', postflop('profile_locks'), { player, stats, aggressor, pot_type, name }),
  profileLocksClear: (player = null) =>
    req('DELETE', postflop('profile_locks') + (player != null ? `?player=${player}` : '')),
  trust: trust => req('POST', '/api/trust', { trust }),
  reportsRun: body => req('POST', '/api/reports/run', body),
  // run now, or wait in line while another report runs (server level 14)
  reportsQueue: body => req('POST', '/api/reports/queue', body),
  reportsQueueRemove: id => req('POST', '/api/reports/queue/remove', { id }),
  reportsEstimate: body => req('POST', '/api/reports/estimate', body),
  reportsCard: body => req('POST', '/api/reports/card', body),
  reportsStatus: () => req('GET', '/api/reports/status'),
  /** Stops the report of that name, and not one that has begun since. */
  reportsStop: name => req('POST', '/api/reports/stop', { name }),
  reportsList: () => req('GET', '/api/reports'),
  reportsGet: name => req('POST', '/api/reports/get', { name }),
  reportsLines: (name, line) => req('POST', '/api/reports/lines', { name, line }),
  reportsCombos: (name, ids) => req('POST', '/api/reports/combos', { name, ids }, { binary: true }),
  reportsDelete: name => req('POST', '/api/reports/delete', { name }),
  unlock: path => req('POST', postflop('unlock'), { path }),
  locks: () => readLocks('locks', []),
  locksList: () => readLocks('locks/list', { locks: [], profile: [0, 0] }),
  locksClear: () => req('POST', postflop('locks/clear')),
  /** One hand ("AsKs") on every runout from `path` on (server level 79). */
  handRunouts: (path, player, hand) => req('POST', '/api/hand_runouts', { path, player, hand }),
  runouts: path => req('POST', postflop('runouts'), { path }),
  parseRange: text => req('POST', '/api/range/parse', { text }),
  presets: () => req('GET', '/api/presets'),
  save: name => req('POST', postflop('save'), { name }),
  /** Load a saved solve; `n` is how many players it has (from `saves`). */
  async load(name, n = 2) {
    const out = await req('POST', postflop('load', n), { name });
    setSpotPlayers(n);
    return out;
  },
  deleteSave: (name, players) => req('POST', '/api/saves/delete', { name, players }),
  /** Current servers list every format. Older ones list HU and three-way separately. */
  async saves() {
    const files = await req('GET', '/api/saves');
    if (files.length && typeof files[0] !== 'string') return files;
    const three = await req('GET', '/api/mw/saves').catch(() => []);
    return [
      ...files.map(name => ({ name, players: 2 })),
      ...three.map(s => ({ name: s.name, players: 3 })),
    ];
  },
};

let toastTimer = null;
/** A short message at the bottom, there as long as it takes to read. */
export function toast(msg, isError = false) {
  const el = document.getElementById('toast');
  el.textContent = msg;
  el.className = isError ? 'show error' : 'show';
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.className = ''; }, Math.max(isError ? 5000 : 2500, 60 * String(msg).length));
}
