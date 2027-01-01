//! What a seat can make behind each of its actions: the walk under `PreflopSolver::action_values`.
//!
//! The accuracy check (`traverse_checkpoint`) walks every line of the game. Nearly all of its time
//! goes into pots three or more seats see, because `multiway.rs` prices each of them over 1,024
//! boards. In a solved game the other seats take most of those lines less than once in a million
//! hands, too seldom to move a value that is read to a hundredth of a bb. This walk leaves them
//! out and lets the lines beside them stand for them.

use rayon::prelude::*;

use super::{PreflopSolver, KIND_ACTION, NUM_CLASSES, PAR_DEPTH};

/// The other seats' lines that come up less often than this behind the decision are left out.
const RARE: f64 = 1e-6;

impl PreflopSolver {
    /// The most seat `p` can make with each class from `node` on, times the other seats' reach
    /// mass: `traverse_checkpoint` in best-reply mode, without the rare lines. `chance` is how
    /// often the others' play leads here from the decision the values are for (infinite: leave
    /// nothing out). None when `stop` ended it.
    pub(super) fn reply_values(
        &self,
        node: usize,
        p: usize,
        reaches: &mut [Vec<f32>],
        chance: f64,
        depth: u32,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Vec<f32>> {
        if stop() {
            return None;
        }
        let nd = &self.nodes[node];
        let mut out = vec![0f32; NUM_CLASSES];
        if nd.kind != KIND_ACTION || self.settled(nd, p) {
            self.terminal_value(node, p, reaches, &mut out);
            return Some(out);
        }
        let (actor, na) = (nd.actor as usize, nd.actions.len());
        let forced = self.forced_sigma(node);
        // the seat's own best action, except where a lock or its model decides for it
        let best =
            actor == p && !((forced.is_some() || self.seat_frozen[p]) && self.constrained_br(p));
        let sigma = forced.unwrap_or_else(|| self.average_strategy(node));
        let here = reaches[actor].clone();
        let taken = |a: usize, h: usize| here[h] * sigma[a * NUM_CLASSES + h];

        // How much of the chance to get here each action takes along: all of it for the seat's
        // own, its share for another seat's, nothing for one that is left out.
        let (mut along, mut scale) = (vec![chance; na], 1f32);
        if actor != p {
            let sum = |a: usize| (0..NUM_CLASSES).map(|h| taken(a, h) as f64).sum::<f64>();
            let sums: Vec<f64> = (0..na).map(sum).collect();
            let all: f64 = sums.iter().sum();
            if all <= 0.0 {
                return Some(out);
            }
            let most = sums.iter().copied().fold(0.0, f64::max);
            let mut kept = 0.0;
            for a in 0..na {
                along[a] *= sums[a] / all;
                if sums[a] == most || along[a] >= RARE {
                    kept += sums[a];
                } else {
                    along[a] = 0.0;
                }
            }
            scale = (all / kept) as f32;
        }
        let child = |a: usize, reaches: &mut [Vec<f32>]| {
            if along[a] <= 0.0 {
                return Some(None);
            }
            for (h, r) in reaches[actor].iter_mut().enumerate() {
                *r = taken(a, h);
            }
            self.reply_values(self.child(node, a), p, reaches, along[a], depth + 1, stop)
                .map(Some)
        };
        let values: Option<Vec<Option<Vec<f32>>>> = if depth < PAR_DEPTH {
            let base: &[Vec<f32>] = reaches;
            (0..na)
                .into_par_iter()
                .map(|a| child(a, &mut base.to_vec()))
                .collect()
        } else {
            let values = (0..na).map(|a| child(a, reaches)).collect();
            reaches[actor].copy_from_slice(&here);
            values
        };
        if best {
            out.fill(f32::NEG_INFINITY);
        }
        for (a, values) in values?.iter().enumerate() {
            let Some(values) = values else { continue };
            for h in 0..NUM_CLASSES {
                if best {
                    out[h] = out[h].max(values[h]);
                } else if actor == p {
                    out[h] += sigma[a * NUM_CLASSES + h] * values[h];
                } else {
                    out[h] += scale * values[h];
                }
            }
        }
        Some(out)
    }
}
