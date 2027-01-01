// What practice deals and how it grades (web/js/practice_deck.js):
// node tools/test_practice.mjs
import assert from 'node:assert/strict';
import {
  leadTo, answered, graded, gradeOf, worstOf, buttonsOf, question, storyOf, plainOdds, solveHand, preflopHand, endingOf,
  leakRound, mixRound, roundSum, roundRecord, spotWords, didThen, stepOf, solveNames, solveTurn, drillTitle, roughSolve, ROUGH_PCT,
} from '../web/js/practice_deck.js';
import { leaksOf } from '../web/js/hand_leaks.js';
import { replayFrames } from '../web/js/hand_replay.js';
import { timeline, sizedDecision } from '../web/js/hand_words.js';
import { decisionNotes, decisionRows, handPanel } from '../web/js/hand_panel.js';
import { moneyAt, oddsOf } from '../web/js/hand_odds.js';

const near = (a, b, what) => assert.ok(Math.abs(a - b) < 1e-6, `${what || ''} ${a} is not ${b}`);
const POS = ['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'], CO = 2, BB = 5;
// made up: the cutoff opens, the big blind 3-bets and bets twice
const JJ = {
  id: '1', date: '2026-12-18 19:20:00', n: 6, hero: CO, cards: ['Jh', 'Jd'], bb: 0.1, ante: 0, posts: [0, 0, 0, 0, 0.5, 1],
  seats: POS.map((pos, i) => ({ pos, stack: i === CO ? 100 : 105 })), board: ['Ks', '8s', '4d', 'Td', '7h'],
  pre: [{ p: 0, a: 'fold' }, { p: 1, a: 'fold' }, { p: CO, a: 'raise', to: 2.5 }, { p: 3, a: 'fold' }, { p: 4, a: 'fold' }, { p: BB, a: 'raise', to: 9 }, { p: CO, a: 'call', to: 9 }],
  flop: [{ p: BB, a: 'bet', to: 6.1 }, { p: CO, a: 'call', to: 6.1 }],
  turn: [{ p: BB, a: 'bet', to: 20.3 }, { p: CO, a: 'call', to: 20.3 }], river: [{ p: BB, a: 'check' }, { p: CO, a: 'check' }], end: { won: {} },
};
const TURN = {
  street: 1, board: ['Ks', '8s', '4d', 'Td'], pot: 51, chosen: 1, loss: 1.5, held: 1,
  actions: [{ kind: 'fold', label: 'Fold', amount: 0 }, { kind: 'call', label: 'Call', amount: 20.3 }, { kind: 'raise', label: 'Raise 55.9', amount: 55.9 }],
  freqs: [0.5, 0.47, 0.03], mine: [1, 0, 0], evs: [0, -1.5, -6.5], why: { parts: [] },
  whys: [{ base: 0, target: 1 }, { base: 1, target: 2 }],
};

// ------------------------------------------- a played hand, asked again --
const lead = leadTo(JJ, 3);
assert.deepEqual(lead.board, ['Ks', '8s', '4d', 'Td'], 'no card of a later street is given away');
assert.equal(lead.turn.length, 1);
assert.equal(lead.river.length, 0);
assert.equal(lead.end, null);
assert.equal(leadTo(JJ, 0).board.length, 0);
assert.equal(leadTo(JJ, 9), null);
assert.equal(question(lead), 'BB bets 20.3. Your move.');
assert.equal(question(leadTo(JJ, 0)), 'Folded to you. Your move.');
assert.equal(question(leadTo(JJ, 1)), 'BB raises to 9. Your move.');
assert.deepEqual(storyOf(lead).map(x => [x.street, x.pot, x.now]), [['pre', null, false], [0, 18.5, false], [1, 30.7, true]]);
assert.deepEqual(buttonsOf(lead, TURN).map(b => [b.word, b.amount, b.key]), [['FOLD', '', 'F'], ['CALL', '20.3', 'C'], ['RAISE TO', '55.9', 'R']]);
assert.match(plainOdds(lead, TURN)[0], /^Pot odds 28%/);
assert.match(plainOdds(lead, TURN)[1], /^MDF 60%/);
// a raise is measured by all the money the other player put in, not by what is
// left to call: 5 into 10, raised to 20, is 20 to win 15
{
  const raised = { id: '', n: 2, hero: 1, cards: ['As', 'Kd'], bb: 1, seats: [{ pos: 'BTN', stack: 100 }, { pos: 'BB', stack: 100 }], ante: 5, posts: [0, 0],
    board: ['7h', '2c', '2d'], pre: [], flop: [{ p: 1, a: 'bet', to: 5 }, { p: 0, a: 'raise', to: 20 }], turn: [], river: [], end: null };
  const d = { street: 0, actions: [{ kind: 'fold' }, { kind: 'call', amount: 20 }], evs: [0, 1], freqs: [0.5, 0.5] };
  assert.match(plainOdds(raised, d)[0], /^Pot odds 30%/);
  assert.match(plainOdds(raised, d)[1], /^MDF 43%/);
}

