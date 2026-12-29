//! Solving on from one decision of a three-player solve: the counterpart of
//! `crate::resize`, with the same meaning. What three players add:
//!
//! * A player who folded on the way there has the hands they folded with for
//!   the rest of the hand, and those cards are gone, exactly as in the solve.
//!   So where two are left it goes on as a three-player game.
//! * How far the play is from the best is the average of those still in the
//!   hand. One who has folded has nothing left to gain.
//! * With three players there is more than one equilibrium. A small gap says
//!   that nobody can gain much by playing differently, not that the EVs are
//!   the only ones the decision could have.
//!
//! The solver the branch is read from is only read.

use std::{collections::HashMap, sync::Arc};

use super::{
    eval::compatible_mass,
    query::{
        action_views, build_history, ev_budget, folds_for_prizes, node_view, walk, MwNodeView,
    },
    solver::{Dealt, MwSolver},
    tree::{others, MwStart, KIND_ACTION, NP},
    MwSpot, MwSpotConfig,
};
use crate::{
    cards::*,
    game::HandInfo,
    query::{ActionView, HistoryStep, PathStep},
    resize::{some_bet, Lock, Locks, ARRIVES},
    store::Storage,
    tree::BetSize,
};

/// What a decision is worth to the three players, in the units of
/// `/api/mw/node`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MwWorth {
    /// Average EV of each player's range (chips owned of the final pot), 0
    /// for one who has folded.
    pub ev: [f64; NP],
    /// How much a player could still gain from here on by the best play
    /// against the other two, in chips: the average of those still in.
    pub gap: f64,
}

impl MwWorth {
    /// From what the node is worth to each player as played and by the best
    /// play against the others' (`MwSolver::values_at`).
    fn of(
        live: u8,
        mut value: impl FnMut(usize) -> Result<[f64; 2], String>,
    ) -> Result<MwWorth, String> {
        let (mut ev, mut gap) = ([0f64; NP], 0f64);
        for p in (0..NP).filter(|p| live & (1 << p) != 0) {
            let [plays, best] = value(p)?;
            ev[p] = plays;
            gap += (best - plays).max(0.0);
        }
        let gap = gap / live.count_ones() as f64;
        Ok(MwWorth { ev, gap })
    }
}

/// A decision in a solve's own tree.
struct At {
    node: u32,
    reach: [Vec<f32>; NP],
    dealt: Dealt,
}

/// One decision of a solve, with everything needed to solve on from it.
pub struct MwBranch {
    config: MwSpotConfig,
    board: Vec<Card>,
    start: MwStart,
    hands: [Vec<HandInfo>; NP],
    /// Reach was divided by this, so the ranges solve at a normal size.
    scale: [f32; NP],
    /// Range weight at the root of the whole tree, by combo.
    weights: [HashMap<usize, f32>; NP],
    /// The line's steps up to the decision.
    history: Vec<HistoryStep>,
    locks: Locks,
    at: At,
    /// Who has not folded, a bit each.
    live: u8,
    /// Who acts there, and the pot.
    pub player: u8,
    pub pot: f64,
    pub street: u8,
    /// Working out what the decision is worth is no more to wait for than
    /// Browse's own numbers there (`ev_budget`).
    pub quick: bool,
}

/// A decision solved again.
pub struct MwResized {
    pub solver: MwSolver,
    branch: Arc<MwBranch>,
}

/// The steps as the slots of the children they lead to: an action's index, a
/// card's number.
fn slots(path: &[PathStep]) -> Result<Vec<usize>, String> {
    path.iter()
        .map(|step| match step {
            PathStep::Action { index } => Ok(*index),
            PathStep::Card { card } => card_from_str(card).map(usize::from),
        })
        .collect()
}

