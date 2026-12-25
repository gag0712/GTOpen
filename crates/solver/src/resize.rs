//! Solving on from one decision: what comes after it, built and solved again
//! on its own. With other sizes for the player to act there it says which size
//! does better, with the solve's own sizes it gets closer than the solve,
//! which has worked little on a line that is hardly ever played.
//!
//! Both players bring to the decision exactly the ranges they bring in the
//! solve (`Solver::branch_at` reads them), and everything else is the solve's
//! own game: the money already in, stacks, rake or prizes, and the bet sizes
//! at every later decision. The tree goes on from the middle of the street
//! (`tree::Start`), so amounts, raise limits and EVs are in the units of the
//! whole tree and can be put next to them.
//!
//! What it says holds HERE, for the ranges that get here and against a player
//! who answers well. It is not a solve of the whole game: with another size
//! both players would get here with other ranges. So nothing in this module
//! gives an exploitability of the whole game.
//!
//! The solver the branch is read from is only read.

use std::{collections::HashMap, sync::Arc};

use crate::{
    cards::*,
    cfr::Solver,
    game::{HandInfo, Spot, SpotConfig},
    query::{HistoryStep, NodeView, PathStep, Walk},
    store::Storage,
    tree::{BetSize, Start, KIND_ACTION, KIND_CHANCE, SENTINEL},
};

/// Hands that get to the decision less than this often, against the hand that
/// does most, are left out.
const ARRIVES: f32 = 1e-5;

/// What a decision is worth to both players, in the units of `/api/node`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Worth {
    /// Average EV of each player's range (chips owned of the final pot).
    pub ev: [f64; 2],
    /// How much a perfect opponent could still gain from here on, in chips
    /// (both players' average, as `Solver::exploitability`).
    pub gap: f64,
}

impl Worth {
    /// From what the node is worth to each player as played and, `true`, by
    /// the best play against the other's (`Solver::value_at`).
    fn of(
        put: [f64; 2],
        mut value: impl FnMut(usize, bool) -> Result<f64, String>,
    ) -> Result<Worth, String> {
        let (mut ev, mut gap) = ([0f64; 2], 0f64);
        for p in 0..2 {
            let plays = value(p, false)?;
            ev[p] = plays + put[p];
            gap += (value(p, true)? - plays) / 2.0;
        }
        Ok(Worth { ev, gap })
    }
}

/// A lock at the decision or after it.
struct Lock {
    /// The steps to it from the decision: an action's index, a card's number.
    steps: Vec<u8>,
    sigma: Vec<f32>,
    label: String,
}

/// One decision of a solve, with everything needed to solve on from it.
pub struct Branch {
    config: SpotConfig,
    board: Vec<Card>,
    start: Start,
    hands: [Vec<HandInfo>; 2],
    /// Reach was divided by this, so the ranges solve at a normal size.
    scale: [f32; 2],
    /// Range weight at the root of the whole tree, by combo.
    weights: [HashMap<usize, f32>; 2],
    /// The line's steps up to the decision.
    history: Vec<HistoryStep>,
    positions: Option<[String; 2]>,
    locks: Vec<Lock>,
    /// The decision in the solve's own tree (on the card that is solved, of
    /// like ones), and what is in the pot there.
    at: Walk,
    put: [f64; 2],
    /// Who acts there, and the pot.
    pub player: u8,
    pub pot: f64,
    pub street: u8,
}

/// A decision solved again.
pub struct Resized {
    pub solver: Solver,
    branch: Arc<Branch>,
}

