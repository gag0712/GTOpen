// The page's two sets of colors (app.css, web/js/palette.js): the usual one is
// as it always was, and in the second no two colors that stand side by side
// look alike to someone who tells red from green badly.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import vm from 'node:vm';
import { WHY_COST, WHY_REST } from '../web/js/why.js';

const web = new URL('../web/', import.meta.url);
const css = readFileSync(new URL('css/app.css', web), 'utf8'), html = readFileSync(new URL('index.html', web), 'utf8');
const block = head => {
  const at = css.indexOf(`\n${head} {`);
  assert.ok(at >= 0, `app.css has the block ${head}`);
  return Object.fromEntries([...css.slice(at, css.indexOf('}', at)).matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6});/g)].map(m => [m[1], m[2]]));
};
const usual = block(':root, [data-colors="1"]'), second = block('[data-colors="2"]');

// ----- the usual colors: not one of them has moved -----
assert.deepEqual(usual, {
  '--c-fold': '#4a78c8', '--c-check': '#5ca75f', '--c-jam': '#7d3ca3',
  '--c-bet1': '#e8484c', '--c-bet2': '#c24345', '--c-bet3': '#a23a3c', '--c-bet4': '#7c3134', '--lab-jam': '#7c3134',
  '--t-fold': '#6f97e2', '--t-check': '#5ca75f', '--t-bet': '#ee5a5d', '--t-jam': '#b279d6',
  '--c-range': '#f28c26',
  '--p-first': '#8edced', '--p-mid': '#f2a23a', '--p-third': '#c2a4ff', '--p-last': '#46b556',
  '--ok': '#5ca75f', '--small': '#e0b84a', '--big': '#e05548', '--big-text': '#f0705f',
  '--suit-s': '#d4d9e0', '--suit-h': '#e05548', '--suit-d': '#5b8fd6', '--suit-c': '#2eaf63',
  '--tile-s': '#45494f', '--tile-h': '#c03b30', '--tile-d': '#2d6fc2', '--tile-c': '#36953f',
  '--why-value': '#c24345', '--why-bluff': '#7a5cc9', '--why-later': '#9d80dc', '--why-denial': '#b8691f',
  '--why-draw': '#1e96a6', '--why-block': '#3a7046', '--why-split': '#8a8f3a', '--who-cost': '#4f86d9',
  '--m-1': '#7dd3fc', '--m-2': '#fbbf75', '--m-3': '#c4a1ff', '--m-4': '#5ee0bc', '--m-5': '#f59fc4',
  '--m-6': '#e3dc78', '--m-7': '#93b2ff', '--m-8': '#f28f83', '--m-9': '#c1dba0',
});
assert.deepEqual(Object.keys(usual).filter(name => !second[name]), [], 'the second set has every color of the first');

