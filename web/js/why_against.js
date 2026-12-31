// Browse's WHY: the small chart in the hand popup.
//
// A line of the popup names kinds of hand ("called by underpairs and second
// pair"). The chart under the lines shows which hands those are: the other
// player's range, and in each hand's cell how much of it is in each line, in
// the line's colour. The popup follows the pointer and cannot be pointed
// into, so the chart shows every line at once and has its key beside it
// (My Hands shows one line at a time, in the tip of that line: hand_who.js,
// which has the cells of both charts).
//
// The numbers are the lists My Hands keeps with a checked hand (`opp_of` and
// `from_of` in crates/server/src/hands.rs), asked for one hand of the grid
// at a time: POST /api/why/against. Pure: `node tools/test_why_against.mjs`.

import { WHY_COLORS, WHO_COST, WHO_COSTS } from './why.js';
import { partIndexes } from './hand_why.js';
import { pairs, whoCell, cellLabel, rangeCells, blockHeight, sharePct } from './hand_who.js';

/** The server level that answers /api/why/against. */
export const AGAINST_LEVEL = 83;

/** A line under this share of a cell's width is not drawn. */
const THIN = 0.005;
/** The colours that take dark letters. */
const PALE = new Set([WHO_COSTS.bloat, WHO_COSTS.raised]);

/** A line's colour in the chart: a gain's own, a cost's blue. */
export const lineColor = ln => (ln.gain ? WHY_COLORS[ln.part] : WHO_COSTS[ln.part]) || WHO_COST;

/**
 * Every line of a hand's split in one chart. `combos`: the combos the popup
 * is about, each `{ opp, from, weight }` (the lists of /api/why/against for
 * the combo, and what it weighs among them: `weighing` in why.js; a combo
 * without lists or weight is left out); `rows`: the popup's lines (popRows).
 * 'The rest' is small parts together and has no colour of its own: its hands
 * stay grey. Null when no combo has its lists.
 *   lines  one per row: { part, label, gain, share: how much of the other
 *          player's range is hands giving the reply the line is about }
 *   rest   how much of the range is in no line (it brings little or nothing)
 *   cells  169, as the chart is drawn (rangeCells), with `parts`: per line,
 *          how much of the range is the cell in that line
 */
export function whoChart(combos, rows) {
  const live = (combos || []).filter(c => c?.opp && Array.isArray(c.from) && c.weight > 0);
  const total = live.reduce((s, c) => s + c.weight, 0);
  if (!(total > 0)) return null;
  const lines = (rows || []).filter(r => r.part !== 'rest')
    .map(r => ({ part: r.part, label: r.label, gain: r.amount > 0, share: 0, at: new Map() }));
  const held = new Map();
  const add = (map, cell, x) => map.set(cell, (map.get(cell) || 0) + x);
  for (const c of live) {
    const w = c.weight / total / 1e4;
    for (const [cell, s] of pairs(c.opp.cells, 2)) add(held, cell, w * s);
    for (const ln of lines) {
      for (const k of partIndexes(ln.part)) for (const [cell, s] of pairs(c.from[k]?.[1], 2)) add(ln.at, cell, w * s);
    }
  }
  const cells = rangeCells(held, (cell, h) => {
    const parts = lines.map(ln => ln.at.get(cell) || 0), sum = parts.reduce((s, x) => s + x, 0);
    // whole numbers were rounded on the way: never more than the cell holds
    return { parts: sum > h ? parts.map(x => x * h / sum) : parts };
  });
  for (const c of cells) c.parts.forEach((x, k) => { lines[k].share += x; });
  const all = cells.reduce((s, c) => s + c.held, 0);
  const lit = lines.reduce((s, ln) => s + ln.share, 0);
  return { lines: lines.map(({ at, ...ln }) => ln), rest: Math.max(0, all - lit), cells };
}

const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

/** The 169 cells with nothing in them: what stands there until the numbers are in. */
const EMPTY = Array.from({ length: 169 }, (_, n) => `<i class="no">${cellLabel(Math.floor(n / 13), n % 13)}</i>`).join('');

/** One cell: a grey block as tall as the hand's weight in the range, and on
 *  it each line's share of the hand, side by side from the left. The letters
 *  are light; a pale blue carries them once more in dark, cut to its own
 *  width and height, so they read wherever a pale blue ends under them. */
function cellHtml(c, lines) {
  if (!(c.held > 0)) return `<i class="no">${c.label}</i>`;
  let left = 0;
  const segs = lines.map((ln, k) => {
    const share = c.parts[k] / c.held;
    if (!(share >= THIN)) return '';
    const from = left, color = lineColor(ln);
    left = Math.min(100, left + 100 * share);
    const wide = left - from, box = `left:${from.toFixed(1)}%;width:${wide.toFixed(1)}%;background:${color}`;
    if (!PALE.has(color)) return `<s style="${box}"></s>`;
    // the dark letters take the whole cell's room again, to stand on the light ones
    return `<s class="p" style="${box}"><u style="left:${(-100 * from / wide).toFixed(0)}%;width:${(1e4 / wide).toFixed(0)}%">${c.label}</u></s>`;
  }).join('');
  return `<i style="--h:${blockHeight(c)}">${segs}${c.label}</i>`;
}

/**
 * The chart with its key, for the popup. `chart`: whoChart()'s, or null while
 * the numbers are on their way (`note` then says so, or why there are none);
 * `who`: the other player's seat name. The block is as big either way, so
 * the popup does not move when the numbers come in.
 */
export function chartHtml(chart, who, note = '') {
  const name = esc(who);
  const key = !chart ? `<div class="n">${esc(note)}</div>` : `<div class="k">` + chart.lines.map(ln =>
    `<span><b style="background:${lineColor(ln)}"></b>${esc(ln.label)}</span><span>${sharePct(ln.share)}</span>`).join('') +
    `<span><b class="in"></b>Little or nothing</span><span>${sharePct(chart.rest)}</span></div>` +
    `<div class="n">Shares of ${name}’s range. A taller block: more of that hand in the range. A wider color: more of it in the line.</div>`;
  return `<div class="why-vs"><div class="t">${name}’s range, line by line</div>` +
    `<div class="b"><div class="g">${chart ? chart.cells.map(c => cellHtml(c, chart.lines)).join('') : EMPTY}</div><div class="x">${key}</div></div></div>`;
}