impl Solver {
    /// Read the decision at `path` out of this solve. Refuses, in words for
    /// the user, where the ranges or the play from here on would not be the
    /// solve's own.
    pub fn branch_at(&self, path: &[PathStep]) -> Result<Branch, String> {
        let spot = &*self.spot;
        let walk = self.walk_path(path)?;
        let node = &spot.tree.nodes[walk.node_idx as usize];
        if node.kind != KIND_ACTION {
            return Err("Nobody acts here. Pick a decision in the line above.".into());
        }
        if self.has_fits() {
            return Err(
                "A \"Least exploitable\" lock is still being worked out. Solve again first.".into(),
            );
        }
        let start = spot
            .tree
            .start_at(path.iter().map(|s| match s {
                PathStep::Action { index } => Some(*index),
                PathStep::Card { .. } => None,
            }))
            .ok_or("path step does not match node type")?;
        let mut board = spot.board.clone();
        board.extend(&walk.dealt.cards[..walk.dealt.len as usize]);
        let dead = board.iter().fold(0u64, |m, &c| m | card_mask(c));

        let mut hands: [Vec<HandInfo>; 2] = Default::default();
        let mut scale = [0f32; 2];
        for p in 0..2 {
            let most = walk.reach[p].iter().copied().fold(0f32, f32::max);
            if !(most > 0.0 && most.is_finite()) {
                return Err("No hands get to this decision in the solve.".into());
            }
            scale[p] = most;
            for (h, &r) in spot.hands[p].iter().zip(&walk.reach[p]) {
                let weight = r / most;
                if weight > ARRIVES && h.mask & dead == 0 {
                    hands[p].push(HandInfo {
                        weight,
                        ..h.clone()
                    });
                }
            }
        }
        // What the decision is worth is asked where the locks sit: a best
        // reply on a twin of that card would find none and beat them.
        let at = self.walk_path(&self.canonical_path(path))?;
        let mut history = self.build_history(path)?;
        history.truncate(path.len());
        Ok(Branch {
            config: SpotConfig {
                board: board.iter().map(|&c| card_to_string(c)).collect(),
                ..spot.config.clone()
            },
            start,
            locks: self.locks_from(path, &hands)?,
            hands,
            scale,
            weights: [0, 1].map(|p| {
                spot.hands[p]
                    .iter()
                    .map(|h| (combo_index(h.c1, h.c2), h.weight))
                    .collect()
            }),
            history,
            positions: self.positions.clone(),
            player: node.player,
            put: node.put,
            pot: node.put[0] + node.put[1],
            street: node.street,
            at,
            board,
        })
    }

    /// The locks at the decision at `path` and after it, for the hands that
    /// get there. A lock holds on every branch of its group of like cards but
    /// sits on the one that is solved, so the walk goes down that one:
    /// `suits` turns the cards asked about into its cards.
    fn locks_from(
        &self,
        path: &[PathStep],
        hands: &[Vec<HandInfo>; 2],
    ) -> Result<Vec<Lock>, String> {
        let mut out = Vec::new();
        if self.locks.is_empty() {
            return Ok(out);
        }
        let tree = &self.spot.tree;
        let (canon, suits) = self.canonical_path_with_perm(path);
        let at = self.walk_path(&canon)?;
        // where each combo is among the solve's hands
        let place = [0, 1].map(|p| {
            let mut place = [0usize; 1326];
            for (i, h) in self.spot.hands[p].iter().enumerate() {
                place[combo_index(h.c1, h.c2)] = i;
            }
            place
        });
        let mut todo = vec![(at.node_idx, at.dealt, suits, Vec::new())];
        while let Some((i, dealt, suits, steps)) = todo.pop() {
            let n = &tree.nodes[i as usize];
            let child = |k: u8| tree.children[n.children_start as usize + k as usize];
            let then = |s: u8| steps.iter().copied().chain([s]).collect::<Vec<u8>>();
            if n.kind == KIND_CHANCE {
                for c in 0..52 {
                    let mut suits = suits;
                    let solved = self.canonical_card(c, &dealt, &mut suits);
                    if child(solved) != SENTINEL && !dealt.contains(solved) {
                        todo.push((child(solved), dealt.push(solved), suits, then(c)));
                    }
                }
            } else if n.kind == KIND_ACTION {
                todo.extend((0..n.num_children).map(|a| (child(a), dealt, suits, then(a))));
                let Some(held) = self.locks.get(&i) else {
                    continue;
                };
                let p = n.player as usize;
                let from: Vec<usize> = hands[p]
                    .iter()
                    .map(|h| [h.c1, h.c2].map(|c| permute_card(c, &suits)))
                    .map(|[c1, c2]| place[p][combo_index(c1, c2)])
                    .collect();
                out.push(Lock {
                    steps,
                    sigma: held
                        .chunks_exact(self.spot.hands[p].len())
                        .flat_map(|action| from.iter().map(|&h| action[h]))
                        .collect(),
                    label: self.lock_labels.get(&i).cloned().unwrap_or_default(),
                });
            }
        }
        Ok(out)
    }

    /// What the node is worth to `p`'s range on average, beyond what `p` has
    /// put in: as played or, with `best`, by the best play against the
    /// other's.
    fn value_at(&self, at: &Walk, p: usize, best: bool) -> Result<f64, String> {
        let (own, other) = (&at.reach[p], &at.reach[1 - p]);
        let valid = self.valid_opp_sum(p, other);
        let pairs: f64 = own.iter().zip(&valid).map(|(&r, v)| r as f64 * v).sum();
        if pairs <= 0.0 || !pairs.is_finite() {
            return Err("The hands that get here cannot be held together.".into());
        }
        let cfv = if best {
            self.traverse_br(at.node_idx, p, other, at.dealt)
        } else {
            self.traverse_avg(at.node_idx, p, other, at.dealt)
        };
        let sum: f64 = own
            .iter()
            .zip(&cfv)
            .map(|(&r, &v)| r as f64 * v as f64)
            .sum();
        Ok(sum / pairs)
    }
}

