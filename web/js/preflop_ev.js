// EV on the Preflop Lab's chart: what each hand makes at the decision on screen, in bb.
//
// The server works the values out for one decision at a time (POST /api/preflop/action-evs), so the
// chart is drawn first and asks for them afterwards. It answers with `evs`, what each action makes
// over the whole hand, and `zero`, what is left after giving the hand up now. A player reads from
// the decision on, so everything here is measured from that: a fold is 0, as on the Browse tab.
//
// No page elements in here (node tools/test_preflop_ev.mjs); preflop_lab.js draws.

import { RARE_STEP } from './preflop_reach.js';
import { either } from './palette.js';

/** The first server level that sends `zero` with the values. */
export const EV_LEVEL = 58;

/** An EV under this reads as nothing: it would round to 0.00. */
const NOTHING = 0.005;

/** "0.42", "-0.35", "12.3", "0": an EV in a cell of the chart. */
export function evText(ev) {
  const size = Math.abs(ev);
  return size < NOTHING ? '0' : ev.toFixed(size < 9.995 ? 2 : size < 99.95 ? 1 : 0);
}

/** The same in a tip, where there is room for the sign and every digit: "+0.42", "+12.31". */
export const evSigned = ev => (Math.abs(ev) < NOTHING ? '0' : `${ev > 0 ? '+' : ''}${ev.toFixed(2)}`);

/** What hand class `h` makes at the decision `view` shows: `acts` behind each action, and `ev` the
 *  way it plays here. null when the server has no value for it. */
export function handEv(view, values, h) {
  const zero = values.zero[h], evs = view.actions.map((_, a) => values.evs[a * 169 + h]);
  if (zero == null || evs.includes(null)) return null;
  const acts = evs.map(ev => ev - zero);
  return { acts, ev: acts.reduce((sum, ev, a) => sum + ev * view.strategy[a * 169 + h], 0) };
}

/** Whether the range takes an action too seldom for what comes after it to be solved: its EV is
 *  rough. A tip marks it with "~" and says why (ROUGH). */
export const isRough = action => !(action.freq >= RARE_STEP);
export const ROUGH = '~ = rough: hardly ever played here';

/** For HERO with TRUST THE READ under 100%: the play is for reads that may be wrong, the EV is not. */
export const AT_READS = 'against your reads, as if they were fully right';

/** "Raise 2 bb is best, 0.07 better than Call 1 bb": how close the two best actions of a hand are,
 *  by the numbers in its tip. `name(action)` words an action. '' when there are no two to compare. */
export function bestText(actions, acts, name) {
  const [best, next] = actions.map((a, k) => ({ a, ev: Number(acts[k].toFixed(2)) }))
    .filter(x => !isRough(x.a)).sort((x, y) => y.ev - x.ev);
  if (!next) return '';
  const by = best.ev - next.ev;
  return by < NOTHING ? `${name(best.a)} and ${name(next.a)} make the same`
    : `${name(best.a)} is best, ${by.toFixed(2)} better than ${name(next.a)}`;
}

/** The colour of an EV: grey for nothing, lime to green the more a hand makes, orange to red the
 *  more it loses, and pale while it is little. `most` is the largest EV on the chart. By its root,
 *  so that the hands that make a little still differ beside aces. In the second set of colors
 *  (palette.js) dark to light blue, and brown to orange. */
export function evColor(ev, most) {
  if (Math.abs(ev) < NOTHING) return '#3d434a';
  const t = Math.sqrt(Math.min(1, Math.abs(ev) / most)), full = Math.min(1, 7 * t);
  const hue = either(ev > 0 ? 70 + 62 * t : 28 - 28 * t, ev > 0 ? 207 : 29);
  const light = 27 + either(23 * full, ev > 0 ? 10 * full + 34 * t : 8 * full + 10 * t);
  return `hsl(${Math.round(hue)} ${Math.round(10 + 60 * full)}% ${Math.round(light)}%)`;
}

/** The legend of the EV view, as [colour or null, words]. `hands` is what `handEv` gave for each.
 *  `icm`: the game is played for prize money, `side`: it has a side game. `atReads`: say so (AT_READS). */
export function evLegend(view, hands, { icm, side, atReads } = {}) {
  const canFold = view.actions.some(a => a.kind === 'fold');
  return [
    [null, `colors and numbers = what the hand makes from here on, in bb${icm ? ' of prize money' : side ? ', the side game included' : ''}:`],
    [evColor(0), `0 = ${canFold ? 'folding now' : 'giving the hand up'}`],
    [evColor(1, 100), 'a little'],
    [evColor(1, 1), 'the most'],
    ...(hands.some(x => x?.ev <= -NOTHING) ? [[evColor(-1, 4), 'loses']] : []),
    ...(atReads ? [[null, `\u00b7 ${AT_READS}`]] : []),
    [null, '\u00b7 bar height = how much of the hand is still in the range \u00b7 dark = hand no longer in the range'],
  ];
}

/** Where the EV view stands at a decision: 'none' (it has none, so no switch), 'ready', or why the
 *  chart still shows the play: 'solving', 'unsolved', 'failed' or 'waiting'. */
export function evState(view, { level, charts, solving, unsolved, values, failed }) {
  if (charts || level < EV_LEVEL || view?.kind !== 'action' || view.strategy_note) return 'none';
  return solving ? 'solving' : unsolved ? 'unsolved' : values ? 'ready' : failed ? 'failed' : 'waiting';
}

/** The words beside the switch while EV is chosen and the chart shows the play. */
export const EV_WAIT = {
  waiting: 'Working out EV\u2026',
  solving: 'EV shows when the solve stops.',
  unsolved: 'No EV: this line is not solved.',
  failed: 'EV did not come through. Click EV to try again.',
};

/**
 * The values of the last few decisions. `ask(path)` fetches one; it brings null when the server
 * broke off for something more urgent. `clear()` when the game was solved on or changed: an answer
 * still on its way then belongs to the old one and is dropped.
 */
export function createEvStore(ask, keep = 12) {
  let kept = new Map(); // path -> { values, reply }
  return {
    /** The values of a decision if they are here. */
    at: path => kept.get(String(path))?.values,
    clear() { kept = new Map(); },
    /** Fetch the values of a decision, once however often it is asked for. */
    get(path) {
      const key = String(path), mine = kept;
      if (!mine.has(key)) {
        const entry = {};
        entry.reply = ask(path).then(values => {
          if (values) entry.values = values; else mine.delete(key);
          return values;
        }, e => { mine.delete(key); throw e; });
        mine.set(key, entry);
        if (mine.size > keep) mine.delete(mine.keys().next().value);
      }
      return mine.get(key).reply;
    },
  };
}
