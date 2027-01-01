//! Node locks of a three-player solve: the counterpart of `Solver::lock_node`
//! (`crate::query`) and of `crate::lock_history`, with the same meaning, the
//! same labels and the same undo. A locked decision plays its fixed strategy
//! in every traversal and learns nothing, and a best response may not leave
//! it (`solver.rs`).
//!
//! Locks sit on the branch the solver visits: of turn or river cards that
//! differ only by suit it visits one and copies the answer to the others, so
//! a lock covers them all and must treat mirrored hands alike.

use std::collections::HashMap;

use rayon::prelude::*;

use super::{
    eval::compatible_mass,
    game::MwSpot,
    query::{action_views, ev_budget, walk},
    solver::{Dealt, MwSolver},
    tree::{KIND_ACTION, KIND_CHANCE, NP},
};
use crate::{
    cards::*,
    cfr::Algorithm,
    fit::{fit_least_loss, QUICK_TAU_POT},
    lock_history::{locks_print, LockHistoryView, LockValue, LockView, LocksView},
    query::{normalize_freqs, rake_to_target, LockMode, PathStep},
    tree::SENTINEL,
    warm::{warm_ahead, WARM_CLOCK},
};

impl MwSolver {
    /// `path` on the branch the solver visits: every card step as the card
    /// that stands for its suit twins, and the suit swap that leads there
    /// (see `Solver::canonical_path_with_perm`).
    pub fn canonical_path_with_perm(&self, path: &[PathStep]) -> (Vec<PathStep>, [u8; 4]) {
        let mut composed = [0u8, 1, 2, 3];
        if !self.use_isomorphism || self.spot.suit_perms.len() < 2 {
            return (path.to_vec(), composed);
        }
        let mut dealt = Dealt::default();
        let out = path
            .iter()
            .map(|step| {
                let PathStep::Card { card } = step else {
                    return step.clone();
                };
                // a bad or a surplus card is left for `walk` to refuse
                let Ok(c) = card_from_str(card) else {
                    return step.clone();
                };
                if dealt.as_slice().len() >= dealt.cards.len() {
                    return step.clone();
                }
                let rep = self.canonical_card(c, dealt, &mut composed);
                dealt = dealt.push(rep);
                PathStep::Card {
                    card: card_to_string(rep),
                }
            })
            .collect();
        (out, composed)
    }

    /// The card that stands for `card` of the browsed branch on the branch the
    /// solver visits, with `dealt` out there so far. `composed` maps the suits
    /// of the one onto the other and takes this step in.
    pub(super) fn canonical_card(&self, card: Card, dealt: Dealt, composed: &mut [u8; 4]) -> Card {
        if !self.use_isomorphism {
            return card;
        }
        let spot = &*self.spot;
        let valid = spot.perms_fixing(dealt.as_slice());
        let (rep, k) = spot.card_rep(permute_card(card, composed), &valid);
        for s in composed.iter_mut() {
            *s = spot.suit_perms[k][*s as usize];
        }
        rep
    }

    fn canonical_node(&self, path: &[PathStep]) -> Result<u32, String> {
        walk(self, &self.canonical_path_with_perm(path).0).map(|w| w.0)
    }

    /// Whether the decision at `path` is locked, on this card or on the suit
    /// twin that stands for it.
    pub fn is_locked_at(&self, path: &[PathStep]) -> bool {
        !self.locks.is_empty()
            && self
                .canonical_node(path)
                .is_ok_and(|idx| self.locks.contains_key(&idx))
    }

