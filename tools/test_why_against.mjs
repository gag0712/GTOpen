// Browse's WHY, the chart in the hand popup (web/js/why_against.js): every
// line's hands in one chart, the combos of the hand weighed together, the
// markup with its key, and the popup that asks for it (web/js/browse.js).
import assert from 'node:assert/strict';
import { El, wait, words } from './mini_dom.mjs';
import { whoChart, chartHtml, lineColor, AGAINST_LEVEL } from '../web/js/why_against.js';
import { whoCell, cellLabel, whoOf } from '../web/js/hand_who.js';
import { PARTS } from '../web/js/hand_why.js';
import { WHY_COLORS, WHO_COSTS, WHO_COST, storyGroup } from '../web/js/why.js';
import { NEEDS_SERVER_LEVEL } from '../web/js/version.js';
import { Browser } from '../web/js/browse.js';
import { cardFromString, cellInfo, comboIndex } from '../web/js/cards.js';
import { classify } from '../web/js/classify.js';

const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) < eps, `${a} vs ${b}`);
const at = label => { for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) if (cellLabel(i, j) === label) return [whoCell(i, j), 13 * i + j]; };
const cell = label => at(label)[0];
// `from` as the server lists it: one entry per part, [] for a part that is nothing
const from = byPart => PARTS.map(n => (byPart[n] ? [[], byPart[n], 0] : []));
const rows = [
  { part: 'value', label: 'Value', amount: 4.5 },
  { part: 'lost', label: 'Loses action', amount: -2.8 },
  { part: 'raised', label: 'Gets raised', amount: -0.3 },
  { part: 'rest', label: 'The rest', amount: 0.1, parts: [] },
];
// the other player holds 99 (40%), AKo (50%) and JJ (10%); shares in hundredths of a percent
const opp = { kinds: [], cells: [cell('99'), 4000, cell('AKo'), 5000, cell('JJ'), 1000] };

// ----- one combo -----
{
  // 99 calls three times in four, AKo folds four times in five, JJ always raises
  const one = { opp, weight: 1, from: from({ value: [cell('99'), 3000], lost: [cell('AKo'), 4000], raised: [cell('JJ'), 1000] }) };
  const c = whoChart([one], rows);
  // 'The rest' has no line of its own
  assert.deepEqual(c.lines.map(l => [l.part, l.label, l.gain]), [['value', 'Value', true], ['lost', 'Loses action', false], ['raised', 'Gets raised', false]]);
  near(c.lines[0].share, 0.3);
  near(c.lines[1].share, 0.4);
  near(c.lines[2].share, 0.1);
  // what is in no line: a quarter of 99, a fifth of AKo
  near(c.rest, 0.2);
  assert.equal(c.cells.length, 169);
  const nines = c.cells[at('99')[1]], ako = c.cells[at('AKo')[1]], jacks = c.cells[at('JJ')[1]];
  assert.equal(nines.label, '99');
  near(nines.held, 0.4);
  assert.deepEqual(nines.parts.map(x => +x.toFixed(6)), [0.3, 0, 0]);
  assert.deepEqual(ako.parts.map(x => +x.toFixed(6)), [0, 0.4, 0]);
  // tall goes by how much of each of the cell's combos is in the range: 99
  // (6 combos, 40%) is the fullest, AKo (12 combos, 50%) less
  near(nines.tall, 1);
  near(ako.tall, (0.5 / 12) / (0.4 / 6));
  near(jacks.tall, (0.1 / 6) / (0.4 / 6));
  assert.equal(c.cells[at('72o')[1]].held, 0);
  // the chart My Hands has for one line of the same hand: the same cells
  const mine = whoOf({ opp }, one, PARTS.indexOf('value'), 'value').cells;
  assert.deepEqual(mine.map(x => [x.label, x.held, x.tall]), c.cells.map(x => [x.label, x.held, x.tall]));

  const html = chartHtml(c, 'HJ');
  assert.equal((html.match(/<i[ >]/g) || []).length, 169);
  assert.ok(html.includes('HJ’s range, line by line'));
  // 99: a red block over three quarters of the cell
  assert.ok(html.includes(`<i style="--h:100"><s style="left:0.0%;width:75.0%;background:${WHY_COLORS.value}"></s>99</i>`), html.match(/<i[^>]*>(<s[^>]*><\/s>)*99<\/i>/)?.[0]);
  // JJ: all of it in the palest blue, which carries the letters once more in dark
  assert.ok(new RegExp(`<i style="--h:\\d+"><s class="p" style="left:0.0%;width:100.0%;background:${WHO_COSTS.raised}"><u style="left:0%;width:100%">JJ</u></s>JJ</i>`).test(html));
  // the key: every line with its colour and share, then what is in none
  assert.ok(html.includes(`<span><b style="background:${WHO_COSTS.lost}"></b>Loses action</span><span>40%</span>`));
  assert.ok(html.includes('Little or nothing</span><span>20%</span>'));
  // a hand outside the range has no block
  assert.ok(html.includes('<i class="no">72o</i>'));
}