// the answer is the hand's last step, so the replay's table draws it
let hand = answered(lead, TURN, 1);
assert.deepEqual(hand.turn.at(-1), { p: CO, a: 'call', to: 20.3 });
near(replayFrames(hand).at(-1).stacks[CO], 100 - 9 - 6.1 - 20.3);
assert.equal(timeline(hand).at(-1).text, 'Call 20.3');
assert.equal(spotWords(hand), '3-bet pot, BB bets 20.3 into 30.7');
hand = answered(lead, TURN, 2);
assert.deepEqual(hand.turn.at(-1), { p: CO, a: 'raise', to: 55.9 });
// a raise of more than the stack is the stack
assert.deepEqual(answered(lead, { ...TURN, actions: [{ kind: 'raise', amount: 500 }] }, 0).turn.at(-1), { p: CO, a: 'raise', to: 84.9, allin: true });
assert.equal(lead.turn.length, 1, 'the question itself is left alone');
assert.equal(didThen(stepOf(JJ, 3)), 'called');
assert.equal(didThen(stepOf(JJ, 0)), 'raised to 2.5');

// ---------------------------------------------------------------- grading --
let g = graded(TURN, 1);
assert.equal(g.loss, 1.5); assert.equal(gradeOf(g), 'bg'); assert.equal(g.off, false);
assert.equal(g.whys.length, 2, 'the action taken at the table keeps every comparison');
g = graded(TURN, 0);
assert.equal(g.loss, 0); assert.equal(gradeOf(g), 'ok');
assert.equal(g.whys.length, 1); assert.equal(g.why, undefined);
// the range takes it 3% of the time: nothing behind it is solved, no price
g = graded(TURN, 2);
assert.equal(g.off, true); assert.equal(g.loss, null); assert.equal(gradeOf(g), 'sm');
// unless it was what the user did (the check solved it aside), ends the hand, or is in the mix of these cards
assert.equal(graded({ ...TURN, chosen: 2 }, 2).off, false);
// SIZES marks the answer, not what was done at the table
const SIZED = { ...TURN, chosen: 0, actions: [{ kind: 'check', amount: 0 }, { kind: 'bet', amount: 10 }, { kind: 'bet', amount: 30 }], sizes: { you: 0, rows: [{ to: 10 }, { to: 20 }] } };
assert.deepEqual([0, 1, 2].map(i => graded(SIZED, i).sizes.you), [0, 1, -1]);
assert.equal(graded({ ...TURN, ends: [true, false, true] }, 2).off, false);
assert.equal(graded({ ...TURN, mine: [0.5, 0, 0.5] }, 2).off, false);
const rareFold = { ...TURN, freqs: [0.02, 0.9, 0.08], evs: [0, -2.5, -3] };
assert.equal(graded(rareFold, 0).off, false, 'a fold always has its price');
assert.equal(graded(rareFold, 1).loss, 2.5);
assert.equal(decisionRows(graded(rareFold, 1)).at(-1)[3], 'best');
assert.equal(worstOf(['ok', 'bg', 'sm']), 'bg'); assert.equal(worstOf([]), '');
// a small mistake
assert.equal(gradeOf(graded({ ...TURN, evs: [0, -0.4, -6] }, 1)), 'sm');

// what the panel says of them
assert.match(decisionNotes(graded(TURN, 2)).join(' '), /has no price/);
assert.equal(decisionRows(graded(TURN, 2))[0][3], '—');
const MIXED = { ...TURN, mine: [0, 0.6, 0.4], freqs: [0.4, 0.4, 0.2], evs: [-2, 1, 1] };
assert.match(decisionNotes(graded(MIXED, 1)).join(' '), /none of them is a mistake/);
assert.equal(decisionNotes(graded(MIXED, 0)).join(' '), '', 'not under an action the solve never takes');

