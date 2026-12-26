// RUN REPORT (web/js/reports.js) on the page's own index.html against a small
// server made up here: a double click is one report, not a second one under a
// name nobody gave it.
// node tools/test_report_run.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { El, reply, wait } from './mini_dom.mjs';

const lost = [];   // rejections nobody caught
process.on('unhandledRejection', e => lost.push(e));
const web = f => readFileSync(new URL(`../web/${f}`, import.meta.url), 'utf8');
document.body.innerHTML = web('index.html').replace(/^[\s\S]*<body[^>]*>|<\/body>[\s\S]*$|<script[\s\S]*?<\/script>/g, '');

// what this page needs beyond the small one
El.prototype.insertAdjacentElement = function (where, e) { if (where === 'beforebegin') this.before(e); else this.after(e); return e; };

const queued = [], asked = [];
let refuse = false, library = [];
globalThis.fetch = async (url, opt = {}) => {
  const path = String(url).split('?')[0];
  if (path === '/api/reports/queue') {
    const { name } = JSON.parse(opt.body);
    if (refuse) return reply(400, { error: 'not now' });
    queued.push(name);
    return reply(200, { ok: true, queued: queued.length > 1, position: queued.length - 1 });
  }
  if (path === '/api/reports/status') return reply(200, { running: queued.length > 0, name: queued[0], done: 0, total: 25, queue: [] });
  if (path === '/api/reports') return reply(200, library);
  if (path === '/api/version') return reply(200, { version: '1', server_level: 99 });
  return reply(404, { error: 'none' });
};
globalThis.confirm = text => { asked.push(text); return true; };

const { initReports } = await import('../web/js/reports.js');
// the same boxes as app.js gives it
const app = web('js/app.js'), from = app.indexOf('initReports({');
const els = Object.fromEntries([...app.slice(from, app.indexOf('toast,', from)).matchAll(/(\w+): \$\('([^']+)'\)/g)].map(m => [m[1], document.getElementById(m[2])]));
const spot = { board: '7h2c2d', starting_pot: 10, effective_stack: 95, range_oop: 'AA', range_ip: 'KK', oop: [], ip: [], positions: ['BB', 'BTN'] };
const failed = [];
initReports({ els, toast() {}, onError: (e, retry) => failed.push(retry), currentSpot: () => ({ ...spot }), villains: () => null, openInBrowse() {}, openLine() {} });
await wait(30);

// ----- two clicks, the second after the server has answered the first -----
els.name.value = 'my report';
els.run.click();
await wait(120);
assert.equal(els.name.value, '');
els.run.click();
await wait(120);
assert.deepEqual(queued, ['my report']);

// ----- the next report has other flops: it goes in at once -----
els.flops.value = els.flops.options.map(o => o.value).find(v => v !== els.flops.value);
els.name.value = 'the next one';
els.run.click();
await wait(60);
assert.deepEqual(queued, ['my report', 'the next one']);

// ----- without a name it gets the time on the user's clock -----
process.env.TZ = 'Asia/Seoul';   // half past six in the evening in London is the next day there
const real = Date.now;
Date.now = () => Date.UTC(2026, 11, 25, 18, 36);
globalThis.Date = class extends Date { constructor(...a) { super(...(a.length ? a : [Date.now()])); } };
els.flops.value = els.flops.options.map(o => o.value)[2];
els.run.click();
await wait(60);
assert.equal(queued.pop(), 'report 2026-12-26 0336');
Date.now = real;

// ----- a run that failed can be pressed again at once -----
library = [{ name: 'sizes', kind: 'sweep' }, ...[33, 75].map(size => ({ name: `sizes size ${size}`, kind: 'report', sweep_parent: 'sizes' })), { name: 'alone', kind: 'report' }];
els.name.value = 'a third';
els.flops.value = els.flops.options.map(o => o.value).findLast(v => v !== els.flops.value);
refuse = true;
els.run.click();
await wait(60);
assert.equal(failed.length, 1);
refuse = false;
failed[0]();
await wait(60);
assert.deepEqual(queued, ['my report', 'the next one', 'a third']);

// ----- a size run is written over with the reports of its sizes -----
asked.length = 0;
for (const name of ['Sizes', 'alone']) {
  els.name.value = name;
  els.flops.value = els.flops.options.map(o => o.value).find(v => v !== els.flops.value);
  els.run.click();
  await wait(60);
}
assert.deepEqual(asked, ['"sizes" already exists, with 2 size reports. Overwrite all of them?', '"alone" already exists — overwrite it?']);

assert.deepEqual(lost, []);
console.log('report run: ok');
process.exit(0);
