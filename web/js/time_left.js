// About how long a running solve still takes, in words.
// The server works it out at each accuracy check, from how fast the solve goes
// and how fast its number falls (`CheckPlan::ends`), and counts down in
// between. It is a guess, so the words are round.

/** "about 3 min left" for a status reply of a running solve, '' while nobody
 *  can say, when it is nearly done or when it is being stopped. */
export function solveLeft(st, stopping = false) {
  const s = st?.left_secs;
  if (st?.state !== 'running' || stopping || !(s >= 10)) return '';
  if (s < 45) return 'less than a minute left';
  if (s < 90) return 'about a minute left';
  const min = s / 60;
  if (min < 10) return `about ${Math.round(min)} min left`;
  if (min < 57.5) return `about ${5 * Math.round(min / 5)} min left`;
  const hours = min / 60;
  if (hours < 1.25) return 'about an hour left';
  if (hours < 9.75) return `about ${Math.round(hours * 2) / 2} hours left`;
  return hours < 48 ? `about ${Math.round(hours)} hours left` : 'days left';
}

/** The same behind a line of other facts. */
export function andLeft(st, stopping = false) {
  const text = solveLeft(st, stopping);
  return text && ` · ${text}`;
}
