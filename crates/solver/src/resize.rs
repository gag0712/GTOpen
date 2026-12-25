//! Other bet sizes at one decision: what comes after a decision, built and
//! solved again on its own with other sizes for the player to act there.
//!
//! Both players bring to the decision exactly the ranges they bring in the
//! solve (`Solver::branch_at` reads them), and everything else is the solve's
//! own game: the money already in, stacks, rake or prizes, and the bet sizes
//! at every later decision. The tree goes on from the middle of the street
//! (`tree::Start`), so amounts, raise limits and EVs are in the units of the
//! whole tree and can be put next to them.
//!
//! What it says is which size does better HERE against a player who answers
//! it well. It is not a solve of the whole game with that size: with it both
//! players would get here with other ranges. So nothing in this module gives
//! an exploitability of the whole game.
//!
//! The solver the branch is read from is only read.

use std::{collections::HashMap, sync::Arc};

use crate::{
    cards::*,
    cfr::Solver,
    game::{HandInfo, Spot, SpotConfig},
    query::{HistoryStep, NodeView, PathStep},
    store::Storage,
    tree::{BetSize, Start, KIND_ACTION},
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
    /// Who acts there, and the pot.
    pub player: u8,
    pub pot: f64,
    pub street: u8,
    /// The same decision as the solve plays it.
    pub before: Worth,
}

/// A decision solved again with other sizes.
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
        // a lock sits on the branch of its group of like cards that is solved
        let canon = self.walk_path(&self.canonical_path(path))?.node_idx;
        if self.locked_from(walk.node_idx) || self.locked_from(canon) {
            return Err(
                "This decision, or one after it, is locked. With other sizes the lock would have \
                 no place to go, so remove it to compare sizes here."
                    .into(),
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
        let mut history = self.build_history(path)?;
        history.truncate(path.len());
        Ok(Branch {
            config: SpotConfig {
                board: board.iter().map(|&c| card_to_string(c)).collect(),
                ..spot.config.clone()
            },
            start,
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
            pot: node.put[0] + node.put[1],
            street: node.street,
            before: self.worth_at(walk.node_idx, &walk.reach, walk.dealt)?,
            board,
        })
    }

    /// Whether a decision at or below `node_idx` holds a lock.
    fn locked_from(&self, node_idx: u32) -> bool {
        if self.locks.is_empty() {
            return false;
        }
        let tree = &self.spot.tree;
        let mut todo = vec![node_idx];
        while let Some(i) = todo.pop() {
            if self.locks.contains_key(&i) {
                return true;
            }
            let n = &tree.nodes[i as usize];
            let from = n.children_start as usize;
            todo.extend(
                tree.children[from..from + n.num_children as usize]
                    .iter()
                    .filter(|&&c| c != crate::tree::SENTINEL),
            );
        }
        false
    }

    /// What the node is worth to both ranges as played, and how far that play
    /// is from the best against it.
    fn worth_at(
        &self,
        node_idx: u32,
        reach: &[Vec<f32>; 2],
        dealt: crate::game::Dealt,
    ) -> Result<Worth, String> {
        let put = self.spot.tree.nodes[node_idx as usize].put;
        let (mut ev, mut gap) = ([0f64; 2], 0f64);
        for p in 0..2 {
            let valid = self.valid_opp_sum(p, &reach[1 - p]);
            let pairs: f64 = reach[p]
                .iter()
                .zip(&valid)
                .map(|(&r, v)| r as f64 * v)
                .sum();
            if pairs <= 0.0 || !pairs.is_finite() {
                return Err("The hands that get here cannot be held together.".into());
            }
            let of = |cfv: Vec<f32>| -> f64 {
                let sum: f64 = reach[p]
                    .iter()
                    .zip(&cfv)
                    .map(|(&r, &v)| r as f64 * v as f64)
                    .sum();
                sum / pairs
            };
            let plays = of(self.traverse_avg(node_idx, p, &reach[1 - p], dealt));
            let best = of(self.traverse_br(node_idx, p, &reach[1 - p], dealt));
            ev[p] = plays + put[p];
            gap += (best - plays) / 2.0;
        }
        Ok(Worth { ev, gap })
    }
}

impl Branch {
    /// Everything after the decision, unsolved, with `sizes` (and no others)
    /// for the player to act there; `None` keeps the solve's own sizes. The
    /// build stops at `max_nodes`.
    pub fn spot(
        &self,
        sizes: Option<&[BetSize]>,
        max_nodes: Option<usize>,
    ) -> Result<Spot, String> {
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
        s.worth_at(0, &s.spot.weights, Default::default())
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