impl MwSolver {
    /// Read the decision at `path` out of this solve. Refuses, in words for
    /// the user, where the ranges or the play from here on would not be the
    /// solve's own.
    pub fn branch_at(&self, path: &[PathStep]) -> Result<MwBranch, String> {
        let spot = &*self.spot;
        let (idx, reach, dealt) = walk(self, path)?;
        let node = &spot.tree.nodes[idx as usize];
        if node.kind != KIND_ACTION {
            return Err("Nobody acts here. Pick a decision in the line above.".into());
        }
        let start = spot
            .tree
            .start_at(slots(path)?)
            .ok_or("path step does not match node type")?;
        let board = [&spot.board[..], dealt.as_slice()].concat();
        let dead = board.iter().fold(0u64, |m, &c| m | card_mask(c));

        let mut hands: [Vec<HandInfo>; NP] = Default::default();
        let mut scale = [0f32; NP];
        for p in 0..NP {
            let most = reach[p].iter().copied().fold(0f32, f32::max);
            if !(most > 0.0 && most.is_finite()) {
                return Err("No hands get to this decision in the solve.".into());
            }
            scale[p] = most;
            for (h, &r) in spot.hands[p].iter().zip(&reach[p]) {
                let weight = r / most;
                if weight > ARRIVES && h.mask & dead == 0 {
                    hands[p].push(HandInfo {
                        weight,
                        ..h.clone()
                    });
                }
            }
        }
        let mut history = build_history(self, path)?;
        history.truncate(path.len());
        let actions = spot.tree.node_actions(node).iter().copied();
        let labels = action_views(self, idx).into_iter().map(|a| a.label);
        let swaps = match self.use_isomorphism {
            true => spot.perms_fixing(dealt.as_slice()),
            false => vec![0],
        };
        let locks = Locks {
            actions: actions.zip(labels).collect(),
            swaps: swaps.iter().map(|&k| spot.suit_perms[k]).collect(),
            list: self.locks_from(path, &hands)?,
        };
        // What the decision is worth is asked where the locks sit: a best
        // reply on a twin of that card would find none and beat them.
        let (at, reach, dealt) = walk(self, &self.canonical_path_with_perm(path).0)?;
        Ok(MwBranch {
            config: MwSpotConfig {
                board: board.iter().map(|&c| card_to_string(c)).collect(),
                ..spot.config.clone()
            },
            start,
            locks,
            hands,
            scale,
            weights: spot.hands.each_ref().map(|hands| {
                let weight = |h: &HandInfo| (combo_index(h.c1, h.c2), h.weight);
                hands.iter().map(weight).collect()
            }),
            history,
            live: node.live,
            player: node.player,
            pot: node.put.iter().map(|&x| x as f64).sum(),
            street: node.street,
            quick: ev_budget(self, node).1,
            at: At {
                node: at,
                reach,
                dealt,
            },
            board,
        })
    }

    /// The locks at the decision at `path` and after it, for the hands that
    /// get there. A lock holds on every branch of its group of like cards but
    /// sits on the one that is solved. So each is followed there, and at a
    /// card every card that is solved as that one gets it too: `suits` turns
    /// the cards asked about into those of the solved branch.
    fn locks_from(
        &self,
        path: &[PathStep],
        hands: &[Vec<HandInfo>; NP],
    ) -> Result<Vec<Lock>, String> {
        let mut out = Vec::new();
        if self.locks.is_empty() {
            return Ok(out);
        }
        let spot = &*self.spot;
        let (canon, suits) = self.canonical_path_with_perm(path);
        let dealt = walk(self, &canon)?.2;
        let canon = slots(&canon)?;
        let mut locked: Vec<u32> = self.locks.keys().copied().collect();
        locked.sort_unstable();
        for idx in locked {
            let to = spot.path_to_node(idx).ok_or("a lock is not in the tree")?;
            if !slots(&to)?.starts_with(&canon) {
                continue; // before the decision, or on another line
            }
            let mut ways = vec![(Vec::new(), dealt, suits)];
            for step in &to[canon.len()..] {
                let mut on = Vec::new();
                for (steps, dealt, suits) in ways {
                    let then = |s: u8| [&steps[..], &[s]].concat();
                    match step {
                        PathStep::Action { index } => on.push((then(*index as u8), dealt, suits)),
                        PathStep::Card { card } => {
                            let solved = card_from_str(card)?;
                            for c in 0..52 {
                                let mut suits = suits;
                                if self.canonical_card(c, dealt, &mut suits) == solved {
                                    on.push((then(c), dealt.push(solved), suits));
                                }
                            }
                        }
                    }
                }
                ways = on;
            }
            let p = spot.tree.nodes[idx as usize].player as usize;
            for (steps, _, suits) in ways {
                let from: Vec<usize> = hands[p]
                    .iter()
                    .map(|h| [h.c1, h.c2].map(|c| permute_card(c, &suits)))
                    .map(|[c1, c2]| spot.combo_hand[p][combo_index(c1, c2)] as usize)
                    .collect();
                out.push(Lock {
                    steps,
                    sigma: self.locks[&idx]
                        .chunks_exact(spot.hands[p].len())
                        .flat_map(|action| from.iter().map(|&h| action[h]))
                        .collect(),
                    label: self.lock_labels.get(&idx).cloned().unwrap_or_default(),
                });
            }
        }
        Ok(out)
    }

