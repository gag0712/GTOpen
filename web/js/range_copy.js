// "copy range" above the hand grids of Browse and the Preflop Lab: the hands
// that get to a decision, or those that take one of its actions, as text for
// Setup's range box and other programs ("AKs:0.35,QdJd").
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

/** The button in `wrap` and its menu. `ranges()` is read when the menu opens:
 *  [{ name, entries }], the first for every hand that gets here. With none
 *  the menu stays shut. */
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
  const copy = async (name, { text, combos }) => {
    open(false);
    button.focus({ preventScroll: true });
    if (await toClipboard(text)) toast(`copied: ${name}, ${combos.toFixed(1)} combos`);
    else toast('The browser does not let GTOpen copy.', true);
  };
  button.addEventListener('click', () => {
    if (!menu.classList.contains('hidden')) return open(false);
    const list = ranges();
    if (!list.length) return;
    const caption = document.createElement('div');
    caption.className = 'vm-cap';
    caption.textContent = 'combos';
    menu.replaceChildren(caption, ...list.map(({ name, entries }) => {
      const range = rangeText(entries);
      const item = document.createElement('button');
      item.type = 'button';
      item.className = 'vm-item';
      item.disabled = !range.text;
      const count = document.createElement('span');
      count.className = 'vm-count';
      count.textContent = range.text ? range.combos.toFixed(1) : 'none';
      item.append(name, count);
      item.addEventListener('click', () => copy(name, range));
      return item;
    }));
    open(true);
  });
  document.addEventListener('click', e => { if (!wrap.contains(e.target)) open(false); });
  // a key that walks the line leaves the decision whose hands the open menu has
  document.addEventListener('keydown', e => { if (e.defaultPrevented && !menu.classList.contains('hidden')) open(false); });
  wrap.addEventListener('keydown', e => {
    if (e.key !== 'Escape' || menu.classList.contains('hidden')) return;
    e.stopPropagation();
    open(false);
    button.focus();
  });
}
