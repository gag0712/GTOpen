//! Locks on one exact preflop spot: how a seat plays at one decision is
//! fixed, and every other decision of the table goes on learning around it.
//!
//! `PreflopSolver::point_locks` holds the strategies and is all the
//! traversals read. This module makes them (`lock_spot`, the ways a decision
//! is locked after the flop), takes changes of them back, keeps how each one
//! was made for the list of locks, remembers how often every action was played
//! before the first one, and gets a solve ready to go on after they changed.
//!
//! A lock is made from how the seat was solved at the spot: its averages
//! there, which a locked decision keeps (nothing is learned at it, and
//! `fade_averages` leaves them standing). So locking again with other numbers
//! starts from the solve and never from the lock before it, and taking a lock
//! off shows what was solved.

use std::collections::{HashMap, VecDeque};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::{
    equity::{class_label, NUM_CLASSES},
    Arena, PNode, PfHistoryStep, PreflopLockView, PreflopSolver, KIND_ACTION, PAR_DEPTH,
};
use crate::{
    fit::{fit_least_loss, QUICK_TAU_POT},
    query::{normalize_freqs, rake_to_target, LockMode},
    warm::WARM_CLOCK,
};

/// An action the solve plays less than this share of the time has no hands
/// worth scaling up: what is left of it is noise.
const SCALE_FLOOR: f32 = 0.005;
/// A whole-range lock is on its numbers within this share.
const ON_TARGET: f32 = 0.005;
/// Behind an action taken less often than this, and on a line that comes up
/// less often than `UNSOLVED_LINE`, nothing was solved to compare with (the
/// limits of web/js/preflop_reach.js).
const RARE_STEP: f32 = 1e-3;
const UNSOLVED_LINE: f32 = 1e-6;
/// A hand with less than this share of the weight of a decision's heaviest
/// hand hardly ever got there: its average is one of the first rounds.
const NEWCOMER: f32 = 0.05;

/// How a lock was made, in `LockMode`'s words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointLockKind {
    /// Held the way it was solved.
    Freeze,
    /// Every hand's mix scaled until the range plays the shares asked for.
    Range,
    /// The hands that lose the least by switching moved onto those shares.
    Fit,
    /// Single hands set, the others held the way they played.
    Hands,
    /// Given hand by hand, or from a save that does not say.
    #[default]
    Policy,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct LockNote {
    pub kind: PointLockKind,
    /// The share of each action asked for, for the whole range.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<f32>,
    /// The hand classes set one by one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hands: Vec<usize>,
    /// The actions asked for that the solve (almost) never takes. What they
    /// are worth rests on answers nobody learned, so which hands take them is
    /// a guess: the same lock set again after a solve can pick quite others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guessed: Vec<usize>,
}

/// A lock in the list of locks: where it is and what is played there
/// (`PreflopLockView`), and how it was made.
#[derive(Debug, Clone, Serialize)]
pub struct PointLockView {
    #[serde(flatten)]
    pub spot: PreflopLockView,
    pub seat: usize,
    pub kind: PointLockKind,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<f32>,
    /// The hands set one by one, "AKs".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hands: Vec<String>,
    /// The actions, by index, whose hands are a guess (`LockNote::guessed`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guessed: Vec<usize>,
    /// The line to the locked decision, which is its last step: how often the
    /// seat's range takes each action there now.
    pub history: Vec<PfHistoryStep>,
}

pub(crate) type Locks = HashMap<u32, Vec<f32>>;

/// What is played at a locked decision, and how it was made.
type Lock = (Vec<f32>, LockNote);
/// A change of the locks: every decision it touched, with the lock that was
/// there before it. UNDO and REDO change it for the one that is there now.
type Edit = Vec<(u32, Option<Lock>)>;
/// So many changes can be taken back, with so many decisions in them all. The
/// last one always can, however many it touched ("clear all").
const EDITS: usize = 100;
const EDITED: usize = 2048;

/// What the solver keeps about its locks besides their strategies.
pub(crate) struct LockBook {
    pub notes: HashMap<u32, LockNote>,
    /// The locks the averages were learned with. None: a save says they were
    /// others than it holds.
    pub learned: Option<Locks>,
    /// The round the locks last changed at, and `learned` as it was then: it
    /// stays true until a round is run with the new ones.
    unanswered: Option<(u32, Option<Locks>)>,
    before: Option<BeforeLocks>,
    /// The changes to take back, the last one at the end, and those taken back.
    /// They end with the game: a save does not have them.
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
}

