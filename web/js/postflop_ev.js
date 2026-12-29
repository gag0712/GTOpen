// What the EVs of a solve are counted in. The open solve or the saved report
// says it, not SETUP, which may have changed since. Every EV is what a hand
// makes over giving up the pot, so a fold is 0 in all of them.
//   chips        null: EVs are chips, and their share of the pot says something
//   payouts      prize money, turned into big blinds (`prizes`)
//   side games   big blinds, with the money of the side game or of the
//                seven-deuce prize in them
// Pure: `node tools/test_range_compare.mjs`.

const ICM = {
  prizes: true, label: 'ICM EV', units: 'bb of prize money',
  what: 'EV is prize money here (ICM), counted in big blinds: what the hand makes over giving up the pot, so a fold is 0.',
};
const SIDE = {
  prizes: false, label: 'EV', units: 'bb, with the side game',
  what: 'EV is in big blinds, with the money of the side game in it. A fold is 0.',
};
const SEVEN_DEUCE = {
  prizes: false, label: 'EV', units: 'bb, with the 7-2 prize',
  what: 'EV is in big blinds, with the 7-2 prize in it. A fold is 0.',
};

/** What the EVs of `spot`'s solve are counted in (above). Payouts with one
 *  prize and no cash bounties are chips: as `TreeConfig::chip_ev` has it. */
export function evMode(spot) {
  if (spot?.seven_deuce) return SEVEN_DEUCE;
  if (spot?.side_gains) return SIDE;
  const icm = spot?.icm;
  if (!icm) return null;
  const b = icm.bounties;
  const bounty = b?.paid > 0 && b.seats?.some(x => x > 0);
  return icm.payouts?.length && icm.payouts.slice(1).every(x => x === 0) && !bounty ? null : ICM;
}

/** The same for a decision on the screen, from its `/api/node` reply. */
export const viewMode = view => (view?.prize ? SEVEN_DEUCE : view?.side_game ? SIDE : view?.worth ? ICM : null);

/** The mode of a spot whose EVs are prize money, else null: no sum in chips
 *  says what a call or a bluff needs there. */
export const prizeMode = spot => {
  const mode = evMode(spot);
  return mode?.prizes ? mode : null;
};

/** Whether the EVs of two solves can be held against each other: chips and
 *  prize money cannot. */
export const sameUnits = (a, b) => !!prizeMode(a) === !!prizeMode(b);
