// REPORTS "New report" form: the words it shows about a run that has not
// started yet. No DOM here; tools/test_report_form.mjs.
//
// A report solves the spot in SETUP on many flops, one report at a time. The
// form says which spot that is, how long it will likely take (the server's
// guess from an earlier report: POST /api/reports/estimate) and, while a
// report runs, adds the new one to a queue (POST /api/reports/queue).

import { sideLabel } from './postflop_side_game.js';
import { positionLabel, spotSeats } from './positions.js';

const num = x => (Number.isFinite(+x) ? String(+(+x).toFixed(2)) : '?');

/** The spot a report would run, in one line: "BB vs BTN · pot 20.5 · stack 89.75 · 5% rake"
 *  (and " · side game" or " · 7-2 prize 25" for a spot with one). */
export function spotLine(spot) {
  if (!spot) return '';
  const rake = (+spot.rake_pct > 0 ? ` · ${num(spot.rake_pct)}% rake` : '') + (sideLabel(spot) && ` · ${sideLabel(spot)}`);
  if (Array.isArray(spot.ranges)) {
    const stacks = [...new Set((spot.stacks || []).map(num))].join(' / ');
    return `${spotSeats(spot).join(' · ')} · pot ${num(spot.starting_pot)} · stack${stacks.includes('/') ? 's' : ''} ${stacks}${rake}`;
  }
  const who = `${positionLabel(spot.positions, 0)} vs ${positionLabel(spot.positions, 1)}`;
  return `${who} · pot ${num(spot.starting_pot)} · stack ${num(spot.effective_stack)}${rake}`;
}

/** A length of time in words a person would say: "12 min", "1 h 20 min", "9 hours". */
export function durationWords(seconds) {
  const s = Number(seconds);
  if (!Number.isFinite(s) || s < 0) return '';
  if (s < 50) return 'under a minute';
  const min = Math.round(s / 60);
  if (min < 60) return `${min} min`;
  if (min < 600) {
    // to the nearest five minutes: an estimate is no more exact than that
    const rounded = Math.round(min / 5) * 5;
    const h = Math.floor(rounded / 60), m = rounded % 60;
    return m ? `${h} h ${m} min` : `${h} h`;
  }
  return `${Math.round(min / 60)} hours`;
}

/**
 * The form's time line from an estimate reply ({flops, estimate?: {seconds,
 * basis, from}}): {text, tip}, or null when the server has nothing to go by
 * (with three players that is said, since two-player reports do not count).
 */
export function estimateLine(reply, { three = false } = {}) {
  const e = reply?.estimate;
  if (three && reply && !e) {
    return {
      text: 'No earlier three-player report to judge the time by',
      tip: 'Three players take much longer than two. Once a flop is finished, the line under this form says how much time is left; STOP keeps the finished flops.',
    };
  }
  if (!e || !(e.seconds >= 0)) return null;
  const words = durationWords(e.seconds);
  if (!words) return null;
  const from = e.from ? `“${e.from}”` : 'an earlier report';
  if (e.basis === 'same') {
    return { text: `Takes about ${words}`, tip: `Going by ${from}, a report of this same spot on this PC.` };
  }
  return {
    text: `Takes roughly ${words}`,
    tip: `Going by ${from}, the newest report on this PC. It is another spot or another kind of run, so this is only a rough guide.`,
  };
}

/**
 * The warning before a report whose flops the graphics card cannot hold, from
 * POST /api/reports/card ({short: null | {over, flops, need_gb, card_gb,
 * free}}), or '' when they fit or the server cannot tell.
 */
export function cardWarning(reply) {
  const s = reply?.short;
  if (!s || !(s.over > 0)) return '';
  const one = s.flops === 1, all = s.over >= s.flops;
  const what = one ? 'This flop is' : all ? `All ${s.flops} flops are` : `${s.over} of ${s.flops} flops ${s.over === 1 ? 'is' : 'are'}`;
  const they = one || s.over === 1 ? 'It needs' : all ? 'They need' : 'Those need';
  const has = s.free ? `${num(s.card_gb)} GB is free` : `it has ${num(s.card_gb)} GB`;
  return `${what} too big for your graphics card and will be solved on the processor, which takes many times longer. ` +
    `${they} about ${num(s.need_gb)} GB of the card's memory; ${has}. Fewer bet sizes make a flop smaller.`;
}

/** One waiting report: "2 · BTN vs BB SRP · 95 flops · about 40 min". */
export function queueLine(entry, index) {
  const flops = `${entry.flops} flop${entry.flops === 1 ? '' : 's'}`;
  const kind = entry.kind === 'sweep' ? ' · best size' : '';
  const words = entry.estimate ? durationWords(entry.estimate.seconds) : '';
  const time = words ? ` · ${entry.estimate.basis === 'same' ? 'about' : 'roughly'} ${words}` : '';
  return `${index + 1} · ${entry.name} · ${flops}${kind}${time}`;
}

/** Time left on the running report, from its own pace so far; '' before the first flop is done. */
export function timeLeft(status) {
  if (!status || !(status.done > 0) || !(status.total > status.done)) return '';
  const words = durationWords((status.seconds / status.done) * (status.total - status.done));
  return words ? `${words} left` : '';
}

/** True when the server can queue reports (its status lists the queue). */
export const canQueue = status => Array.isArray(status?.queue);
