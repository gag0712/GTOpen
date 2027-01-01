// A browser that is set to keep no site data: asking for localStorage throws
// (Chrome) or gives nothing (Firefox). index.html puts a stand-in there before
// any other script asks, or the page would stop halfway.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const html = readFileSync(new URL('../web/index.html', import.meta.url), 'utf8');
const early = /<script>\s*(try \{ localStorage\.getItem\(''\);[\s\S]*?)<\/script>/.exec(html);
assert.ok(early, 'index.html looks whether localStorage works');
assert.ok(early.index < html.indexOf('js/app.js'), 'before the page starts');

const start = descriptor => {
  const window = {};
  Object.defineProperty(window, 'localStorage', { configurable: true, ...descriptor });
  // (inline scripts see the window's properties as names of their own)
  vm.runInNewContext(`with (window) { ${early[1]} }`, { window });
  return window.localStorage;
};
for (const [what, refused] of [
  ['Chrome', { get() { throw new Error('Access is denied for this document.'); } }],
  ['Firefox', { get: () => null }],
]) {
  const store = start(refused);
  assert.equal(store.getItem('gtopen-last-spot'), null, what);
  store.setItem('gtopen-last-spot', 7);
  assert.equal(store.getItem('gtopen-last-spot'), '7', `${what}: text, as the real one`);
  store.removeItem('gtopen-last-spot');
  assert.equal(store.getItem('gtopen-last-spot'), null, what);
}
// one that works stays what it is
const works = { getItem: () => null };
assert.equal(start({ value: works }), works);

// One that is full refuses to write, and only that. A tree is built all the same, so SOLVE goes on with it, and a
// spot of the Preflop Lab still goes to SETUP (its own build: tools/test_preflop_form.mjs).
const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const part = (from, to) => { const at = app.indexOf(from), end = app.indexOf(to, at) + to.length; assert.ok(at > 0 && end > at, from); return app.slice(at, end); };
const sent = [], nothing = () => {};
const page = {
  localStorage: { getItem: () => null, setItem() { throw new Error('The quota has been exceeded.'); } },
  $: () => ({ classList: { contains: () => false } }), state: {}, browser: { reset() {}, setPositions() {} }, editor: { settle() {} }, firstSlot: () => 0, spotPlayerCount: () => 2, pflSpots: () => [],
  api: { buildSpot: async () => ({}) }, currentSpotRequest: () => ({ range_oop: 'AA', range_ip: 'KK' }), labCheckedFor: null, positionsReady: null,
  applyExportedSpot: ex => { sent.push(ex.name); }, applyExportedThreeWay: ex => { sent.push(ex.name); },
};
for (const name of ['refreshSession', 'clearError', 'toast', 'pollStatus', 'isThreeWay', 'spotFingerprint', 'positionNames', 'updateIps', 'reportError', 'refreshPresetDropdown']) page[name] = nothing;
const { buildTree, onExport, onExport3 } = new Function('page', `with (page) { ${part('async function buildTree', '\n}\n')}
  return { buildTree, ${part('  onExport3: async', '\n  },\n')} ${part('  onExport: async', '\n  },\n')} }; }`)(page);
assert.equal(await buildTree(), true);
await onExport({ oop_pos: 'BB', ip_pos: 'BTN', pot_bb: 5.5 }, 'BTN raises, BB calls');
await onExport3({ positions: ['SB', 'BB', 'BTN'], pot_bb: 7.5 }, 'BTN raises, both call');
assert.equal(sent.length, 2);

console.log('a browser that keeps nothing: ok');
