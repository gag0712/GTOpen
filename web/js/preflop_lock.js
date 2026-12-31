// The lock box of the Preflop Lab: fix how one seat plays one exact spot, then solve the rest of the
// table around it ("BB folds 70% to a button open: how should BTN open now?").
//
// It looks and works like NODE LOCKING on the Browse tab and takes its number boxes, its chips and
// its words from there (browse.js). Two things differ. A lock here sets whole hands ("AKs"), on the
// exact line it was made on. And the server sends every lock with each spot it shows (`view.locks`),
// so the page keeps none itself. An older server sends none, nor do the ready-made charts: no box.
//
// The top half is words and numbers (node tools/test_preflop_lock.mjs); createPreflopLock draws them.

import { api, toast } from './api.js';
import { freqEditor, handList, lockChip, lockMix, lockWhere, readFreqs } from './browse.js';
import { cellInfo } from './cards.js';
import { pressed } from './line_keys.js';
import { frequencyText } from './preflop_reach.js';

const COMBOS = { pair: 6, suited: 4, offsuit: 12 };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/** The hand in cell `k` of the chart, counted row by row. */
const handAt = k => cellInfo(Math.floor(k / 13), k % 13);

/** The actions that lead to the spot a view shows. */
export const pathOf = view => view.history.filter(h => h.chosen != null).map(h => h.chosen);

/** The lock on the decision `path` leads to, if there is one. */
export const lockAt = (locks, path) => locks?.find(l => same(l.path, path));

/** Where a lock sits: "first to act", "after folds", "after BTN Raise 2.5 bb". */
export function lockSpot(lock, seatName = pos => pos) {
  const taken = lock.history.filter(h => h.chosen != null);
  const steps = taken.map(h => [h.actor_pos, h.actions[h.chosen]]).filter(([, a]) => a.kind !== 'fold');
  if (steps.length) return lockWhere(steps.map(([pos, a]) => `${seatName(pos)} ${a.label}`));
  return taken.length ? 'after folds' : 'first to act';
}

const actionsOf = lock => lock.history.at(-1).actions;
const mixOf = (lock, freqs) => lockMix(actionsOf(lock).map(a => a.label), freqs);

/** What a lock makes the range do now: "as solved · 41% Fold, 59% Call 1.5 bb". */
export function lockDoes(lock) {
  const n = lock.hands?.length;
  const kind = lock.kind === 'freeze' ? 'as solved · ' : n ? `${n} hand${n === 1 ? '' : 's'} set · ` : '';
  return kind + mixOf(lock, actionsOf(lock).map(a => a.freq));
}

/** How a lock was made, in a sentence. Which hands take an action the solve never takes is a guess. */
export function lockHow(lock, who) {
  const rare = (lock.guessed || []).map(k => actionsOf(lock)[k].label).join(' or ');
  return {
    freeze: 'Locked the way it was solved.',
    range: 'Locked: every hand\'s mix was scaled to get to your numbers.',
    fit: 'Locked: the hands that lose the least by switching were moved to get to your numbers.' +
      (rare && ` The solve hardly ever takes ${rare} here, so which hands do it now is a guess. Look at the chart, and click hands to set them yourself.`),
    hands: `You set ${handList(lock.hands || [], 12)}. ${who}'s other hands play as they did then.`,
  }[lock.kind] || 'Locked hand by hand.';
}

/** What was asked for and what it comes to, when they are a point or more apart (the seat gets here
 *  with other hands since the last solve); else ''. */
export function lockMiss(lock) {
  const now = actionsOf(lock).map(a => a.freq);
  if (!lock.asked?.some((f, k) => Math.abs(f - now[k]) >= 0.01)) return '';
  return `You asked for ${mixOf(lock, lock.asked)}. With the hands that get here now it comes to ${mixOf(lock, now)}.`;
}

/** How often each action is taken by the hands in these cells of the chart, as shares to compare:
 *  by how much of each hand gets here, or evenly when none does. */
export function playOf(view, cells) {
  const sum = weight => view.actions.map((_, a) =>
    cells.reduce((t, k) => t + weight(k) * view.strategy[a * 169 + 168 - k], 0));
  const here = sum(k => view.reach[168 - k] * COMBOS[handAt(k).type]);
  return here.some(x => x > 0) ? here : sum(() => 1);
}

/** "41%": how often an action was taken before the first lock, when it moved by half a point or more. */
export function wasText({ freq, was }) {
  if (was == null || Math.abs(was - freq) < 0.005) return '';
  return frequencyText(was) === frequencyText(freq) ? '' : frequencyText(was);
}