    /// Lock the decision at `path`. Each mode starts from the solved play
    /// (`Hands` from the play as it stands), so locking again never compounds.
    pub fn lock_node(
        &mut self,
        path: &[PathStep],
        mode: LockMode,
        label: String,
    ) -> Result<(), String> {
        let (canon, perm) = self.canonical_path_with_perm(path);
        let (idx, reach, dealt) = walk(self, &canon)?;
        let spot = &*self.spot;
        let node = &spot.tree.nodes[idx as usize];
        if node.kind != KIND_ACTION {
            return Err("only action nodes can be locked".into());
        }
        let p = node.player as usize;
        let na = node.num_children as usize;
        let nh = spot.hands[p].len();
        let mut sigma = vec![0f32; na * nh];
        self.solved_strategy_into(idx, node, &mut sigma);
        match mode {
            LockMode::Freeze => {}
            LockMode::Range { freqs } => {
                let target = normalize_freqs(&freqs, na)?;
                rake_to_target(&mut sigma, na, nh, &reach[p], &target);
            }
            LockMode::Fit { freqs } => {
                let target = normalize_freqs(&freqs, na)?;
                sigma = self.least_loss(idx, &reach, dealt, &sigma, &target)?;
            }
            LockMode::Hands { edits } => {
                sigma = self.average_strategy(idx);
                let mut placed: HashMap<usize, Vec<f32>> = HashMap::new();
                let mut order = Vec::new();
                for edit in &edits {
                    let target = normalize_freqs(&edit.freqs, na)?;
                    let combo = parse_cards(&edit.combo)?;
                    if combo.len() != 2 {
                        return Err(format!("expected a 2-card combo, got {:?}", edit.combo));
                    }
                    // named on the board on screen; here it has the suits of
                    // the branch the solver visits
                    let want = card_mask(permute_card(combo[0], &perm))
                        | card_mask(permute_card(combo[1], &perm));
                    let i = spot.hands[p]
                        .iter()
                        .position(|h| h.mask == want)
                        .ok_or_else(|| {
                            let who = spot.seat_name(p);
                            format!("{} is not in {who}'s range here", edit.combo)
                        })?;
                    for a in 0..na {
                        sigma[a * nh + i] = target[a];
                    }
                    order.push(i);
                    placed.insert(i, target);
                }
                if self.use_isomorphism {
                    self.check_mirrors(p, dealt, &perm, &order, &placed)?;
                }
            }
        }
        self.play_alike(p, dealt, &mut sigma);
        self.put_lock(idx, sigma, label);
        Ok(())
    }

    /// Where the solver folds suits it plays one hand for all of its mirror
    /// images, so a lock has them play alike: each as they do on average. A
    /// solve on a card can leave them a rounding apart, and the EVs that Fit
    /// goes by a digit.
    pub(super) fn play_alike(&self, p: usize, dealt: Dealt, sigma: &mut [f32]) {
        let first = self.spot.mirrors(p, dealt.as_slice());
        let Some(first) = first.filter(|_| self.use_isomorphism) else {
            return;
        };
        for row in sigma.chunks_exact_mut(first.len()) {
            let mut all = vec![(0f64, 0f64); row.len()];
            for (x, &f) in row.iter().zip(first) {
                let (sum, hands) = &mut all[f as usize];
                *sum += *x as f64;
                *hands += 1.0;
            }
            for (x, &f) in row.iter_mut().zip(first) {
                let (sum, hands) = all[f as usize];
                *x = (sum / hands) as f32;
            }
        }
    }

    /// Refuses hand edits that treat mirrored hands differently: the solver
    /// visits one card of each suit orbit and reads the others off it, which
    /// is only right while mirrored hands play alike.
    fn check_mirrors(
        &self,
        p: usize,
        dealt: Dealt,
        perm: &[u8; 4],
        order: &[usize],
        placed: &HashMap<usize, Vec<f32>>,
    ) -> Result<(), String> {
        let spot = &*self.spot;
        let mut back = [0u8; 4];
        for (i, &q) in perm.iter().enumerate() {
            back[q as usize] = i as u8;
        }
        let shown = |i: usize| {
            let h = &spot.hands[p][i];
            format!(
                "{}{}",
                card_to_string(permute_card(h.c1, &back)),
                card_to_string(permute_card(h.c2, &back))
            )
        };
        for k in spot.perms_fixing(dealt.as_slice()) {
            for &i in order {
                let m = spot.hand_perm[p][k][i] as usize;
                let alike = placed
                    .get(&m)
                    .is_some_and(|f| f.iter().zip(&placed[&i]).all(|(a, b)| (a - b).abs() < 1e-4));
                if !alike {
                    return Err(format!(
                        "per-hand lock breaks the suit symmetry the solver uses on this board: \
                         {} is mirrored by {} — lock the mirror to the same frequencies too",
                        shown(i),
                        shown(m)
                    ));
                }
            }
        }
        Ok(())
    }

