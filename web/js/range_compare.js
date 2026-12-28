// Browse's COMPARE tab: the players' ranges side by side at the node on
// screen. Each range's combos, EV, equity and EQR (the numbers of the cards
// beside the equity graph, so the two can never disagree), and how much of
// each range sits in each equity bucket. Arithmetic only; the page draws it.

import { EQA_LABELS, eqaKey } from './classify.js';

export const BUCKETS = Object.keys(EQA_LABELS);

/** What the whole pot is worth to player `p` at a node, in the units of the
 *  EVs: the pot, with tournament payouts the prize money winning it brings, with
 *  a side game or the seven-deuce prize the pot and what taking it brings there. */
export const potWorth = (view, p) => view.worth?.[p] ?? view.pot;

/** What EQR says, for a node's `view`. */
export const eqrTip = view => 'EQR = equity realization: EV as a fraction of ' +
  (!view.worth ? '(equity × pot)' : view.prize ? '(equity × what winning the pot is worth, the 7-2 prize included)'
    : view.side_game ? '(equity × what winning the pot is worth, the side game included)'
      : '(equity × what winning the pot is worth in prize money)') +
  '. Under 100% this range under-realizes its equity.';

/** What the EV row of the tab says, for a node's `view`. */
export const evWorthTip = view => {
  if (!view.worth) return 'What each range is worth here on average, in the same units as the pot. The bar is its share of the pot.';
  const what = view.prize ? 'What each range makes here on average, the 7-2 prize included'
    : view.side_game ? 'What each range makes here on average, the side game’s money included'
      : 'The prize money each range makes here on average, counted in chips';
  return `${what}: giving up is 0. The bar is its share of what winning the pot is worth.`;
};

/** One range in four numbers. `hands` are the node's hands of one player
 *  (`reach`, `ev`, `eq`, and `valid` when the server sends it), `pot` what the
 *  pot is worth to that player (`potWorth`). EV and equity weight a hand by
 *  reach x valid, the card-removal-adjusted mass of the other range, so the
 *  players' EVs add up to the pot; combos are reach alone. A number that
 *  cannot be worked out is null. */
export function rangeStats(hands, pot) {
  let combos = 0, ev = 0, evW = 0, eq = 0, eqW = 0;
  for (const h of hands || []) {
    combos += h.reach;
    const w = h.reach * (h.valid != null ? h.valid : 1);
    if (h.ev != null) { ev += h.ev * w; evW += w; }
    if (h.eq != null) { eq += h.eq * w; eqW += w; }
  }
  // (with four players the masses can be very small)
  const avgEv = evW > 0 ? ev / evW : null;
  const avgEq = eqW > 0 ? eq / eqW : null;
  const eqr = avgEv != null && avgEq > 1e-9 && pot > 0 ? avgEv / (avgEq * pot) : null;
  return { combos, ev: avgEv, eq: avgEq, eqr };
}

/** The share of a range in each equity bucket, by reach: the same numbers
 *  the FILTERS tab shows beside its equity rows. Null when the range is
 *  empty or no hand has an equity. */
export function bucketShares(hands) {
  const sums = Object.fromEntries(BUCKETS.map(k => [k, 0]));
  let total = 0, known = 0;
  for (const h of hands || []) {
    total += h.reach;
    if (h.eq == null) continue;
    known += h.reach;
    sums[eqaKey(h.eq)] += h.reach;
  }
  if (total <= 1e-12 || known <= 1e-12) return null;
  for (const k of BUCKETS) sums[k] /= total;
  return sums;
}

const most = xs => xs.reduce((m, x) => (x != null && x > m ? x : m), 0);
const part = (x, of) => (x != null && of > 1e-12 ? Math.max(0, Math.min(1, x / of)) : 0);

/** The rows of the tab. `players` holds each player's hands, or null for a
 *  player who is out of the hand; `pots` what the pot is worth to each
 *  (`potWorth`). Every row has one value per player (`vals`, null when
 *  unknown), a bar length per player from 0 to 1 (`fill`) and the index of the
 *  player with the largest value (`top`, -1 on a tie or with fewer than two
 *  values).
 *    combos and EQR: the bar is against the larger of the players' numbers;
 *    EV: against the pot; equity: against 100%;
 *    buckets: against the fullest bucket of any player, so the bars of
 *    different rows can be compared. */
export function compareRows(players, pots) {
  const stats = players.map((h, p) => (h ? rangeStats(h, pots[p]) : null));
  const shares = players.map(h => (h ? bucketShares(h) : null));
  const col = key => stats.map(s => (s ? s[key] : null));
  const row = (key, vals, of) => {
    const known = vals.filter(v => v != null);
    const best = most(vals);
    const lead = vals.map((v, p) => (v === best ? p : -1)).filter(p => p >= 0);
    return {
      key, vals,
      fill: vals.map((v, p) => part(v, Array.isArray(of) ? of[p] : of)),
      top: known.length > 1 && lead.length === 1 ? lead[0] : -1,
    };
  };
  const combos = col('combos').map((v, p) => (players[p] ? v : null));
  const eqr = col('eqr');
  const fullest = most(shares.flatMap(s => (s ? BUCKETS.map(k => s[k]) : [])));
  return {
    top: [
      row('combos', combos, most(combos)),
      row('ev', col('ev'), pots),
      row('eq', col('eq'), 1),
      row('eqr', eqr, most(eqr)),
    ],
    buckets: shares.some(Boolean)
      ? BUCKETS.map(k => ({ ...row(k, shares.map(s => (s ? s[k] : null)), fullest), label: EQA_LABELS[k] }))
      : [],
  };
}