// ----- dark letters on a pale blue -----
{
  // a pale strip at the right of a cell: its dark letters take the whole
  // cell's room again (left -400%, five times as wide), so they stand on the
  // light ones; the red beside it carries none
  const opp1 = { kinds: [], cells: [cell('JJ'), 10000] };
  const part = whoChart([{ opp: opp1, weight: 1, from: from({ value: [cell('JJ'), 8000], raised: [cell('JJ'), 2000] }) }], rows);
  assert.ok(chartHtml(part, 'HJ').includes(`<i style="--h:100"><s style="left:0.0%;width:80.0%;background:${WHY_COLORS.value}"></s>` +
    `<s class="p" style="left:80.0%;width:20.0%;background:${WHO_COSTS.raised}"><u style="left:-400%;width:500%">JJ</u></s>JJ</i>`));
}

// ----- the combos of a hand together, by their weights -----
{
  const a = { opp, weight: 3, from: from({ value: [cell('99'), 4000] }) };
  const b = { opp, weight: 1, from: from({ value: [cell('99'), 0], lost: [cell('99'), 4000] }) };
  const c = whoChart([a, b, { weight: 5 }, null, { opp, from: from({}), weight: 0 }], rows);
  const nines = c.cells[at('99')[1]];
  near(nines.parts[0], 0.3);
  near(nines.parts[1], 0.1);
  near(c.lines[0].share, 0.3);
  // nothing to draw without a combo that has its lists
  assert.equal(whoChart([{ weight: 1 }, null], rows), null);
  assert.equal(whoChart([], rows), null);
}

// ----- a raise against a fold: its folds are one line -----
{
  const one = { opp, weight: 1, from: from({ denial: [cell('99'), 1000], bluff: [cell('AKo'), 2000], split: [cell('JJ'), 500] }) };
  const c = whoChart([one], [{ part: 'pot', label: 'Wins the pot', amount: 3 }]);
  near(c.lines[0].share, 0.35);
  assert.equal(lineColor(c.lines[0]), WHY_COLORS.pot);
}

// ----- rounded numbers never light more of a cell than the range holds -----
{
  const one = { opp, weight: 1, from: from({ value: [cell('JJ'), 600], lost: [cell('JJ'), 600] }) };
  const c = whoChart([one], rows);
  const jacks = c.cells[at('JJ')[1]];
  near(jacks.parts[0] + jacks.parts[1], 0.1);
  near(c.rest, 0.9);
}

// ----- until the numbers are in: the same block, empty, with a note -----
{
  const html = chartHtml(null, 'BB', 'Working out <it>…');
  assert.equal((html.match(/<i class="no">/g) || []).length, 169);
  assert.ok(html.includes('Working out &lt;it&gt;…'));
  assert.ok(html.includes('BB’s range, line by line'));
}

// ----- colours: a gain's own, a cost's blue, and every cost another one -----
{
  assert.equal(lineColor({ part: 'value', gain: true }), WHY_COLORS.value);
  assert.equal(lineColor({ part: 'lost', gain: false }), WHO_COSTS.lost);
  assert.equal(lineColor({ part: 'unknown', gain: false }), WHO_COST);
  const blues = Object.values(WHO_COSTS);
  assert.equal(new Set(blues).size, 4);
  for (const c of blues) assert.ok(!Object.values(WHY_COLORS).includes(c));
}

