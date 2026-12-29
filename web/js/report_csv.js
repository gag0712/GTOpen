// REPORTS "as CSV": the decision being read as a table for a spreadsheet.
// No DOM here; tools/test_report_csv.mjs.
//
// Two tables, both from numbers the report already holds:
//   flopsCsv    a line per flop: equity, EV and EQR of both players, how often
//               each action is taken
//   classesCsv  a line per kind of hand (the Hand classes view), on every flop
// Both begin with the flops taken together, pooled as the page pools them: a
// flop by how often it comes, a player by how much of the range gets here.
//
// Percentages are written as numbers from 0 to 100 and an EV in the pot's
// units. A number the report does not have is an empty field, never a 0.

import { MADE_LABELS, DRAW_LABELS, EQA_LABELS } from './classify.js';

const KINDS = [['made', 'Made hands', MADE_LABELS], ['draw', 'Draws', DRAW_LABELS], ['eqa', 'Equity', EQA_LABELS]];

const field = x => {
  const text = x == null ? '' : String(x);
  return /[",\r\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
};
const csv = lines => lines.map(line => line.map(field).join(',') + '\r\n').join('');
const round = (x, digits) => (Number.isFinite(x) ? +x.toFixed(digits) : null);
const pct = x => round(100 * x, 2);
const ev = x => round(x, 4);
/** "Ks8h4d" as "Ks 8h 4d". */
const cards = board => String(board).replace(/..(?=.)/g, '$& ');

/** Every action named on any of the flops, the largest bet first as on the page. */
function actionsOf(rows) {
  const out = [];
  for (const r of rows) for (const a of r.strat?.actions || []) if (!out.includes(a)) out.push(a);
  return out.reverse();
}
const freqOf = (strat, action) => {
  const i = strat ? strat.actions.indexOf(action) : -1;
  return i < 0 ? null : strat.freqs[i];
};

/** A running weighted mean that skips what is not there. */
function mean() {
  let sum = 0, weight = 0;
  return {
    add(x, w) { if (Number.isFinite(x) && w > 0) { sum += x * w; weight += w; } },
    get value() { return weight > 0 ? sum / weight : null; },
  };
}

/**
 * `rows`: the flops as the page holds them: `{ board, weight, pot,
 * exploit_pct, strat: { actor, actions, freqs, w } | null, players: [{ ev, eq,
 * eqr, w, hasEq }, ...] }`. `names`: the two players, first to act first.
 */
export function flopsCsv(rows, names) {
  const actions = actionsOf(rows);
  const head = ['Flop', 'Weight', 'Pot', ...names.flatMap(n => [`${n} equity %`, `${n} EV`, `${n} EQR %`]),
    ...actions.map(a => `${a} freq %`), 'Solved to % of pot'];
  const eq = p => (p.hasEq === false ? null : p.eq), eqr = p => (p.hasEq === false ? null : p.eqr);
  const all = names.map(() => ({ eq: mean(), ev: mean(), eqr: mean() })), freqs = actions.map(mean);
  let weight = 0;
  const pot = mean();
  const lines = rows.map(r => {
    const w = r.weight || 1;
    weight += w;
    if (r.pot > 0) pot.add(r.pot, w);
    r.players.forEach((p, i) => {
      if (p.out) return;   // folded by then, with three players
      const reach = w * (p.w ?? 1);
      all[i].eq.add(eq(p), reach); all[i].ev.add(p.ev, reach); all[i].eqr.add(eqr(p), reach);
    });
    actions.forEach((a, i) => freqs[i].add(freqOf(r.strat, a), w * (r.strat?.w ?? 1)));
    return [cards(r.board), w, r.pot > 0 ? round(r.pot, 4) : null, ...r.players.flatMap(p => (p.out ? [null, null, null] : [pct(eq(p) ?? NaN), ev(p.ev), pct(eqr(p) ?? NaN)])),
      ...actions.map(a => pct(freqOf(r.strat, a) ?? NaN)), round(r.exploit_pct ?? NaN, 3)];
  });
  const total = [`All ${rows.length} flops`, weight, round(pot.value ?? NaN, 4),
    ...all.flatMap(p => [pct(p.eq.value ?? NaN), ev(p.ev.value ?? NaN), pct(p.eqr.value ?? NaN)]), ...freqs.map(f => pct(f.value ?? NaN)), null];
  return csv([head, total, ...lines]);
}

/** True when these flops carry the Hand classes view's numbers. */
export const hasClasses = rows => rows.some(r => r.players.some(p => p.cats));

/** A line per flop, player and kind of hand. The same hand is in one line of
 *  each `Grouping`, so filter on one of them before adding lines up. */
export function classesCsv(rows, names) {
  const actions = actionsOf(rows);
  const head = ['Flop', 'Weight', 'Player', 'Grouping', 'Hand class', 'Share of range %', 'EV', 'Equity %', ...actions.map(a => `${a} freq %`)];
  const lines = [], pooled = new Map();
  let weight = 0;
  for (const r of rows) {
    const w = r.weight || 1;
    weight += w;
    r.players.forEach((p, i) => {
      const acts = r.strat && r.strat.actor === i ? r.strat : null;
      for (const [kind, title, labels] of KINDS) {
        const list = p.cats?.[kind] || [];
        const total = list.reduce((sum, c) => sum + c.w, 0);
        Object.values(labels).forEach((label, k) => {
          const c = list[k];
          if (!(c?.w > 0)) return;
          const freqs = actions.map(a => (acts && c.freqs ? freqOf({ actions: acts.actions, freqs: c.freqs }, a) : null));
          lines.push([cards(r.board), w, names[i], title, label, pct(c.w / total), ev(c.ev), pct(c.eq), ...freqs.map(f => pct(f ?? NaN))]);
          const key = `${i} ${kind} ${k}`;
          if (!pooled.has(key)) pooled.set(key, { i, kind, title, label, k, w: 0, ev: mean(), eq: mean(), freqs: actions.map(mean) });
          const sum = pooled.get(key), reach = w * c.w;
          sum.w += reach; sum.ev.add(c.ev, reach); sum.eq.add(c.eq, reach);
          freqs.forEach((f, n) => sum.freqs[n].add(f, reach));
        });
      }
    });
  }
  const order = KINDS.map(k => k[0]);
  const all = [...pooled.values()].sort((a, b) => a.i - b.i || order.indexOf(a.kind) - order.indexOf(b.kind) || a.k - b.k);
  const whole = new Map();
  for (const c of all) whole.set(`${c.i} ${c.kind}`, (whole.get(`${c.i} ${c.kind}`) || 0) + c.w);
  return csv([head, ...all.map(c => [`All ${rows.length} flops`, weight, names[c.i], c.title, c.label, pct(c.w / whole.get(`${c.i} ${c.kind}`)),
    ev(c.ev.value ?? NaN), pct(c.eq.value ?? NaN), ...c.freqs.map(f => pct(f.value ?? NaN))]), ...lines]);
}

/** A file name from the report's title, the line taken and what is in it:
 *  "BTN vs BB SRP - Check, Bet 3.3 33% - flops.csv". */
export function csvName(title, line, what) {
  const clean = s => String(s || '').replace(/[()]/g, '').replace(/[\\/:*?"<>|\x00-\x1f]+/g, ' ').replace(/\s+/g, ' ').trim();
  // room for a long name on every system, with the part that tells files apart kept
  const parts = [clean(title).slice(0, 80).trim() || 'report', clean(line).slice(0, 80).trim(), what].filter(Boolean);
  return `${parts.join(' - ')}.csv`;
}
