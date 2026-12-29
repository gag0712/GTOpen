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
    tree::{Action, BetSize, Start, KIND_ACTION, KIND_CHANCE, SENTINEL},
};

/// Hands that get to the decision less than this often, against the hand that
/// does most, are left out.
pub(crate) const ARRIVES: f32 = 1e-5;

/// Said where the player to act has no bet or raise to size.
const NO_BET: &str = "There is no bet or raise to make here: the stacks are in, or the raises for this street are used up.";
/// ... and where there is one, but not of the sizes given.
const NOT_OF_THESE: &str = "One of these sizes is no bet here: 3x raises a bet that somebody made, and a300 is all-in only where that is at most 300% of the pot. Give percent of the pot instead, like 75.";

/// Refuses, in words for the user, `sizes` that are no bet or raise at a
/// decision. `now`: what can be done there with the sizes it is given.
pub(crate) fn some_bet(
    now: impl Fn(&[BetSize]) -> Vec<Action>,
    sizes: &[BetSize],
) -> Result<(), String> {
    let bets = |sizes: &[BetSize]| now(sizes).iter().any(Action::is_aggressive);
    if bets(sizes) {
        return Ok(());
    }
    let why = match bets(&[BetSize::AllIn]) {
        true => NOT_OF_THESE,
        false => NO_BET,
    };
    Err(why.into())
}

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
    fn of(mut value: impl FnMut(usize, bool) -> Result<f64, String>) -> Result<Worth, String> {
        let (mut ev, mut gap) = ([0f64; 2], 0f64);
        for (p, ev) in ev.iter_mut().enumerate() {
            *ev = value(p, false)?;
            gap += (value(p, true)? - *ev) / 2.0;
        }
        Ok(Worth { ev, gap })
    }
}

/// A lock at the decision or after it.
pub(crate) struct Lock {
    /// The steps to it from the decision: an action's index, a card's number.
    pub steps: Vec<u8>,
    pub sigma: Vec<f32>,
    pub label: String,
}

/// The locks a branch takes along.
pub(crate) struct Locks {
    /// What can be done at the decision in the solve, with its label.
    pub actions: Vec<(Action, String)>,
    /// The suit swaps that change nothing there in the solve.
    pub swaps: Vec<[u8; 4]>,
    pub list: Vec<Lock>,
}

impl Locks {
    /// With locks, the only suits that may count as alike in the branch: those
    /// that do in the solve. Ranges that get here untouched can be alike in
    /// two more, once the turn pairs a card of the flop, and then a lock on
    /// one river would be on its twin too.
    pub fn swaps(&self) -> Option<&[[u8; 4]]> {
        (!self.list.is_empty()).then_some(&self.swaps[..])
    }

    /// Where the solve's action `a` is among `now`, what can be done in a
    /// tree that begins with the decision.
    fn place(&self, a: usize, now: &[Action]) -> Option<usize> {
        now.iter().position(|x| match (x, &self.actions[a].0) {
            (Action::Bet(x), Action::Bet(y)) | (Action::Raise(x), Action::Raise(y)) => {
                (x - y).abs() < 1e-6
            }
            (x, y) => x == y,
        })
    }

    /// Refuses, in words for the user, a tree that begins with other sizes,
    /// `now`, and has no place for one of the locks. What comes after an
    /// action that is still there is the solve's own tree, so a lock behind
    /// it means what it meant. Behind a size that is gone there is nothing to
    /// hold it, and without it the answer would be for another opponent.
    pub fn check(&self, now: &[Action]) -> Result<(), String> {
        for lock in &self.list {
            let Some(&first) = lock.steps.first() else {
                return Err(
                    "This decision is locked, and the lock is for the sizes in the solve. Remove \
                     it to compare other sizes here."
                        .into(),
                );
            };
            if self.place(first as usize, now).is_none() {
                // (the page shows no more than 180 characters)
                return Err(format!(
                    "A lock comes after \"{}\", and sizes without it would lose the lock. Put it \
                     beside every size with a plus (33+50), or remove the lock.",
                    self.actions[first as usize].1
                ));
            }
        }
        Ok(())
    }

    /// Every lock with the steps to it in a tree that begins with `now`.
    pub fn placed<'a>(
        &'a self,
        now: &'a [Action],
    ) -> impl Iterator<Item = (Vec<usize>, &'a Lock)> + 'a {
        self.list.iter().filter_map(|lock| {
            let mut steps: Vec<usize> = lock.steps.iter().map(|&s| s as usize).collect();
            if let Some(first) = steps.first_mut() {
                *first = self.place(*first, now)?;
            }
            Some((steps, lock))
        })
    }

    /// Memory they take up.
    pub fn bytes(&self) -> u64 {
        self.list.iter().map(|l| l.sigma.len() as u64 * 4).sum()
    }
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
    locks: Locks,
    /// The decision in the solve's own tree (on the card that is solved, of
    /// like ones).
    at: Walk,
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
        let first = node.actions_start as usize;
        let actions = spot.tree.actions[first..].iter().copied();
        let labels = self.action_views(walk.node_idx).into_iter();
        let swaps = match self.use_isomorphism {
            true => spot.perms_fixing(&walk.dealt),
            false => vec![0],
        };
        let locks = Locks {
            actions: actions.zip(labels.map(|a| a.label)).collect(),
            swaps: swaps.iter().map(|&k| spot.suit_perms[k]).collect(),
            list: self.locks_from(path, &hands)?,
        };
        Ok(Branch {
            config: SpotConfig {
                board: board.iter().map(|&c| card_to_string(c)).collect(),
                ..spot.config.clone()
            },
            start,
            locks,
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

    /// What the node is worth to `p`'s range on average, counted from giving
    /// up there: as played or, with `best`, by the best play against the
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
        let node = &self.spot.tree.nodes[at.node_idx as usize];
        let prize = self.spot.prize_given_up(p, other).unwrap_or_default();
        let lost: f64 = own
            .iter()
            .zip(&prize)
            .map(|(&r, &v)| r as f64 * v as f64)
            .sum();
        Ok((sum - lost) / pairs - self.spot.given_up(node, p))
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
        Worth::of(value)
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
    ) -> Result<Spot, String> {
        if let Some(sizes) = sizes {
            self.takes(sizes)?;
        }
        Spot::from_start(
            self.config.clone(),
            self.board.clone(),
            self.hands.clone(),
            self.locks.swaps(),
            &self.start,
            sizes,
            max_nodes,
        )
    }

    /// The branch on `spot` (one of `Branch::spot`), ready to be solved.
    pub fn solver(self: &Arc<Self>, spot: Spot, storage: Storage) -> Resized {
        let mut solver = Solver::with_storage(Arc::new(spot), storage);
        solver.positions = self.positions.clone();
        let spot = solver.spot.clone();
        let tree = &spot.tree;
        let now = &tree.actions[..tree.nodes[0].num_children as usize];
        for (steps, lock) in self.locks.placed(now) {
            let node = steps.iter().fold(0u32, |n, s| {
                tree.children[tree.nodes[n as usize].children_start as usize + s]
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
        Worth::of(|p, best| s.value_at(&at, p, best))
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