    /// What the node is worth to `p`'s range on average, counted from giving
    /// up there (`query::zeros`): as played, and by the best play against the
    /// others'.
    fn values_at(&self, at: &At, p: usize) -> Result<[f64; 2], String> {
        let reach = at.reach.each_ref().map(Vec::as_slice);
        let mut mass = vec![0f32; reach[p].len()];
        compatible_mass(&self.spot, p, reach, &mut mass);
        let sum = |values: &[f32]| -> f64 {
            let each = reach[p].iter().zip(values);
            each.map(|(&r, &v)| r as f64 * v as f64).sum()
        };
        let deals = sum(&mass);
        if deals <= 0.0 || !deals.is_finite() {
            return Err("The hands that get here cannot be held together.".into());
        }
        let (best, plays) = self.best_and_played(at.node, p, reach, at.dealt);
        let node = &self.spot.tree.nodes[at.node as usize];
        let zero = match folds_for_prizes(&self.spot, node, p) {
            Some(a) => {
                let child = self.spot.tree.child(node, a);
                sum(&self.node_values(child, p, reach, at.dealt, false)) / deals
            }
            None => self.spot.given_up(node, p),
        };
        Ok([sum(&plays) / deals - zero, sum(&best) / deals - zero])
    }
}

impl MwBranch {
    /// One player's part of [`MwBranch::worth`], from the solve the branch
    /// was read from. Takes a walk of everything after the decision.
    pub fn value(&self, solve: &MwSolver, p: usize) -> Result<[f64; 2], String> {
        solve.values_at(&self.at, p)
    }

    /// What the decision is worth as the solve plays it. `value` gives the
    /// numbers behind it ([`MwBranch::value`]) a player at a time, so whoever
    /// else waits for the solve can have it in between.
    pub fn worth(
        &self,
        value: impl FnMut(usize) -> Result<[f64; 2], String>,
    ) -> Result<MwWorth, String> {
        MwWorth::of(self.live, value)
    }

    /// Memory the solve's locks take up in the branch.
    pub fn lock_bytes(&self) -> u64 {
        self.locks.bytes()
    }

    /// Refuses, in words for the user, `sizes` that leave a lock from here on
    /// without its place (`Locks::check`) or are no bet here (`some_bet`).
    pub fn takes(&self, sizes: &[BetSize]) -> Result<(), String> {
        let now = |sizes: &[BetSize]| self.start.actions(&self.config.tree, sizes);
        self.locks.check(&now(sizes))?;
        some_bet(now, sizes)
    }

    /// Everything after the decision, unsolved, with `sizes` (and no others)
    /// for the player to act there; `None` keeps the solve's own sizes. The
    /// build stops at `max_nodes`.
    pub fn spot(
        &self,
        sizes: Option<&[BetSize]>,
        max_nodes: Option<usize>,
    ) -> Result<MwSpot, String> {
        if let Some(sizes) = sizes {
            self.takes(sizes)?;
        }
        MwSpot::from_start(
            self.config.clone(),
            self.board.clone(),
            self.hands.clone(),
            self.locks.swaps(),
            &self.start,
            sizes,
            max_nodes,
        )
    }

    /// The branch on `spot` (one of `MwBranch::spot`), ready to be solved.
    pub fn solver(self: &Arc<Self>, spot: MwSpot, storage: Storage) -> MwResized {
        let spot = Arc::new(spot);
        let mut solver = MwSolver::new(spot.clone(), storage);
        let tree = &spot.tree;
        for (steps, lock) in self.locks.placed(tree.node_actions(&tree.nodes[0])) {
            let node = steps
                .iter()
                .fold(0, |n, &s| tree.child(&tree.nodes[n as usize], s));
            solver.put_lock(node, lock.sigma.clone(), lock.label.clone());
        }
        MwResized {
            solver,
            branch: self.clone(),
        }
    }
}

impl MwResized {
    /// How far the play is from the best against it, in chips
    /// (`MwWorth::gap`).
    pub fn gap(&self) -> f64 {
        self.gap_of(self.solver.exploitability().1)
    }

    /// `gap`, from what each player could gain.
    pub fn gap_of(&self, gaps: [f64; NP]) -> f64 {
        gaps.iter().sum::<f64>() / self.branch.live.count_ones() as f64
    }

    pub fn worth(&self) -> Result<MwWorth, String> {
        let (node, reach, dealt) = walk(&self.solver, &[])?;
        let at = At { node, reach, dealt };
        self.branch.worth(|p| self.solver.values_at(&at, p))
    }

    /// The first decision's actions and how often the range takes each.
    pub fn plays(&self) -> Result<(Vec<ActionView>, Vec<f64>), String> {
        let (_, freqs, actions) = self.solver.range_play(&[])?;
        Ok((actions, freqs))
    }

    /// The node `path` leads to from the decision, as `/api/mw/node` gives it
    /// for the whole tree: how often hands get here, their weights and the
    /// line are the whole tree's.
    pub fn view(&self, path: &[PathStep]) -> Result<MwNodeView, String> {
        let mut v = node_view(&self.solver, path)?;
        let b = &*self.branch;
        for (p, player) in v.players.iter_mut().enumerate() {
            let (q, r) = others(p);
            for h in &mut player.hands {
                h.reach *= b.scale[p];
                h.valid *= b.scale[q] * b.scale[r];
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
