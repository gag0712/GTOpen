// Browse's COMPARE tab (web/js/range_compare.js): the ranges side by side.
// Its four top numbers are the ones of the cards beside the equity graph, and
// its equity buckets are the FILTERS tab's, so the test holds them to both.
import assert from 'node:assert/strict';
import { rangeStats, bucketShares, compareRows, potWorth, eqrTip, evWorthTip, BUCKETS } from '../web/js/range_compare.js';
import { evMode, viewMode, prizeMode, sameUnits } from '../web/js/postflop_ev.js';
import { classify, EQA_LABELS, eqaKey } from '../web/js/classify.js';
import { Browser } from '../web/js/browse.js';
import { cardFromString } from '../web/js/cards.js';

const near = (a, b, msg) => assert.ok(Math.abs(a - b) < 1e-9, `${msg}: ${a} vs ${b}`);
const hand = (reach, ev, eq, valid) => ({ reach, ev, eq, valid });

// ---- the bucket edges: the lower edge belongs to the bucket ----
assert.deepEqual(BUCKETS, ['eqa_90', 'eqa_80', 'eqa_70', 'eqa_60', 'eqa_50', 'eqa_25', 'eqa_0']);
for (const [eq, key] of [[1, 'eqa_90'], [0.9, 'eqa_90'], [0.8999, 'eqa_80'], [0.8, 'eqa_80'],
  [0.7, 'eqa_70'], [0.6, 'eqa_60'], [0.5, 'eqa_50'], [0.4999, 'eqa_25'], [0.25, 'eqa_25'],
  [0.2499, 'eqa_0'], [0, 'eqa_0']]) {
  assert.equal(eqaKey(eq), key, `equity ${eq}`);
}
{
  // the FILTERS tab's bucket of a hand is the same rule
  const board = ['Ts', '8s', '6s'].map(cardFromString);
  for (const eq of [0.05, 0.3, 0.55, 0.65, 0.75, 0.85, 0.95]) {
    assert.equal(classify(board, cardFromString('Ah'), cardFromString('Kd'), eq).eqa, eqaKey(eq));
  }
  assert.equal(classify(board, cardFromString('Ah'), cardFromString('Kd'), null).eqa, null);
}

// ---- one range in four numbers ----
{
  // EV and equity weight a hand by reach x valid, combos by reach alone
  const hands = [hand(1, 10, 0.8, 0.5), hand(3, 2, 0.4, 1)];
  const s = rangeStats(hands, 10);
  near(s.combos, 4, 'combos');
  near(s.ev, (10 * 0.5 + 2 * 3) / 3.5, 'EV');
  near(s.eq, (0.8 * 0.5 + 0.4 * 3) / 3.5, 'equity');
  near(s.eqr, s.ev / (s.eq * 10), 'EQR');
  // no `valid` from the server: a plain reach weight
  near(rangeStats([hand(1, 4, 0.5), hand(1, 6, 0.7)], 10).ev, 5, 'no valid');
  // nothing to work out is null, never NaN
  assert.deepEqual(rangeStats([], 10), { combos: 0, ev: null, eq: null, eqr: null });
  assert.equal(rangeStats([hand(1, null, 0.5)], 10).eqr, null, 'no EV: no EQR');
  assert.equal(rangeStats([hand(1, 3, 0.5)], 0).eqr, null, 'no pot: no EQR');
}
{
  // the cards beside the equity graph print these same numbers
  const hands = [[hand(2, 3, 0.45, 0.9), hand(1, 1, 0.2, 1)], [hand(4, 4, 0.6, 0.8)]];
  const el = { classList: { toggle() {} }, innerHTML: '' };
  Browser.prototype.renderEqStats.call({
    els: { eqStats: el }, view: { pot: 6, players: hands.map(h => ({ hands: h })) }, np: 2,
    everyPlayer: () => [0, 1], posLabel: p => ['BB', 'BTN'][p],
  });
  const s = rangeStats(hands[0], 6);
  assert.ok(el.innerHTML.includes(`${(s.eq * 100).toFixed(1)}%`), 'the card shows the equity');
  assert.ok(el.innerHTML.includes(`${Math.round(s.eqr * 100)}%`), 'and the EQR');
  assert.ok(el.innerHTML.includes(`>${s.combos.toFixed(1)}<`), 'and the combos');
  assert.ok(el.innerHTML.includes('(equity × pot)'));
}
{
  // with tournament payouts the EVs are prize money: EQR and the EV's bar go by
  // what the pot is worth to each player, not by its chips
  const view = { pot: 25, worth: [20, 15.5] };
  assert.deepEqual([potWorth(view, 0), potWorth(view, 1), potWorth({ pot: 25 }, 1)], [20, 15.5, 25]);
  assert.ok(eqrTip(view).includes('prize money') && !eqrTip({ pot: 25 }).includes('prize'));
  // a side game's money is no prize money: its own words
  assert.ok(eqrTip({ ...view, side_game: true }).includes('what winning the pot is worth, the side game included'));
  assert.ok(!eqrTip({ ...view, side_game: true }).includes('prize'));
  assert.ok(eqrTip({ ...view, prize: true }).includes('what winning the pot is worth, the 7-2 prize included'));
  const hands = [[hand(1, 5, 0.5, 1)], [hand(1, 7.75, 0.5, 1)]];
  const [, ev, , eqr] = compareRows(hands, [0, 1].map(p => potWorth(view, p))).top;
  near(eqr.vals[0], 0.5, 'EQR of the first');
  near(eqr.vals[1], 1, 'the second gets all of its share');
  near(ev.fill[0], 0.25, 'the bar, of what the pot is worth');
  near(ev.fill[1], 0.5, 'to each of them');
}
{
  // an EV counts from giving up, so it can be below 0: its bar is empty then
  const { top: [, ev, , eqr] } = compareRows([[hand(1, -0.12, 0.45, 1)], [hand(1, 0, 0.55, 1)]], [10, 10]);
  assert.deepEqual([ev.vals, ev.fill], [[-0.12, 0], [0, 0]]);
  near(eqr.vals[0], -0.12 / 4.5, 'EQR below 0');
}