// ------------------------------------------------- a hand from the solve --
const deal = { hero: 1, cards: ['KsQs', 'AhJh'], positions: ['BB', 'BTN'], stack: 97.5, start: 5.5 };
const act = (street, player, chosen, ...actions) => ({ kind: 'action', street, player, chosen, actions: actions.map(([kind, amount]) => ({ kind, amount })) });
const steps = [
  act(0, 0, 0, ['check', 0]), act(0, 1, 1, ['check', 0], ['bet', 1.82]), act(0, 0, 1, ['fold', 0], ['call', 1.82]),
  { kind: 'card', card: '2c' },
  act(1, 0, 1, ['check', 0], ['bet', 6]), act(1, 1, 2, ['fold', 0], ['call', 6], ['raise', 95.68]), act(1, 0, 1, ['fold', 0], ['call', 95.68]),
];
hand = solveHand(deal, steps.slice(0, 5), ['Qs', 'Th', '6h', '2c']);
assert.equal(hand.hero, 0); assert.equal(hand.button, 0);
assert.deepEqual(hand.seats.map(s => s.pos), ['BTN', 'BB']);
let f = replayFrames(hand).at(-1);
near(f.pot + f.put[0] + f.put[1], 5.5 + 3.64 + 6); near(f.stacks[0], 97.5 - 1.82); near(f.stacks[1], 97.5 - 1.82 - 6);
assert.equal(question(hand), 'BB bets 6. Your move.');
assert.equal(storyOf(hand)[0].street, 0, 'nothing is said about before the flop');
// all-in and called: the end of the hand
const lastLead = hand, whole = solveHand(deal, steps, ['Qs', 'Th', '6h', '2c', '3d']);
const mine = answered(lastLead, { street: 1, actions: [{ kind: 'raise', amount: 95.68 }] }, 0);
assert.equal(mine.turn.at(-1).allin, true);
let end = endingOf(whole, deal, mine, { rake: 3, end: { kind: 'showdown', winner: 0, ranks: ['Pair', 'High Card'] } });
assert.equal(end.text, 'BB calls (all-in). BB wins 198 bb. BB had');
assert.deepEqual(end.cards, ['Ks', 'Qs']); assert.equal(end.rank, 'pair');
f = replayFrames(end.hand).at(-1);
assert.equal(f.end, true); near(f.won[1], 197.5); assert.deepEqual(f.shown[1], ['Ks', 'Qs']);
end = endingOf(lastLead, deal, lastLead, { end: { kind: 'fold', who: 0, winner: 1 } });
assert.match(end.text, /^BB folds and you win 9\.1 bb/);
assert.equal(endingOf(lastLead, deal, lastLead, { end: { kind: 'off' } }).hand, null);
// the user first to act, a spot with no names
hand = solveHand({ ...deal, hero: 0, positions: null }, [], ['Qs', 'Th', '6h']);
assert.equal(hand.hero, 1); assert.equal(hand.button, -1); assert.deepEqual(hand.cards, ['Ks', 'Qs']);
assert.equal(question(hand), 'Your move.');
assert.deepEqual(buttonsOf(hand, { street: 0, actions: [{ kind: 'check' }, { kind: 'bet', amount: 1.815 }, { kind: 'bet', amount: 4.125 }, { kind: 'bet', amount: 97.5 }] }).map(b => [b.word, b.tag, b.key]),
  [['CHECK', '', 'C'], ['BET', '33%', '1'], ['BET', '75%', '2'], ['ALL-IN', '', 'A']]);

// ----------------------------------------------- a spot with a side game --
{
  // the button gets 1.5 for this pot and pays 0.5 when the big blind takes it: 2 on top of the pot; the big blind 3
  const side = { ...deal, side_gains: [[2.5, -0.5], [-0.5, 1.5]] }, FCR = { street: 1, actions: [{ kind: 'fold' }, { kind: 'call', amount: 6 }], evs: [0, 1], freqs: [0.5, 0.5] };
  const h = solveHand(side, steps.slice(0, 5), ['Qs', 'Th', '6h', '2c']);
  assert.deepEqual(h.sideGains, [[1.5, -0.5], [-0.5, 2.5]], 'by the seats of the hand, not by who acts first');
  // 6 to call into 15.14: 15.14 + 6 + 2 for the side game
  assert.deepEqual(plainOdds(h, FCR), [
    'Pot odds 26%: 6 to call ÷ 23.1, the pot after your call and 2 for the side game.',
    'MDF 67%: how much of your range has to go on.',   // (9.14 + 3) ÷ (12.14 + 6)
  ]);
  assert.deepEqual(plainOdds(solveHand(deal, steps.slice(0, 5), ['Qs', 'Th', '6h', '2c']), FCR), [
    'Pot odds 28%: 6 to call ÷ 21.1, the pot after your call.', 'MDF 60%: how much of your range has to go on.',
  ]);
  // checked to: a bluff wins it too, and the note says why it needs so little
  const lead = solveHand(side, steps.slice(0, 1), ['Qs', 'Th', '6h']);
  assert.deepEqual(plainOdds(lead, { street: 0, actions: [{ kind: 'check' }, { kind: 'bet', amount: 5 }], evs: [0, 1], freqs: [0.5, 0.5] }), [
    'Bet 5: a bluff has to get a fold 40% of the time.', 'Winning this pot is worth 2 more to you than its chips: the side game is counted in.',
  ]);
  // the panel under the answer has the same sums
  const d = { street: 1, board: ['Qs', 'Th', '6h', '2c'], pot: 15.14, actions: [{ kind: 'fold', label: 'Fold', amount: 0 }, { kind: 'call', label: 'Call', amount: 6 }], freqs: [0.5, 0.5], mine: [0, 1], held: 1, evs: [0, 3], eq: 0.4, folds: [null, null], whys: [] };
  assert.match(oddsOf(answered(h, d, 1), timeline(h).length, graded(d, 1)).rows[0].text, /^6 to call ÷ \(15\.1 pot \+ 2 side game \+ 6 call\)/);
}

// with tournament payouts what a call or a bluff needs is counted in prize money, and
// where that was not kept the sums say that they are chips
{
  const spot = { icm: { payouts: [60, 40] } };
  const paid = { ...TURN, prices: { actions: [null, [24, 60], [60, 100]], faced: [22, 50] } };
  assert.deepEqual(plainOdds(lead, TURN, spot).map(x => x.split(':')[0]), ['Pot odds 28% in chips', 'MDF 60% in chips']);
  assert.deepEqual(plainOdds(lead, paid, spot), [
    'A call has to win 40%: 20.3 to call ÷ 71.3, the pot after your call, is 28% in chips, +12% for the prizes.',
    'MDF 56%: how much of your range has to go on (60% in chips, −4% for the prizes).']);
  const first = { ...lead, turn: [{ p: BB, a: 'check' }] };
  const bets = { street: 1, actions: [{ kind: 'check' }, { kind: 'bet', amount: 15.35 }], evs: [0, 1], freqs: [0.5, 0.5] };
  assert.deepEqual(plainOdds(first, bets, spot), ['Bet 15.4: a bluff has to get a fold 33% of the time, in chips.']);
  assert.deepEqual(plainOdds(first, { ...bets, prices: { actions: [null, [18, 48]] } }, spot),
    ['Bet 15.4: a bluff has to get a fold 38% of the time (33% in chips, +5% for the prizes).']);
}

