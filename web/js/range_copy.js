// "copy range" above the hand grids of Browse and the Preflop Lab: the hands
// that get to a decision, those that take one of its actions, or how each hand
// plays there, as text for Setup's range box and other programs ("AKs:0.35,QdJd").
// node tools/test_range_copy.mjs

import { cellInfo, cellCombos, comboIndex, weightsToText } from './cards.js';
import { toast } from './api.js';

/** `entries`: [combo index, how much of it] pairs. The text, and how many
 *  combos it comes to. */
export function rangeText(entries) {
  const weights = new Float32Array(1326);
  let combos = 0;
  for (const [k, w] of entries) {
    if (!(w >= 0.0005)) continue; // the text would say 0
    weights[k] = Math.min(w, 1);
    combos += weights[k];
  }
  return { text: weightsToText(Array.from(weights)), combos };
}

/** `entries` of a chart of hand classes; `at(i, j)` is how much of the class in
 *  that row and column there is. */
export function classEntries(at) {
  const out = [];
  for (let i = 0; i < 13; i++) {
    for (let j = 0; j < 13; j++) {
      for (const [a, b] of cellCombos(cellInfo(i, j))) out.push([comboIndex(a, b), at(i, j)]);
    }
  }
  return out;
}

/** Put text on the clipboard. Browsers have the new way only on https and on
 *  this computer; a phone that opens GTOpen over the network has the old one. */
async function toClipboard(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch { /* not there, or not allowed */ }
  const box = document.createElement('textarea');
  box.value = text;
  box.readOnly = true; // no keyboard on a phone
  box.style.cssText = 'position:fixed;top:0;opacity:0';
  document.body.append(box);
  box.select();
  let done = false;
  try { done = document.execCommand('copy'); } catch { /* not allowed either */ }
  box.remove();
  return done;
}

/** What the menus copy, the same in both: a 'range' is how much of each hand
 *  gets here and takes the action, the 'strategy' how often a hand that is here
 *  takes it. 55 that gets here 43% of the time and then calls 70% is 0.3 in the
 *  one and 0.7 in the other. */
const WHAT = {
  range: 'What is left of each hand after the action: how often it gets here, times how often it does this. For the next street, or for Setup.',
  strategy: 'How often each hand does this once it is here, as the chart shows it.',
};
let what = 'range';

/** The button in `wrap` and its menu. `ranges()` is read when the menu opens:
 *  [{ name, entries, strategy }], the first for every hand that gets here, the
 *  others for the actions. Only those have a `strategy`: how often each hand
 *  that is here takes the action. With none the menu stays shut. Returns what to
 *  call when the grid is drawn: an open menu then follows it (a step back with
 *  Backspace, a solve that goes on), so it never copies another decision. */
export function initRangeCopy(wrap, ranges) {
  const [button, menu] = wrap.children;
  const open = on => {
    menu.classList.toggle('hidden', !on);
    // in a narrow window there is room on one side of the button only
    menu.classList.remove('flip');
    const { left, right } = menu.getBoundingClientRect();
    menu.classList.toggle('flip', left < 0 || right > document.documentElement.clientWidth);
    button.classList.toggle('open', on);
    button.setAttribute('aria-expanded', on);
  };
  const copy = async (text, said) => {
    open(false);
    button.focus({ preventScroll: true });
    if (await toClipboard(text)) toast(`copied: ${said}`);
    else toast('The browser does not let GTOpen copy.', true);
  };
  let shown = [], built = '';   // the menu's lines, and which they are
  const build = (strategy, acts) => {
    const caption = document.createElement('div');
    caption.className = 'vm-cap';
    caption.textContent = strategy ? 'how often' : 'combos';
    const lines = shown.map(({ name }, k) => {
      const item = document.createElement('button');
      item.type = 'button';
      item.className = 'vm-item';
      const count = document.createElement('span');
      count.className = 'vm-count';
      item.append(name, count);
      item.addEventListener('click', () => {
        const r = shown[k];
        if (strategy) copy(rangeText(r.strategy).text, `strategy of ${r.name}, ${r.amount}`);
        else copy(r.text, `${r.name}, ${r.amount} combos`);
      });
      return item;
    });
    const choice = document.createElement('div');
    choice.className = 'seg';
    choice.append(...Object.keys(WHAT).map(key => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = key;
      b.dataset.tip = WHAT[key];
      b.classList.toggle('active', key === what);
      b.setAttribute('aria-pressed', key === what);
      b.addEventListener('click', e => {
        e.stopPropagation(); // this button is gone when the page looks where the click was
        what = key;
        show();
        menu.querySelector('.seg .active')?.focus({ preventScroll: true });
      });
      return b;
    }));
    menu.replaceChildren(...(acts ? [choice] : []), caption, ...lines);
  };
  const fill = list => {
    const acts = list.filter(r => r.strategy);
    const strategy = what === 'strategy' && acts.length > 0;
    const all = rangeText(list[0].entries).combos;
    shown = (strategy ? acts : list).map(r => {
      const { text, combos } = rangeText(r.entries);
      return { ...r, text, amount: strategy ? `${(100 * combos / all).toFixed(1)}%` : combos.toFixed(1) };
    });
    // a solve that goes on changes the numbers only: the lines stay then, or a
    // click that falls between two paints would be lost
    const now = JSON.stringify([what, acts.length, shown.map(r => r.name)]);
    if (now !== built) { built = now; build(strategy, acts.length > 0); }
    menu.querySelectorAll('.vm-item').forEach((item, k) => {
      item.disabled = !shown[k].text;
      item.querySelector('.vm-count').textContent = shown[k].text ? shown[k].amount : 'none';
    });
  };
  const show = () => {
    const list = ranges();
    if (list.length) fill(list);
    open(list.length > 0);
  };
  button.addEventListener('click', () => (menu.classList.contains('hidden') ? show() : open(false)));
  document.addEventListener('click', e => { if (!wrap.contains(e.target)) open(false); });
  wrap.addEventListener('keydown', e => {
    if (e.key !== 'Escape' || menu.classList.contains('hidden')) return;
    e.stopPropagation();
    open(false);
    button.focus();
  });
  return () => {
    if (menu.classList.contains('hidden')) return;
    const at = [...menu.querySelectorAll('button')].indexOf(document.activeElement);
    show();
    // another decision has new lines: the keyboard stays on the one it was on
    if (at >= 0) (menu.querySelectorAll('button')[at] || button).focus({ preventScroll: true });
  };
}
