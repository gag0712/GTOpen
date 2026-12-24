import assert from 'node:assert/strict';
import { quitGTOpen, initQuit, runningAsk, QUIT_ASK } from '../web/js/quit.js';
import { versionTip, initVersion, RESTART_TIP_INSTALLED, RELEASES_URL } from '../web/js/version.js';

const busy = Object.assign(new Error('still running: a postflop solve, a report'), { status: 409 });
const play = async (answers, server) => {
  const asked = [], sent = [];
  const ok = await quitGTOpen({
    ask: text => { asked.push(text); return answers.shift(); },
    quit: async force => { sent.push(force); server?.(force); },
  });
  return { ok, asked, sent };
};
const working = force => { if (!force) throw busy; };

// nothing runs: one question
assert.deepEqual(await play([true]), { ok: true, asked: [QUIT_ASK], sent: [false] });
assert.deepEqual(await play([false]), { ok: false, asked: [QUIT_ASK], sent: [] });
// a running solve is named and never ended without a second yes
let r = await play([true, false], working);
assert.deepEqual([r.ok, r.sent], [false, [false]]);
assert.match(r.asked[1], /a postflop solve, a report/);
r = await play([true, true], working);
assert.deepEqual([r.ok, r.sent], [true, [false, true]]);
assert.match(runningAsk(''), /a solve/);
// any other failure is told, not taken for a quit
await assert.rejects(play([true], () => { throw new Error('server unreachable'); }), /unreachable/);

// the button shows in an installed GTOpen only
const button = () => { const c = new Set(['hidden']); return { c, classList: { remove: x => c.delete(x) }, addEventListener() {} }; };
for (const [info, shown] of [[{ packaged: true }, true], [{ packaged: false }, false], [{}, false], [null, false]]) {
  const b = button();
  await initQuit({ button: b, info: Promise.resolve(info) });
  assert.equal(!b.c.has('hidden'), shown);
}

// the version tip and the restart note speak of the setup there, not of a pull
const info = { version: '1.0.0', date: '2026-11-18', packaged: true };
assert.ok(versionTip(info).includes(RELEASES_URL.replace('https://', '')));
assert.ok(!versionTip({ ...info, packaged: false }).includes('releases'));
const note = { dataset: {}, classList: { toggle() {} } };
await initVersion({ dataset: {} }, async () => info, note);
assert.equal(note.dataset.tip, RESTART_TIP_INSTALLED);
console.log('quit tests passed');