// a prize for 7-2: only the winner's own cards say whether it is paid
{
  const seven_deuce = { gain: 25, pay: 5 }, FCR = { street: 1, actions: [{ kind: 'fold' }, { kind: 'call', amount: 6 }], evs: [0, 1], freqs: [0.5, 0.5] };
  const board = ['Qs', 'Th', '6h', '2c'], at = d => plainOdds(solveHand(d, steps.slice(0, 5), board), FCR);
  assert.deepEqual(at({ ...deal, seven_deuce }), at(deal), 'ace-jack wins no prize');
  assert.deepEqual(at({ ...deal, seven_deuce, cards: ['7d2d', '7h2h'] }), [
    'Pot odds 13%: 6 to call ÷ 46.1, the pot after your call and 25 for the side game.', 'MDF 60%: how much of your range has to go on.',
  ]);
  const ends = (cards, reply) => {
    const d = { ...deal, cards, seven_deuce };
    return endingOf(solveHand(d, steps.slice(0, 5), board), d, solveHand(d, steps.slice(0, 5), board), { end: reply }).text;
  };
  assert.equal(ends(['KsQs', '7h2h'], { kind: 'fold', who: 0, winner: 1 }), 'BB folds and you win 9.1 bb and 25 bb for 7-2. BB had');
  assert.equal(ends(['7s2s', 'AhJh'], { kind: 'fold', who: 1, winner: 0 }), 'BB takes the pot, 9.1 bb and 25 bb for 7-2, 5 of it yours. BB had');
  assert.equal(ends(['7s2s', 'AhJh'], { kind: 'showdown', winner: 1 }), 'You win 9.1 bb. BB had');
  assert.equal(ends(['7s2s', '7h2h'], { kind: 'showdown', winner: null }), 'You share the pot of 9.1 bb. BB had');
}

