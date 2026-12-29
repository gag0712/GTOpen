// node tools/test_start_tab.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { startTab, TABS, DEFAULT_TAB } from '../web/js/start_tab.js';

assert.equal(DEFAULT_TAB, 'preflop');

// a fresh open lands on the Preflop Lab, whatever was open before and
// whether or not a solve is held
for (const saved of [undefined, null, ...TABS]) {
  for (const hasTree of [false, true]) {
    assert.equal(startTab({ navType: 'navigate', saved, hasTree }), 'preflop');
    assert.equal(startTab({ navType: 'back_forward', saved, hasTree }), 'preflop');
    assert.equal(startTab({ navType: undefined, saved, hasTree }), 'preflop');
  }
}

// a refresh keeps the tab
assert.equal(startTab({ navType: 'reload', saved: 'setup', hasTree: false }), 'setup');
assert.equal(startTab({ navType: 'reload', saved: 'reports', hasTree: false }), 'reports');
assert.equal(startTab({ navType: 'reload', saved: 'browse', hasTree: true }), 'browse');
assert.equal(startTab({ navType: 'reload', saved: 'preflop', hasTree: true }), 'preflop');
// ...but not an empty Browse, and not a tab that does not exist
assert.equal(startTab({ navType: 'reload', saved: 'browse', hasTree: false }), 'preflop');
assert.equal(startTab({ navType: 'reload', saved: 'solve', hasTree: true }), 'preflop');
assert.equal(startTab({ navType: 'reload', saved: null, hasTree: true }), 'preflop');

// a link to a Browse node opens Browse when there is a tree to browse
assert.equal(startTab({ navType: 'navigate', deepLink: true, hasTree: true }), 'browse');
assert.equal(startTab({ navType: 'reload', saved: 'setup', deepLink: true, hasTree: true }), 'browse');
assert.equal(startTab({ navType: 'navigate', deepLink: true, hasTree: false }), 'preflop');
assert.equal(startTab({ navType: 'reload', saved: 'setup', deepLink: true, hasTree: false }), 'setup');

assert.equal(startTab(), 'preflop');
// Browse picked before the server's first answer: nothing is said about a solve until it is known
const app = readFileSync(new URL('../web/js/app.js', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const part = (from, to) => { const at = app.indexOf(from), end = app.indexOf(to, at) + to.length; assert.ok(at > 0 && end > at, from); return app.slice(at, end); };
for (const tree of [null, { nodes: 9 }]) {
  const said = [];
  const page = {
    $: () => ({ classList: { toggle() {}, contains: () => true }, querySelector: () => null }),
    document: { querySelector: () => ({ dataset: {} }), querySelectorAll: () => [] }, tabs: [], STRIP_TABS: new Set(),
    sessionStorage: { setItem() {} }, TAB_STORE: '', location: { hash: '' }, performance: {}, renderStrip() {},
    startTab, DEFAULT_TAB, tabBeforeRefresh: null, tabShown: false, firstPoll: true, state: { built: false }, st: { tree },
    browser: { refresh: () => said.push('the solve'), renderEmptyState: () => said.push('no solve open') },
  };
  const { showTab, first } = new Function('page', `with (page) { ${part('function showTab', '\n}\n')} return { showTab, first() { ${part('  if (firstPoll) {', '\n  }\n')} } }; }`)(page);
  showTab('browse');
  assert.deepEqual(said, []);
  page.state.built = !!tree; // the answer is there
  first();
  assert.deepEqual(said, [tree ? 'the solve' : 'no solve open']);
}

console.log('start tab: ok');
