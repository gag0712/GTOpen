// OTHER BET SIZES — Browse's box at a decision: solve on from here with other
// sizes for the player to act, compare them with the loaded solve, and show
// one of them on the same page (browse.js `showSizes`), with one step back.
//
// The ranges that get to the decision stay as in the solve, so this compares
// sizes at this decision. It says nothing about how exploitable the whole
// game would be with them, and the box says so.
//
// On the turn and the river an open box compares the usual sizes by itself
// when a decision takes only a moment (the server knows: `by_itself`).

import { api } from './api.js';

const esc = s => String(s).replace(/[&<>"']/g, c =>
  ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

/** What the box compares until something else is typed, % of the pot. */
export const USUAL = '25 33 50 75 125';
/** Rest on a decision this long before the box starts by itself (ms). */
const REST = 700;
const STORE = 'gtopen.sizesOpen';

/** What was typed as menus, one solve each: a space or a comma parts them, a
 *  plus puts sizes into one menu ("33+75"). null when it cannot be read. */
export function readMenus(text) {
  const out = [];
  for (const word of String(text).toLowerCase().replace(/%/g, '').replace(/\s*\+\s*/g, '+').split(/[\s,;]+/).filter(Boolean)) {
    const sizes = word.split('+');
    if (!sizes.every(s => /^(a|all-?in|\d+(\.\d+)?x?)$/.test(s) && !/^0+(\.0*)?x?$/.test(s))) return null;
    const menu = sizes.join(' ');
    if (!out.includes(menu)) out.push(menu);
  }
  return out.length ? out : null;
}

/** "33 75" as "33% + 75%", "a" as "all-in", "a300" as "all-in up to 300%",
 *  "2.5x" as it is. */
export function menuName(menu) {
  return menu.split(' ').map(s => /^a\d/.test(s) ? `all-in up to ${s.slice(1)}%`
    : /^a/.test(s) ? 'all-in' : /x$/.test(s) ? s : `${s}%`).join(' + ');
}

const chips = x => (Math.abs(x) >= 100 ? x.toFixed(1) : x.toFixed(2));
const signed = x => `${x >= 0 ? '+' : '\u2212'}${chips(Math.abs(x))}`;

/** Against the loaded solve: { text, level }. `level` when the two are closer
 *  than their solves can tell. */
export function against(st, row) {
  const d = row.ev - st.ev;
  const level = Math.abs(d) <= row.gap + st.gap;
  return { text: level ? 'about the same' : signed(d), level };
}

/** One sentence on what the comparison says; '' while there is too little. */
export function verdict(st, who) {
  const rows = st.rows || [];
  if (st.running || st.best == null || !rows.length) return '';
  const best = rows[st.best], ties = rows.filter(r => r.tie);
  const vs = against(st, best);
  const over = vs.level ? 'no better than the sizes in the solve'
    : best.ev > st.ev ? `${chips(best.ev - st.ev)} better for ${who} than the sizes in the solve`
      : `${chips(st.ev - best.ev)} worse for ${who} than the sizes in the solve`;
  if (rows.length === 1) return `${menuName(best.menu)} is ${over}.`;
  if (ties.length === rows.length - 1) return `These sizes are too close to tell apart. ${menuName(best.menu)} came out highest: ${over}.`;
  const also = ties.length ? ` (${ties.map(r => menuName(r.menu)).join(', ')} too close to tell apart from it)` : '';
  return `Best here: ${menuName(best.menu)}${also}, ${over}.`;
}

export const FIXED_TIP = 'Solves on from this decision with other sizes for the player to act, one solve per size. ' +
  'Put a plus between sizes to give both at once (33+75), "a" is all-in, 3x is a raise to three times the bet. ' +
  'Both players keep the ranges they bring here in the solve, and everything after this decision keeps the sizes from Setup. ' +
  'So it compares sizes at this decision. It does not say how good the whole game would be with them: ' +
  'if a player used another size here, both would get here with other hands. Your solve stays as it is.';

export function initResize(el, ctx) {
  const S = { path: null, key: '', view: null, st: null, error: '', text: USUAL, open: false, poll: null, rest: null, shown: null, away: false, asked: 0 };
  try { S.open = localStorage.getItem(STORE) === '1'; } catch { /* storage off */ }

  /** The box is for the loaded two-player solve at a decision with a bet to size. */
  const sizable = view => view?.node_type === 'action' &&
    (view.players[view.player].hands || []).some(h => h.reach > 1e-9);
  const raises = view => view.actions.some(a => a.kind === 'fold');

  /** Browse shows another node (or none): start over there. */
  function update(view, path) {
    const key = view && sizable(view) ? JSON.stringify([view.board, path, ctx.solve()]) : '';
    if (key === S.key && key) { S.view = view; paint(); return; }
    leave();
    Object.assign(S, { key, view: key ? view : null, path: key ? path.slice() : null });
    paint();
    byItself();
  }

  function leave() {
    clearTimeout(S.rest);
    clearTimeout(S.poll);
    if (S.st?.running) api.resizeStop().catch(() => {});
    Object.assign(S, { st: null, error: '', shown: null, poll: null, asked: S.asked + 1 });
  }

  /** On the turn and river the open box starts by itself after a rest. */
  function byItself() {
    clearTimeout(S.rest);
    if (!S.open || !S.key || S.st || S.view.street === 0 || ctx.running()) return;
    S.rest = setTimeout(() => {
      if (!document.hidden && ctx.onScreen() && !ctx.running()) start(readMenus(S.text), true);
    }, REST);
  }

  async function start(menus, itself = false) {
    if (!menus) { S.error = 'Give sizes in percent of the pot, like 33 75 or 33+75.'; paint(); return; }
    clearTimeout(S.rest);
    const mine = ++S.asked;
    S.error = '';
    if (!itself) { S.st = { running: true, rows: [], menus }; paint(); }
    try {
      const st = await api.resize(S.path, menus, itself);
      if (mine !== S.asked) { if (st.id) api.resizeStop().catch(() => {}); return; }
      // too much work to start unasked: the button is there
      S.st = st.id ? st : null;
      if (st.id) follow(mine);
    } catch (e) {
      if (mine !== S.asked) return;
      S.st = null;
      if (!itself) S.error = plain(e);
    }
    paint();
  }

  /** The server's sentence without the status number in front of it. */
  const plain = e => String(e?.message || e).replace(/^\d{3} — /, '');

  function follow(mine) {
    clearTimeout(S.poll);
    S.poll = setTimeout(async () => {
      let st;
      try { st = await api.resizeStatus(); } catch { if (mine === S.asked) follow(mine); return; }
      if (mine !== S.asked) return;
      if (!st.id) { S.st = null; S.error = 'The solve has changed, so this comparison ended.'; paint(); return; }
      S.st = st;
      S.error = st.error || '';
      paint();
      if (st.running) follow(mine);
    }, 400);
  }

  async function stop() {
    const mine = ++S.asked;
    clearTimeout(S.poll);
    try {
      const st = await api.resizeStop();
      if (mine === S.asked) S.st = st.id && st.rows.length ? st : null;
    } catch { if (mine === S.asked) S.st = null; }
    paint();
  }

  /** Put a solved menu on the page; one that is no longer held is solved again. */
  async function show(i) {
    const row = S.st.rows[i], who = ctx.posLabel(S.view.player);
    if (!row.kept) {
      await start([row.menu]);
      const mine = S.asked;
      while (mine === S.asked && S.st?.running) await new Promise(r => setTimeout(r, 200));
      if (mine !== S.asked || !S.st?.rows.length) return;
      return show(0);
    }
    ctx.show({ id: S.st.id, row: i, path: S.path, name: `${who} ${raises(S.view) ? 'raises' : 'bets'} ${menuName(row.menu)}` });
  }

  /** The page shows a solved menu, at this decision or (`away`) further down
   *  its tree; null: the loaded solve again. */
  function showing(row, away = false) { S.shown = row; S.away = away; paint(); }

  function rowsHtml() {
    const st = S.st;
    const line = (name, ev, vs, bets, button, cls = '') =>
      `<tr class="${cls}"><th scope="row">${name}</th><td>${ev}</td><td>${vs}</td><td>${bets}</td><td>${button}</td></tr>`;
    const verb = raises(S.view) ? 'raises' : 'bets';
    const own = freqs => freqs.map(f => `${(f * 100).toFixed(0)}%`).join(' + ') || '0%';
    const actor = S.view.players[S.view.player].hands;
    const total = actor.reduce((a, h) => a + h.reach, 0);
    const bets = S.view.actions.map((a, k) => [a, actor.reduce((t, h) => t + h.reach * (h.strategy?.[k] || 0), 0) / (total || 1)])
      .filter(([a]) => a.kind === 'bet' || a.kind === 'raise').map(x => x[1]);
    let html = '<table class="rz-table"><thead><tr><th scope="col">size</th><th scope="col">EV</th><th scope="col">vs solve</th>' +
      `<th scope="col">${verb}</th><th></th></tr></thead><tbody>` +
      line('in the solve', chips(st.ev), '', own(bets), '', 'rz-own');
    const parted = !st.running && st.rows.some((r, i) => i !== st.best && !r.tie); // else none is the best
    st.rows.forEach((r, i) => {
      const vs = against(st, r);
      const best = parted && i === st.best;
      html += line(`${esc(menuName(r.menu))}${best ? ' <b class="rz-best">best</b>' : r.tie && parted ? ' <span class="dim">level</span>' : ''}`,
        chips(r.ev), vs.level ? `<span class="dim">${vs.text}</span>` : vs.text, own(r.freqs),
        S.shown === i ? '<span class="dim">shown</span>'
          : `<button type="button" class="btn ghost xs" data-show="${i}" ${st.running ? 'disabled' : ''} aria-label="show ${esc(menuName(r.menu))} on the page">SHOW</button>`,
        best ? 'rz-top' : '');
    });
    return `${html}</tbody></table>`;
  }

  function paint() {
    if (!S.key || S.away) { el.innerHTML = ''; el.classList.add('hidden'); S.html = ''; return; }
    el.classList.remove('hidden');
    const st = S.st, who = ctx.posLabel(S.view.player), solving = ctx.running();
    let body = '';
    if (S.open) {
      body = `<div class="bs-browse-row"><label>sizes % pot <input type="text" id="rz-sizes" value="${esc(S.text)}" inputmode="text" autocomplete="off" spellcheck="false"></label>` +
        (st?.running ? '<button type="button" class="btn danger xs" id="rz-stop">STOP</button>'
          : `<button type="button" class="btn xs" id="rz-run" ${solving ? 'disabled' : ''}>COMPARE</button>`) + '</div>';
      if (solving) body += '<div class="dim rz-note">A solve is running. Other sizes can be compared when it is done.</div>';
      if (st?.running) {
        const n = st.menus.length, k = Math.min(st.rows.length + 1, n);
        const how = st.exploit_pct != null ? `, within ${st.exploit_pct.toFixed(2)}% of the pot (to ${st.target_pct}%)` : '';
        body += `<div class="mono dim rz-note">solving ${esc(menuName(st.menus[k - 1]))} (${k}/${n})${how}</div>` +
          `<div class="bsb-bar" role="progressbar" aria-label="Sizes solved" aria-valuemin="0" aria-valuemax="${n}" aria-valuenow="${st.rows.length}"><i style="width:${(100 * st.rows.length / n).toFixed(1)}%"></i></div>`;
      }
      if (S.error) body += `<div class="bs-error" role="alert">${esc(S.error)}</div>`;
      if (st?.rows.length) {
        const says = verdict(st, who);
        body += rowsHtml() + (says ? `<div class="rz-says">${esc(says)}</div>` : '');
      }
      body += `<div class="dim rz-note">Both players keep the ranges they bring here in the solve. This compares sizes at this decision and is not a solve of the whole game with them.</div>`;
    }
    const html = `<div class="bs-browse-head"><button type="button" class="lock-toggle rz-toggle" aria-expanded="${S.open}"><span class="lock-caret" aria-hidden="true">▸</span><b>Other bet sizes</b></button>` +
      ` <span class="dim">${esc(who)}'s ${raises(S.view) ? 'raise' : 'bet'} here</span>` +
      ` <button type="button" class="info-dot" aria-label="How other bet sizes are compared" data-tip="${esc(FIXED_TIP)}">?</button></div>${body}`;
    if (html === S.html) return; // polled: leave the focus and the tooltip alone
    const old = el.querySelector('#rz-sizes');
    const typing = old && document.activeElement === old ? [old.selectionStart, old.selectionEnd] : null;
    S.html = html;
    el.innerHTML = html;
    el.classList.toggle('open', S.open);
    const input = el.querySelector('#rz-sizes');
    if (typing) { input.focus({ preventScroll: true }); input.setSelectionRange(...typing); }
    input?.addEventListener('input', () => { S.text = input.value; clearTimeout(S.rest); });
    input?.addEventListener('keydown', e => { if (e.key === 'Enter' && !S.st?.running && !ctx.running()) start(readMenus(S.text)); });
    el.querySelector('#rz-run')?.addEventListener('click', () => start(readMenus(S.text)));
    el.querySelector('#rz-stop')?.addEventListener('click', stop);
    el.querySelectorAll('[data-show]').forEach(b => b.addEventListener('click', () => show(+b.dataset.show)));
    el.querySelector('.rz-toggle').addEventListener('click', () => {
      S.open = !S.open;
      try { localStorage.setItem(STORE, S.open ? '1' : '0'); } catch { /* storage off */ }
      if (!S.open && S.st?.running) stop();
      paint();
      el.querySelector('.rz-toggle').focus({ preventScroll: true });
      byItself();
    });
  }

  /** A solve started or ended: the button follows. */
  function sync() {
    const now = ctx.running();
    if (now === S.was) return;
    S.was = now;
    if (now) leave(); // what was compared was the old solve
    paint();
  }

  return { update, showing, sync };
}
