// Browse's kept solve: how the solve on screen differs from one that was put
// aside (KEEP TO COMPARE, or a save; crates/server/src/kept.rs).
//
// Arithmetic and words only: what a hand of the CHANGES grid says, how often an
// action was taken before, and the line above the grid. browse.js draws them.
// node tools/test_kept.mjs

import { comboIndex, SUIT_GLYPH } from './cards.js';
import { pctText } from './live_solve.js';

/** The server level that came with it. */
export const KEPT_LEVEL = 99;
/** A smaller change is none: two solves of one spot differ by as much. */
const SMALL = 0.02;
/** A hand that gets here less often than this, next to the busiest one, has no
 *  play that a solve settled. */
const RARE = 0.02;

const num = x => String(Math.round(x * 100) / 100);
/** "SB", "SB and BB", "SB, BB and BTN". */
const list = names => names.join(', ').replace(/, ([^,]*)$/, ' and $1');

/** How often the busiest of these hands gets here. */
export const busiest = hands => hands.reduce((m, h) => Math.max(m, h.reach), 0);
/** Whether a hand gets here often enough for its play to mean something. */
export const comesHere = (reach, most) => reach > 1e-9 && reach >= RARE * most;

/** The server's answer for one decision (POST /api/kept/node), ready to look
 *  hands up in: `at` each player's hands by combo, `most` how often each
 *  player's busiest hand gets here, `gone` the actions only the kept solve has. */
export function readKept(reply) {
  const { view, same } = reply;
  if (!view) return reply;
  return {
    ...reply,
    at: view.players.map(p => new Map(p.hands.map(h => [comboIndex(h.c1, h.c2), h]))),
    most: view.players.map(p => busiest(p.hands)),
    gone: view.actions.map((_, j) => j).filter(j => !same.includes(j)),
  };
}

/** What these hands do together, each counted by how often it gets here: the
 *  share of each action. Null when none of them gets here. */
export function mix(hands) {
  let reach = 0;
  const sum = [];
  for (const h of hands) {
    if (!h.strategy) continue;
    reach += h.reach;
    h.strategy.forEach((s, k) => { sum[k] = (sum[k] || 0) + s * h.reach; });
  }
  return reach > 1e-9 ? sum.map(x => x / reach) : null;
}

/** The action whose share changed most: `{ k, by }`. `now` and `was` are the
 *  shares, `same` the place in the kept solve of each action here (null: it is
 *  new). `only`: this action, whatever the others did.
 *  An action only the kept solve has is never it. After a change of sizes it
 *  would be on every hand that bets, and what says something is what the hand
 *  does instead. */
export function mostChanged(now, was, same, only = null) {
  const all = now.map((f, k) => ({ k, by: f - (same[k] == null ? 0 : was[same[k]]) }));
  if (only != null) return all[only];
  // What one action loses another gains, so often two moved about as far: then
  // the one it takes more often now, and a grid of two actions reads "+" only.
  const up = all.reduce((a, b) => (b.by > a.by ? b : a));
  const down = all.reduce((a, b) => (b.by < a.by ? b : a));
  return up.by >= -down.by * 0.9 ? up : down;
}

/** "+23", "−8", '' for a change too small to mean anything. */
export function changeText(by) {
  return Math.abs(by) < SMALL ? '' : `${by > 0 ? '+' : '\u2212'}${Math.round(Math.abs(by) * 100)}`;
}

/** What a cell of the CHANGES grid says: `{ text, by }`, and for the player to
 *  act the action it is about (`k`). 'new' and 'gone' are hands that only one
 *  of the solves brings here, null is one that hardly gets here in either.
 *  `pairs`: its combos, `{ now, was }` each, null where a solve has none.
 *  `most`: `{ now, was }`, the busiest hand of each. `same`: see `mostChanged`;
 *  none for a player who does not act, whose change is in how often the hand
 *  gets here. */
export function cellChange(pairs, most, { same = null, only = null } = {}) {
  const side = key => {
    const hands = pairs.map(x => x[key]).filter(Boolean);
    return { reach: hands.reduce((sum, h) => sum + h.reach, 0) / Math.max(pairs.length, 1), mix: mix(hands) };
  };
  const now = side('now'), was = side('was');
  const here = comesHere(now.reach, most.now), there = comesHere(was.reach, most.was);
  if (!here && !there) return null;
  if (!same) return { text: changeText(now.reach - was.reach), by: now.reach - was.reach };
  if (!here || !there) return { text: here ? 'new' : 'gone', by: 0 };
  const c = mostChanged(now.mix, was.mix, same, only);
  return { ...c, text: changeText(c.by) };
}

/** The line above the grid. `at`: the last answer (`readKept`), with
 *  `differences` as soon as they are known. `back`: what to do where something
 *  else than the open solve is on screen ("Go back to the solve"). */
export function keptLine(kept, at, { on = true, back = '' } = {}) {
  const it = kept.save ? `the save \u201c${kept.save}\u201d` : 'the kept solve';
  if (!on) return 'A solve is kept. Press SHOW to see what changed.';
  if (back) return `${back} to compare with ${it} again.`;
  if (at?.unchanged) return 'This solve is kept. Change something (a lock, a size, a range) and solve again: every decision then shows what changed.';
  if (at?.note) return at.note;
  const all = at?.differences;
  if (!all) return `Reading ${it}\u2026`;
  if (!all.length) return `The same spot as ${it}: what changed comes from how close each was solved.`;
  const rest = all.length - 3;
  return `Different from ${it}: ${all.slice(0, 3).join(' \u00b7 ')}${rest > 0 ? ` \u00b7 ${rest} more` : ''}.`;
}

/** The tip of the line's info dot: what is different, all of it, and what the
 *  kept solve is of. */
export function keptTip(kept, at) {
  const all = at?.differences || [];
  const seats = kept.seats.filter(Boolean);
  const board = kept.board.match(/../g).map(c => c[0] + SUIT_GLYPH[c[1]]).join(' ');
  const words = [
    kept.save ? `The save \u201c${kept.save}\u201d:` : 'The kept solve:',
    seats.length ? `${board}, ${list(seats)}` : board,
    `pot ${num(kept.pot)}, ${kept.stacks.length > 1 ? 'stacks' : 'stack'} ${kept.stacks.map(num).join(', ')}`,
    ...kept.sizes,
    kept.locks ? `${kept.locks} lock${kept.locks > 1 ? 's' : ''}` : 'no locks',
    ...(kept.exploit_pct == null ? [] : [`solved to ${pctText(kept.exploit_pct)} of the pot`]),
  ];
  const mb = kept.mb < 1 ? 'under 1 MB' : `${Math.round(kept.mb)} MB`;
  return (all.length > 3 ? `Different now:\n${all.join('\n')}\n\n` : '') +
    `${words.join('\n')}\n\nIt is kept in memory (${mb}) until you drop it, keep another one or close GTOpen. It is not a save.`;
}