// ---- what the EVs of a solve are counted in: the rule of TreeConfig::chip_ev ----
{
  const icm = (payouts, bounties) => ({ icm: { payouts, ...(bounties && { bounties }) } });
  const side = { side_gains: [[3, -3], [-3, 3]] }, seven = { seven_deuce: { gain: 15, pay: 5 } };
  for (const chips of [undefined, {}, icm([1]), icm([5, 0, 0]), icm([1], { paid: 0, seats: [3, 5] }), icm([1], { paid: 0.5, seats: [0, 0] })]) assert.equal(evMode(chips), null);
  const prizes = [icm([50, 50]), icm([50, 30, 20], { paid: 0.5, seats: [3, 5] }), icm([1], { paid: 0.5, seats: [3, 5] })];
  for (const spot of prizes) assert.equal(prizeMode(spot), evMode(spot));
  assert.deepEqual([side, seven].map(s => [!!evMode(s), prizeMode(s)]), [[true, null], [true, null]]);
  assert.ok(sameUnits({}, side) && sameUnits(seven, side) && sameUnits(prizes[0], prizes[1]) && !sameUnits({}, prizes[0]) && !sameUnits(prizes[0], seven));

  // a decision says it by its own reply, and the tiles of a hand and the rows of Compare tell it
  const views = [[{ pot: 10 }, null, /in the same units as the pot/], [{ pot: 10, worth: [8, 8] }, evMode(prizes[0]), /prize money/],
    [{ pot: 10, worth: [12, 12], side_game: true }, evMode(side), /side game/], [{ pot: 10, worth: [12, 12], prize: true }, evMode(seven), /7-2 prize/]];
  const acts = [{ kind: 'fold', label: 'Fold' }, { kind: 'call', label: 'Call' }], h = { ev: -0.12, evs: [0, -0.12], strategy: [0, 1] };
  for (const [view, mode, says] of views) {
    assert.equal(viewMode(view), mode);
    for (const val of [null, { mode: 'ev', color: () => null }]) {
      const html = Browser.prototype.handTile.call({ view }, h, 40, 42, true, [], acts, false, false, false, false, val);
      assert.match(html, says);
      if (val) assert.match(html, /Fold<\/span>[^]*>0\.00</);
      assert.match(html, /Call<\/span>[^]*>-0\.12</);
    }
    assert.match(evWorthTip(view), says);
  }
}

