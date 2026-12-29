// node tools/test_pio_tree.mjs
import assert from 'node:assert/strict';
import { isPioTree, readPioTree, pioTreeLine } from '../web/js/pio_tree.js';

// as PioSOLVER writes one: every street and player with the same few keys
const tree = (over = {}) => {
  const base = {
    TreeBuilding: 'V2', Range0: 'AA:0.5,KK,AK,A5s:0.25', Range1: 'QQ,JJ,T9', Board: 'Qs Jh 2h', Pot: '40', EffectiveStacks: '230',
    AllinThreshold: '67', AddAllinOnlyIfLessThanThisTimesThePot: '300', MinimumBetsize: '0', UseUnifiedBetAfterRaise: 'False',
    ForceIPBet: 'False', ForceOOPBet: 'False', CapEnabled: 'False', RemovedLines: '', ExtraLines: '',
    'FlopConfig.BetSize': '30,60', 'FlopConfig.RaiseSize': '40', 'FlopConfig.AddAllin': 'False', 'FlopConfig.DonkBetSize': '',
    'TurnConfig.BetSize': '33.33 66.66', 'TurnConfig.RaiseSize': '50', 'TurnConfig.DonkBetSize': '30',
    'RiverConfig.BetSize': '65', 'RiverConfig.RaiseSize': '40', 'RiverConfig.AddAllin': 'True', 'RiverConfig.DonkBetSize': '65',
    'FlopConfigIP.BetSize': '30,60', 'FlopConfigIP.RaiseSize': '40', 'FlopConfigIP.Dont3bet': 'False',
    'TurnConfigIP.BetSize': '', 'TurnConfigIP.RaiseSize': '', 'RiverConfigIP.BetSize': '65', 'RiverConfigIP.RaiseSize': '40', 'RiverConfigIP.AddAllin': 'True',
    'Rake.Enabled': 'False', 'Rake.Fraction': '0', 'Rake.Cap': '0',
  };
  const all = { ...base, ...over };
  return Object.entries(all).filter(([, v]) => v !== null).map(([k, v]) => `#${k}#${v}`).join('\r\n');
};

// told apart from a range
assert.equal(isPioTree(tree()), true);
for (const text of ['AA,KK:0.5', '[50]AA[/50]', '', null, '# a comment\nAA']) assert.equal(isPioTree(text), false, String(text));

const { spot, notes } = readPioTree(tree());
assert.equal(spot.board, 'QsJh2h');
assert.equal(spot.range_oop, 'AA:0.5,KK,AK,A5s:0.25');
assert.equal(spot.range_ip, 'QQ,JJ,T9');
assert.deepEqual([spot.starting_pot, spot.effective_stack, spot.allin_threshold, spot.add_allin], [40, 230, 67, false]);
assert.deepEqual([spot.rake_pct, spot.rake_cap], [0, 0]);
// an all-in is added where PioSOLVER adds it, up to its share of the pot; no donk bet on the first street
assert.deepEqual(spot.oop, [
  { bet: '30 60', raise: '40', donk: '' },
  { bet: '33.33 66.66', raise: '50', donk: '30' },
  { bet: '65 a300', raise: '40 a300', donk: '65 a300' }]);
assert.deepEqual(spot.ip, [
  { bet: '30 60', raise: '40', donk: '' },
  { bet: '', raise: '', donk: '' },
  { bet: '65 a300', raise: '40 a300', donk: '' }]);
// the one thing this tree does otherwise is said
assert.equal(notes.length, 1);
assert.match(notes[0], /^All-in threshold 67%: PioSOLVER counts it from the whole stack/);
assert.equal(pioTreeLine(spot), 'Qs Jh 2h · pot 40 · stack 230');

// a limit the stacks never reach is a plain all-in; so is none at all
assert.equal(readPioTree(tree({ AddAllinOnlyIfLessThanThisTimesThePot: '1000000' })).spot.oop[2].bet, '65 a');
assert.equal(readPioTree(tree({ AddAllinOnlyIfLessThanThisTimesThePot: null })).spot.oop[2].bet, '65 a');
assert.equal(readPioTree(tree({ EffectiveStacks: '120' })).spot.oop[2].bet, '65 a', 'exactly the limit is within it');
// PioSOLVER adds one to the sizes there are: a row without any stays empty, one with only a size left out here does not. None twice
const bare = readPioTree(tree({ 'RiverConfig.BetSize': '', 'RiverConfigIP.RaiseSize': null, 'RiverConfig.RaiseSize': '20c', 'RiverConfig.DonkBetSize': '20c' })).spot;
assert.deepEqual([bare.oop[2], bare.ip[2]], [{ bet: '', raise: 'a300', donk: 'a300' }, { bet: '65 a300', raise: '', donk: '' }]);
assert.equal(readPioTree(tree({ 'RiverConfig.BetSize': '50 allin', AddAllinOnlyIfLessThanThisTimesThePot: '0' })).spot.oop[2].bet, '50 a');
// no donk size means no donk bet, an all-in one neither
assert.equal(readPioTree(tree({ 'RiverConfig.DonkBetSize': '' })).spot.oop[2].donk, '');

