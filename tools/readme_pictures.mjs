#!/usr/bin/env node
// Takes the README's pictures of the app (docs/screenshots) again: solves the
// spot of each one, opens the page in Chrome and photographs it.
//
//   node tools/readme_pictures.mjs               all of them
//   node tools/readme_pictures.mjs browse why    only these
//
//   --server PATH   the server program. Without it: target/release/gto-server,
//                   which is built first when it is not there
//   --chrome PATH   Google Chrome, when it is not in the usual place
//
// Needs Node 22, Chrome and the internet, where the page has its fonts from. The
// server runs in a new folder with an empty saves/, so it touches nobody's solves,
// and shares nothing. The four pictures of My Hands are not here: they need a hand
// history to show.
import { execFileSync, spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { request } from 'node:http';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { weightsToText } from '../web/js/cards.js';
import { needsRestart } from '../web/js/version.js';

const REPO = resolve(import.meta.dirname, '..');
// README shows a picture about 900 wide: twice the pixels are sharp on any screen.
// In a window under 1565 the WHY view has words cut off, or a "?" alone on a line.
const WIDTH = 1568, SCALE = 1.15;

const { values: options, positionals: names } = parseArgs({
  options: { server: { type: 'string' }, chrome: { type: 'string' } }, allowPositionals: true,
});
const sleep = ms => new Promise(done => setTimeout(done, ms));

// ---------------------------------------------------------------- the server

const home = mkdtempSync(join(tmpdir(), 'gtopen-pictures-'));
const children = [];
process.on('exit', () => {
  for (const child of children) child.kill('SIGKILL');
  rmSync(home, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
});
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => process.exit(1));

/** The first free port from `port` on. */
const freePort = port => new Promise((found, failed) => {
  const probe = createServer().once('error', () => freePort(port + 1).then(found, failed));
  probe.listen(port, '127.0.0.1', () => probe.close(() => found(port)));
});

/** Starts a program that has to run until the last picture is taken. */
function run(program, args, settings) {
  const child = spawn(program, args, { cwd: home, stdio: ['ignore', 'ignore', 'inherit'], ...settings });
  const ended = why => { console.error(`${program} ended: ${why}`); process.exit(1); };
  child.on('error', ended).on('exit', (code, signal) => ended(signal ?? `code ${code}`));
  children.push(child);
}

/** A link to one of the repository's files or folders (a copy where the system allows no link). */
function lend(name) {
  try { symlinkSync(join(REPO, name), join(home, name)); } catch { cpSync(join(REPO, name), join(home, name), { recursive: true }); }
}

/** The server program: the one named, or this checkout's own. When there is none yet it is built, on a Mac for its GPU as in start.sh. */
function serverProgram() {
  if (options.server) return resolve(options.server);
  const program = resolve(REPO, process.env.CARGO_TARGET_DIR || 'target', 'release', process.platform === 'win32' ? 'gto-server.exe' : 'gto-server');
  const gpu = process.platform === 'darwin' && process.arch === 'arm64' ? ['--features', 'metal'] : [];
  if (!existsSync(program)) execFileSync('cargo', ['build', '--release', '-p', 'server', ...gpu], { cwd: REPO, stdio: 'inherit' });
  return program;
}

let site;
async function startServer() {
  const program = serverProgram();
  for (const name of ['saves', 'cache']) mkdirSync(join(home, name));
  // what users put into cache/ themselves (the ready-made charts) stays out of the pictures
  for (const name of ['web', 'docs', 'CHANGELOG.md', ...readdirSync(join(REPO, 'cache')).filter(f => f !== 'rangelab').map(f => `cache/${f}`)]) lend(name);
  const port = await freePort(3958);
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GTOPEN_')));
  // nobody listens on port 9: no solve can leave this computer
  run(program, [], { env: { ...env, PORT: String(port), GTOPEN_SHARE_RELAY: 'http://127.0.0.1:9' } });
  site = `http://127.0.0.1:${port}`;
  let info;
  while (!info) { await sleep(200); info = await api('/api/version').catch(() => null); }
  if (needsRestart(info)) throw new Error('the server program is older than the page: build it again');
  console.log(`GTOpen ${info.version}`);
}

/** One call of the server. It waits as long as the answer takes: fetch() would give up after five minutes. */
const api = (path, body) => new Promise((done, failed) => {
  request(site + path, { method: body ? 'POST' : 'GET', headers: { 'Content-Type': 'application/json' } }, reply => {
    let text = '';
    reply.setEncoding('utf8').on('data', part => { text += part; });
    reply.on('end', () => (reply.statusCode === 200 ? done(JSON.parse(text)) : failed(new Error(`${path}: ${reply.statusCode} ${text}`))));
  }).on('error', failed).end(body && JSON.stringify(body));
});
/** Waits for the end of the solve or the report that `path` tells about. */
async function finished(path) {
  for (;;) {
    const status = await api(path);
    if (status.error) throw new Error(`${path}: ${status.error}`);
    if (status.state !== 'running' && !status.running) return;
    await sleep(500);
  }
}

// ------------------------------------------------------------------ the page

const errors = [];         // what went wrong in the page: a picture of that is worth nothing
const waiting = new Map(); // the requests the page has no answer to yet, by their id
let send;                  // one call of Chrome's debugging port
async function startChrome() {
  const program = options.chrome || [
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    'C:/Program Files/Google/Chrome/Application/chrome.exe',
    '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser',
  ].find(existsSync);
  if (!program) throw new Error('no Google Chrome found: name it with --chrome');
  const port = await freePort(4410);
  run(program, ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${join(home, 'chrome')}`,
    // a real scale: with an emulated one some of the thin lines between the cells of a grid are lost
    `--force-device-scale-factor=${SCALE}`, '--no-first-run', '--hide-scrollbars', 'about:blank'], { stdio: 'ignore' });
  let tab;
  while (!tab) {
    await sleep(200);
    const tabs = await fetch(`http://127.0.0.1:${port}/json`).then(r => r.json()).catch(() => []);
    tab = tabs.find(t => t.type === 'page');
  }
  const socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise(open => { socket.onopen = open; });
  const asked = new Map();
  let id = 0;
  send = (method, params = {}) => new Promise((done, failed) => {
    asked.set(++id, { done, failed });
    socket.send(JSON.stringify({ id, method, params }));
  });
  socket.onmessage = ({ data }) => {
    const { id, result, error, method, params } = JSON.parse(data);
    if (method === 'Runtime.exceptionThrown') errors.push(params.exceptionDetails.exception?.description || params.exceptionDetails.text);
    if (method === 'Page.javascriptDialogOpening') { console.error(`the page asks, and nobody answers: ${params.message}`); process.exit(1); }
    if (method === 'Page.frameNavigated') waiting.clear(); // Chrome does not tell the end of what the page before had asked for
    if (method === 'Network.requestWillBeSent') waiting.set(params.requestId, params.request.url);
    if (method === 'Network.loadingFinished' || method === 'Network.loadingFailed') waiting.delete(params.requestId);
    if (!asked.has(id)) return;
    if (error) asked.get(id).failed(new Error(error.message)); else asked.get(id).done(result);
    asked.delete(id);
  };
  for (const part of ['Runtime', 'Page', 'Network']) await send(`${part}.enable`);
}

/** In the page: the first element on screen that `selector` finds and that has `text` in it. */
const seek = (selector, text = '') => [...document.querySelectorAll(selector)].find(e => e.offsetParent && e.textContent.includes(text));
/** Runs a function in the page; it may use seek(). */
async function page(what, ...args) {
  const { result, exceptionDetails: wrong } = await send('Runtime.evaluate',
    { expression: `{ const seek = ${seek}; (${what})(...${JSON.stringify(args)}) }`, awaitPromise: true, returnByValue: true });
  if (wrong) throw new Error(wrong.exception?.description || wrong.text);
  return result.value;
}
/** Waits until a function is true in the page (ten minutes at most). */
async function until(what, ...args) {
  for (let k = 0; k < 6000; k++) {
    if (await page(what, ...args).catch(() => false)) return;
    await sleep(100);
  }
  throw new Error(`the page did not get there: ${what} ${args.join(' ')}`);
}
/** Waits until the page has every answer it asked for and has looked the same for a second. */
async function still() {
  for (let calm = 0, k = 0; calm < 10; k++) {
    if (k === 6000) throw new Error(`the page never stands still. Open requests: ${[...waiting.values()].join(' ') || 'none'}`);
    await sleep(100);
    // what it says, not whether it was written: the page writes the same status again every second
    const same = await page(() => { const before = window.looked; window.looked = document.documentElement.outerHTML; return window.looked === before; });
    calm = same && !waiting.size ? calm + 1 : 0;
  }
}

const setHeight = height => send('Emulation.setDeviceMetricsOverride', { width: WIDTH, height, deviceScaleFactor: 0, mobile: false });

/** Opens the page in a browser that remembers nothing but `stored` (and the turn report in the library). */
async function open(path, stored = {}) {
  await setHeight(900);
  await send('Page.navigate', { url: `${site}/api/version` });
  await until(() => location.pathname === '/api/version' && document.readyState === 'complete');
  await page(entries => {
    localStorage.clear();
    sessionStorage.clear();
    for (const [name, value] of entries) localStorage.setItem(name, JSON.stringify(value));
  }, Object.entries(stored));
  await send('Page.navigate', { url: site + path });
  await until(() => window.browser && document.readyState === 'complete');
  if (!await page(async () => (await document.fonts.load('12px "IBM Plex Sans"')).length)) throw new Error('the page got no fonts: they come from the internet');
}
/** Clicks what seek() finds. */
async function click(...what) {
  await still();
  await until((...what) => !!seek(...what), ...what);
  await page((...what) => seek(...what).click(), ...what);
}
const mouse = (type, x, y) => send('Input.dispatchMouseEvent', { type, x, y, ...type !== 'mouseMoved' && { button: 'left', clickCount: 1 } });
const tipShown = () => !!document.querySelector('#tip.show, #hand-pop:not(.hidden)');
/** Puts the mouse on what seek() finds, `down` of its height from the top, and waits for its tip. The window
 *  gets as high as the page, and `below` more: room for the tip of a last row. Returns where the mouse is. */
async function pointAt(selector, text = '', { down = 0.5, below = 0 } = {}) {
  let at;
  for (let k = 0; k < 2; k++) { // twice: what the mouse opens can make the page longer
    await still();
    await setHeight(below + await page(() => Math.max(900, Math.ceil(document.querySelector('.view.active').getBoundingClientRect().bottom + scrollY))));
    await still();
    await until((...what) => !!seek(...what), selector, text);
    const { x, y, width, height } = await page((...what) => seek(...what).getBoundingClientRect().toJSON(), selector, text);
    at = [x + width / 2, y + height * down];
    await mouse('mouseMoved', 0, 0);
    await mouse('mouseMoved', ...at);
    await until(tipShown);
  }
  return at;
}

/** Takes the picture, unless something is wrong on the page. */
async function photograph(name) {
  await until(() => !document.querySelector('#toast.show'));
  await still();
  errors.push(...await page(() => [...document.querySelectorAll('#error-bar:not(.hidden)')].map(bar => bar.innerText)));
  if (!await page(tipShown)) errors.push('the tip is gone');
  if (errors.length) throw new Error(`${name}: ${errors.join('\n')}`);
  const picture = Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64');
  writeFileSync(join(REPO, 'docs/screenshots', `${name}.png`), picture);
  console.log(`${name}.png  ${picture.readUInt32BE(16)} x ${picture.readUInt32BE(20)}  ${Math.round(picture.length / 1000)} kB`);
}

// ----------------------------------------------------------------- the spots

const once = make => { let made; return () => (made ||= make()); };

/** The game of the preflop picture after three folds, solved as far as the page's own SOLVE goes: that takes
 *  seconds, and the spots after the flop get their ranges from it. */
const lastThree = once(async () => {
  await api('/api/preflop/spot', {
    positions: ['BTN', 'SB', 'BB'], stack: 100, posts: [0, 0.5, 1], limp: false,
    open_raises: [2.5], raise_mults: [3], raise_mults_oop: [4], fourbet_mults: [2.3], fourbet_mults_oop: [2.7],
    limper_extra: 1, caller_extra: 1, max_raises: 4, allin_threshold: 0.300000001, rake_pct: 5, rake_cap: 3,
    realization: 'leafnet', leaf_net: 'v4', leaf_net_3p: 'v1', card_removal: true,
  });
  await api('/api/preflop/solve', { iterations: 3000, target_gap: 0.005 });
  await finished('/api/preflop/status');
});
/** What the Preflop Lab sends to SETUP at the end of a line, as the page keeps it. `steps`: who put money in, and how. */
async function sent(path, ...steps) {
  await lastThree();
  const lab = await api('/api/preflop/export', { path });
  return { ...lab, name: `${lab.oop_pos} vs ${lab.ip_pos}`, segments: steps.map(([pos, label]) => ({ pos, label })) };
}
/** A range in the words the page's own range editor uses (it holds 32-bit numbers). */
const words = async text => weightsToText(Array.from(Float32Array.from((await api('/api/range/parse', { text })).weights)));

/** Bet sizes of the three streets, each with the raise size that goes with it. */
const menu = (...streets) => streets.map(([bet, raise]) => ({ bet, raise, donk: '' }));
/** The spot on `board` that `lab` leads to, with the bet sizes of the player out of position and of the one in position. */
async function twoPlayers(lab, board, oop, ip) {
  return { board, range_oop: await words(lab.range_oop), range_ip: await words(lab.range_ip), positions: [lab.oop_pos, lab.ip_pos],
    starting_pot: lab.pot_bb, effective_stack: lab.eff_stack_bb, rake_pct: lab.rake_pct, rake_cap: lab.rake_cap, oop, ip };
}

/** The button opens, the big blind calls. */
const single = once(async () => {
  const lab = await sent([1, 0, 1], ['BTN', 'Raise 2.5 bb'], ['BB', 'Call 1.5 bb']);
  return { lab, spot: await twoPlayers(lab, 'QsTh6h', menu(['33', '60'], ['75', '60'], ['75', '60']), menu(['33 75', '60'], ['75', '60'], ['75', '60'])) };
});
/** The small blind re-raises the button's open, the button calls. A small tree: the report solves it on 47 flops. */
const threeBet = once(async () => {
  const lab = await sent([1, 2, 0, 1], ['BTN', 'Raise 2.5 bb'], ['SB', '3-bet 10 bb'], ['BTN', 'Call 7.5 bb']);
  return { lab, spot: await twoPlayers(lab, 'QsTh6h', menu(['33 75', 'a'], ['75', ''], ['75', '']), menu(['75', 'a'], ['75', ''], ['75', ''])) };
});
/** The button opens and both blinds call; on the turn nobody has bet yet. */
const threeWay = { spot: {
  board: 'Ks7h2d9h', seats: ['SB', 'BB', 'BTN'], starting_pot: 7.5, stacks: [97.5, 97.5, 97.5], rake_pct: 5, rake_cap: 3, max_raises: 1,
  ranges: [
    'TT-22,AQs-A8s,A5s-A4s,KQs-KTs,QJs-QTs,JTs,T9s,98s,87s,76s,65s,AQo-AJo,KQo',
    '99-22,ATs-A2s,KTs-K2s,QTs-Q2s,J9s-J5s,T8s-T6s,97s-95s,86s-84s,75s-74s,64s-63s,54s-53s,43s,AJo-A5o,KJo-K8o,QJo-Q9o,JTo-J9o,T9o-T8o,98o,87o',
    '22+,A2s+,K2s+,Q3s+,J5s+,T6s+,96s+,85s+,75s+,64s+,54s,A3o+,K8o+,Q9o+,J9o+,T8o+',
  ],
  sizes: [{ bet: '33', raise: 'a' }, { bet: '50', raise: '60' }, { bet: '75', raise: '60' }],
} };

const solve = kind => api(`${kind}/solve`, { max_iterations: 1000, target_exploit_pct: 0.3 });
let held = null; // the spot the server holds, solved
/** Opens the page at `path` with a spot after the flop, solved. The page is there while it solves, so it knows the speed too. */
async function openSolved({ lab, spot }, path, stored = {}) {
  const kind = spot.ranges ? '/api/mw' : '/api';
  if (held !== spot) {
    await api(`${kind}/spot`, spot);
    await solve(kind);
  }
  held = spot;
  await open(path, { ...lab && { 'gtopen-pfl-spots': [lab] }, ...stored });
  await finished(`${kind}/status`);
}
/** The report on 47 flops of the re-raised pot. */
const report = once(async () => {
  const { spot } = await threeBet();
  await api('/api/reports/run', { name: 'SB 3-bets BTN 100bb', spot, flops: 47, target: 0.35, why: true });
  await finished('/api/reports/status');
});
const tab = name => click('#tabs .tab', name);

// -------------------------------------------------------------- the pictures

// In this order: the game of the first one makes room for the small one of the others,
// and the lock goes on the spot that the pictures before it show.
const PICTURES = {
  async preflop() { // all on the page: choose a scenario, SOLVE, SAVE
    const game = '6-max 100bb cash';
    await api('/api/preflop/scenarios/save', { name: `${game} · 5% rake`, scenario: {
      players: 6, stack: 100, smallBlind: 0.5, bigBlind: 1, limp: false, opens: '2.5', mult: '3', multOop: '4', laterMult: '2.3', laterOop: '2.7',
      limperExtra: '1', callerMoney: true, maxRaises: 4, jamPct: 30, allin: false, ante: 0, rakePct: 5, rakeCap: 3,
    } });
    await open('/');
    await still();
    await page(game => {
      window.prompt = () => game; // the name that SAVE asks for
      const list = document.querySelector('#pfl-preset');
      list.value = [...list.options].find(o => o.textContent.startsWith(game)).value;
      list.dispatchEvent(new Event('change'));
    }, game);
    await click('#pfl-solve');
    await until(async () => (await (await fetch('/api/preflop/status')).json()).state === 'running');
    await finished('/api/preflop/status');
    await until(() => seek('#pfl-status', 'done'));
    await click('#pfl-savegame');
    for (const action of ['Fold', 'Fold', 'Fold', 'Raise', 'Fold']) await click('#pfl-ribbon .current .hist-chip', action);
    await pointAt('#pfl-grid .cell', 'A5o');
  },
  async 'setup-solve'() {
    await openSolved(await single(), '/');
    await tab('1');
    await pointAt('#sizes-body td', 'IP raise', { below: 70 });
  },
  async browse() {
    await openSolved(await single(), '/#line=a0');
    await pointAt('#browse-matrix .cell', '75s');
  },
  async compare() {
    await openSolved(await single(), '/#line=a0');
    await click('.htab', 'COMPARE');
    await pointAt('.cmp-row', 'Equity 0-25', { below: 90 });
  },
  async why() {
    await openSolved(await single(), '/#line=a0');
    await click('#seg-mode button', 'WHY');
    await pointAt('#browse-matrix .cell', '54s');
  },
  async 'turn-report'() {
    await openSolved(await single(), '/#line=a0,a1,a1'); // the button's small bet is called
    await click('#view-browse button', 'TURN REPORT');
    await until(() => seek('#sr-ribbon .current', 'BTN')); // the big blind can only check the turn
    await pointAt('.sr-col[data-card=Ah]');
  },
  async locking() {
    const spot = await single();
    await openSolved(spot, '/#line=a0', { 'gtopen.lockOpen': 1 });
    await click('.lk-act:nth-child(2) .lk-always'); // the small bet, with every hand
    await click('.lk-go', 'LOCK WHOLE RANGE');
    await still();
    await solve('/api');
    await openSolved(spot, '/#line=a0,a1', { 'gtopen.lockOpen': 1 });
    held = null;
    const at = await pointAt('#browse-matrix .cell', 'J9s');
    await mouse('mousePressed', ...at);
    await mouse('mouseReleased', ...at);
    await pointAt('#browse-matrix .cell', 'J9s');
  },
  async 'three-way'() {
    await openSolved(threeWay, '/');
    await tab('1');
    await click('.rtab', 'BTN');
    await pointAt('#seg-players button', '3');
  },
  async 'three-way-browse'() {
    await openSolved(threeWay, '/#line=a0,a0');
    await pointAt('#browse-matrix .cell', 'Q4s');
  },
  async reports() {
    await report();
    await openSolved(await threeBet(), '/');
    await tab('3');
    await click('#rep-library .report-item', 'SB 3-bets');
    await pointAt('#rep-canvas', '', { down: 0.8 }); // the tip opens above the mouse: over the bars, not over the numbers
  },
  async 'reports-why'() {
    await report();
    await openSolved(await threeBet(), '/');
    await tab('3');
    await click('#rep-library .report-item', 'SB 3-bets');
    await click('#rep-display button', 'Why');
    await pointAt('.rep-why-bar div');
  },
};

// ------------------------------------------------------------------- the run

const unknown = names.filter(name => !PICTURES[name]);
if (unknown.length) throw new Error(`no picture called ${unknown.join(', ')}. There are: ${Object.keys(PICTURES).join(', ')}`);
const from = Date.now();
await startServer();
await startChrome();
for (const name of Object.keys(PICTURES).filter(name => !names.length || names.includes(name))) {
  await PICTURES[name]();
  await photograph(name);
}
console.log(`done in ${Math.round((Date.now() - from) / 1000)} s`);
process.exit();
