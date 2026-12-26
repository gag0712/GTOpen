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

console.log('a browser that keeps nothing: ok');
