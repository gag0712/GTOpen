// The parts of app.js for somebody who works with the keyboard, on the page's own markup.
// node tools/test_keyboard.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import './mini_dom.mjs';

const web = path => readFileSync(new URL(`../web/${path}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/[\s\S]*<body[^>]*>|<\/body>[\s\S]*/g, '');
const app = web('js/app.js'), $ = id => document.getElementById(id);
/** A piece of app.js, from its first words to its last. */
const piece = (from, to) => { const at = app.indexOf(from), end = app.indexOf(to, at) + to.length; assert.ok(at > 0 && end > at + to.length, from); return app.slice(at, end); };

// the "display" menus of Browse and the Preflop Lab close on Escape, and Browse keeps the hand that is picked
let browse = 0;
document.addEventListener('keydown', () => { browse++; });
new Function('$', 'browser', 'colorSet', 'setColors', piece('const displayMenus = ', '\nsyncDisplayMenus();\n'))($, {}, () => '1', () => {});
for (const [button, menu] of [['view-menu-btn', 'view-menu'], ['pfl-display-btn', 'pfl-display']]) {
  const shut = () => $(menu).classList.contains('hidden');
  await $(button).click();
  assert.equal(shut(), false);
  const item = $(menu).querySelector('[data-colors="1"]');
  item.focus();
  item.fire('keydown', { key: 'Escape' });
  assert.deepEqual([shut(), document.activeElement.id, browse], [true, button, 0], button);
}
$('view-menu-btn').fire('keydown', { key: 'Escape' });
assert.equal(browse, 1, 'with the menu closed the key is for the page again');

console.log('keyboard: ok');