// ----- how far apart two colors look -----
// What an eye without the cones for green (deutan) or red (protan) sees:
// Machado, Oliveira & Fernandes 2009, severity 1.0, on linear RGB.
const EYES = {
  usual: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  deutan: [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
  protan: [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
};
const linear = hex => [1, 3, 5].map(k => parseInt(hex.slice(k, k + 2), 16) / 255).map(v => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
function lab(hex, eye) {
  const l = linear(hex), [r, g, b] = EYES[eye].map(row => Math.max(0, Math.min(1, row[0] * l[0] + row[1] * l[1] + row[2] * l[2])));
  const [x, y, z] = [(0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047, 0.2126729 * r + 0.7151522 * g + 0.072175 * b,
    (0.0193339 * r + 0.119192 * g + 0.9503041 * b) / 1.08883].map(t => (t > 216 / 24389 ? Math.cbrt(t) : (24389 / 27 * t + 16) / 116));
  return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
}
/** CIEDE2000: 1 is just seen side by side, 10 at a glance. */
function ciede2000([L1, a1, b1], [L2, a2, b2]) {
  const rad = Math.PI / 180, big = c => Math.sqrt(c ** 7 / (c ** 7 + 25 ** 7));
  const G = 1.5 - 0.5 * big((Math.hypot(a1, b1) + Math.hypot(a2, b2)) / 2), c1 = Math.hypot(a1 * G, b1), c2 = Math.hypot(a2 * G, b2);
  const h1 = (Math.atan2(b1, a1 * G) / rad + 360) % 360, h2 = (Math.atan2(b2, a2 * G) / rad + 360) % 360;
  const turn = ((h2 - h1 + 540) % 360) - 180, L = (L1 + L2) / 2, C = (c1 + c2) / 2, h = (h1 + turn / 2 + 360) % 360;
  const T = 1 - 0.17 * Math.cos((h - 30) * rad) + 0.24 * Math.cos(2 * h * rad) + 0.32 * Math.cos((3 * h + 6) * rad) - 0.2 * Math.cos((4 * h - 63) * rad);
  const dL = (L2 - L1) / (1 + 0.015 * (L - 50) ** 2 / Math.sqrt(20 + (L - 50) ** 2)), dC = (c2 - c1) / (1 + 0.045 * C);
  const dH = 2 * Math.sqrt(c1 * c2) * Math.sin(turn / 2 * rad) / (1 + 0.015 * C * T);
  return Math.sqrt(dL ** 2 + dC ** 2 + dH ** 2 - 2 * big(C) * Math.sin(60 * Math.exp(-(((h - 275) / 25) ** 2)) * rad) * dC * dH);
}
const apart = (p, q, eye) => ciede2000(lab(p, eye), lab(q, eye));
// (two pairs of the test data in Sharma, Wu & Dalal 2005)
assert.equal(ciede2000([50, 2.6772, -79.7751], [50, 0, -82.7485]).toFixed(4), '2.0425');
assert.equal(ciede2000([60.2574, -34.0099, 36.2677], [60.4626, -34.1751, 39.4387]).toFixed(4), '1.2644');

/** The two closest of these colors, for the eye that has it hardest. */
function closest(set, names) {
  let least = [Infinity];
  for (const eye of Object.keys(EYES)) names.forEach((a, i) => names.slice(i + 1).forEach(b => {
    const d = apart(set[a], set[b], eye);
    if (d < least[0]) least = [d, `${a} and ${b} (${eye})`];
  }));
  return least;
}
const names = re => Object.keys(second).filter(name => re.test(name));
const BESIDE = {
  // [the colors that can stand side by side, how far apart they have to be]
  'what a hand does': [names(/^--c-(fold|check|jam|bet)/), 13],
  'an all-in on the Lab\'s chart': [['--c-fold', '--c-check', '--c-bet1', '--c-bet3', '--lab-jam'], 15],
  'an action as text': [names(/^--t-/), 12],
  'fold, check, a bet and the range': [['--c-fold', '--c-check', '--c-bet1', '--c-range'], 15],
  'the players': [names(/^--p-/), 25],
  'how good a play was': [['--ok', '--small', '--big'], 20],
  'the same as text': [['--ok', '--small', '--big-text'], 18],
  'suits': [names(/^--suit-/), 18],
  'card tiles': [names(/^--tile-/), 20],
  'the reasons of WHY': [names(/^--why-/), 13],
  'three player models at a table': [['--m-1', '--m-2', '--m-3'], 25],
  'nine player models': [names(/^--m-/), 11],
};
for (const [what, [list, least]] of Object.entries(BESIDE)) {
  assert.ok(list.length >= 3, what);
  const [d, pair] = closest(second, list);
  assert.ok(d >= least, `${what}: ${pair} are ${d.toFixed(1)} apart, under ${least}`);
}
// a bar beside the part of a cell that is not in the range (--bg2)
for (const name of BESIDE['what a hand does'][0]) for (const eye of Object.keys(EYES)) {
  assert.ok(apart(second[name], '#1a1a1a', eye) > 13, `${name} on an empty cell (${eye})`);
}
// a reason of WHY beside the part of a hand that does not bet, the bar of a cost,
// and the other player's range in the small chart of a line (.mh-who)
for (const name of names(/^--(why|who)-/)) for (const eye of Object.keys(EYES)) for (const grey of [WHY_REST, WHY_COST, '#4a4f4b']) {
  assert.ok(apart(second[name], grey, eye) > 11, `${name} beside ${grey} (${eye})`);
}
// the reason for all this: the usual check and small bet, for an eye that misses green
assert.ok(closest(usual, BESIDE['what a hand does'][0])[0] < 6);
// a bigger bet is a darker one in both sets
for (const set of [usual, second]) {
  const light = ['--c-bet1', '--c-bet2', '--c-bet3', '--c-bet4'].map(name => lab(set[name], 'usual')[0]);
  assert.ok(light.every((L, i) => !i || L < light[i - 1]), String(light));
}

// ----- white text on the tiles reads at least as well as it did -----
const light = hex => { const [r, g, b] = linear(hex); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
const white = hex => 1.05 / (light(hex) + 0.05);
for (const name of [...names(/^--c-(fold|check|jam|bet)/), ...names(/^--(tile|why|who)-/), '--big', '--lab-jam']) {
  assert.ok(white(second[name]) >= white(usual[name]), `${name}: ${white(second[name]).toFixed(2)}, was ${white(usual[name]).toFixed(2)}`);
}
// and colored text on a panel (#1f1f1f)
const onPanel = hex => (light(hex) + 0.05) / (light('#1f1f1f') + 0.05);
for (const name of names(/^--(t|suit|m)-|^--(ok|small|big-text)$/)) {
  assert.ok(onPanel(second[name]) >= Math.min(4.5, onPanel(usual[name])), `${name} as text: ${onPanel(second[name]).toFixed(2)}`);
}

// ----- every name in use is one of these -----
const files = readdirSync(new URL('js/', web)).filter(f => f.endsWith('.js')).map(f => [f, readFileSync(new URL(`js/${f}`, web), 'utf8')]);
for (const [file, text] of [['app.css', css], ...files]) {
  for (const [, name] of text.matchAll(/var\((--(?:c|t|p|m|lab|why|who|suit|tile)-[\w-]+|--(?:ok|small|big)[\w-]*)\)/g)) {
    assert.ok(usual[name], `${file} uses ${name}`);
  }
}
// (a new action color belongs in app.css, or it stays red and green in the second set)
for (const [file, text] of files) assert.doesNotMatch(text, /#4a78c8|#5ca75f|#7d3ca3/i, `${file} writes an action's color by its value`);

// ----- the choice: remembered, applied before the first paint, told to who draws -----
const KEY = 'gtopen.colors';
const style = { 1: usual, 2: second };
const kept = new Map(), documentElement = { dataset: {} };
globalThis.document = { documentElement };
globalThis.localStorage = { getItem: k => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v) };
globalThis.getComputedStyle = el => ({ getPropertyValue: name => ` ${style[el.dataset.colors || 1][name] || ''}` });
const P = await import('../web/js/palette.js');
assert.equal(P.colorSet(), '1', 'the usual colors, unless someone chose the others');
assert.equal(P.either('red', 'orange'), 'red');
assert.equal(P.real('var(--c-check)'), usual['--c-check']);
assert.equal(P.real('hsl(65 70% 50%)'), 'hsl(65 70% 50%)', 'a plain color is its own value');
assert.equal(P.real(undefined), undefined);
// the scale of the EV and EQ views is as it was
assert.deepEqual([0, 0.5, 1].map(t => P.heat(t)), ['hsl(0 70% 50%)', 'hsl(65 70% 50%)', 'hsl(130 70% 50%)']);
assert.equal(P.heat(0.337, 75, 52), 'hsl(44 75% 52%)');

const { textOn, parseColor } = await import('../web/js/cell_text.js');
assert.deepEqual(parseColor('var(--c-range)'), [242, 140, 38, 1], 'the grids read a color by its name');

let drawn = 0;
P.onColors(() => { drawn++; assert.equal(P.colorSet(), documentElement.dataset.colors, 'the page has changed by then'); });
P.setColors('2');
assert.deepEqual([P.colorSet(), documentElement.dataset.colors, kept.get(KEY), drawn], ['2', '2', '2', 1]);
P.setColors('2');
assert.equal(drawn, 1, 'the same set again: nothing to draw');
assert.equal(P.either('red', 'orange'), 'orange');
assert.equal(P.real('var(--c-check)'), second['--c-check'], 'not the value of the other set');
assert.equal(textOn('var(--c-range)'), '#000');
assert.equal(textOn('var(--c-bet3)'), '#fff');

// SIZES in My Hands: a hand's cell shows a check, six sizes and an all-in side by side
const { chartColors } = await import('../web/js/hand_panel.js');
{
  const { sizes, check, jam } = chartColors(), all = { check, ...sizes, jam };
  const [d, pair] = closest(all, Object.keys(all));
  assert.ok(d >= 10, `${pair} are ${d.toFixed(1)} apart`);
  for (const eye of Object.keys(EYES)) sizes.forEach((c, i) => assert.ok(!i || lab(c, eye)[0] < lab(sizes[i - 1], eye)[0], `${eye}: a bigger size is darker`));
  // black text on the three lightest, white on the rest
  sizes.forEach((c, i) => assert.ok((i < 3 ? 21 / white(c) : white(c)) > 4.5, `text on ${c}`));
  for (const c of [check, jam]) assert.ok(white(c) > 4.5, `text on ${c}`);
}

// the second scale, and its dark one for white text: lighter all the way for every eye, and a tenth is seen
const hex = rgb => '#' + rgb.match(/\d+/g).map(v => (+v).toString(16).padStart(2, '0')).join('');
for (const [heat, least] of [[P.heat, 4.5], [t => P.heat(t, 60, 34), 3]]) {
  const scale = Array.from({ length: 11 }, (_, i) => hex(heat(i / 10)));
  for (const eye of Object.keys(EYES)) for (let i = 1; i < scale.length; i++) {
    const [was, now] = [scale[i - 1], scale[i]], d = apart(now, was, eye);
    assert.ok(lab(now, eye)[0] > lab(was, eye)[0] && d > least, `${eye}: ${was} to ${now}, ${d.toFixed(1)}`);
  }
  assert.equal(heat(-1), heat(0)); assert.equal(heat(2), heat(1));
}
for (let i = 0; i <= 20; i++) assert.ok(white(hex(P.heat(i / 20, 60, 34))) > 3.8, `white text at ${i / 20}`); // 3.7 in the usual colors

// no storage (a private window): it still changes, for this visit
globalThis.localStorage = { setItem() { throw new Error('off'); } };
P.setColors('1');
assert.deepEqual([P.colorSet(), documentElement.dataset.colors, drawn], ['1', '1', 2]);

// index.html sets it in <head>, before the styles, from the same place
const head = html.slice(0, html.indexOf('</head>')), early = /<script>(try .*)<\/script>/.exec(head);
assert.ok(early && early.index < head.indexOf('<link rel="stylesheet" href="css/app.css">'), 'before the page is first drawn');
const start = storage => { const dataset = {}; vm.runInNewContext(early[1], { document: { documentElement: { dataset } }, localStorage: storage }); return dataset.colors; };
const holds = value => ({ getItem: k => (k === KEY ? value : null) });
assert.deepEqual([start(holds('2')), start(holds('1')), start(holds(null)), start({ getItem() { throw new Error('off'); } })], ['2', undefined, undefined, undefined]);
// both "display" menus offer the two sets
assert.equal([...html.matchAll(/class="vm-item" data-colors="([12])"/g)].map(m => m[1]).join(), '1,2,1,2');

const [d, pair] = closest(second, BESIDE['what a hand does'][0]);
console.log(`colors: ok (closest two actions: ${d.toFixed(1)}, ${pair}; in the usual set ${closest(usual, BESIDE['what a hand does'][0])[0].toFixed(1)})`);
