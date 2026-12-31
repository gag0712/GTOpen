// What app.css says at a width: the parts of the page that would stand outside
// a narrow window, or be cut off in it, wrap instead.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../web/css/app.css', import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
const rules = []; // [the media query they stand in, the selectors, the declarations]
for (const [, media, body, head, own] of css.matchAll(/@media([^{]*)\{((?:[^{}]*\{[^{}]*\})*)\s*\}|([^{}]+)\{([^{}]*)\}/g)) {
  if (media) for (const [, inner, text] of body.matchAll(/([^{}]+)\{([^{}]*)\}/g)) rules.push([media, inner, text]);
  else rules.push(['', head, own]);
}
/** What a selector, written as it is in app.css, has for a property in a window this wide. */
function says(width, selector, property) {
  let value;
  for (const [media, head, text] of rules) {
    const fits = [...media.matchAll(/\((min|max)-width:\s*(\d+)px\)/g)].every(([, end, px]) => (end === 'min' ? width >= +px : width <= +px));
    if (!fits || (media && !/width/.test(media)) || !head.split(',').some(one => one.trim() === selector)) continue;
    for (const line of text.split(';')) if (line.slice(0, line.indexOf(':')).trim() === property) value = line.slice(line.indexOf(':') + 1).trim();
  }
  return value;
}
assert.equal(says(761, '#topbar', 'flex-wrap'), 'wrap', 'the rules are read');
assert.equal(says(1280, '#topbar', 'flex-wrap'), undefined, 'and their widths');

// Browse's row of buttons, HANDS OF to KEEP TO COMPARE, needs about 1,000 px in one line
for (const width of [320, 760, 761, 844, 960, 1440]) assert.equal(says(width, '.browse-modes', 'flex-wrap'), 'wrap', `at ${width} px`);

// the panels beside the grid on the narrowest phones: the words of WHY under the bar, the suits of FILTERS in
// two lines, and three players side by side in COMPARE
for (const width of [320, 390, 480]) {
  assert.equal(says(width, '.why-row .t', 'grid-column'), '1 / -1', `at ${width} px`);
  assert.equal(says(width, '.filter-suits', 'flex-wrap'), 'wrap', `at ${width} px`);
  assert.equal(says(width, '.cmp.multi .cmp-row', 'gap'), '0 6px', `at ${width} px`);
}
assert.equal(says(481, '.why-row .t', 'grid-column'), undefined, 'beside the bar where there is room');

// BLOCKERS with four sizes in a laptop's window: "Bet 2.15 (33%)" takes two lines, and the arrow is still there
for (const width of [390, 1280, 1440]) assert.notEqual(says(width, '.bk-head', 'white-space'), 'nowrap', `at ${width} px`);

// the row over the Preflop Lab's chart: its buttons take a line of their own where they do not fit beside the
// rest, and one below the other on the narrowest phones
for (const width of [320, 390, 1280, 1920]) {
  assert.equal(says(width, '.pfl-nodetools', 'flex-wrap'), 'wrap', `at ${width} px`);
  assert.equal(says(width, '.pfl-main > .pfl-nodehead', 'flex-wrap'), 'wrap', `at ${width} px`);
}

// the Preflop Lab's "Sizes by seat": its boxes are 90 px wide like the others of that side, where a phone has less
assert.equal(says(360, '.pfl-position-sizes input', 'max-width'), '100%');

// the views of a report, Chart to Compare: a phone has room for half of them in one line
assert.equal(says(390, '.rep-display', 'flex-wrap'), 'wrap');

// the grids of a turn report are at least 330 px wide, but never wider than the page
assert.match(says(320, '.sr-grids', 'grid-template-columns'), /minmax\(min\(100%, max\(330px,/);

// Practice's "CLOSE ONES" has 122 px beside its label on the narrowest phones, and no word there breaks
assert.equal(says(320, '.pr-box .f .seg button', 'letter-spacing'), '0');
assert.equal(says(390, '.pr-box .f .seg button', 'letter-spacing'), '.05em');

console.log('widths: ok');