impl Default for LockBook {
    fn default() -> Self {
        LockBook {
            notes: HashMap::new(),
            learned: Some(Locks::new()),
            unanswered: None,
            before: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
}

/// How often every action was played when the first lock was set.
struct BeforeLocks {
    /// The hero at the time. That seat's numbers were its best reply's, so
    /// they say nothing once it is a seat like the others again.
    hero: Option<usize>,
    /// One share per action, at `data_off / 169 + action`; NaN where the
    /// decision was not solved.
    freqs: Vec<f32>,
}

impl PreflopSolver {
    /// Lock the decision `path` leads to, in one of the ways a decision is
    /// locked after the flop. `HandEdit::combo` names a hand class ("AKs").
    /// Scaling cannot bring in an action the solve (almost) never plays, nor
    /// move a hand that always does the same. Where it does not get there the
    /// lock is made by least EV loss, and the list of locks says so.
    pub fn lock_spot(&mut self, path: &[usize], mode: &LockMode) -> Result<(), String> {
        let (node, reaches) = self.walk(path)?;
        let nd = &self.nodes[node];
        if nd.kind != KIND_ACTION {
            return Err("only a decision can be locked".into());
        }
        let na = nd.actions.len();
        let reach = &reaches[nd.actor as usize];
        let solved = || {
            self.solved_play(node).ok_or_else(|| {
                format!(
                    "solve first: there is no solved play of {} here to lock",
                    self.cfg.positions[nd.actor as usize]
                )
            })
        };
        let (sigma, note) = match mode {
            LockMode::Freeze => (
                solved()?,
                LockNote {
                    kind: PointLockKind::Freeze,
                    ..Default::default()
                },
            ),
            LockMode::Range { freqs } | LockMode::Fit { freqs } => {
                let target = normalize_freqs(freqs, na)?;
                if reach.iter().sum::<f32>() <= 1e-12 {
                    return Err(format!(
                        "none of {}'s hands gets here, so there is no range to shift",
                        self.cfg.positions[nd.actor as usize]
                    ));
                }
                let base = solved()?;
                let guessed = unplayed(&base, reach, &target);
                let scaled = (guessed.is_empty() && matches!(mode, LockMode::Range { .. }))
                    .then(|| scale_to(&base, reach, &target))
                    .flatten();
                let kind = match scaled {
                    Some(_) => PointLockKind::Range,
                    None => PointLockKind::Fit,
                };
                let sigma = match scaled {
                    Some(s) => s,
                    None => self.least_loss_to(path, &base, reach, &target)?,
                };
                (
                    sigma,
                    LockNote {
                        kind,
                        asked: target,
                        guessed,
                        ..Default::default()
                    },
                )
            }
            LockMode::Hands { edits } => {
                if edits.is_empty() {
                    return Err("pick the hands to lock".into());
                }
                // on top of the play there is, so one lock after another adds up
                let locked = self.point_locks.get(&(node as u32)).cloned();
                let mut sigma = match locked {
                    Some(s) => s,
                    None => solved()?,
                };
                let mut hands = match self.lock_book.notes.get(&(node as u32)) {
                    Some(n) => n.hands.clone(),
                    None => Vec::new(),
                };
                for edit in edits {
                    let class = (0..NUM_CLASSES)
                        .find(|&c| class_label(c) == edit.combo)
                        .ok_or_else(|| {
                            format!("{:?} is not a hand like AA, AKs or T9o", edit.combo)
                        })?;
                    for (a, f) in normalize_freqs(&edit.freqs, na)?.into_iter().enumerate() {
                        sigma[a * NUM_CLASSES + class] = f;
                    }
                    if !hands.contains(&class) {
                        hands.push(class);
                    }
                }
                (
                    sigma,
                    LockNote {
                        kind: PointLockKind::Hands,
                        hands,
                        ..Default::default()
                    },
                )
            }
        };
        self.put_point_lock(node, sigma, note);
        Ok(())
    }

    /// `base` moved onto `target` by the hands that lose the least EV. The
    /// values are what each action is worth to a hand when the seat plays on
    /// as well as it can (`action_values`).
    fn least_loss_to(
        &self,
        path: &[usize],
        base: &[f32],
        reach: &[f32],
        target: &[f32],
    ) -> Result<Vec<f32>, String> {
        let (values, mass) = self.action_values_and_mass(path, &|| false)?;
        let evs: Vec<f64> = values
            .iter()
            .map(|v| v.map_or(f64::NAN, f64::from))
            .collect();
        let pot = self.nodes[self.walk(path)?.0].pot;
        let tau = QUICK_TAU_POT * pot;
        let na = target.len();
        Ok(fit_least_loss(base, &evs, &mass, reach, target, tau, na, NUM_CLASSES).0)
    }

    /// How the seat to act at `node` plays when nothing locks it there: its
    /// player model, else its average. None where it was never solved.
    fn solved_play(&self, node: usize) -> Option<Vec<f32>> {
        self.profile_sigma(node)
            .or_else(|| self.has_sums(node).then(|| self.settled_average(node)))
    }

    /// The hands of a decision that hardly ever got there while it was solved.
    /// What they have for an average is the play of the first rounds, which was
    /// still random. A lock further up can bring them there. Only those the
    /// solve knows better about: the regrets of a seat the table froze are
    /// wiped, and it was settled when that happened.
    fn newcomers(&self, node: usize) -> impl Iterator<Item = usize> + use<'_> {
        let nd = &self.nodes[node];
        let block = nd.data_off..nd.data_off + nd.actions.len() * NUM_CLASSES;
        // SAFETY: read-only; callers hold the solver
        let sums = unsafe { &self.strat_sum.slice()[block.clone()] };
        let regrets = unsafe { &self.regrets.slice()[block] };
        let most = (0..NUM_CLASSES)
            .map(|h| weight(sums, h))
            .fold(0.0, f32::max);
        (0..NUM_CLASSES)
            .filter(move |&h| weight(sums, h) < NEWCOMER * most && weight(regrets, h) > 0.0)
    }

    /// The average at a decision, with the newcomers' hands playing as the
    /// solve would play them now.
    fn settled_average(&self, node: usize) -> Vec<f32> {
        let mut play = self.summed_average(node);
        let mut now = vec![0.0; play.len()];
        self.current_strategy(node, &mut now);
        for h in self.newcomers(node) {
            for i in (h..play.len()).step_by(NUM_CLASSES) {
                play[i] = now[i];
            }
        }
        play
    }

    /// The seats in `who` are held at their averages from here on. Gives the
    /// newcomers' hands of each decision the play of `settled_average`, at the
    /// little weight they have, so that going on with the solve soon forgets it.
    pub(super) fn settle_averages(&mut self, who: &[bool]) {
        let mine = |nd: &PNode| nd.kind == KIND_ACTION && who[nd.actor as usize];
        (0..self.nodes.len()).into_par_iter().for_each(|node| {
            let nd = &self.nodes[node];
            if !mine(nd) || !self.has_sums(node) {
                return;
            }
            let new: Vec<usize> = self.newcomers(node).collect();
            if new.is_empty() {
                return;
            }
            let play = self.settled_average(node);
            // SAFETY: &mut self, no traversal is running, and every decision
            // has a block of its own
            let sums = unsafe { &mut self.strat_sum.slice_mut()[nd.data_off..][..play.len()] };
            let most = sums.iter().fold(0.0, |m: f32, &v| m.max(v));
            let little = (1e-6 * most).max(1e-9);
            for h in new {
                let has = weight(sums, h).max(little);
                for i in (h..play.len()).step_by(NUM_CLASSES) {
                    sums[i] = play[i] * has;
                }
            }
        });
    }

    /// Whether anything was ever learned at a decision.
    pub(super) fn has_sums(&self, node: usize) -> bool {
        let nd = &self.nodes[node];
        // SAFETY: read-only; callers hold the solver
        let sums = unsafe { self.strat_sum.slice() };
        sums[nd.data_off..nd.data_off + nd.actions.len() * NUM_CLASSES]
            .iter()
            .any(|v| *v > 0.0)
    }

    pub(super) fn put_point_lock(&mut self, node: usize, sigma: Vec<f32>, note: LockNote) {
        self.edit_locks(vec![(node as u32, Some((sigma, note)))]);
    }

    pub(super) fn take_point_lock(&mut self, node: usize) -> bool {
        self.take_point_locks(&[node as u32]) > 0
    }

    /// Take every lock off. Returns how many there were.
    pub fn clear_point_locks(&mut self) -> usize {
        let nodes: Vec<u32> = self.point_locks.keys().copied().collect();
        self.take_point_locks(&nodes)
    }

    fn take_point_locks(&mut self, nodes: &[u32]) -> usize {
        self.edit_locks(nodes.iter().map(|&node| (node, None)).collect())
    }

    /// Put other locks at some decisions, or none, as one change to take back.
    /// Returns at how many that made a difference.
    fn edit_locks(&mut self, mut edit: Edit) -> usize {
        edit.retain(|(node, lock)| self.lock_at(*node) != *lock);
        let changed = edit.len();
        if changed > 0 {
            self.swap_locks(&mut edit);
            let book = &mut self.lock_book;
            book.redo.clear();
            book.undo.push_back(edit);
            let decisions = |edits: &VecDeque<Edit>| edits.iter().map(Vec::len).sum::<usize>();
            while book.undo.len() > 1 && (book.undo.len() > EDITS || decisions(&book.undo) > EDITED)
            {
                book.undo.pop_front();
            }
        }
        changed
    }

    /// Take the last change of the locks back. False: there is none.
    pub fn undo_locks(&mut self) -> bool {
        let Some(mut edit) = self.lock_book.undo.pop_back() else {
            return false;
        };
        self.swap_locks(&mut edit);
        self.lock_book.redo.push(edit);
        true
    }

    /// Make the last change that was taken back again. False: there is none.
    pub fn redo_locks(&mut self) -> bool {
        let Some(mut edit) = self.lock_book.redo.pop() else {
            return false;
        };
        self.swap_locks(&mut edit);
        self.lock_book.undo.push_back(edit);
        true
    }

    /// Whether there is a change of the locks to take back, and one to make again.
    pub fn lock_steps(&self) -> (bool, bool) {
        (
            !self.lock_book.undo.is_empty(),
            !self.lock_book.redo.is_empty(),
        )
    }

    /// The locks of `edit` take the places of those that are there, which it
    /// has afterwards.
    fn swap_locks(&mut self, edit: &mut Edit) {
        for (node, lock) in edit {
            let was = self.lock_at(*node);
            self.set_lock(*node, std::mem::replace(lock, was));
        }
    }

    fn lock_at(&self, node: u32) -> Option<Lock> {
        let sigma = self.point_locks.get(&node)?.clone();
        let note = self.lock_book.notes.get(&node).cloned();
        Some((sigma, note.unwrap_or_default()))
    }

    fn set_lock(&mut self, node: u32, lock: Option<Lock>) {
        let Some((sigma, note)) = lock else {
            let at = node as usize;
            let held = self.seat_frozen[self.nodes[at].actor as usize];
            if held && self.profile_sigma(at).is_none() {
                // a frozen seat learns nothing here: where it was never solved it
                // goes on as it was locked, not at random (one with a player model
                // goes on as that plays)
                self.pin_forced_node(at);
            }
            self.lock_book.notes.remove(&node);
            if self.point_locks.remove(&node).is_some() {
                self.leaf_mark_moved();
            }
            return;
        };
        // the first lock on a solved table: remember how it was played
        if self.point_locks.is_empty() && self.lock_book.before.is_none() && self.iteration > 0 {
            self.lock_book.before = Some(BeforeLocks {
                hero: self.hero,
                freqs: self.every_action_freq(),
            });
        }
        if self.point_locks.get(&node) != Some(&sigma) {
            self.leaf_mark_moved(); // the flop values belong to the play before
        }
        self.point_locks.insert(node, sigma);
        self.lock_book.notes.insert(node, note);
    }

    /// Every lock, in the order of the tree.
    pub fn point_lock_list(&self) -> Vec<PointLockView> {
        let made = |spot: PreflopLockView| {
            let node = self.node_at(&spot.path).expect("a path of the tree") as u32;
            let note = self.lock_book.notes.get(&node).cloned().unwrap_or_default();
            PointLockView {
                seat: spot.actor,
                kind: note.kind,
                asked: note.asked,
                hands: note.hands.into_iter().map(class_label).collect(),
                guessed: note.guessed,
                history: self
                    .line_history(&spot.path)
                    .expect("a path of the tree")
                    .history,
                spot,
            }
        };
        self.point_locks_view().into_iter().map(made).collect()
    }

    /// The actions that lead to a node.
    pub(super) fn path_to(&self, target: usize) -> Vec<usize> {
        self.path_to_node(target)
            .expect("every node is below the root")
    }

    /// Whether the averages on hand were learned with other locks than there
    /// are now: the rest of the table has not adjusted to them yet.
    pub fn locks_moved(&self) -> bool {
        self.iteration > 0 && self.learned_locks() != Some(&self.point_locks)
    }

    /// The locks the averages were learned with. None: a save does not say.
    pub(super) fn learned_locks(&self) -> Option<&Locks> {
        match &self.lock_book.unanswered {
            Some((at, before)) if self.iteration <= *at => before.as_ref(),
            _ => self.lock_book.learned.as_ref(),
        }
    }

    /// Say which locks the averages were learned with.
    pub(super) fn set_learned_locks(&mut self, learned: Option<Locks>) {
        self.lock_book.learned = learned;
        self.lock_book.unanswered = None;
    }

    /// The answer so far holds with the locks there are now: it counts as
    /// learned with them, and the next solve goes on from it as it is.
    pub fn accept_locks(&mut self) {
        self.set_learned_locks(Some(self.point_locks.clone()));
    }

    /// A round was learned with the locks there are now.
    pub(super) fn locks_answered(&mut self) {
        if self.locks_moved() {
            self.accept_locks();
        }
    }

    /// Call before solving on: gets the solve ready for the locks there are.
    /// Returns whether they changed since the last one.
    pub fn restart_after_locks(&mut self) -> bool {
        if self.point_locks.is_empty() {
            self.lock_book.before = None; // nothing left to compare with
        }
        let moved = self.locks_moved();
        let before = moved.then(|| self.learned_locks().cloned());
        if moved && self.hero.is_some() {
            self.restart_hero_average();
        } else if moved && self.iteration > WARM_CLOCK {
            let live: Vec<bool> = self.seat_frozen.iter().map(|f| !f).collect();
            self.fade_averages(&live, WARM_CLOCK as f32 / self.iteration as f32);
            self.iteration = WARM_CLOCK;
        }
        if moved {
            self.leaf_mark_moved();
        }
        self.set_learned_locks(Some(self.point_locks.clone()));
        self.lock_book.unanswered = before.map(|b| (self.iteration, b));
        moved
    }

    /// Scale the averages of the seats in `who` by `keep` (0 clears them). A
    /// locked decision keeps its own, its heaviest hand's brought back to a
    /// sum of 1: they are how the seat was solved there, and every solve wears
    /// them down a little without adding to them. The other hands move by the
    /// same factor, so that `newcomers` still knows who hardly got there.
    pub(super) fn fade_averages(&mut self, who: &[bool], keep: f32) {
        // SAFETY: &mut self, no traversal is running
        let sums = unsafe { self.strat_sum.slice_mut() };
        for (i, nd) in self.nodes.iter().enumerate() {
            if nd.kind != KIND_ACTION || !who[nd.actor as usize] {
                continue;
            }
            let block = &mut sums[nd.data_off..nd.data_off + nd.actions.len() * NUM_CLASSES];
            if self.point_locks.contains_key(&(i as u32)) {
                let most = (0..NUM_CLASSES)
                    .map(|h| weight(block, h))
                    .fold(0.0, f32::max);
                if most > 1e-12 {
                    block.iter_mut().for_each(|v| *v /= most);
                }
            } else {
                block.iter_mut().for_each(|v| *v *= keep);
            }
        }
    }

    /// Forget how the table was played before its locks: it is another table.
    pub(super) fn forget_before_locks(&mut self) {
        self.lock_book.before = None;
    }

    /// How often `action` was taken at `node` before the first lock. None
    /// without a lock, or where that was not solved.
    pub(super) fn freq_before_locks(&self, node: usize, action: usize) -> Option<f32> {
        let before = self.lock_book.before.as_ref()?;
        if before.hero.is_some() && before.hero != self.hero {
            return None;
        }
        let f = before.freqs[self.nodes[node].data_off / NUM_CLASSES + action];
        (!f.is_nan()).then_some(f)
    }

    /// How often every action is taken by the range that gets to it, wherever
    /// the tree is solved, laid out as `BeforeLocks::freqs`.
    fn every_action_freq(&self) -> Vec<f32> {
        let out = Arena::new(self.arena_len / NUM_CLASSES);
        // SAFETY: the arena is ours alone until the walk below
        unsafe { out.slice_mut().fill(f32::NAN) };
        self.freqs_below(0, &self.root_reaches(), 1.0, 0, &out);
        out.0.into_inner()
    }

    /// `chance`: how often the line to `node` comes up.
    fn freqs_below(&self, node: usize, reaches: &[Vec<f32>], chance: f32, depth: u32, out: &Arena) {
        let nd = &self.nodes[node];
        if nd.kind != KIND_ACTION {
            return;
        }
        let seat = nd.actor as usize;
        let sigma = self.average_strategy(node);
        let total: f32 = reaches[seat].iter().sum();
        let follow = |a: usize| {
            let taken: Vec<f32> = reaches[seat]
                .iter()
                .zip(&sigma[a * NUM_CLASSES..])
                .map(|(r, s)| r * s)
                .collect();
            let share = taken.iter().sum::<f32>() / total;
            // SAFETY: one task writes this node's entries (see Arena)
            unsafe { out.slice_mut()[nd.data_off / NUM_CLASSES + a] = share };
            let chance = chance * share;
            if share >= RARE_STEP && chance >= UNSOLVED_LINE {
                let mut below = reaches.to_vec();
                below[seat] = taken;
                self.freqs_below(self.child(node, a), &below, chance, depth + 1, out);
            }
        };
        if depth < PAR_DEPTH {
            (0..nd.actions.len()).into_par_iter().for_each(follow);
        } else {
            (0..nd.actions.len()).for_each(follow);
        }
    }
}

/// What a hand's row of a decision's block adds up to, below 0 not counted.
fn weight(block: &[f32], h: usize) -> f32 {
    let row = block[h..].iter().step_by(NUM_CLASSES);
    row.map(|v| v.max(0.0)).sum()
}

/// How often the range takes each action.
fn shares(sigma: &[f32], reach: &[f32]) -> Vec<f32> {
    let total: f32 = reach.iter().sum();
    sigma
        .chunks(NUM_CLASSES)
        .map(|row| row.iter().zip(reach).map(|(s, r)| s * r).sum::<f32>() / total)
        .collect()
}

/// The actions `target` asks for that the range in `base` (almost) never takes.
fn unplayed(base: &[f32], reach: &[f32], target: &[f32]) -> Vec<usize> {
    let solved = shares(base, reach);
    (0..target.len())
        .filter(|&a| solved[a] < SCALE_FLOOR && target[a] > solved[a] && target[a] >= SCALE_FLOOR)
        .collect()
}

/// `base` with every hand's mix scaled by one factor per action until the
/// range plays `target`. None when it cannot get there.
fn scale_to(base: &[f32], reach: &[f32], target: &[f32]) -> Option<Vec<f32>> {
    let mut out = base.to_vec();
    rake_to_target(&mut out, target.len(), NUM_CLASSES, reach, target);
    shares(&out, reach)
        .iter()
        .zip(target)
        .all(|(s, t)| (s - t).abs() < ON_TARGET)
        .then_some(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::preflop::equity::EquityTable;

    /// A game keeps the last hundred changes of its locks. A change of more
    /// decisions than all of them may have together is kept alone.
    #[test]
    fn so_many_changes_of_the_locks_are_kept() {
        let cfg = serde_json::from_value(serde_json::json!({
            "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0],
            "stack": 100.0, "limp": true, "open_raises": [2.5], "raise_mults": [3.0],
            "max_raises": 4, "add_allin": true, "rake_pct": 0.0, "realization": "raw"
        }));
        let mut s = PreflopSolver::new(cfg.unwrap(), Arc::new(EquityTable::build(4))).unwrap();
        let decisions: Vec<usize> = (0..s.nodes.len())
            .filter(|&i| s.nodes[i].kind == KIND_ACTION)
            .collect();
        assert!(decisions.len() > EDITED, "{}", decisions.len());
        for &node in &decisions {
            let len = s.nodes[node].actions.len() * NUM_CLASSES;
            let mut fold = vec![0.0; len];
            fold[..NUM_CLASSES].fill(1.0);
            s.put_point_lock(node, fold, LockNote::default());
        }
        assert_eq!(s.clear_point_locks(), decisions.len());
        assert_eq!(s.lock_book.undo.len(), 1);
        assert!(s.undo_locks() && !s.undo_locks());
        assert_eq!(s.point_locks.len(), decisions.len());

        for &node in &decisions[..EDITS + 20] {
            assert!(s.take_point_lock(node));
        }
        assert_eq!(s.lock_book.undo.len(), EDITS);
        while s.undo_locks() {}
        assert_eq!(s.point_locks.len(), decisions.len() - 20);
        assert_eq!(s.lock_book.redo.len(), EDITS);
    }
}