// ------------------------------------------- a solve with three players --
{
  const three = { hero: 2, cards: ['KsQs', 'AhJh', '7c7d'], positions: ['SB', 'BB', 'BTN'], stacks: [40, 97, 90], start: 30 };
  const FLOP = ['Qs', 'Th', '6h'];
  let line = [act(0, 0, 1, ['check', 0], ['bet', 15]), act(0, 1, 1, ['fold', 0], ['call', 15])];
  let h = solveHand(three, line, FLOP);
  // round the table: the last to act, then the others as they act
  assert.deepEqual(h.seats.map(s => [s.pos, s.stack]), [['BTN', 100], ['SB', 50], ['BB', 107]]);
  assert.deepEqual([h.n, h.hero, h.button, h.cards.join('')], [3, 0, 0, '7c7d']);
  let fr = replayFrames(h).at(-1);
  near(fr.pot + fr.put.reduce((a, b) => a + b), 60); assert.deepEqual(fr.stacks, [90, 25, 82]);
  assert.equal(question(h), 'SB bets 15, BB calls. Your move.', 'what both did, not only the last one');
  const D = { street: 0, board: FLOP, pot: 60, freqs: [0.6, 0.3, 0.1], mine: [0.5, 0.5, 0], held: 1, evs: [0, 0.01, -4], eq: 0.25, ends: [true, false, false], folds: [null, null, 0.2],
    actions: [{ kind: 'fold', label: 'Fold', amount: 0 }, { kind: 'call', label: 'Call', amount: 15 }, { kind: 'raise', label: 'All-in 90', amount: 90 }] };
  assert.equal(spotWords(answered(h, D, 1)), 'SB bets 15, BB calls', 'the pot has the call in it: not what the bet was made into');
  // the price of the call; MDF is one player's defending against one bettor
  assert.deepEqual(plainOdds(h, D), ['Pot odds 20%: 15 to call ÷ 75, the pot after your call.']);
  let o = oddsOf(answered(h, D, 1), 0, graded(D, 1));
  assert.deepEqual(o.rows.map(r => r.key), ['odds', 'eq', 'eqr', 'net'], 'no MDF against two');
  assert.match(o.rows[1].text, /against SB and BB at once/);
  // a fold after the bet leaves two players, but the bet was made against two
  h = solveHand(three, [line[0], act(0, 1, 0, ['fold', 0])], FLOP);
  assert.equal(question(h), 'SB bets 15, BB folds. Your move.');
  assert.equal(spotWords(answered(h, D, 1)), 'SB bets 15, BB folds');
  assert.equal(plainOdds(h, D).length, 1);
  o = oddsOf(answered(h, D, 1), 0, graded(D, 1));
  assert.ok(!o.rows.some(r => r.key === 'mdf') && o.rows.some(r => r.key === 'eqr'), 'against one player the equity can be realized again');
  // on the next street the two of them are alone, and MDF is back
  line = [line[0], act(0, 1, 0, ['fold', 0]), act(0, 2, 1, ['fold', 0], ['call', 15]), { kind: 'card' }, act(1, 0, 1, ['check', 0], ['bet', 20])];
  h = solveHand(three, line, [...FLOP, '2c']);
  assert.equal(question(h), 'SB bets 20. Your move.');
  assert.equal(plainOdds(h, { ...D, street: 1 }).length, 2);

  // a raise over a raise: its share of the pot is the same in the list and in the line
  {
    const steps = [act(0, 0, 0, ['check', 0]), act(0, 1, 1, ['check', 0], ['bet', 10]), act(0, 2, 1, ['fold', 0], ['call', 10]), act(0, 0, 2, ['fold', 0], ['call', 10], ['raise', 40])];
    const got = { ...D, pot: 90, actions: [{ kind: 'fold', label: 'Fold', amount: 0 }, { kind: 'call', label: 'Call', amount: 30 }, { kind: 'raise', label: 'Raise 97', amount: 97 }] };
    const { lead, d } = solveTurn({ ...three, hero: 1 }, steps, got);
    assert.equal(d.actions[1].amount, 40, 'as the two-player solve gives a call');
    const x = answered(lead, d, 2), e = timeline(x).at(-1);
    near(replayFrames(x).at(-1).share, 57 / 120);
    assert.equal(sizedDecision(graded(d, 2), e).actions[2].label, 'Raise 97 (48%)');
    assert.equal(solveTurn({ hero: 0, cards: ['KsQs', 'AhJh'], stack: 90, start: 30 }, [], got).d, got, 'two players: as it came');
  }

  // a bluff into two needs both to fold
  h = solveHand(three, [act(0, 0, 0, ['check', 0]), act(0, 1, 0, ['check', 0])], FLOP);
  assert.equal(question(h), 'SB checks, BB checks. Your move.');
  const B = { ...D, pot: 30, freqs: [0.5, 0.5], mine: [0.5, 0.5], evs: [5, 5], eq: 0.2, ends: [false, false], folds: [null, 0.3], actions: [{ kind: 'check', label: 'Check' }, { kind: 'bet', label: 'Bet 15 (50%)', amount: 15 }] };
  assert.match(plainOdds(h, B)[0], /^Bet 15: a bluff needs both players to fold 33% of the time/);
  const nine = { ...three, cards: ['KsQs', 'AhJh', '9c8c'] };
  h = solveHand(nine, [act(0, 0, 0, ['check', 0]), act(0, 1, 0, ['check', 0])], FLOP);
  o = oddsOf(answered(h, B, 1), 0, graded(B, 1));
  assert.match(o.head, /from both SB and BB/); assert.match(o.rows[0].text, /SB and BB both fold 30%/);
  // 40% of a pot three play for is more than a share of it: no bluff
  assert.equal(oddsOf(answered(h, B, 1), 0, graded({ ...B, eq: 0.4 }, 1)), null);
  // nobody can bluff a player who is all-in
  h = solveHand(nine, [act(0, 0, 1, ['check', 0], ['bet', 40]), act(0, 1, 1, ['fold', 0], ['call', 40]), act(0, 2, 1, ['fold', 0], ['call', 40]), { kind: 'card' }, act(1, 1, 0, ['check', 0])], [...FLOP, '2c']);
  assert.deepEqual(plainOdds(h, { ...B, street: 1 }), []);
  assert.equal(oddsOf(answered(h, { ...B, street: 1 }, 1), 1, graded({ ...B, street: 1 }, 1)), null);

  // a call on the river with a player behind it does not end the betting
  const R = { ...D, street: 2, freqs: [0.6, 0.02, 0.38], mine: [1, 0, 0] };
  assert.equal(graded(R, 1).off, true);
  assert.equal(graded({ ...R, ends: [true, true, false] }, 1).off, false);

  // a spot too big to price: the solve's own play is right, any other a miss with no price
  const big = { ...D, evs: null, unpriced: true };
  const [can, not] = [graded(big, 1), graded(big, 2)];
  assert.deepEqual([gradeOf(can), gradeOf(not), can.loss, not.loss, not.off], ['ok', 'sm', null, null, false]);
  assert.match(decisionNotes(not).join(' '), /too big to work out.*how often the solve makes it/);
  assert.ok(!decisionNotes(not).join(' ').includes('restart'));
  assert.ok(decisionRows(not).every(x => x[3] === '—'));
  h = solveHand(three, line.slice(0, 1).concat(act(0, 1, 1, ['fold', 0], ['call', 15])), FLOP);
  const say = i => { const x = answered(h, big, i), f = replayFrames(x).at(-1); return handPanel({ level: () => 43, fold: {} }).decision(x, f, { ...timeline(x).at(-1), d: graded(big, i) }, { what: '', fix: false }).say; };
  assert.match(say(1), /v ok">AS THE SOLVE/); assert.match(say(2), /v sm">NOT WITH THESE CARDS/);
  const s = roundSum([can, not].map(x => ({ grade: gradeOf(x), answers: [{ g: x, hand: answered(h, big, x.chosen), k: 0 }] })));
  assert.deepEqual([s.right, s.small, s.lost, s.off, s.bare, s.misses.length], [1, 1, 0, 0, 2, 1]);

  // how hands end: `won` by the order the players act
  const at = answered(h, D, 1);
  const whole = solveHand(three, [...line.slice(0, 1), act(0, 1, 1, ['fold', 0], ['call', 15]), act(0, 2, 1, ['fold', 0], ['call', 15]), { kind: 'card' }, act(1, 0, 1, ['check', 0], ['bet', 25]), act(1, 1, 0, ['fold', 0])], [...FLOP, '2c']);
  let e = endingOf(whole, three, at, { end: { kind: 'out' } });
  assert.equal(e.text, 'SB bets 25 (all-in), BB folds. You are out, and SB and BB play on. SB had');
  assert.deepEqual([e.cards.join(''), e.more.who, e.more.cards.join('')], ['KsQs', 'BB', 'AhJh']);
  assert.deepEqual(replayFrames(e.hand).at(-1).shown, [null, ['Ks', 'Qs'], ['Ah', 'Jh']]);
  e = endingOf(at, three, at, { end: { kind: 'showdown', won: [75, 14, 0], ranks: ['Pair', 'High Card', null] } });
  assert.equal(e.text, 'SB wins 75 bb, BB wins 14 bb. SB had'); assert.equal(e.rank, 'pair'); assert.equal(e.more.rank, 'high card');
  assert.deepEqual(e.hand.end.won, [0, 75, 14]);
  e = endingOf(at, three, at, { end: { kind: 'showdown', won: [30, 0, 30], ranks: [] } });
  assert.match(e.text, /^You and SB share the pot of 60 bb/);
  e = endingOf(at, three, at, { end: { kind: 'fold', won: [0, 0, 30], ranks: [] } });
  assert.match(e.text, /^You win 30 bb\. SB had/);
  for (const kind of ['off', 'blind']) assert.equal(endingOf(at, three, at, { end: { kind } }).hand, null);
  assert.deepEqual(solveNames(null, 3), ['P1', 'P2', 'P3']); assert.deepEqual(solveNames(['BB', ''], 2), ['BB', 'IP']);
}

