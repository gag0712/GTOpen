// node tools/test_lab_context.mjs
import assert from 'node:assert/strict';
import { labCandidates, findLabExport, labBrowseContext, labSegments } from '../web/js/lab_context.js';

// SETUP rewrites a range's text; here: upper case, no spaces
const setupText = async t => { if (t === 'bad') throw new Error('parse'); return t.replace(/\s+/g, '').toUpperCase(); };

const older = { name: 'BB vs CO · old', oop_pos: 'BB', ip_pos: 'CO', pot_bb: 5.5, eff_stack_bb: 97.5,
  range_oop: 'aa, kk', range_ip: 'qq', segments: [{ pos: 'CO', label: 'raise 2.5' }],
  villains: { oop: null, ip: { name: 'Maniac Alt', stats: {} } }, aggressor: 1, pot_type: 'srp' };
const newer = { ...older, name: 'BB vs CO · new', villains: { oop: null, ip: { name: 'Nit', stats: {} } } };
const other = { ...older, name: 'other', range_ip: 'jj' };
const three = { name: '3 players', positions: ['SB', 'BB', 'CO'], ranges: ['aa', 'kk', 'qq'], pot_bb: 8.004, stacks_bb: [97.5, 97.5, 40.126],
  villains: [null, { name: 'Nit', stats: {} }, null], aggressor: 2, pot_type: 'single_raised' };
const modelReq = { ranges: ['AA', 'KK', 'QQ'], starting_pot: 8, stacks: [97.5, 97.5, 40.13] };
// pot and stack narrow the list, and so does the number of players
assert.deepEqual(labCandidates([older, three], modelReq), [three]);
assert.deepEqual(labCandidates([three], { ...modelReq, stacks: [97.5, 97.5, 40] }), []);
assert.deepEqual(labCandidates([three], { ...modelReq, ranges: ['AA', 'KK', 'QQ', 'JJ'], stacks: [97.5, 97.5, 40.13, 40] }), []);
const bad = { ...older, name: 'bad', range_oop: 'bad' };
const req = { range_oop: 'AA,KK', range_ip: 'QQ', starting_pot: 5.5000000001, effective_stack: 97.5 };

// pot and stack narrow the list; an export for three players never matches a spot for two
assert.deepEqual(labCandidates([three, older, other], req).map(s => s.name), ['BB vs CO · old', 'other']);
assert.deepEqual(labCandidates([older], { ...req, starting_pot: 6 }), []);
assert.deepEqual(labCandidates([older], { ...req, effective_stack: 100 }), []);
assert.deepEqual(labCandidates([older], { ranges: ['AA', 'KK', 'QQ'], starting_pot: 5.5 }), []);
assert.deepEqual(labCandidates(null, req), []);
assert.deepEqual(labCandidates([older], null), []);

// ranges are compared as SETUP writes them; the first (newest) match wins
assert.equal((await findLabExport([bad, other, newer, older], req, setupText)).name, 'BB vs CO · new');
assert.equal(await findLabExport([other, three], req, setupText), null);
assert.equal(await findLabExport([older], { ...req, range_ip: 'QQ,JJ' }, setupText), null);
assert.equal(await findLabExport([], req, setupText), null);
assert.equal(await findLabExport([older, { ...three, ranges: ['aa', 'kk', 'jj'] }, three], modelReq, setupText), three);

// Browse gets the line and the models, not the ranges. An export from before
// 1.104 names the models of two players oop and ip.
assert.deepEqual(labBrowseContext(older), { potBb: 5.5, effStackBb: 97.5,
  segments: older.segments, villains: [null, older.villains.ip], aggressor: 1, pot_type: 'srp' });
assert.deepEqual(labBrowseContext(three).villains, three.villains);
assert.equal(labBrowseContext(three).aggressor, 2);
assert.deepEqual(labBrowseContext({ pot_bb: 3, eff_stack_bb: 50 }),
  { potBb: 3, effStackBb: 50, segments: [], villains: null, aggressor: null, pot_type: null });

// three players: the three ranges, the pot and every stack, as SETUP writes them (to the cent)
const sent = { name: 'SB vs BB vs BTN', positions: ['SB', 'BB', 'BTN'], ranges: ['aa', 'kk, qq', 'jj'],
  pot_bb: 7.5, stacks_bb: [97.5, 97.5, 40.123], segments: [{ pos: 'BTN', label: 'Raise 2.5 bb' }] };
const req3 = { ranges: ['AA', 'KK,QQ', 'JJ'], starting_pot: 7.5, stacks: [97.5, 97.5, 40.12] };
assert.equal((await findLabExport([three, older, sent], req3, setupText)).name, 'SB vs BB vs BTN');
assert.equal(await findLabExport([sent], req, setupText), null);
assert.equal(await findLabExport([older, newer], req3, setupText), null);
assert.equal(await findLabExport([sent], { ...req3, starting_pot: 8 }, setupText), null);
assert.equal(await findLabExport([sent], { ...req3, stacks: [97.5, 90, 40.12] }, setupText), null);
assert.equal(await findLabExport([sent], { ...req3, stacks: undefined }, setupText), null);
assert.equal(await findLabExport([sent], { ...req3, ranges: ['AA', 'JJ', 'KK,QQ'] }, setupText), null, 'the seats count');
assert.equal(await findLabExport([{ ...sent, ranges: ['aa', 'bad', 'jj'] }], req3, setupText), null);
assert.deepEqual(labBrowseContext(sent).segments, sent.segments);
assert.equal(labBrowseContext(sent).villains, null);

// the line before the flop: who put money in; folds are left out, a straddler keeps the seat's shown name
assert.deepEqual(labSegments([{ pos: 'UTG', label: 'Straddle 2 bb', kind: 'straddle' }, { pos: 'CO', label: 'Fold', kind: 'fold' },
  { pos: 'BTN', label: 'Raise 5 bb', kind: 'raise', phrase: 'raise' }, { pos: 'BB', label: 'Call 4 bb', kind: 'call' }],
  pos => pos === 'UTG' ? 'UTG (straddle)' : pos),
[{ pos: 'UTG (straddle)', label: 'Straddle 2 bb' }, { pos: 'BTN', label: 'Raise 5 bb' }, { pos: 'BB', label: 'Call 4 bb' }]);
assert.deepEqual(labSegments([]), []);

console.log('lab context: ok');