// The page asks a server that has the call: from 80 the level goes up once,
// for everything that came over from the original after it (what
// test_preflop_blockers.mjs says of that raise makes sure of it).
assert.ok(NEEDS_SERVER_LEVEL === 80 || NEEDS_SERVER_LEVEL >= AGAINST_LEVEL, `level ${NEEDS_SERVER_LEVEL}`);

// ----- the popup in Browse -----
{
  const cards = text => text.match(/../g).map(cardFromString);
  const board = cards('Kh9h4c7s'), BET = ['8d8c', '8s8d', 'AhKd'].map(cards), THEIRS = ['9d9c', 'AsKc'].map(cards);
  const grid = new El('div'), panel = new El('div');
  grid.className = 'matrix'; panel.className = 'panel';
  panel.append(grid);
  document.body.append(panel);
  const page = Object.assign(Object.create(Browser.prototype), {
    view: {
      node_type: 'action', player: 1, pot: 8, live: [true, true],
      actions: [{ label: 'Check', kind: 'check' }, { label: 'Bet 4 (50%)', kind: 'bet' }],
      players: [{ hands: THEIRS.map(([c1, c2]) => ({ c1, c2, reach: 1 })) }, { hands: BET.map(([c1, c2], i) => ({ c1, c2, reach: 1, strategy: [[0.5, 0.5], [0.9, 0.1], [0, 1]][i] })) }],
    },
    positions: ['BB', 'BTN'], player: 1, path: [{ type: 'action', index: 0 }], serverLevel: AGAINST_LEVEL,
    mode: 'why', handsTab: 'why', filterCats: new Set(), actionFilter: null, pendingLockEdits: 0,
    cats: [THEIRS, BET].map(list => list.map(c => classify(board, ...c, 0.5))),
    handIdx: [THEIRS, BET].map(list => new Map(list.map((c, i) => [comboIndex(...c), i]))),
    cells: Array.from({ length: 169 }, () => { const cell = new El('div'); cell.className = 'cell'; grid.append(cell); return cell; }),
    gridShows: () => true,
    renderActions() {}, renderMatrix() {}, renderLegend() {}, renderHandsPanel() {},
  });
  // the split of WHY: every hand's bet is called by worse and costs what would have paid more after a check
  const list = byPart => PARTS.map(n => byPart[n] || 0);
  const split = {
    base: 0, target: 1, aside: false, river: false, parts: PARTS, groups: [],
    hands: BET.map(([c1, c2], i) => ({ c1, c2, combo: '', reach: 1, freq: [0.5, 0.1, 1][i], parts: list({ value: 4, lost: -1 }), who: PARTS.map(() => []) })),
  };
  // against one 88 the calls are 99, against the other AKo
  const lists = ([c1]) => ({ opp, from: from({ value: c1 === BET[0][0] ? [cell('99'), 4000] : [cell('AKo'), 5000], lost: [cell('JJ'), 1000] }) });
  const asked = [];
  let slow = 0, answer = b => ({ hands: b.hands.map(lists) });
  globalThis.fetch = async (url, opts) => {
    const b = opts.body && JSON.parse(opts.body);
    if (url === '/api/why') return { ok: true, status: 200, json: async () => split };
    assert.equal(url, '/api/why/against');
    asked.push(b);
    await wait(slow);
    const got = answer(b);
    return got ? { ok: true, status: 200, json: async () => got } : { ok: false, status: 409, text: async () => 'WHY has to work this decision out first' };
  };
  const again = async () => { page.dropWhy(); page._whyAsk = null; await page.loadWhy(page.whyKey()); assert.ok(page.whyReady()); asked.length = 0; };
  const rest = 170;   // longer than the pointer has to rest on a hand
  const show = label => { const [, n] = at(label); page.showHandPop(Math.floor(n / 13), n % 13, page.cells[n]); return page.handPop; };
  const chart = () => page.handPop.querySelector('.why-vs');
  const key = () => page.handPop.querySelectorAll('.why-vs .k span').map(words);
  assert.equal(cellInfo(Math.floor(at('88')[1] / 13), at('88')[1] % 13).label, '88');

  // at once the block with a line of words, then the chart: the two 88 weighed by how often they bet
  await again();
  const pop = show('88');
  assert.ok(pop.classList.contains('vs'));
  assert.match(words(chart()), /Working out which of BB’s hands each line is about…$/);
  assert.equal(asked.length, 0, 'not before the pointer has rested on the hand');
  await wait(rest);
  assert.deepEqual(asked, [{ path: page.path, target: 1, hands: BET.slice(0, 2), groups: page.cats[0].map(storyGroup) }], 'its combos, with the labels WHY was asked with');
  const [value, lost] = key().filter((_, n) => n % 2 === 0), shares = key().filter((_, n) => n % 2);
  assert.deepEqual([value, lost], ['Value', 'Loses action']);
  // five sixths of 40%, and one sixth of 50%
  assert.deepEqual(shares, ['42%', '10%', '48%']);

  // once more on the same hand: it is there at once, and the server is left alone
  page.hideHandPop();
  assert.equal(page.popCell, null);
  show('88');
  assert.deepEqual(key().filter((_, n) => n % 2), shares);
  await wait(rest);
  assert.equal(asked.length, 1);

  // the pointer crosses a hand on its way to another: only that one is asked about
  await again();
  show('88');
  show('AKo');
  await wait(rest);
  assert.deepEqual(asked.map(b => b.hands), [[BET[2]]]);
  assert.equal(key().length, 6);

  // to and fro between two hands: asked once, about the one it stays on
  await again();
  for (const label of ['88', 'AKo', '88']) show(label);
  await wait(rest);
  assert.deepEqual(asked.map(b => b.hands), [BET.slice(0, 2)]);

  // away and back while the answer is on its way: asked once, drawn when it is in
  await again();
  slow = 200;
  show('88');
  await wait(rest);
  page.hideHandPop();
  show('AKo');
  show('88');
  await wait(rest);
  assert.equal(asked.length, 1);
  assert.equal(key().length, 6);

  // an answer for a hand that is no longer under the pointer does not bring its popup back
  await again();
  show('88');
  await wait(rest);
  page.hideHandPop();
  await wait(slow + 40);
  assert.ok(page.handPop.classList.contains('hidden'));
  slow = 0;

  // no answer, and an answer without this hand: words in place of the chart
  for (const none of [() => null, b => ({ hands: b.hands.map(() => null) })]) {
    answer = none;
    await again();
    show('88');
    await wait(rest);
    assert.match(words(chart()), /Which hands these are could not be worked out here\.$/);
    assert.equal(chart().querySelectorAll('i.no').length, 169);
    show('88');
    await wait(rest);
    assert.equal(asked.length, 1, 'not asked again and again');
  }

  // where the popup has no chart: an older server, and a phone
  await again();
  page.serverLevel = AGAINST_LEVEL - 1;
  assert.ok(!show('88').classList.contains('vs') && !chart());
  page.serverLevel = AGAINST_LEVEL;
  const wide = globalThis.matchMedia;
  globalThis.matchMedia = () => ({ matches: true });
  assert.ok(!show('88').classList.contains('vs') && !chart());
  globalThis.matchMedia = wide;
  await wait(rest);
  assert.equal(asked.length, 0);

  // a window too short for it under the lines: beside them, or no chart where the panel is narrow
  const box = page.handPop.getBoundingClientRect, low = document.documentElement.clientHeight;
  let beside = 0;   // how far below the window it ends with the chart beside the lines
  page.handPop.getBoundingClientRect = () => ({ ...box.call(page.handPop), top: 8, bottom: low + (page.handPop.classList.contains('side') ? beside : 1) });
  page.handPop.offsetWidth = 720;
  panel.clientWidth = 800;
  assert.ok(show('88').classList.contains('side') && !page.handPop.classList.contains('bare'));
  panel.clientWidth = 700;
  assert.ok(show('88').classList.contains('bare') && !page.handPop.classList.contains('side'));
  panel.clientWidth = 800;
  beside = 9;
  assert.ok(show('88').classList.contains('bare') && !page.handPop.classList.contains('side'), 'cut off there too');
  page.handPop.getBoundingClientRect = box;
  assert.ok(!show('88').classList.contains('side') && !page.handPop.classList.contains('bare'), 'and as before where it fits');
  page.hideHandPop();
}

console.log('why_against: ok');