    /// The solved play `prior` moved onto `target` by the hands that lose the
    /// least EV with it (`Solver::quick_fit`).
    fn least_loss(
        &self,
        idx: u32,
        reach: &[Vec<f32>; NP],
        dealt: Dealt,
        prior: &[f32],
        target: &[f32],
    ) -> Result<Vec<f32>, String> {
        let spot = &*self.spot;
        let node = &spot.tree.nodes[idx as usize];
        if !ev_budget(self, node).0 {
            return Err(
                "this spot is too big to work out the EVs here: use Scale, or lock on a later street"
                    .into(),
            );
        }
        let p = node.player as usize;
        let (na, nh) = (node.num_children as usize, spot.hands[p].len());
        let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
        let mut mass = vec![0f32; nh];
        compatible_mass(spot, p, rr, &mut mass);
        let mut evs = vec![f64::NAN; na * nh];
        for a in 0..na {
            let cfv = self.node_values(spot.tree.child(node, a), p, rr, dealt, false);
            for i in 0..nh {
                if mass[i] > 1e-9 {
                    evs[a * nh + i] = cfv[i] as f64 / mass[i] as f64 + node.put[p] as f64;
                }
            }
        }
        let mass: Vec<f64> = mass.iter().map(|&m| m as f64).collect();
        let pot: f64 = node.put.iter().map(|&x| x as f64).sum();
        let tau = QUICK_TAU_POT * pot;
        Ok(fit_least_loss(prior, &evs, &mass, &reach[p], target, tau, na, nh).0)
    }

    /// Remove the lock at `path`; true if there was one.
    pub fn unlock_node(&mut self, path: &[PathStep]) -> Result<bool, String> {
        let idx = self.canonical_node(path)?;
        Ok(self.take_lock(idx))
    }

    /// Remove every lock. Returns how many went.
    pub fn clear_all_locks(&mut self) -> usize {
        let mut nodes: Vec<u32> = self.locks.keys().copied().collect();
        nodes.sort_unstable();
        for &idx in &nodes {
            self.take_lock(idx);
        }
        nodes.len()
    }

    /// Lock as solved every decision on the way to `path` that has no lock
    /// yet: of the player who acts at `path` (`own`), or of all three.
    /// Returns how many.
    pub fn freeze_line(
        &mut self,
        path: &[PathStep],
        label: &str,
        own: bool,
    ) -> Result<usize, String> {
        let player = |s: &Self, idx: u32| s.spot.tree.nodes[idx as usize].player;
        let actor = player(self, self.canonical_node(path)?);
        let mut frozen = 0;
        for (i, step) in path.iter().enumerate() {
            if !matches!(step, PathStep::Action { .. }) {
                continue;
            }
            let idx = self.canonical_node(&path[..i])?;
            if self.locks.contains_key(&idx) || (own && player(self, idx) != actor) {
                continue;
            }
            let at = self.path_description(&path[..i])?;
            let label = format!("{at} (frozen on the line to {label})");
            self.lock_node(&path[..i], LockMode::Freeze, label)?;
            frozen += 1;
        }
        Ok(frozen)
    }

    // ----- every change of a lock goes through these -----

    pub(super) fn put_lock(&mut self, idx: u32, sigma: Vec<f32>, label: String) {
        self.set_lock(idx, Some((sigma, label)));
    }

    pub(super) fn take_lock(&mut self, idx: u32) -> bool {
        let was_locked = self.locks.contains_key(&idx);
        self.set_lock(idx, None);
        was_locked
    }

    fn set_lock(&mut self, idx: u32, value: LockValue) {
        let before = self.lock_value(idx);
        self.locks_moved |= before.as_ref().map(|v| &v.0) != value.as_ref().map(|v| &v.0);
        if let Some(journal) = &mut self.lock_history.journal {
            journal.entry(idx).or_insert(before);
        }
        self.restore_lock(idx, value);
    }

    fn lock_value(&self, idx: u32) -> LockValue {
        let label = || self.lock_labels.get(&idx).cloned().unwrap_or_default();
        self.locks.get(&idx).map(|s| (s.clone(), label()))
    }

    /// Set a node's lock without noting it in an open edit.
    fn restore_lock(&mut self, idx: u32, value: LockValue) {
        match value {
            Some((sigma, label)) => {
                self.locks.insert(idx, sigma);
                self.lock_labels.insert(idx, label);
            }
            None => {
                self.locks.remove(&idx);
                self.lock_labels.remove(&idx);
            }
        }
        // the suit twins of the node show the lock once they are filled again
        self.mark_sym_dirty();
    }

