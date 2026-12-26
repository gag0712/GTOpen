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

console.log('widths: ok');
