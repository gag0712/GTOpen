// What app.css says at a width: the parts of the page that would stand outside
// a narrow window, or be cut off in it, wrap or get smaller instead. It reads
// the rules only. How the page looks needs a browser: see "Small windows"
// in docs/agents/browse-and-page.md.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../web/css/app.css', import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
const rules = []; // [the media query they stand in, the selectors, the declarations]
for (const [, kind, query, body, head, own] of css.matchAll(/@(media|container)([^{]*)\{((?:[^{}]*\{[^{}]*\})*)\s*\}|([^{}]+)\{([^{}]*)\}/g)) {
  if (kind === 'media') for (const [, inner, text] of body.matchAll(/([^{}]+)\{([^{}]*)\}/g)) rules.push([query, inner, text]);
  else if (!kind) rules.push(['', head, own]);
}
/** The selectors of a rule, apart at the commas that are not in brackets. */
const selectors = head => {
  const out = [''];
  let deep = 0;
  for (const c of head) {
    if (c === ',' && !deep) { out.push(''); continue; }
    deep += c === '(' ? 1 : c === ')' ? -1 : 0;
    out[out.length - 1] += c;
  }
  return out.map(s => s.trim());
};
/** What a selector, written as it is in app.css, has for a property in a window this wide. */
function says(width, selector, property) {
  let value;
  for (const [media, head, text] of rules) {
    const fits = [...media.matchAll(/\((min|max)-width:\s*(\d+)px\)/g)].every(([, end, px]) => (end === 'min' ? width >= +px : width <= +px));
    if (!fits || (media && !/width/.test(media)) || !selectors(head).includes(selector)) continue;
    for (const line of text.split(';')) if (line.slice(0, line.indexOf(':')).trim() === property) value = line.slice(line.indexOf(':') + 1).trim();
  }
  return value;
}
/** The property has this value at the first widths and not at the others. */
function only(selector, property, value, at, notAt = []) {
  for (const w of at) assert.equal(says(w, selector, property), value, `${selector} at ${w} px`);
  for (const w of notAt) assert.notEqual(says(w, selector, property), value, `${selector} at ${w} px`);
}
const WIDE = [1501, 1600, 1920];
assert.equal(says(761, '#topbar', 'flex-wrap'), 'wrap', 'the rules are read');
assert.equal(says(1280, '#topbar', 'flex-wrap'), undefined, 'and their widths');

// ---- the top bar: its right end takes two short lines where one does not fit ----
only('#hdr-right', 'flex-wrap', 'wrap', [981, 1100, 1270], [1271, ...WIDE]);
only('.wordmark em', 'display', 'none', [981, 1270], [1271, ...WIDE]);
// the note to restart needs them up to 1,410 px, a check beside a solve button up to 1,500 px
only('#hdr-right:has(.app-restart:not(.hidden))', 'flex-wrap', 'wrap', [1271, 1410], [1411, ...WIDE]);
only('#hdr-right:has(#solve-controls:not(.hidden)):has(#status-pill.hands)', 'flex-wrap', 'wrap', [1271, 1500], WIDE);
// two lines fit the bar's 46 px, three cut STOP off: what was shared goes first
only('#hdr-right:has(.app-restart:not(.hidden)) #share-note', 'display', 'none', [981, 1500], WIDE);

// ---- Browse ----
// an action's name goes on before the arrow, and the mark of a chosen action is off its size
only('.at-badge', 'top', '23px', [390, 1500], WIDE);
only('.at-foot', 'gap', '2px', [390, 1366, 1500], WIDE);

// ---- My Hands and Practice ----
// the sessions stand in a row above the list, which needs up to 960 px
only('#mh-sessions', 'display', 'flex', [390, 761, 1260], [1261, ...WIDE]);
only('.mh-list:not(.mh-leaks) th', 'white-space', 'normal', [981, 1360], [1361, ...WIDE]);
only('.pr-list th', 'white-space', 'normal', [761, 900], [901, ...WIDE]);

console.log('widths: ok');
