// The bet and raise sizes of a spot for three or four players. They share one
// menu, or each seat has its own. A spot request carries the first as `sizes`
// (a row {bet, raise} per street) and the second as `seat_sizes` (those rows
// for each seat, in the order they act), which four players send as `sizes` too.

/** The server level that knows `seat_sizes`; an older one refuses the spot. */
export const SEAT_SIZES_LEVEL = 42;

const row = r => ({ bet: (r?.bet || '').trim(), raise: (r?.raise || '').trim() });

/** The menu of each seat: a request of either form as a list for each seat of a
 *  row per street. One that is left out has no bets, a fourth street is not
 *  read: as the server takes them. */
export function seatMenus(spot) {
  const own = spot?.seat_sizes || (Array.isArray(spot?.sizes?.[0]) ? spot.sizes : null);
  return Array.from({ length: spot?.ranges?.length === 4 ? 4 : 3 }, (_, p) => {
    const rows = own ? own[p] : spot?.sizes;
    return [0, 1, 2].map(st => row(rows?.[st]));
  });
}

/** True when the seats do not all have the same sizes. */
export function menusDiffer(spot) {
  const [first, ...rest] = seatMenus(spot).map(m => JSON.stringify(m));
  return rest.some(m => m !== first);
}

/** The size fields of a request for three menus. Equal ones are the shared
 *  menu: it is the same game, and every server knows that form. */
export function sizeFields(menus) {
  const seat_sizes = menus.map(m => m.map(row));
  return menusDiffer({ seat_sizes }) ? { seat_sizes } : { sizes: seat_sizes[0] };
}

/** The sizes in the spot strip. `seq(rows, kind)` writes one row of a menu. */
export function multiwaySummary(spot, seats, seq) {
  const n = +spot.max_raises;
  const max = Number.isFinite(n) ? `max ${n} raise${n === 1 ? '' : 's'}` : '';
  const menus = seatMenus(spot);
  const parts = (rows, bet, raise) => {
    const bets = seq(rows, 'bet'), raises = seq(rows, 'raise');
    return [bets && `${bet} ${bets}`, raises && `${raise} ${raises}`].filter(Boolean);
  };
  const shown = menusDiffer(spot)
    ? menus.map((rows, p) => `${seats[p]} ${parts(rows, 'b', 'r').join(' ') || 'no bets'}`)
    : parts(menus[0], 'bet', 'raise');
  return [...shown, max].filter(Boolean).join(' · ');
}