impl Branch {
    /// One of the four numbers behind [`Branch::worth`], from the solve the
    /// branch was read from. Takes a walk of everything after the decision.
    pub fn value(&self, solve: &Solver, p: usize, best: bool) -> Result<f64, String> {
        solve.value_at(&self.at, p, best)
    }

    /// What the decision is worth as the solve plays it. `value` gives the
    /// numbers behind it ([`Branch::value`]) one at a time, so whoever else
    /// waits for the solve can have it in between.
    pub fn worth(
        &self,
        value: impl FnMut(usize, bool) -> Result<f64, String>,
    ) -> Result<Worth, String> {
        Worth::of(self.put, value)
    }

    /// Memory the solve's locks take up in the branch.
    pub fn lock_bytes(&self) -> u64 {
        self.locks.iter().map(|l| l.sigma.len() as u64 * 4).sum()
    }

    /// Everything after the decision, unsolved, with `sizes` (and no others)
    /// for the player to act there; `None` keeps the solve's own sizes. The
    /// build stops at `max_nodes`.
    pub fn spot(
        &self,
        sizes: Option<&[BetSize]>,
        max_nodes: Option<usize>,
    ) -> Result<Spot, String> {
        if sizes.is_some() && !self.locks.is_empty() {
            return Err(
                "This decision, or one after it, is locked. With other sizes the lock would have \
                 no place to go, so remove it to compare sizes here."
                    .into(),
            );
        }
        let spot = Spot::from_start(
            self.config.clone(),
            self.board.clone(),
            self.hands.clone(),
            &self.start,
            sizes,
            max_nodes,
        )?;
        let bets = spot.tree.actions[..spot.tree.nodes[0].num_children as usize]
            .iter()
            .any(|a| a.is_aggressive());
        if sizes.is_some() && !bets {
            return Err("There is no bet or raise to make here: the stacks are in, or the raises for this street are used up.".into());
        }
        Ok(spot)
    }

    /// The branch on `spot` (one of `Branch::spot`), ready to be solved.
    pub fn solver(self: &Arc<Self>, spot: Spot, storage: Storage) -> Resized {
        let mut solver = Solver::with_storage(Arc::new(spot), storage);
        solver.positions = self.positions.clone();
        // with locks the spot has the solve's own sizes: the same steps lead
        // to the same decisions
        for lock in &self.locks {
            let tree = &solver.spot.tree;
            let node = lock.steps.iter().fold(0u32, |n, &s| {
                tree.children[tree.nodes[n as usize].children_start as usize + s as usize]
            });
            solver.put_lock(node, lock.sigma.clone(), lock.label.clone());
        }
        Resized {
            solver,
            branch: self.clone(),
        }
    }
}

impl Resized {
    /// How far the play is from the best against it, in chips.
    pub fn gap(&self) -> f64 {
        self.solver.exploitability()
    }

    pub fn worth(&self) -> Result<Worth, String> {
        let s = &self.solver;
        let at = s.walk_path(&[])?;
        Worth::of(s.spot.tree.nodes[0].put, |p, best| s.value_at(&at, p, best))
    }

    /// The first decision's actions and how often the range takes each.
    pub fn plays(&self) -> Result<(Vec<crate::query::ActionView>, Vec<f64>), String> {
        self.solver.action_shares(&[], &[])
    }

    /// The node `path` leads to from the decision, as `/api/node` gives it
    /// for the whole tree: how often hands get here, their weights and the
    /// line are the whole tree's.
    pub fn view(&self, path: &[PathStep]) -> Result<NodeView, String> {
        let mut v = self.solver.node_view(path)?;
        let b = &*self.branch;
        for (p, player) in v.players.iter_mut().enumerate() {
            for h in &mut player.hands {
                h.reach *= b.scale[p];
                h.valid *= b.scale[1 - p];
                if let Some(&w) = b.weights[p].get(&combo_index(h.c1, h.c2)) {
                    h.weight = w;
                }
            }
        }
        let own = std::mem::take(&mut v.history);
        v.history = b.history.iter().cloned().chain(own).collect();
        Ok(v)
    }
}
