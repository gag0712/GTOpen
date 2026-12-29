// A PioSOLVER tree as a spot for SETUP.
//
// PioSOLVER keeps a tree as lines of "#Key#Value": what its Copy button puts
// on the clipboard, what its .txt files hold, and the head of the scripts it
// writes. The spot that comes out has the shape SETUP's own spots have
// (applySpotToSetup), and `notes` says in plain words what of the tree
// GTOpen does otherwise or leaves out.
//
// How the two build a tree from the same numbers was checked against the line
// list PioSOLVER itself wrote for a tree with two sizes, donk bets and
// all-ins: the same 408 bets and raises, but for the all-in threshold (it
// counts from the whole stack there, from the stack a street starts with
// here) and for its rounding of every bet to whole chips. That tree had no
// raise like 3x: see `times`.
// No DOM here; tools/test_pio_tree.mjs.

const STREETS = ['Flop', 'Turn', 'River'];
const RANKS = '23456789TJQKA';
const SUITS = 'cdhs';

/** True for text that holds a PioSOLVER tree (a range as text never does). */
export function isPioTree(text) {
  return /^\s*#Range[01]#/im.test(text || '') || /^\s*#(TreeBuilding|EffectiveStacks)#/im.test(text || '');
}

/** The "#Key#Value" lines; the last of a repeated key counts. */
function pioFields(text) {
  const out = new Map();
  for (const line of String(text).split(/\r\n|\r|\n/)) {
    const m = /^\s*#([^#]+)#(.*)$/.exec(line);
    if (m) out.set(m[1].trim().toLowerCase(), m[2].trim());
  }
  return out;
}

const yes = v => /^(true|1|yes)$/i.test(v || '');
const number = v => (v != null && v !== '' && Number.isFinite(+v) ? +v : null);
const plain = x => String(+(+x).toFixed(4));

function cards(text) {
  const list = (text || '').match(/[2-9TJQKA][cdhs]/gi) || [];
  const board = list.map(c => c[0].toUpperCase() + c[1].toLowerCase());
  const left = (text || '').replace(/[2-9TJQKA][cdhs]/gi, '').replace(/[\s,]/g, '');
  const sound = !left && new Set(board).size === board.length &&
    board.every(c => RANKS.includes(c[0]) && SUITS.includes(c[1]));
  return sound && board.length >= 3 && board.length <= 5 ? board : null;
}

/**
 * Read a tree. Returns {spot, notes}; throws an Error with a sentence for the
 * user when the text is not a tree, or not one a two-player flop, turn or
 * river solve can use.
 */
