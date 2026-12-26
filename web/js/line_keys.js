// The keys that walk a line of play, the same ones wherever there is a line: Browse, the Preflop Lab and Practice.

/** The key somebody pressed, whatever the keyboard writes at the moment: with Korean, Russian or Greek letters on, the
 *  key marked F does not give an "f". Letters are capitals. With Num Lock off the number pad has arrows, Home and End
 *  where its digits are, and those are what was pressed. */
export function pressed(e) {
  if (/^[a-z0-9]$/i.test(e.key)) return e.key.toUpperCase();
  if (e.key === '=') return '+'; // the same key without Shift
  if (e.key === '_') return '-';
  const by = /^(?:Key([A-Z])|(?:Digit|Numpad)(\d))$/.exec(e.code || '');
  return by && !/^([+*/.,-]|Arrow.+|Page.+|Home|End|Insert|Clear)$/.test(e.key) ? by[1] || by[2] : e.key;
}

/** The key of each action of a decision: F folds, C checks or calls, A goes all in, R makes the one bet or raise there is,
 *  1 2 3 the first, second, third of several. */
export function actionKeys(actions) {
  const keys = actions.map(({ kind, label }) => ({ fold: 'F', check: 'C', call: 'C', jam: 'A' })[kind] ?? (/^all-in/i.test(label) ? 'A' : ''));
  const several = keys.filter(k => !k).length > 1;
  let n = 0;
  return keys.map(k => k || (several ? String(++n) : 'R'));
}

const DECK = [...'shdc'].flatMap(suit => [...'23456789TJQKA'].map(rank => rank + suit));

/** The next higher card (`by` 1) or the next lower one (-1) that is not in `out`. After the ace comes the two of the next
 *  suit. Without a `card` it starts at the end it comes from. */
export function nextCard(card, by, out) {
  let i = card ? DECK.indexOf(card) : by > 0 ? -1 : DECK.length;
  do i = (i + by + DECK.length) % DECK.length; while (out.includes(DECK[i]));
  return DECK[i];
}

/** A line with another card dealt at step `at`. What was played after it stays, because every card has the same actions
 *  behind it, up to a river that would be the same card again. `history` has a box for each step and one for what is next. */
export function otherCard(line, history, at, card) {
  const twice = line.findIndex((step, i) => i > at && step.card === card), end = twice < 0 ? line.length : twice;
  return {
    line: line.slice(0, end).map((step, i) => (i === at ? { type: 'card', card } : step)),
    history: history && history.slice(0, end + 1).map((box, i) => (i === at ? { ...box, card } : i === twice ? { ...box, card: null } : box)),
  };
}

const WALKS = /^([A-Z0-9+-]|Backspace|Arrow(Left|Right))$/;
/** Gives `press` each key that may walk a line while `shown()`: not one that is typed into a box, or that something on
 *  the page took already. `press` says whether it did anything with it. A key pressed while the last step is still being
 *  read (`busy()`) waits for `ready()`: it means the decision after it. */
export function walkByKeys({ shown, busy, press }) {
  const waiting = [];
  document.addEventListener('keydown', e => {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || !shown()) return;
    if (e.target.closest?.('input, select, textarea') || document.querySelector('dialog[open]')) return;
    const key = pressed(e);
    if (!WALKS.test(key)) return;
    if (!busy()) { if (press(key)) e.preventDefault(); return; }
    e.preventDefault();
    if (!e.repeat && waiting.length < 8) waiting.push(key);
  });
  return {
    ready() { while (waiting.length && !busy()) press(waiting.shift()); },
    forget() { waiting.length = 0; },
  };
}