// ------------------------------------------------------- before the flop --
const pf = {
  seat: 2, cards: 'AsKd', config: { positions: ['BTN', 'SB', 'BB'], stack: 100, posts: [0, 0.4, 1], ante: 0, bb_ante: 0.6 },
  history: [
    { kind: 'action', actor_pos: 'BTN', chosen: 1, actions: [{ kind: 'fold' }, { kind: 'raise', to: 2.5 }] },
    { kind: 'action', actor_pos: 'SB', chosen: 0, actions: [{ kind: 'fold' }, { kind: 'jam', to: 100 }] },
  ],
  decision: { street: 'pre', actions: [{ kind: 'fold' }, { kind: 'call' }, { kind: 'raise', to: 9 }, { kind: 'jam', to: 100 }] },
};
hand = preflopHand(pf);
f = replayFrames(hand).at(-1);
near(f.pot + f.put.reduce((a, b) => a + b), 0.6 + 2.5 + 0.4 + 1); near(f.stacks[2], 99);
assert.deepEqual(f.live, [true, false, true]);
assert.equal(question(hand), 'BTN raises to 2.5. Your move.');
assert.deepEqual(buttonsOf(hand, pf.decision).map(b => [b.word, b.amount, b.key]), [['FOLD', '', 'F'], ['CALL', '1.5', 'C'], ['RAISE TO', '9', 'R'], ['ALL-IN', '100', 'A']]);
assert.equal(spotWords(answered(hand, pf.decision, 1)), 'BTN raises to 2.5');
// a side game (the server sends its gains by seat): the big blind stands, so does the button
{
  const h = preflopHand({ ...pf, side_gains: [[1.5, -0.5, -0.5], [-1, 2, -1], [-0.5, -0.5, 1.5]] });
  assert.equal(moneyAt(answered(h, pf.decision, 1), 0).side, 2);
  assert.deepEqual(plainOdds(h, pf.decision), ['Pot odds 19%: 1.5 to call ÷ 8, the pot after your call and 2 for the side game.']);
  assert.deepEqual(plainOdds(hand, pf.decision), ['Pot odds 25%: 1.5 to call ÷ 6, the pot after your call.']);
  // seven-deuce: only their own 7-2 wins it, from the two others; where just those who stay in pay, nobody knows yet from whom
  const game = side_game => preflopHand({ ...pf, cards: '7c2c', config: { ...pf.config, side_game: { kind: 'seven_deuce', amount: 1.5, ...side_game } } });
  assert.deepEqual(plainOdds(game({}), pf.decision), ['Pot odds 17%: 1.5 to call ÷ 9, the pot after your call and 3 for the side game.']);
  for (const none of [game({ suited: false }), game({ everyone: false }), preflopHand({ ...pf, config: { ...pf.config, side_game: { kind: 'seven_deuce', amount: 1.5 } } })]) {
    assert.deepEqual(plainOdds(none, pf.decision), plainOdds(hand, pf.decision));
  }
}

