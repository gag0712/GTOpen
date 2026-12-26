// Browse while a solve is still running.
//
// Once a solve is close enough to read, the Setup/Solve Postflop page gives
// way to Browse and the solve goes on to its target underneath. The rules for
// when that may happen, the note over the grid and when the numbers are read
// again are here; app.js and browse.js only act on them.

/** Close enough to read, in percent of the pot. */
export const OPEN_AT = 1.5;
/** Nobody is taken off the page while they are using it: this long after the
 *  last click, key or scroll (ms). */
export const HANDS_OFF = 5000;
/** The page Browse may open from: the one the solve was started on. */
export const OPENS_FROM = 'setup';

/** How accurate what Browse shows is (% of the pot), null when this solve has
 *  nothing measured to show yet. The status keeps the last solve's figure
 *  until the first check of a new one, so `exploit_pct` alone would lie. */
export function shownPct(st) {
  const pct = st && 'shown_pct' in st ? st.shown_pct
    : st?.history?.length ? st.history[st.history.length - 1].exploit_pct : null;
  return Number.isFinite(pct) ? pct : null;
}

/**
 * What to do about opening Browse for the solve that is running:
 *  - 'open': now
 *  - 'wait': ask again at the next status
 *  - 'never': not for this solve any more
 * `target` is the solve's own aim (a coarser aim than OPEN_AT opens Browse
 * when it is met), `tab` the tab on screen, `busy` whether somebody is in the
 * middle of something there.
 */
export function openBrowse({ st, target, tab, busy }) {
  if (tab === 'browse') return 'never'; // there already: they know the way
  const running = st?.state === 'running';
  if (!running && st?.state !== 'done') return 'never'; // stopped or failed
  const pct = shownPct(st);
  const near = pct != null && pct <= Math.max(OPEN_AT, target > 0 ? target : 0);
  if (!near) return running ? 'wait' : 'never';
  if (tab !== OPENS_FROM) return 'never'; // they are somewhere else by choice
  if (busy) return running ? 'wait' : 'never';
  return 'open';
}

/** 0.84 as "0.84%", 3.27 as "3.3%", 41.8 as "42%". */
export function pctText(pct) {
  return `${pct.toFixed(pct < 1 ? 2 : pct < 10 ? 1 : 0)}%`;
}

/** The note over the grid while a solve runs; '' when there is none. `shown`
 *  is how accurate the solve was when the numbers on screen were read: null
 *  when that was before its first check, undefined when nobody knows. On a
 *  graphics card the solve is often further than what there is to read, and
 *  one that goes on from an earlier answer has nothing measured at first. */
export function liveNote(st, target, shown) {
  if (st?.state !== 'running') return '';
  const pct = [st.history?.at(-1)?.exploit_pct, shownPct(st), shown].find(Number.isFinite);
  if (pct == null) return 'The solve has just started, so these numbers mean little yet.';
  const aim = target > 0 && target < pct ? `, going on to ${pctText(target)}` : '';
  const move = shown === null ? 'The numbers on screen are from its start and mean little yet.'
    : shown > 1.5 * pct ? `The numbers on screen are from when it was at ${pctText(shown)}.`
      : pct > OPEN_AT ? 'The numbers still move a lot.' : 'The numbers still move a little.';
  return `Solved to ${pctText(pct)} of the pot so far${aim}. ${move}`;
}

/** Is it time to read the node on screen again? Only when the solve has been
 *  measured since (`pct` against `shown`), and never while a read is under way
 *  (`reading`): on a big flop one takes seconds. Reading may take no more than
 *  about a twentieth of the time, because it holds the solve up; a ninth while
 *  what is on screen is from the start or was four times as far off. A solve on
 *  a graphics card (`gpu`) goes on meanwhile, so there a third of the time, and
 *  from twice as far off. */
export function rereadDue({ pct, shown, now, last, took, reading, gpu }) {
  if (reading || pct == null || pct === shown) return false;
  const old = shown == null || shown >= (gpu ? 2 : 4) * pct;
  return now - last >= Math.max(3000, (!old ? 20 : gpu ? 2 : 8) * (took || 0));
}