    /// Run `edit` as one undoable change of the locks. It returns its result
    /// and the label the history shows. An edit that fails is rolled back;
    /// one that changes nothing leaves no entry.
    pub fn record_lock_edit<R>(
        &mut self,
        edit: impl FnOnce(&mut MwSolver) -> Result<(R, String), String>,
    ) -> Result<R, String> {
        let moved = self.locks_moved;
        self.lock_history.journal = Some(HashMap::new());
        let out = edit(self);
        let journal = self.lock_history.journal.take().unwrap_or_default();
        match out {
            Ok((result, label)) => {
                let mut changes: Vec<_> = journal
                    .into_iter()
                    .map(|(idx, before)| (idx, before, self.lock_value(idx)))
                    .filter(|(_, before, after)| before != after)
                    .collect();
                if !changes.is_empty() {
                    changes.sort_unstable_by_key(|c| c.0);
                    self.lock_history.push(label, changes);
                }
                Ok(result)
            }
            Err(e) => {
                for (idx, before) in journal {
                    self.restore_lock(idx, before);
                }
                self.locks_moved = moved;
                Err(e)
            }
        }
    }

    /// Undo the latest lock edit, or redo the one undone last. `None` when
    /// there is none, else the label of the edit.
    pub fn step_lock_history(&mut self, undo: bool) -> Result<Option<String>, String> {
        let h = &mut self.lock_history;
        let Some(edit) = (if undo { h.undo.pop() } else { h.redo.pop() }) else {
            return Ok(None);
        };
        let holds = |(idx, before, after): &(u32, LockValue, LockValue)| {
            &self.lock_value(*idx) == if undo { after } else { before }
        };
        if !edit.changes.iter().all(holds) {
            self.lock_history.clear();
            return Err("locks changed outside the edit history since this edit; \
                        the history has been cleared"
                .into());
        }
        for (idx, before, after) in &edit.changes {
            self.set_lock(*idx, if undo { before.clone() } else { after.clone() });
        }
        let label = edit.label.clone();
        let h = &mut self.lock_history;
        (if undo { &mut h.redo } else { &mut h.undo }).push(edit);
        Ok(Some(label))
    }

    /// Take over the undo history of the solver this one replaces (a solve on
    /// the card hands back a new solver).
    pub fn keep_lock_history(&mut self, from: &mut MwSolver) {
        self.lock_history = std::mem::take(&mut from.lock_history);
    }

    // ----- what the page shows -----

    pub fn lock_history(&self) -> LockHistoryView {
        let labels = |edits: &[crate::lock_history::LockEdit]| {
            edits.iter().rev().map(|e| e.label.clone()).collect()
        };
        LockHistoryView {
            undo: labels(&self.lock_history.undo),
            redo: labels(&self.lock_history.redo),
            profile_players: self
                .profile_lock_counts()
                .iter()
                .enumerate()
                .filter_map(|(p, &n)| (n > 0).then_some(p))
                .collect(),
            locked_nodes: self.locks.len(),
            locks_moved: self.locks_moved,
        }
    }

    /// The labels of the locks, sorted.
    pub fn list_locks(&self) -> Vec<String> {
        let mut v: Vec<String> = self.lock_labels.values().cloned().collect();
        v.sort();
        v
    }

    /// Every manual lock in tree order: where it is, whose decision, and how often
    /// the locked range takes each action.
    pub(crate) fn manual_lock_views(&self) -> Vec<LockView> {
        let spot = &*self.spot;
        let mut nodes: Vec<u32> = self
            .locks
            .keys()
            .copied()
            .filter(|&i| !self.is_profile_lock(i))
            .collect();
        nodes.sort_unstable();
        nodes
            .into_iter()
            .map(|idx| {
                let node = &spot.tree.nodes[idx as usize];
                let p = node.player as usize;
                let nh = spot.hands[p].len();
                let label = self.lock_labels.get(&idx).cloned().unwrap_or_default();
                let path = spot.path_to_node(idx);
                // each hand counts by how often it gets here; when none does,
                // by its weight in the starting range
                let reach = path
                    .as_ref()
                    .and_then(|path| walk(self, path).ok())
                    .map(|(_, [a, b, c], _)| [a, b, c][p].clone())
                    .filter(|r| r.iter().any(|&x| x > 1e-9))
                    .unwrap_or_else(|| spot.weights[p].clone());
                let total: f64 = reach.iter().map(|&w| w as f64).sum();
                let freqs = self.locks[&idx]
                    .chunks_exact(nh)
                    .map(|row| {
                        let sum: f64 = row
                            .iter()
                            .zip(&reach)
                            .map(|(&s, &w)| s as f64 * w as f64)
                            .sum();
                        (sum / total.max(1e-12)) as f32
                    })
                    .collect();
                LockView {
                    line: path
                        .as_ref()
                        .and_then(|path| self.line_labels(path).ok())
                        .unwrap_or_default(),
                    path,
                    player: node.player,
                    street: node.street,
                    kind: if label.contains(" (frozen on the line to ") {
                        "kept"
                    } else {
                        "manual"
                    },
                    label,
                    actions: action_views(self, idx)
                        .into_iter()
                        .map(|a| a.label)
                        .collect(),
                    freqs,
                }
            })
            .collect()
    }
    pub fn locks_view(&self) -> LocksView {
        let counts = self.profile_lock_counts();
        LocksView {
            locks: self.manual_lock_views(),
            profile: [counts[0], counts[1]],
            print: format!("{:x}", locks_print(self.locks.par_iter())),
        }
    }