// -------------------------------------------------------------- a round --
const rows = Array.from({ length: 30 }, (_, i) => {
  const h = { ...JJ, id: String(i) }, entries = timeline(h);
  entries[3].d = i % 3 ? { ...TURN } : { ...TURN, chosen: 0, loss: 0 };
  return { session: 's', hand: h, entries, any: true };
});
const { leaks } = leaksOf(rows);
assert.equal(leaks.length, 1);
let picks = leakRound(rows, leaks[0], { n: 20 });
assert.equal(picks.length, 20);
assert.equal(new Set(picks.map(x => x.id)).size, 20, 'no hand twice in a round');
assert.equal(picks.filter(x => x.f.loss > 0).length, 12, 'more mistakes than right ones');
// what was dealt before waits until the others are used up
const seen = new Set(picks.map(x => x.id));
picks = leakRound(rows, leaks[0], { n: 10, seen });
assert.equal(picks.filter(x => seen.has(x.id)).length, 0);
assert.equal(mixRound(rows, leaks, { n: 20 }).length, 20);
// a decision with one action, or one an old check gave no values, is not asked
assert.equal(leakRound(rows.map(r => ({ ...r, entries: r.entries.map(e => (e.d ? { ...e, d: { ...e.d, evs: null } } : e)) })), leaks[0]).length, 0);

const miss = answered(lead, TURN, 1), right = answered(lead, TURN, 0);
const item = (i, h) => { const gr = graded(TURN, i); return { grade: gradeOf(gr), was: 1.5, answers: [{ g: gr, hand: h, k: 3 }] }; };
const sum = roundSum([item(1, miss), item(1, miss), item(1, miss), item(0, right), { grade: '', was: 1.5, answers: [] }]);
assert.deepEqual([sum.done, sum.right, sum.small, sum.big], [4, 1, 0, 3]);
near(sum.lost, 4.5); near(sum.was, 6);
assert.equal(sum.misses.length, 3);
assert.match(sum.pattern, /^All 3 of your misses were calls/);
const rec = roundRecord({ id: 'a', at: 'x', kind: 'leak', title: 'T' }, sum);
assert.deepEqual([rec.hands, rec.right, rec.lost, rec.was], [4, 1, 4.5, 6]);
assert.equal(roundRecord({ id: 'a' }, roundSum([])).was, null);

// ------------------------------------------------- a drill's name, from Browse --
const at = (player, street, actions = [], chosen = null) => ({ kind: 'action', player, street, actions, chosen });
const acts = [{ kind: 'check', label: 'Check' }, { kind: 'bet', label: 'Bet 5 (50%)' }, { kind: 'raise', label: 'Raise 12.5' }, { kind: 'bet', label: 'All-in 20' }];
const names = ['BB', 'BTN'], drilled = (...h) => drillTitle(names, h);
assert.equal(drilled(at(0, 0, acts)), 'BTN vs BB, first to act on the flop');
assert.equal(drilled(at(0, 0, acts, 0), at(1, 0)), 'BTN vs BB, after a check');
assert.equal(drilled(at(0, 0, acts, 1), at(1, 0)), 'BTN vs BB, facing a bet of 5 (50%)');
assert.equal(drilled(at(0, 0, acts, 1), at(1, 0, acts, 2), at(0, 0)), 'BTN vs BB, facing a raise to 12.5');
assert.equal(drilled(at(0, 0, acts, 3), at(1, 0)), 'BTN vs BB, facing an all-in');
assert.equal(drilled(at(1, 0, acts, 0), { kind: 'card', card: '2c', street: 1 }, at(0, 1)), 'BTN vs BB, first to act on the turn', 'what was done on the flop is not faced on the turn');
// three players: two may have acted since, and a turn starts anew
{
  const seats = ['SB', 'BB', 'BTN'], three = (...h) => drillTitle(seats, h).replace('SB vs BB vs BTN, ', '');
  const menu = [{ kind: 'check', label: 'Check' }, { kind: 'bet', label: 'Bet 10 (50%)' }, { kind: 'raise', label: 'Raise 34' }, { kind: 'raise', label: 'All-in 90' }, { kind: 'fold', label: 'Fold' }, { kind: 'call', label: 'Call' }];
  const [CHECK, BET, RAISE, JAM, FOLD, CALL] = [0, 1, 2, 3, 4, 5], did = (p, i, street = 0) => at(p, street, menu, i);
  assert.equal(drillTitle(seats, [at(0, 0)]), 'SB vs BB vs BTN, first to act on the flop');
  assert.equal(three(did(0, CHECK), at(1, 0)), 'after a check');
  assert.equal(three(did(0, CHECK), did(1, CHECK), at(2, 0)), 'after two checks');
  assert.equal(three(did(0, BET), did(1, CALL), at(2, 0)), 'facing a bet of 10 (50%) from SB, BB called');
  assert.equal(three(did(0, CHECK), did(1, BET), did(2, FOLD), at(0, 0)), 'facing a bet of 10 (50%) from BB, BTN folded');
  assert.equal(three(did(0, BET), did(1, CALL), did(2, RAISE), at(0, 0)), 'facing a raise to 34 from BTN', 'the call before the raise is no part of what is faced');
  assert.equal(three(did(0, BET), did(1, JAM), at(2, 0)), 'facing an all-in from BB');
  assert.equal(three(did(0, CHECK), did(1, BET), did(2, FOLD), did(0, CALL), { kind: 'card', street: 1 }, at(0, 1)), 'first to act on the turn');
}
// a solve that was stopped early is marked before a hand is dealt from it
assert.match(roughSolve(3.214), /could still win 3\.2% of the pot .*Solve it on in Setup.*>rough solve</);
for (const fine of [ROUGH_PCT, 0.29, 0, null, undefined]) assert.equal(roughSolve(fine), '');

