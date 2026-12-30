// Which Preflop Lab hand does a built spot belong to?
//
// SEND TO POSTFLOP keeps the last exports in the browser ("from Preflop
// Lab…" in SETUP). The spot the server holds is matched against them by what
// an export pins down (the ranges, pot and stacks), so Browse gets the
// hand's preflop boxes and its player models back after a page refresh, an
// app restart or a loaded save, not only right after the export.

const num = x => Math.round(+x * 1e6) / 1e6; // absorb float round-trips
export const cents = x => +(+x).toFixed(2); // SETUP writes three players' money this way

/** The exports for as many players whose pot and stacks are the spot's. */
export function labCandidates(spots, req) {
  if (!req) return [];
  if (Array.isArray(req.ranges)) {
    return (spots || []).filter(sp => sp && Array.isArray(sp.positions) &&
      Array.isArray(sp.ranges) && sp.ranges.length === req.ranges.length &&
      cents(sp.pot_bb) === cents(req.starting_pot) &&
      (req.stacks || []).length === (sp.stacks_bb || []).length &&
      sp.stacks_bb.every((x, i) => cents(x) === cents(req.stacks[i])));
  }
  return (spots || []).filter(sp => sp && !Array.isArray(sp.positions) &&
    typeof sp.range_oop === 'string' && typeof sp.range_ip === 'string' &&
    num(sp.pot_bb) === num(req.starting_pot) &&
    num(sp.eff_stack_bb) === num(req.effective_stack));
}

/**
 * The newest export the spot was built from, or null. `setupText(text)`
 * resolves to the text SETUP sends for a range (an export's own text is
 * written differently), so the ranges compare as SETUP built them.
 */
export async function findLabExport(spots, req, setupText) {
  const wanted = Array.isArray(req?.ranges) ? req.ranges : [req?.range_oop, req?.range_ip];
  for (const sp of labCandidates(spots, req)) {
    const own = Array.isArray(sp.ranges) ? sp.ranges : [sp.range_oop, sp.range_ip];
    try {
      const texts = await Promise.all(own.map(setupText));
      if (texts.every((t, i) => t === wanted[i])) return sp;
    } catch { /* an export whose range no longer parses is not a match */ }
  }
  return null;
}

/** The steps before the flop as Browse shows them: who put money in, and how.
 *  Folds are left out, they are only dead money in the pot. */
export function labSegments(steps, shown = pos => pos) {
  return steps.filter(s => s.kind !== 'fold').map(s => ({ pos: shown(s.pos), label: s.label }));
}

/** What Browse keeps of an export: the preflop line and the player models. */
export function labBrowseContext(ex) {
  return {
    potBb: ex.pot_bb,
    effStackBb: ex.eff_stack_bb,
    segments: ex.segments || [],
    villains: ex.villains && !Array.isArray(ex.villains) ? [ex.villains.oop, ex.villains.ip] : ex.villains || null,
    aggressor: ex.aggressor ?? null,
    pot_type: ex.pot_type ?? null,
  };
}