    /// The actions and cards of `path` as the page writes them.
    fn line_labels(&self, path: &[PathStep]) -> Result<Vec<String>, String> {
        path.iter()
            .enumerate()
            .map(|(i, step)| match step {
                PathStep::Card { card } => Ok(card.clone()),
                PathStep::Action { index } => action_views(self, self.canonical_node(&path[..i])?)
                    .get(*index)
                    .map(|a| a.label.clone())
                    .ok_or_else(|| format!("action index {index} out of range")),
            })
            .collect()
    }

    /// Where `path` is, in words: "Ks7d2c Check > Bet 3.3 (33%)", or
    /// "Ks7d2c root" (`Solver::path_description`).
    pub fn path_description(&self, path: &[PathStep]) -> Result<String, String> {
        let board: String = self.spot.board.iter().map(|&c| card_to_string(c)).collect();
        Ok(if path.is_empty() {
            format!("{board} root")
        } else {
            format!("{board} {}", self.line_labels(path)?.join(" > "))
        })
    }

    // ----- solving on -----

    /// Whether a lock changed since the last round.
    pub fn locks_moved(&self) -> bool {
        self.locks_moved
    }

    /// The change of the locks needs no restart: the solve goes on as it is.
    pub fn accept_locks(&mut self) {
        self.locks_moved = false;
    }

    /// Go on after the locks changed, as `Solver::restart_after_locks` does:
    /// the old answer counts as `WARM_CLOCK` rounds from here on. The change
    /// is one until a round has played it (a STOP can come first), and doing
    /// this again does no more.
    pub fn restart_after_locks(&mut self) {
        if self.iteration > WARM_CLOCK && self.algo == Algorithm::Dcfr {
            let k = WARM_CLOCK as f32 / self.iteration as f32;
            for store in self.strat.iter_mut() {
                store.scale_by(k);
            }
            self.iteration = WARM_CLOCK;
            self.regrets_ahead = warm_ahead(self.spot.board.len());
        }
    }
}

impl MwSpot {
    /// The way from the root to a node. A node's number is below those of
    /// everything under it and children are numbered in turn, so the way down
    /// is always the child with the largest number not above the target.
    pub(super) fn path_to_node(&self, target: u32) -> Option<Vec<PathStep>> {
        let tree = &self.tree;
        let (mut idx, mut path) = (0u32, Vec::new());
        while idx != target {
            let node = tree.nodes.get(idx as usize)?;
            let slots = match node.kind {
                KIND_ACTION => node.num_children as usize,
                KIND_CHANCE => 52,
                _ => return None,
            };
            let first = node.children_start as usize;
            let (slot, child) = tree.children[first..first + slots]
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, c)| c != SENTINEL && c <= target)
                .max_by_key(|&(_, c)| c)?;
            path.push(if node.kind == KIND_ACTION {
                PathStep::Action { index: slot }
            } else {
                PathStep::Card {
                    card: card_to_string(slot as u8),
                }
            });
            idx = child;
        }
        Some(path)
    }

    /// The cards dealt on the way to a node.
    pub(super) fn dealt_to(&self, node: u32) -> Dealt {
        let path = self.path_to_node(node).unwrap_or_default();
        let card = |step: &PathStep| match step {
            PathStep::Card { card } => card_from_str(card).ok(),
            PathStep::Action { .. } => None,
        };
        path.iter()
            .filter_map(card)
            .fold(Dealt::default(), Dealt::push)
    }
}
