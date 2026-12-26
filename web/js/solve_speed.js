// The SPEED box beside a solve. While a solve runs the page measures it between
// two looks at its status. A river is done before the second look, and a page
// that was opened later has not looked at all: then it is the average.
// Test: node tools/test_solve_speed.mjs

/** A speed as the box shows it. */
export const speedText = rate => (rate >= 10 ? rate.toFixed(0) : rate.toFixed(1));

/** Rounds a second over a finished solve, 0 when its status does not tell. With
 *  three players the server says it. With two the count of rounds goes on from
 *  one solve of a tree to the next, so only the first one tells. */
export function averageSpeed(st) {
  if (st.iters_per_sec > 0) return st.iters_per_sec;
  return st.solves === 1 && st.elapsed_secs > 0 ? st.iteration / st.elapsed_secs : 0;
}
