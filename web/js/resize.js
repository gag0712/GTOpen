// OTHER BET SIZES — Browse's box at a decision: solve on from here with other
// sizes for the player to act, compare them with the loaded solve, and show
// one of them on the same page (browse.js `showSizes`), with one step back.
//
// CLOSER FROM HERE, above it, does the same with the sizes the solve has. A
// solve works on a line as often as it is played, so on a rare one its play
// can be rough. After a short rest at a decision the row says how rough, and
// only its button starts a solve.
//
// The ranges that get to the decision stay as in the solve, so this compares
// sizes at this decision. It says nothing about how exploitable the whole
// game would be with them, and the box says so.
//
// On the turn and the river an open box compares the usual sizes by itself
// when a decision takes only a moment (the server knows: `by_itself`).
//
// With three players it is the same box. While all three are in there is more
// than one equilibrium, so how far off the play is reads as what a player
// could still gain, and a small lead of one size as something that can have
// that reason. Once one has folded the two others play a two-player game.

import { api } from './api.js';
import { andLeft, solveLeft } from './time_left.js';

const esc = s => String(s).replace(/[&<>"']/g, c =>
  ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

/** What the box compares until something else is typed, % of the pot. */
export const USUAL = '25 33 50 75 125';
/** Rest on a decision this long before anything starts by itself (ms). */
const REST = 700;
const STORE = 'gtopen.sizesOpen';

/** What was typed as menus, one solve each: a space or a comma parts them, a
 *  plus puts sizes into one menu ("33+75"). null when it cannot be read. */
export function readMenus(text) {
  const out = [];
  for (const word of String(text).toLowerCase().replace(/%/g, '').replace(/\s*\+\s*/g, '+').split(/[\s,;]+/).filter(Boolean)) {
    const sizes = word.split('+');
    if (!sizes.every(s => /^(a(\d+(\.\d+)?)?|all-?in|[123]?e([1-9]\d*(\.\d+)?)?|\d+(\.\d+)?x?)$/.test(s) && !/^a?0+(\.0*)?x?$/.test(s))) return null;
    const menu = sizes.join(' ');
    if (!out.includes(menu)) out.push(menu);
  }
  return out.length ? out : null;
}

/** "33 75" as "33% + 75%", "a" as "all-in", "a300" as "all-in up to 300%",
 *  "2e" as "geometric over 2 streets", "2.5x" as it is. */
export function menuName(menu) {
  return menu.split(' ').map(s => {
    const [, streets, most] = /^(\d?)e(.*)$/.exec(s) || [];
    if (streets != null) return `geometric${streets ? ` over ${streets} street${streets > 1 ? 's' : ''}` : ''}${most ? ` up to ${most}%` : ''}`;
    return /^a\d/.test(s) ? `all-in up to ${s.slice(1)}%` : /^a/.test(s) ? 'all-in' : /x$/.test(s) ? s : `${s}%`;
  }).join(' + ');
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

/** The loaded play is called rough over the first and fine up to the second
 *  (% of the pot here): Setup's accuracy for a quick look and for study. Up
 *  to the last there is nothing left to solve closer. */
const ROUGH = 0.5, FINE = 0.3, CLOSE = 0.1;
const percent = x => (x < 0.01 ? 'under 0.01%' : `${x.toFixed(x < 1 ? 2 : 1)}%`);
const off = (st, gap) => 100 * gap / st.pot;

/** How far off the play is, `three`: with all three players in. */
const from = (pct, three) => (three ? `a player could still gain ${percent(pct)} of the pot by playing differently`
  : `${percent(pct)} of the pot from perfect play`);

/** How close the loaded solve plays from here on. */
export function closeness(st, three = false) {
  const pct = off(st, st.gap);
  const word = pct > ROUGH ? 'rough: ' : pct <= FINE ? 'fine: ' : '';
  return `${three && !word ? 'Here ' : 'The play here is '}${word}${from(pct, three)}.`;
}

/** What a closer solve came to, beside the loaded one: its EV too, where the
 *  loaded one is off by more than the closer solve still can be. */
export function closer(st, who, three = false) {
  const row = st.rows[0];
  const ev = Math.abs(row.ev - st.ev) > row.gap ? ` ${who}'s EV here is ${chips(row.ev)}, was ${chips(st.ev)}.` : '';
  return `Now ${from(off(st, row.gap), three)}, was ${percent(off(st, st.gap))}.${ev}`;
}

/** Whose ranges a decision keeps: with three players also those of one who
 *  has folded, whose cards are gone. */
const all = view => (view.players.length === 3 ? 'All three players' : 'Both players');
/** Nobody of three has folded. */
const threeIn = view => view.players.length === 3 && view.live.every(Boolean);

export const closerTip = view => 'A solve works on a line as often as it is played. So where a line is hardly ever played, the play in it can be rough, even in a solve that is close as a whole. ' +
  'This solves on from this decision with the same bet sizes, until ' + (threeIn(view)
  ? 'a player could gain only about 0.05% of the pot by playing differently from here on. With three players there is more than one equilibrium: close means that nobody can gain much, not that this is the only good way to play. '
  : 'the play here is within about 0.05% of the pot of perfect play. That is what a player could still gain from here on against the other\'s play. ') +
  `${all(view)} keep the ranges they bring here in the solve, and your solve stays as it is. On the flop it can take ${view.players.length === 3 ? 'many' : 'some'} minutes. STOP ends it, and so does a step to another decision.`;

export const sizesTip = view => 'Solves on from this decision with other sizes for the player to act, one solve per size. ' +
  'Put a plus between sizes to give both at once (33+75), "a" is all-in, 3x is a raise to three times the bet. ' +
  `${all(view)} keep the ranges they bring here in the solve, and everything after this decision keeps the sizes from Setup. ` +
  'So it compares sizes at this decision. It does not say how good the whole game would be with them: ' +
  `if a player used another size here, ${view.players.length === 3 ? 'all' : 'both'} would get here with other hands. Your solve stays as it is.`;

export function initResize(el, ctx) {
  const S = { path: null, key: '', view: null, st: null, done: null, looking: false, error: '', closer: false, text: USUAL, open: false, poll: null, rest: null, shown: null, away: false, asked: 0 };
  // `closer`: what was asked for last. A step away and back loses nothing: the
  // newest answers (`done`, the server holds them until the next request) and
  // how close the loaded solve plays, by decision, are kept.
  const plays = new Map();
  try { S.open = localStorage.getItem(STORE) === '1'; } catch { /* storage off */ }

  /** The box is for the loaded solve at a decision with a bet to size. */
  const sizable = view => view?.node_type === 'action' &&
    (view.players[view.player].hands || []).some(h => h.reach > 1e-9);
  const raises = view => view.actions.some(a => a.kind === 'fold');

  /** Browse shows another node (or none): start over there. */
  function update(view, path) {
    const key = view && sizable(view) ? JSON.stringify([view.board, path, ctx.solve()]) : '';
    if (key === S.key && key) { S.view = view; paint(); return; }
    leave();
    Object.assign(S, { key, view: key ? view : null, path: key ? path.slice() : null });
    if (S.done?.key === key) S.st = S.done.st;
    paint();
    byItself();
  }

  function leave() {
    clearTimeout(S.rest);
    clearTimeout(S.poll);
    if (S.st?.running || S.looking) api.resizeStop().catch(() => {});
    else if (S.st) S.done = { key: S.key, st: S.st };
    Object.assign(S, { st: null, looking: false, error: '', shown: null, poll: null, asked: S.asked + 1 });
  }

  /** After a rest: how close the loaded play is here, and then, on the turn
   *  and river, the sizes of the open box. */
  function byItself() {
    clearTimeout(S.rest);
    if (!S.key || S.st || ctx.running()) return;
    S.rest = setTimeout(async () => {
      if (document.hidden || !ctx.onScreen() || ctx.running()) return;
      const mine = S.asked;
      if (S.path.length && !plays.has(S.key)) await look(mine);
      if (mine === S.asked && S.open && S.view.street !== 0) start(readMenus(S.text), true);
    }, REST);
  }

  async function look(mine) {
    const key = S.key;
    S.looking = true;
    try {
      const st = await api.resizeLoaded(S.path);
      if (st.pot) plays.set(key, st); // else other work runs
    } catch { /* the button says why not */ }
    if (mine !== S.asked) return;
    S.looking = false;
    paint();
  }

  /** `menus`: one solve each, or 'closer': one with the solve's own sizes. */
  async function start(menus, itself = false) {
    S.closer = menus === 'closer';
    if (!menus) { S.error = 'Give sizes in percent of the pot, like 33 75 or 33+75.'; paint(); return; }
    clearTimeout(S.rest);
    if (S.shown != null) ctx.back(); // what is on the page goes with the next request
    const mine = ++S.asked;
    // the measuring of `look` ends with this request, so it does not reset its own mark
    Object.assign(S, { error: '', looking: false });
    if (!itself) { Object.assign(S, { done: null, st: { running: true, closer: S.closer, rows: [], menus } }); paint(); }
    try {
      const st = await (S.closer ? api.resizeCloser(S.path) : api.resize(S.path, menus, itself));
      if (itself && st.id) { // only now are the answers from before gone, also where the user went back to them
        if (S.st && S.st === S.done?.st) { S.st = null; paint(); }
        S.done = null;
      }
      if (mine !== S.asked) { if (st.id) api.resizeStop().catch(() => {}); return; }
      // too much work to start unasked: the button is there
      S.st = st.id ? st : null;
      if (st.id) { plays.set(S.key, st); follow(mine); }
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
      if (st.id !== S.st.id) { // the rows there are now can be about another decision
        S.st = null;
        S.error = st.id ? 'Another window asked for something else, so this ended.' : 'The solve has changed, so this ended.';
        paint();
        return;
      }
      S.st = st.running || st.rows.length ? st : null; // one that failed leaves its error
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
    if (S.st.closer) { ctx.show({ id: S.st.id, row: i, path: S.path, closer: true, name: 'The same sizes' }); return; }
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

  const errorHtml = () => (S.error ? `<div class="bs-error" role="alert">${esc(S.error)}</div>` : '');

  /** Closer from here: one line on how close the play is, one thing to press. */
  function closerHtml(who) {
    // at the start of the spot it is the solve itself that goes on, and with
    // other sizes on the page the loaded play is not what is on screen
    if (!S.path.length || (S.shown != null && !S.st?.closer)) return '';
    const st = S.st?.closer ? S.st : null, play = plays.get(S.key), three = threeIn(S.view);
    let says = '', button = ['SOLVE CLOSER', 'btn'];
    if (st?.rows.length) {
      says = closer(st, who, three);
      button = S.shown === 0 ? null : ['SHOW', 'btn ghost'];
    } else if (st?.running) {
      const left = solveLeft({ ...st, state: 'running' });
      says = st.exploit_pct == null ? 'Solving.' : `Solving: ${from(st.exploit_pct, three)}, going to ${percent(st.target_pct)}.${left ? ` ${left[0].toUpperCase()}${left.slice(1)}.` : ''}`;
      button = ['STOP', 'btn danger'];
    } else if (play) {
      says = closeness(play, three);
      if (off(play, play.gap) <= CLOSE) button = null;
    }
    return '<div class="rz-closer"><div class="bs-browse-head"><b>Closer from here</b>' +
      ` <button type="button" class="info-dot" aria-label="What closer from here does" data-tip="${esc(closerTip(S.view))}">?</button>` +
      (button ? ` <button type="button" class="${button[1]} xs" id="rz-closer" ${ctx.running() ? 'disabled' : ''}>${button[0]}</button>` : S.shown === 0 ? ' <span class="dim">shown</span>' : '') + '</div>' +
      (says ? `<div class="rz-says">${esc(says)}</div>` : '') + (S.closer ? errorHtml() : '') +
      (play?.hands ? `<div class="dim rz-note">${esc(play.hands)}</div>` : '') + '</div>';
  }

  /** The one thing to press there: what it does goes with what it says. */
  function pressCloser() {
    if (!S.st?.closer) start('closer');
    else if (S.st.running) stop();
    else show(0);
  }

  function paint() {
    if (!S.key || S.away) { el.innerHTML = ''; el.classList.add('hidden'); S.html = ''; return; }
    el.classList.remove('hidden');
    const st = S.st?.closer ? null : S.st, who = ctx.posLabel(S.view.player), solving = ctx.running();
    let body = '';
    if (S.open) {
      body = `<div class="bs-browse-row"><label>sizes % pot <input type="text" id="rz-sizes" value="${esc(S.text)}" inputmode="text" autocomplete="off" spellcheck="false"></label>` +
        (st?.running ? '<button type="button" class="btn danger xs" id="rz-stop">STOP</button>'
          : `<button type="button" class="btn xs" id="rz-run" ${solving || S.st?.running ? 'disabled' : ''}>COMPARE</button>`) + '</div>';
      if (solving) body += '<div class="dim rz-note">A solve is running. Other sizes can be compared when it is done.</div>';
      if (st?.running) {
        const n = st.menus.length, k = Math.min(st.rows.length + 1, n);
        const how = st.exploit_pct != null ? `, within ${st.exploit_pct.toFixed(2)}% of the pot (to ${st.target_pct}%)${andLeft({ ...st, state: 'running' })}` : '';
        body += `<div class="mono dim rz-note">solving ${esc(menuName(st.menus[k - 1]))} (${k}/${n})${how}</div>` +
          `<div class="bsb-bar" role="progressbar" aria-label="Sizes solved" aria-valuemin="0" aria-valuemax="${n}" aria-valuenow="${st.rows.length}"><i style="width:${(100 * st.rows.length / n).toFixed(1)}%"></i></div>`;
      }
      if (!S.closer) body += errorHtml();
      if (st?.rows.length) {
        const says = verdict(st, who);
        body += rowsHtml() + (says ? `<div class="rz-says">${esc(says)}</div>` : '');
      }
      body += `<div class="dim rz-note">${all(S.view)} keep the ranges they bring here in the solve. This compares sizes at this decision and is not a solve of the whole game with them.${
        threeIn(S.view) ? ' With three players there is more than one equilibrium, so a small lead can come from that and not from the size.' : ''}</div>`;
    }
    const html = closerHtml(who) + `<div class="bs-browse-head"><button type="button" class="lock-toggle rz-toggle" aria-expanded="${S.open}"><span class="lock-caret" aria-hidden="true">▸</span><b>Other bet sizes</b></button>` +
      ` <span class="dim">${esc(who)}'s ${raises(S.view) ? 'raise' : 'bet'} here</span>` +
      ` <button type="button" class="info-dot" aria-label="How other bet sizes are compared" data-tip="${esc(sizesTip(S.view))}">?</button></div>${body}`;
    if (html === S.html) return; // polled: leave the focus and the tooltip alone
    const old = el.querySelector('#rz-sizes');
    const typing = old && document.activeElement === old ? [old.selectionStart, old.selectionEnd] : null;
    const pressed = document.activeElement?.id === 'rz-closer';
    S.html = html;
    el.innerHTML = html;
    el.classList.toggle('open', S.open);
    const input = el.querySelector('#rz-sizes');
    if (typing && input) { input.focus({ preventScroll: true }); input.setSelectionRange(...typing); }
    const button = el.querySelector('#rz-closer');
    button?.addEventListener('click', pressCloser);
    if (pressed) button?.focus({ preventScroll: true });
    input?.addEventListener('input', () => { S.text = input.value; clearTimeout(S.rest); });
    input?.addEventListener('keydown', e => { if (e.key === 'Enter' && !S.st?.running && !ctx.running()) start(readMenus(S.text)); });
    el.querySelector('#rz-run')?.addEventListener('click', () => start(readMenus(S.text)));
    el.querySelector('#rz-stop')?.addEventListener('click', stop);
    el.querySelectorAll('[data-show]').forEach(b => b.addEventListener('click', () => show(+b.dataset.show)));
    el.querySelector('.rz-toggle').addEventListener('click', () => {
      S.open = !S.open;
      try { localStorage.setItem(STORE, S.open ? '1' : '0'); } catch { /* storage off */ }
      if (!S.open && S.st?.running && !S.st.closer) stop();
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
    else byItself();
    paint();
  }

  return { update, showing, sync };
}