// a turn or river tree: earlier streets are never played, and the threshold is the same on the last street
const river = readPioTree(tree({ Board: 'QsJh2h 5c5d', 'FlopConfig.BetSize': '3e', AllinThreshold: '67' }));
assert.equal(river.spot.board, 'QsJh2h5c5d');
assert.deepEqual(river.spot.oop[0], { bet: '', raise: '', donk: '' });
assert.equal(river.spot.oop[2].donk, '', 'nobody bet before the first street');
assert.deepEqual(river.notes, []);
assert.deepEqual(readPioTree(tree({ AllinThreshold: '100' })).notes, []);
assert.equal(readPioTree(tree({ AllinThreshold: null })).spot.allin_threshold, 100);

// rake as a share, only when it is on
const raked = readPioTree(tree({ 'Rake.Enabled': 'True', 'Rake.Fraction': '0.05', 'Rake.Cap': '12' })).spot;
assert.deepEqual([raked.rake_pct, raked.rake_cap], [5, 12]);
assert.equal(pioTreeLine(raked), 'Qs Jh 2h · pot 40 · stack 230 · 5% rake');
assert.equal(readPioTree(tree({ 'Rake.Fraction': '0.05' })).spot.rake_pct, 0);

// a geometric size is the same in both
assert.deepEqual(readPioTree(tree({ AllinThreshold: '100', 'FlopConfig.BetSize': 'e, 33', 'TurnConfig.BetSize': '2e150', 'TurnConfigIP.RaiseSize': 'E' })).spot.oop.slice(0, 2).map(s => s.bet), ['e 33', '2e150']);
assert.equal(readPioTree(tree({ 'TurnConfigIP.RaiseSize': 'E' })).spot.ip[1].raise, 'e');

// a multiple is kept, and that its re-raises are not the same is said once; streets before the board's do not count
const times = readPioTree(tree({ AllinThreshold: '100', 'FlopConfig.RaiseSize': '3x', 'TurnConfigIP.RaiseSize': '40, 2.50x' }));
assert.deepEqual([times.spot.oop[0].raise, times.spot.ip[1].raise], ['3x', '40 2.5x']);
assert.equal(times.notes.length, 1);
assert.match(times.notes[0], /^Raises like 2\.5x: PioSOLVER counts a re-raise from what is left to call, .* larger here\.$/);
assert.deepEqual(readPioTree(tree({ Board: 'QsJh2h5c5d', 'FlopConfig.RaiseSize': '3x' })).notes, []);

// what is left out or different is said, once each
const said = readPioTree(tree({ AllinThreshold: '100', Board: 'Qs Qs 2h', 'FlopConfig.BetSize': '30 20c', 'FlopConfigIP.BetSize': '3x', 'FlopConfigIP.Dont3bet': 'True',
  ForceOOPBet: 'True', CapEnabled: 'True', RemovedLines: '0 12', ExtraLines: '0 99', MinimumBetsize: '5', 'ICM.Enabled': 'True' }));
assert.equal(said.spot.board, undefined);
assert.equal(said.spot.oop[0].bet, '30');
assert.equal(said.spot.ip[0].bet, '');
const has = re => assert.equal(said.notes.filter(n => re.test(n)).length, 1, String(re));
[/board “Qs Qs 2h” could not be read/, /Flop, OOP bet: the size “20c”/, /Flop, IP bet: the size “3x”/, /not to 3-bet on the flop \(IP\)\./, /first player is made to bet/,
  /cap on raises/, /taken out of the tree/, /added to the tree/, /smallest bet there \(5 chips\)/, /tournament payouts/].forEach(has);
assert.equal(said.notes.length, 10);

// PioSOLVER 3 has other names for the lines changed by hand (this is how 3.3 writes them), and two more rules
const third = readPioTree(tree({ AllinThreshold: '100', RemovedLines: null, ExtraLines: null, UseUnifiedBetAfterRaise: null, UseUnifiedRaiseAfterRaise: 'True',
  MergeSimilarBets: 'True', RemovedLines_2: 'Check, Bet 33, Call, Check, Bet 33\\\\0Bet 75, Call, Bet 33', ExtraLines_2: 'Check, Check, Bet 300, Raise 2.2x' })).notes;
assert.equal(third.length, 4);
[/^One raise size after a raise/, /^Sizes close to each other are merged there/, /taken out of the tree by hand/, /added to the tree by hand/].forEach(re => assert.equal(third.filter(n => re.test(n)).length, 1, String(re)));

// the same rule on several streets is one note
assert.match(readPioTree(tree({ AllinThreshold: '100', 'FlopConfigIP.Dont3bet': 'True', 'RiverConfigIP.Dont3bet': 'True', 'TurnConfig.Dont3bet': 'True' })).notes.join('|'),
  /^PioSOLVER is told not to 3-bet on the turn \(OOP\), flop \(IP\), river \(IP\)\. GTOpen has no such rule, so the re-raise is in the tree\.$/);

// not a tree, or not one for this page
const bad = (text, re) => assert.throws(() => readPioTree(text), re);
bad('AA,KK', /not a PioSOLVER tree/);
bad(tree({ Pot: '' }), /no pot/);
bad(tree({ EffectiveStacks: '0' }), /no stacks/);
bad(tree({ Range1: '' }), /player in position/);
bad(tree({ Range0: null }), /out of position/);
bad(tree({ Type: 'Preflop' }), /preflop tree/);

// a script PioSOLVER wrote starts with the same lines and goes on with commands
assert.equal(readPioTree(`${tree()}\nset_board QsJh2h\nadd_line 0 0 0 26`).spot.starting_pot, 40);

console.log('pio tree: ok');