console.log('practice: ok');

import { namedLines, lineSpot, atTable, leftWords, sameFlopWords, flopWords } from '../web/js/practice_flops.js';
// ------------------------------------------- a new flop every hand --
{
  const config = { positions: ['CO', 'BTN', 'SB', 'BB'], stack: 100, posts: [0, 0, 0.5, 1], ante: 0 };
  const line = (seats, ...steps) => ({ path: steps.map((_, i) => i), share: 0.1, seats, steps: steps.map(([seat, kind, to = 0]) => ({ seat, kind, to })) });
  const lines = namedLines({ config, lines: [
    line([3, 1], [0, 'fold'], [1, 'raise', 2.5], [2, 'fold'], [3, 'call', 2.5]),
    line([3, 1], [0, 'fold'], [1, 'raise', 2.5], [2, 'fold'], [3, 'raise', 11], [1, 'call', 11]),
    line([3, 1], [0, 'raise', 2.5], [1, 'call', 2.5], [2, 'fold'], [3, 'raise', 13], [0, 'fold'], [1, 'call', 13]),
    line([3, 1], [0, 'fold'], [1, 'raise', 4], [2, 'fold'], [3, 'call', 4]),
    line([2, 3], [0, 'fold'], [1, 'fold'], [2, 'call', 1], [3, 'check']),
    line([2, 3], [0, 'fold'], [1, 'fold'], [2, 'call', 1], [3, 'raise', 4], [2, 'call', 4]),
  ] });
  assert.deepEqual(lines.map(l => l.name), ['BTN opens, BB calls', 'BB 3-bets, BTN calls', 'CO opens, BTN calls, BB 3-bets, BTN calls',
    'BTN opens to 4, BB calls', 'SB limps, BB checks', 'BB raises, SB calls']);
  assert.deepEqual(lines[0].names, ['BB', 'BTN'], 'first to act after the flop first');
  assert.deepEqual(namedLines(), [], 'an older server');

  // the hand of two at its whole table: the pot is that of the line, and the ending has its seats
  const [, bb3] = lines, two = { ...deal, positions: bb3.names, stack: 89, start: 22.5 }, flop = ['Qs', 'Th', '6h'];
  const table = atTable(solveHand(two, [act(0, 0, 1, ['check', 0], ['bet', 7])], flop), bb3);
  assert.equal(table.hero, 1); assert.deepEqual(table.cards, ['Ah', 'Jh']);
  f = replayFrames(table).at(-1);
  near(f.pot, 22.5); near(f.put[3], 7); near(f.stacks[3], 82); near(f.stacks[1], 89);
  assert.deepEqual(f.live, [false, true, false, true]);
  assert.equal(question(table), 'BB bets 7. Your move.');
  assert.equal(storyOf(table)[0].street, 'pre', 'a line of the Preflop Lab says how it came to the flop');
  const over = endingOf(solveHand(two, [], flop), two, { flop: [] }, { end: { kind: 'fold', who: 0, winner: 1 } });
  const ended = replayFrames(atTable(over.hand, bb3)).at(-1);
  near(ended.won[1], 22.5); assert.deepEqual(ended.shown, [null, null, null, ['Ks', 'Qs']]);
  assert.equal(atTable(hand, undefined), hand, 'a hand of the open spot stays at a table of two');

  const spot = lineSpot(bb3, { range_oop: 'AA', range_ip: 'KK', pot_bb: 22.5, eff_stack_bb: 89, rake_pct: 5, rake_cap: 2, icm: null, publication: {} }, { oop: [1], ip: [2] });
  assert.deepEqual(spot, { oop: [1], ip: [2], board: '', range_oop: 'AA', range_ip: 'KK', starting_pot: 22.5, effective_stack: 89, rake_pct: 5, rake_cap: 2, positions: ['BB', 'BTN'] });

  assert.deepEqual([3.2, 0.2, 59, 130, null].map(leftWords), ['about 3 s', 'about 1 s', 'about 59 s', 'about 2 min', '']);
  assert.equal(sameFlopWords({ left: 150 }, 25), 'Same flop, the next one is ready in about 2 min');
  assert.equal(sameFlopWords({ left: 20 }, 25), 'Same flop, the next one is ready soon');
  assert.match(sameFlopWords({ held: true }, 0), /waits for another solve/);

  // which kind of flop the loss was on
  const played = (board, loss) => ({ answers: [{ g: { ...TURN, loss, mine: null }, hand: { board: board.match(/../g) } }] });
  const other = [['Ks8d3c', 0], ['Qh9d2c', 0.2], ['Jc7d2s', 0], ['KdJs5c', 0]].map(([b, l]) => played(b, l));
  assert.equal(flopWords([...other, played('8h8c3d', 3), played('KhKc2d', 2)]), '5.0 bb of it went on paired flops, 2 of your 6 hands.');
  assert.equal(flopWords([...other, played('8h8c3d', 5), played('8h8c3d', 2)]), '', 'one flop says nothing about its kind');
  assert.equal(flopWords([...other.slice(1), played('8h8c3d', 3), played('KhKc2d', 2)]), '', 'too few hands');
}