/** What OLD SOLVE above the chart means: the solve is older than the locks. '' when it is not. */
export function staleText(view, solve) {
  if (!view?.locks_moved || solve.running) return '';
  const press = `Press <b>${solve.label}</b>`;
  if (solve.drift) return `Not solved with your locks yet. The setup has changed too, so <b>${solve.label}</b> would build a new game without them. Put the setup back to keep them.`;
  if (!view.locks.length) return `Your locks are off, but this was solved with them. ${press} to solve without them.`;
  if (lockAt(view.locks, pathOf(view))) return `The locked play shows here, but nobody has adjusted to it yet. ${press}.`;
  return `This is how it was solved before your last lock change. ${press} to solve with the locks.`;
}

/** What taking a change of the locks back ('undo'), or making it again, did to them. */
export function stepText(dir, was, now, seatName) {
  const said = dir === 'undo' ? 'undone' : 'done again';
  const changed = [...new Map([...was, ...now].map(l => [JSON.stringify(l.path), l])).values()]
    .filter(l => !same(lockAt(was, l.path), lockAt(now, l.path)));
  if (changed.length !== 1) return changed.length ? `${said}: ${changed.length} locks` : `nothing to ${dir}`;
  const [l] = changed, here = lockAt(now, l.path);
  return `${said}: ${seatName(l.history.at(-1).actor_pos)} · ${lockSpot(l, seatName)} · ${here ? `locked, ${lockDoes(here)}` : 'unlocked'}`;
}

/** The tag above the chart while the locks and the numbers do not go together: { word, tip }, or null.
 *  While a solve runs with them, the chart keeps the old numbers until there are new ones. */
export function staleTag(view, solve) {
  if (view?.locks_moved && solve.running) return { word: 'RE-SOLVING', tip: 'Solving again with your locks as they are now. The chart changes as soon as there is something new to show.' };
  const tip = staleText(view, solve);
  return tip ? { word: 'OLD SOLVE', tip } : null;
}

const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const el = (tag, className, text = '') => Object.assign(document.createElement(tag), { className, textContent: text });
const button = (className, text, tip, onClick) => {
  const b = el('button', className, text);
  b.type = 'button';
  b.dataset.tip = tip;
  b.addEventListener('click', onClick);
  return b;
};
const stored = key => { try { return localStorage.getItem(key); } catch { return null; } };
const store = (key, value) => { try { localStorage.setItem(key, value); } catch { /* storage off */ } };

// which hands move when a range is locked, as on Browse: [mode, kept as, name, tip]
const WAYS = [
  ['range', 'rake', 'Scale', 'Every hand shifts its mix by the same factor until the range hits your numbers. A hand that never takes an action still never takes it.'],
  ['fit', 'quick', 'Least EV loss', 'The hands that lose the least by switching do the switching. This can also bring in an action the solve never takes.'],
];

const ABOUT = 'Change how a player acts at this decision: type how often they take each action, lock it, then solve again so the others adjust. Opens and closes the lock box.';

/**
 * The box (drawn into `box`), the button above the chart that opens it (`toggle`), the list of locks
 * (`bar`) and the tag of an old solve (in `stale`).
 * `grid`, `cells`: the hand chart, where hands are picked. `game()` names the game on the page (api.js).
 * `solve()` tells {label, running, drift} of
 * the lab's solve button and `resolve()` presses it. `go(path)` shows a decision, `changed()` follows
 * a change of the locks, `fail(error)` says what went wrong.
 */