export function readPioTree(text) {
  if (!isPioTree(text)) throw new Error('This is not a PioSOLVER tree: it has no line that starts with #Range0# or #EffectiveStacks#.');
  const f = pioFields(text);
  const get = key => f.get(key.toLowerCase());
  const notes = [];
  if (/preflop/i.test(get('Type') || '')) throw new Error('This is a preflop tree. Setup takes trees that start on the flop, turn or river.');

  const pot = number(get('Pot')), stack = number(get('EffectiveStacks'));
  if (!(pot > 0)) throw new Error('The tree has no pot (#Pot#).');
  if (!(stack > 0)) throw new Error('The tree has no stacks (#EffectiveStacks#).');
  const oop = get('Range0'), ip = get('Range1');
  if (!oop || !ip) throw new Error(`The tree has no range for ${oop ? 'the player in position (#Range1#)' : 'the player out of position (#Range0#)'}.`);

  const spot = {
    range_oop: oop, range_ip: ip, starting_pot: pot, effective_stack: stack,
    rake_pct: 0, rake_cap: 0, allin_threshold: 67, add_allin: false, positions: null, icm: null,
  };
  const boardText = get('Board');
  const board = cards(boardText);
  if (board) spot.board = board.join('');
  else notes.push(boardText ? `The board “${boardText}” could not be read, so the one in Setup stays.` : 'The tree has no board, so the one in Setup stays.');
  const first = board ? board.length - 3 : 0; // streets before the board's are never played

  // sizes: percentages of the pot mean the same in both. A 3x does for the first
  // raise of a street; a re-raise PioSOLVER counts from what is left to call: its
  // manual has 50, 100, 200, 300, 500 for raises of 2x and 3x in turn, here they
  // are 50, 100, 300, 600, 1800.
  let times = '';
  const limit = number(get('AddAllinOnlyIfLessThanThisTimesThePot'));
  const allin = limit > 0 && 100 * stack / pot > limit ? `a${plain(limit)}` : 'a';
  const sizes = (raw, where, raise) => {
    const out = [];
    for (const token of (raw || '').split(/[\s,;]+/).filter(Boolean)) {
      const t = token.toLowerCase();
      const pct = /^(\d+(?:\.\d+)?)%?$/.exec(t), mult = /^(\d+(?:\.\d+)?)x$/.exec(t);
      if (/^(a|all-?in)$/.test(t)) out.push('a');
      // "Geometric betsize" in its manual is the same as here
      else if (/^[123]?e([1-9]\d*(\.\d+)?)?$/.test(t)) out.push(t);
      else if (pct && +pct[1] > 0) out.push(plain(pct[1]));
      else if (mult && raise && +mult[1] > 1) out.push(times = `${plain(mult[1])}x`);
      else notes.push(`${where}: the size “${token}” is one GTOpen does not have, so it was left out.`);
    }
    return out;
  };
  const noRaise = []; // where PioSOLVER is told not to 3-bet
  const side = (who, suffix, donks) => STREETS.map((street, k) => {
    const of = name => get(`${street}Config${suffix}.${name}`);
    const where = `${street}, ${who}`;
    if (k < first) return { bet: '', raise: '', donk: '' };
    // "Add all-in" adds one to the sizes there are: where none is set, its
    // manual says, there is no all-in either
    const all = yes(of('AddAllin')) ? [allin] : [];
    const row = (name, what) => (of(name) ? [...new Set([...sizes(of(name), `${where} ${what}`, what === 'raise'), ...all])].join(' ') : '');
    if (yes(of('Dont3bet'))) noRaise.push(`${street.toLowerCase()} (${who})`);
    return { bet: row('BetSize', 'bet'), raise: row('RaiseSize', 'raise'), donk: donks && k > first ? row('DonkBetSize', 'donk') : '' };
  });
  spot.oop = side('OOP', '', true);
  spot.ip = side('IP', 'IP', false);
  if (times) {
    notes.push(`Raises like ${times}: PioSOLVER counts a re-raise from what is left to call, GTOpen from the whole bet. ` +
      'The first raise of a street is the same, the re-raises after it are larger here.');
  }
  if (noRaise.length) notes.push(`PioSOLVER is told not to 3-bet on the ${noRaise.join(', ')}. GTOpen has no such rule, so the re-raise is in the tree.`);

  const threshold = number(get('AllinThreshold'));
  spot.allin_threshold = threshold > 0 && threshold <= 100 ? threshold : 100;
  if (spot.allin_threshold < 100 && first < 2) {
    notes.push(`All-in threshold ${plain(spot.allin_threshold)}%: PioSOLVER counts it from the whole stack, GTOpen from the stack a street starts with. ` +
      'A few big bets on later streets stay bets here that are all-in there. With 100 both build the same tree.');
  }

  const cut = number(get('Rake.Fraction'));
  if (cut > 0 && (get('Rake.Enabled') === undefined || yes(get('Rake.Enabled')))) {
    spot.rake_pct = +plain(cut <= 1 ? 100 * cut : cut);
    spot.rake_cap = number(get('Rake.Cap')) || 0;
  }

  // what a two-player spot of GTOpen has no place for
  const told = (key, words) => { if (yes(get(key))) notes.push(words); };
  told('ForceOOPBet', 'The first player is made to bet there. GTOpen lets every player check.');
  told('ForceOOPDonkBet', 'The first player is made to donk bet there. GTOpen lets every player check.');
  told('ForceIPBet', 'The player in position is made to bet there. GTOpen lets every player check.');
  told('ForceOOPCheckIPBet', 'The start of the hand is fixed there (check, then a bet). GTOpen lets both players choose.');
  told('UseUnifiedBetAfterRaise', 'One bet size after a raise is not carried over: the sizes of the street count.');
  told('UseUnifiedRaiseAfterRaise', 'One raise size after a raise is not carried over: the sizes of the street count.');
  told('MergeSimilarBets', 'Sizes close to each other are merged there. Here each of them is in the tree.');
  told('CapEnabled', 'The cap on raises is not carried over.');
  told('ICM.Enabled', 'The tournament payouts are not carried over. Set them under Pot & stack.');
  // version 3 writes both with a 2 behind
  if (get('RemovedLines') || get('RemovedLines_2')) notes.push('Lines taken out of the tree by hand are in it here.');
  if (get('ExtraLines') || get('ExtraLines_2')) notes.push('Lines added to the tree by hand are not carried over.');
  if (number(get('MinimumBetsize')) > 0) notes.push(`The smallest bet there (${get('MinimumBetsize')} chips) is not carried over.`);
  return { spot, notes };
}

/** What was opened, in one line: "Qh Qc 2c · pot 40 · stack 230". */
export function pioTreeLine(spot) {
  const board = spot.board ? `${spot.board.match(/.{2}/g).join(' ')} · ` : '';
  return `${board}pot ${plain(spot.starting_pot)} · stack ${plain(spot.effective_stack)}${spot.rake_pct > 0 ? ` · ${plain(spot.rake_pct)}% rake` : ''}`;
}
