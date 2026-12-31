// Which tips a tap opens (web/js/tooltip.js): a finger cannot point, so all of
// them but those of the things a tap does something else with.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { El } from './mini_dom.mjs';
import { tapOpens } from '../web/js/tooltip.js';

const at = html => { const box = new El('div'); box.innerHTML = html; return box; };
const opens = (html, on) => { const box = at(html), n = box.querySelector(on); return tapOpens(n, n.closest('[data-tip]')); };

// the numbers and words the keyboard stops at for their tip, on the page itself
const page = at(readFileSync(new URL('../web/index.html', import.meta.url), 'utf8').replace(/[\s\S]*<body[^>]*>|<\/body>[\s\S]*/g, ''));
const CONTROL = 'a, button, input, select, textarea, label, summary';
const texts = page.querySelectorAll('[data-tip]').filter(e => !e.closest(CONTROL) && e.id !== 'rep-canvas');
assert.ok(texts.filter(e => e.getAttribute('tabindex') === '0').length >= 10, 'the page still has such texts');
for (const e of texts) assert.equal(tapOpens(e, e), true, `a tap opens no tip on ${e.id || e.className}: ${e.dataset.tip}`);
// and what stands in one of them has the same tip
assert.equal(tapOpens(page.querySelector('#exploit-now'), page.querySelector('#exploit-now').closest('[data-tip]')), true);
const caption = page.querySelector('.bignum[data-tip]').querySelector('label');
Object.assign(caption, { localName: 'label', control: null }); // as in a browser
assert.equal(tapOpens(caption, caption.closest('[data-tip]')), true, 'the word over the number too');

// no tip where a tap does something: a control, a row that opens, a painted grid, the bars of a report
for (const e of page.querySelectorAll('button[data-tip], input[data-tip], select[data-tip], textarea[data-tip]')) {
  if (!e.matches('.info-dot') && !e.matches('[data-tip-click]')) assert.equal(tapOpens(e, e), false, e.id || e.className);
}
assert.equal(opens('<table><tr class="mh-row" tabindex="0"><td data-tip="when">12:30</td></tr></table>', 'td'), false);
assert.equal(opens('<div data-tip="the line"><button>Bet 33</button></div>', 'button'), false);
assert.equal(opens('<div class="matrix editor"><div class="cell" data-tip="AKs"></div></div>', '.cell'), false);
assert.equal(opens('<canvas id="rep-canvas" tabindex="0" data-tip="Ks7h2d"></canvas>', 'canvas'), false);
// ... and none on a box of the line over the grid, which goes to its decision; the ones from before the flop go nowhere
const line = '<div id="history-bar" tabindex="0" data-tip="Each box is one decision"><div class="hist-seg hist-preflop" data-tip="before the flop"><i></i></div>' +
  '<div class="hist-seg"><div class="hist-head"><span>BB</span></div></div><div class="hist-seg" data-tip="Click to view this point"><div class="hist-cards"></div></div></div>';
for (const [on, tip] of [['span', false], ['.hist-cards', false], ['i', true], ['#history-bar', true]]) assert.equal(opens(line, on), tip, on);
// but on a ?, and on a hand that a tap also picks
assert.equal(opens('<button class="info-dot" data-tip="why">?</button>', 'button'), true);
assert.equal(opens('<div class="cell" role="button" tabindex="0" data-tip="AKs" data-tip-tap></div>', '.cell'), true);
assert.equal(tapOpens(page, null), false);

console.log('tap tips: ok');