export function createPreflopLock({ grid, cells, box, toggle, bar, stale, game, seatName, solve, resolve, go, changed, fail }) {
  // one tag for good, or its tip would close under the mouse whenever a solve draws the rest again
  const tag = el('span', 'pfl-state old');
  tag.setAttribute('role', 'status');
  tag.tabIndex = 0;
  stale.replaceChildren(tag);

  let view = null, colors = [];
  const picked = new Set(); // cells picked in the chart
  let draft = null;         // { at, vals }: what is typed stays until it is locked
  let drawn = null;         // what is on screen: a status poll must not redraw it under the user
  let open = stored('gtopen.lockOpen') === '1';
  let way = WAYS.find(w => w[1] === stored('gtopen.fitMethod')) || WAYS[0];

  /** The box is for a decision with solved play, on a server that knows the locks. */
  const lockable = () => !!view?.locks && view.kind === 'action' && !view.strategy_note;

  /** Change the locks, say what came of it and show the game as it is now. */
  async function edit(call, said) {
    let out;
    try { out = await call; } catch (e) { fail(e); return; }
    picked.clear();
    draft = null;
    toast(said(out));
    const { locks, locks_moved, can_undo, can_redo } = out;
    if (view) view = { ...view, locks, locks_moved, can_undo, can_redo };
    render(); // the list at once, the chart when it is here
    changed();
  }
  const lock = (mode, said) => {
    const path = pathOf(view);
    return edit(api.pfLock(path, mode, game()), out => said(lockAt(out.locks, path)));
  };
  const lockRange = (kind, freqs) => lock({ kind, freqs }, made => made.kind === kind ? 'whole range locked'
    : 'whole range locked by least EV loss: scaling the hands could not get to your numbers');
  const unlock = path => edit(api.pfUnlock(path, game()), () => 'unlocked');
  let stepping = false;
  /** Take the last change of the locks back ('undo'), or make it again ('redo'). */
  async function step(dir) {
    if (stepping || solve().running || !view?.[dir === 'undo' ? 'can_undo' : 'can_redo']) return;
    stepping = true;
    const was = view.locks;
    await edit(api.pfStepLocks(dir, game()), out => stepText(dir, was, out.locks, seatName));
    stepping = false;
  }

  /** OLD SOLVE with the button that brings the solve up to date, or RE-SOLVING. */
  function drawTag(state) {
    const now = staleTag(view, state);
    stale.classList.toggle('hidden', !now);
    stale.querySelector('button')?.remove();
    if (!now) return;
    tag.textContent = now.word;
    tag.dataset.tip = now.tip.replace(/<\/?b>/g, '');
    tag.dataset.tipHtml = now.tip;
    if (state.running) return;
    stale.append(button(`btn sm ${state.drift ? 'ghost' : 'due'}`, state.label, state.drift
      ? 'The setup no longer matches this game, so solving builds a new one and drops these locks.'
      : 'Solve again with the locks as they are now, so the others can adjust to them.', resolve));
  }

  /** The locks have a line of their own while there are any, or a change of them to take back. */
  function drawBar({ running }) {
    const locks = view?.locks || [];
    const steps = !!(view?.can_undo || view?.can_redo);
    bar.classList.toggle('hidden', !locks.length && !steps);
    bar.replaceChildren(el('span', 'lb-head', 'LOCKS'));
    for (const l of locks) {
      const who = seatName(l.history.at(-1).actor_pos);
      const what = `${who} · ${lockSpot(l, seatName)} · ${lockDoes(l)}`;
      const current = same(l.path, pathOf(view));
      bar.append(lockChip(what, `${lockHow(l, who)}${current ? ' You are looking at it.' : ' Click to go to this decision.'}`, {
        current, go: current ? null : () => go(l.path),
        remove: running ? null : () => unlock(l.path), removeTip: 'Remove this lock. The other locks stay.',
      }));
    }
    if (!locks.length) bar.append(el('span', 'lb-note', 'none'));
    if (running) return;
    if (steps) {
      for (const [dir, name, on, tip] of [
        ['undo', '\u21b6 Undo', view.can_undo, 'Take the last change of the locks back (Ctrl+Z).'],
        ['redo', '\u21b7 Redo', view.can_redo, 'Make the change you took back again (Ctrl+Shift+Z).'],
      ]) {
        const b = button('btn ghost xs lock-step', name, on ? tip : `Nothing to ${dir}.`, () => step(dir));
        b.disabled = !on;
        bar.append(b);
      }
    }
    if (locks.length > 1) {
      bar.append(button('btn ghost xs', 'clear all', `Remove every lock.${'can_undo' in view ? ' One Undo brings them all back.' : ''}`,
        () => edit(api.pfClearLocks(game()), () => 'all locks removed')));
    }
  }

  function setOpen(on) {
    open = on;
    store('gtopen.lockOpen', open ? '1' : '0');
    render();
  }
  toggle.addEventListener('click', () => {
    setOpen(!open);
    if (open) box.scrollIntoView({ block: 'nearest', behavior: 'smooth' }); // on a phone it is under the chart
  });

  /** The button that opens and closes the box. It says what is locked here, and of a closed box which
   *  hands are picked: a pick in the chart opens nothing. */
  function drawToggle() {
    toggle.classList.toggle('hidden', !lockable());
    if (!lockable()) return;
    const here = lockAt(view.locks, pathOf(view));
    toggle.classList.toggle('open', open);
    toggle.setAttribute('aria-expanded', String(open));
    toggle.dataset.tip = here ? `${seatName(view.actor_pos)} is locked here: ${lockDoes(here)}.\n${ABOUT}` : ABOUT;
    toggle.replaceChildren('node locking');
    if (!open && picked.size) toggle.append(el('span', 'lock-badge lock-picked', `${picked.size > 1 ? `${picked.size} hands` : handAt([...picked][0]).label} picked`));
    else if (here) toggle.append(el('span', 'lock-badge', 'locked'));
    toggle.append(el('i', 'lock-caret'));
  }

  function drawBox({ running }) {
    box.classList.toggle('hidden', !lockable() || !open);
    if (!lockable() || !open) { box.replaceChildren(); return; }
    const who = esc(seatName(view.actor_pos)), at = JSON.stringify(pathOf(view));
    const here = lockAt(view.locks, pathOf(view));
    const hands = [...picked].sort((a, b) => a - b);
    const names = hands.map(k => handAt(k).label);

    const wrap = el('div', 'lock-panel');
    wrap.innerHTML = `
      <div class="lock-head"><button type="button" class="lock-toggle" aria-expanded="true" data-tip="Close the lock box."><span class="lock-caret" aria-hidden="true">▸</span>NODE LOCKING</button> <button type="button" class="info-dot" aria-label="How node locking works" data-tip="A lock fixes how ${who} plays at this decision until you remove it. It counts here only: ${who}'s other decisions stay free. After a lock, solve again, so the others can adjust to it.">?</button></div>
      <div class="lk-for"></div>
      <div class="lock-body"></div>`;
    const [head, forWhom, body] = wrap.children;
    if (here) {
      const badge = el('span', 'lock-badge', { freeze: 'as solved', range: 'whole range', fit: 'whole range', hands: `${here.hands?.length} hand${here.hands?.length === 1 ? '' : 's'}` }[here.kind] || 'locked');
      badge.dataset.tip = 'What is locked at this decision now.';
      head.append(badge);
    }
    if (here && !running) head.append(button('btn ghost xs lock-unlock', 'unlock this decision', 'Remove the lock at this decision. Locks elsewhere stay.', () => unlock(here.path)));
    head.addEventListener('click', e => {
      if (e.target.closest('button') && !e.target.closest('.lock-toggle')) return;
      setOpen(false);
      toggle.focus();
    });
    box.replaceChildren(wrap);
    if (running) {
      forWhom.textContent = 'A solve is running. Stop it or let it finish, then set your lock.';
      return;
    }

    forWhom.innerHTML = names.length ? `<span>How <b>${who}</b> plays <b>${handList(names)}</b> here</span>`
      : `<span>How <b>${who}</b> plays here, as a <b>whole range</b>. <span class="dim">Click hands in the chart to lock only those.</span></span>`;
    if (names.length) {
      forWhom.append(button('btn ghost xs', 'whole range instead', 'Drop the picked hands. The numbers then apply to the whole range.', () => {
        picked.clear();
        draft = null;
        render();
      }));
    }
    if (here) body.append(el('div', 'lk-help lk-fit', lockHow(here, seatName(view.actor_pos))));
    const miss = here && lockMiss(here);
    if (miss) {
      const again = here.kind === 'fit' ? 'fit' : 'range';
      const line = el('div', 'lk-help lk-fit', `${miss} `);
      line.append(button('btn ghost xs', 'lock those numbers again', 'Lock the range on the numbers you asked for, with the hands that get here now.', () => lockRange(again, here.asked)));
      body.append(line);
    }
    const ed = freqEditor({ acts: view.actions, colors,
      init: names.length ? playOf(view, hands) : view.actions.map(a => a.freq),
      draft: draft?.at === at ? draft.vals : null,
      onDraft: vals => {
        draft = vals && { at, vals };
        if (!vals) { drawn = null; render(); }
      } });
    body.append(ed.cont, ed.sumRow);
    const foot = el('div', 'btn-row');
    const lockButton = (what, tip, act) => foot.append(button('btn lk-go', `LOCK ${what}`, tip, () => {
      const freqs = readFreqs(ed);
      if (freqs) act(freqs);
    }));
    if (names.length) {
      body.append(el('div', 'lk-help', `${seatName(view.actor_pos)}'s other hands stay as they play now.`));
      lockButton(names.length === 1 ? names[0] : `${names.length} HANDS`, 'Make these hands play exactly these numbers at this decision.',
        freqs => lock({ kind: 'hands', edits: names.map(combo => ({ combo, freqs })) }, () => `${handList(names, 4)} locked`));
    } else {
      const how = el('div', 'lk-how');
      const seg = el('div', 'seg lk-method');
      for (const w of WAYS) {
        seg.append(button(w === way ? 'active' : '', w[2], w[3], () => { way = w; store('gtopen.fitMethod', w[1]); render(); }));
      }
      how.append(el('span', 'dim', 'Which hands change:'), seg);
      body.append(how);
      if (here?.hands) body.append(el('div', 'lk-help', 'A lock on the whole range starts from the solve and drops the hands you set.'));
      lockButton('WHOLE RANGE', `Make ${seatName(view.actor_pos)}'s range take each action this often at this decision.`, freqs => lockRange(way[0], freqs));
    }
    foot.append(button('btn ghost', 'LOCK AS SOLVED', 'Lock this decision the way the solve plays it, so it stays put while you change things elsewhere and solve again.',
      () => lock({ kind: 'freeze' }, () => 'locked as solved')));
    body.append(foot);
  }

  function render() {
    const state = solve();
    const key = JSON.stringify([state, open, way, [...picked], picked.size && view?.strategy, view && [pathOf(view), view.kind,
      view.strategy_note, view.actions, view.locks, view.locks_moved, view.can_undo, view.can_redo]]);
    if (key === drawn) return;
    drawn = key;
    const set = lockable() ? lockAt(view.locks, pathOf(view))?.hands || [] : [];
    cells.forEach((cell, k) => {
      cell.classList.toggle('picked', picked.has(k));
      cell.classList.toggle('hand-set', set.includes(handAt(k).label));
      cell.setAttribute('aria-pressed', String(picked.has(k)));
    });
    drawTag(state);
    drawBar(state);
    drawToggle();
    drawBox(state);
  }

  // Hands are picked as on Browse: press one, or keep the button down and move over several. From
  // the keyboard the arrows move over the chart and Enter or Space picks.
  let dragging = null;
  const pick = (k, add) => {
    if (k < 0 || !lockable() || solve().running || picked.has(k) === add) return;
    if (add) picked.add(k); else picked.delete(k);
    render();
  };
  const cellOf = e => cells.indexOf(e.target.closest('.cell'));
  cells.forEach((cell, k) => {
    cell.tabIndex = k ? -1 : 0;
    cell.setAttribute('role', 'button');
    cell.setAttribute('data-tip-tap', '');
    cell.setAttribute('aria-label', handAt(k).label);
  });
  grid.addEventListener('mousedown', e => {
    grid.classList.remove('keys');
    if (e.button !== 0) return;
    dragging = !picked.has(cellOf(e));
    pick(cellOf(e), dragging);
  });
  grid.addEventListener('mouseover', e => { if (dragging !== null && e.buttons & 1) pick(cellOf(e), dragging); });
  window.addEventListener('mouseup', () => { dragging = null; });
  grid.addEventListener('keyup', e => { if (e.key === 'Tab') grid.classList.add('keys'); });
  grid.addEventListener('keydown', e => {
    const k = cellOf(e);
    const to = { ArrowUp: k - 13, ArrowDown: k + 13, ArrowLeft: k % 13 ? k - 1 : k, ArrowRight: k % 13 < 12 ? k + 1 : k }[e.key];
    if (to === undefined && e.key !== 'Enter' && e.key !== ' ') return;
    e.preventDefault();
    grid.classList.add('keys');
    if (to === undefined) pick(k, !picked.has(k));
    else if (cells[to]) {
      cells[k].tabIndex = -1;
      cells[to].tabIndex = 0;
      cells[to].focus();
    }
  });

  // As on Browse: Ctrl+Z takes the last change of the locks back, Ctrl+Shift+Z or Ctrl+Y makes it
  // again, and Escape drops the picked hands. In a box they mean what they mean there.
  document.addEventListener('keydown', e => {
    if (e.target.closest?.('input, select, textarea') || document.querySelector('dialog[open]')) return;
    const mod = (e.ctrlKey || e.metaKey) && !e.altKey, key = pressed(e);
    if (mod && (key === 'Z' || key === 'Y') && bar.offsetParent) {
      e.preventDefault();
      step(key === 'Y' || e.shiftKey ? 'redo' : 'undo');
    } else if (e.key === 'Escape' && picked.size && grid.offsetParent) {
      picked.clear();
      draft = null;
      render();
    }
  });

  return {
    render,
    /** The spot on screen; null when there is none, or when another game is about to be shown:
     *  hands picked and numbers typed for the last one mean nothing there. */
    show(next, nextColors = []) {
      if (!next || !view || !same(pathOf(next), pathOf(view))) picked.clear();
      if (!next) draft = null;
      view = next;
      colors = nextColors;
      render();
    },
    /** Unfold the box, for a link that leads to it. */
    open() { open = true; render(); },
  };
}
