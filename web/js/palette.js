// The page's two sets of colors: the usual one, and one for people who tell
// red from green badly (blue stands where green was, orange where red was).
//
// The colors themselves are variables in two blocks at the top of app.css. A
// color that only goes into a style is written `var(--c-check)` and changes
// with the set by itself. This file is for the rest: a canvas and the choice
// of black or white text need the value (`real`), a scale is worked out
// (`heat`), and a sentence or a shade of its own differs by set (`either`).
// Whoever uses those draws again when the set changes (`onColors`).
// Test: node tools/test_palette.mjs

/** Where the choice is kept. index.html reads it too, before the first paint. */
const KEY = 'gtopen.colors';
const root = typeof document === 'undefined' ? null : document.documentElement;
let second = root?.dataset?.colors === '2';
const listeners = new Set();
const values = new Map(); // variable -> its value in the set of now

/** '1', the usual colors, or '2', those for red-green color blindness. */
export const colorSet = () => (second ? '2' : '1');

/** Change the set, remember it, and tell everyone who draws colors. */
export function setColors(set) {
  const to = String(set) === '2';
  if (to === second) return;
  second = to;
  values.clear();
  if (root) root.dataset.colors = colorSet();
  try { localStorage.setItem(KEY, colorSet()); } catch { /* storage off */ }
  for (const draw of listeners) draw();
}
export const onColors = draw => { listeners.add(draw); };

/** The first in the usual colors, the other in the second set. */
export const either = (usual, other) => (second ? other : usual);

/** A color's value: `var(--c-check)` looked up, any other color as it is. */
export function real(color) {
  const name = /^var\((--[\w-]+)\)$/.exec(color)?.[1];
  if (!name || !root) return color;
  if (!values.has(name)) values.set(name, getComputedStyle(root).getPropertyValue(name).trim());
  return values.get(name);
}

// The second set's scale: dark orange, grey, light blue, lighter all the way,
// so that it also reads for someone who sees no hue at all. DARK is the same
// for cells with white text.
const SCALE = [[134, 56, 0], [190, 104, 28], [170, 148, 126], [116, 168, 216], [190, 228, 255]];
const DARK = [[72, 28, 0], [116, 60, 14], [108, 90, 74], [84, 112, 138], [40, 134, 212]];

/** The color of `t` on the scale from the worst (0) to the best (1): red over
 *  yellow to green, or dark orange to light blue. `light`: under 50 for a
 *  cell with white text. */
export function heat(t, sat = 70, light = 50) {
  if (!second) return `hsl(${(t * 130).toFixed(0)} ${sat}% ${light}%)`;
  const scale = light < 50 ? DARK : SCALE;
  const at = Math.max(0, Math.min(1, t)) * (scale.length - 1), k = Math.min(scale.length - 2, Math.floor(at));
  return `rgb(${scale[k].map((from, c) => Math.round(from + (scale[k + 1][c] - from) * (at - k))).join(', ')})`;
}