// ---- the share of a range in each bucket ----
{
  const hands = [hand(2, 0, 0.95), hand(1, 0, 0.9), hand(1, 0, 0.55), hand(4, 0, 0.1), hand(2, 0, 0.3)];
  const b = bucketShares(hands);
  near(b.eqa_90, 0.3, '90-100');
  near(b.eqa_50, 0.1, '50-60');
  near(b.eqa_25, 0.2, '25-50');
  near(b.eqa_0, 0.4, '0-25');
  near(b.eqa_80 + b.eqa_70 + b.eqa_60, 0, 'empty buckets are 0');
  near(BUCKETS.reduce((s, k) => s + b[k], 0), 1, 'the buckets are the whole range');
  // by reach, as the FILTERS tab counts: `valid` does not change a share
  near(bucketShares([hand(1, 0, 0.95, 0.1), hand(1, 0, 0.1, 1)]).eqa_90, 0.5, 'reach alone');
  assert.equal(bucketShares([]), null, 'an empty range');
  assert.equal(bucketShares([hand(1, 2, null)]), null, 'no equities');
  assert.equal(bucketShares([hand(0, 2, 0.5)]), null, 'nothing reaches the node');
}

// ---- the rows of the tab ----
{
  const a = [hand(3, 2, 0.4, 1), hand(1, 8, 0.95, 1)];
  const b = [hand(2, 6.5, 0.55, 1)];
  const { top, buckets } = compareRows([a, b], [10, 10]);
  assert.deepEqual(top.map(r => r.key), ['combos', 'ev', 'eq', 'eqr']);
  const [combos, ev, eq, eqr] = top;
  assert.deepEqual(combos.vals, [4, 2]);
  assert.deepEqual(combos.fill, [1, 0.5], 'combos: against the larger range');
  assert.equal(combos.top, 0);
  near(ev.vals[0], 3.5, 'EV of the first range');
  near(ev.fill[0], 0.35, 'EV: the bar is the share of the pot');
  near(ev.fill[1], 0.65, 'for both');
  assert.equal(ev.top, 1);
  near(eq.fill[0], eq.vals[0], 'equity: the bar is the equity');
  near(Math.max(...eqr.fill), 1, 'EQR: against the larger one');
  assert.deepEqual(buckets.map(r => r.key), BUCKETS);
  assert.deepEqual(buckets.map(r => r.label), BUCKETS.map(k => EQA_LABELS[k]));
  const by = Object.fromEntries(buckets.map(r => [r.key, r]));
  assert.deepEqual(by.eqa_90.vals, [0.25, 0]);
  assert.deepEqual(by.eqa_50.vals, [0, 1]);
  assert.deepEqual(by.eqa_25.vals, [0.75, 0]);
  // one scale for every bucket row: the fullest bucket of any player is a full bar
  assert.deepEqual(by.eqa_50.fill, [0, 1]);
  assert.deepEqual(by.eqa_25.fill, [0.75, 0]);
  assert.deepEqual(by.eqa_90.fill, [0.25, 0]);
  assert.equal(by.eqa_90.top, 0);
  assert.equal(by.eqa_80.top, -1, 'a tie has no larger side');
}
{
  // three players, one of them folded: its column is empty, nothing crashes
  const live = [hand(1, 3, 0.5, 1)];
  const { top, buckets } = compareRows([live, null, [hand(2, 6, 0.7, 1)]], [9, 9, 9]);
  assert.deepEqual(top[0].vals, [1, null, 2]);
  assert.deepEqual(top[0].fill, [0.5, 0, 1]);
  assert.equal(top[2].top, 2);
  assert.deepEqual(buckets.find(r => r.key === 'eqa_70').vals, [0, null, 1]);
}
{
  // no equities at all (a reply without them): the four rows, no buckets
  const { top, buckets } = compareRows([[hand(1, 2, null)], [hand(1, 3, null)]], [5, 5]);
  assert.deepEqual(top[2].vals, [null, null]);
  assert.equal(top[2].top, -1);
  assert.deepEqual(buckets, []);
}

console.log('range compare ok');
