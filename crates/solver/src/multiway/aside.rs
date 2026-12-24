//! Pricing a play the solve hardly makes, and how big a round is.
//!
//! My Hands prices every decision of the user by what each action is worth
//! against the others' solved play. Behind an action the range hardly takes
//! nobody was trained, so there is nothing to read. `play_sometimes` makes
//! the range take it and the solve then goes on, as `Solver::play_sometimes`
//! does for two players.

use super::{
    query::walk,
    solver::{Dealt, MwSolver},
    tree::{KIND_ACTION, KIND_CHANCE},
    MwSpot,
};
use crate::{query::PathStep, reasons::TRY_SHARE, tree::SENTINEL};

impl MwSolver {
    /// Make every hand take `action` half the time at the decision at `path`
    /// and play the rest as it does now, scaled down; hold the play on the
    /// way there as it is solved, so all three still arrive with the ranges
    /// they have now; and forget the average play gathered behind the action.
    /// The solver is then solved on, and is good for nothing else.
    ///
    /// The locks sit on the one line of cards that was dealt, which its suit
    /// twins do not share, so the solve goes on without suit symmetry.
    pub fn play_sometimes(&mut self, path: &[PathStep], action: usize) -> Result<(), String> {
        // every branch holds its own play from here on
        self.ensure_symmetric();
        let (idx, _, _) = walk(self, path)?;
        let node = self.spot.tree.nodes[idx as usize].clone();
        if node.kind != KIND_ACTION {
            return Err("nobody acts here".to_string());
        }
        if action >= node.num_children as usize {
            return Err("no such action here".to_string());
        }
        let mut held = Vec::new();
        for (at, step) in path.iter().enumerate() {
            if matches!(step, PathStep::Action { .. }) {
                let on_way = walk(self, &path[..at])?.0;
                held.push((on_way, self.average_strategy(on_way)));
            }
        }
        let nh = self.spot.hands[node.player as usize].len();
        let mut sigma = self.average_strategy(idx);
        for (i, x) in sigma.iter_mut().enumerate() {
            let add = if i / nh == action { TRY_SHARE } else { 0.0 };
            *x = (1.0 - TRY_SHARE) * *x + add;
        }
        for (on_way, play) in held {
            self.locks.entry(on_way).or_insert(play);
        }
        self.locks.insert(idx, sigma);
        self.use_isomorphism = false;
        self.forget_average_below(self.spot.tree.child(&node, action));
        Ok(())
    }

    /// Set the average play of every decision from `idx` on back to nothing.
    /// The regrets stay.
    fn forget_average_below(&mut self, idx: u32) {
        let spot = self.spot.clone();
        let mut todo = vec![idx];
        while let Some(idx) = todo.pop() {
            let node = &spot.tree.nodes[idx as usize];
            let slots = match node.kind {
                KIND_ACTION => node.num_children as usize,
                KIND_CHANCE => 52,
                _ => continue,
            };
            let first = node.children_start as usize;
            let kids = &spot.tree.children[first..first + slots];
            todo.extend(kids.iter().filter(|&&c| c != SENTINEL));
            if node.kind == KIND_ACTION {
                let p = node.player as usize;
                let n = slots * spot.hands[p].len();
                // SAFETY: `&mut self`, so nothing else reads or writes it
                unsafe { self.strat[p].write_f32(idx, node.data_offset, n, &vec![0f32; n]) };
            }
        }
    }
}

impl MwSpot {
    /// How big a round of this solve is: strategy entries (a hand and an
    /// action), without the turns and rivers that are only suit twins of
    /// others.
    pub fn walked_entries(&self) -> f64 {
        let entries: u64 = self.tree.data_size.iter().sum();
        let runouts = 5 - self.board.len();
        let cards = |dealt: Dealt| {
            (0..52u8).filter(move |&c| self.board_mask & (1 << c) == 0 && !dealt.contains(c))
        };
        // (cards or pairs of cards solved, all of them)
        let count = |dealt: Dealt| {
            let valid = self.perms_fixing(dealt.as_slice());
            let own = cards(dealt).filter(|&c| self.card_rep(c, &valid).0 == c);
            (own.collect::<Vec<_>>(), cards(dealt).count())
        };
        let none = Dealt::default();
        let (walked, all) = match runouts {
            0 => (1, 1),
            1 => {
                let (own, all) = count(none);
                (own.len(), all)
            }
            _ => {
                let (own, all) = count(none);
                let rivers = |&t: &u8| count(none.push(t)).0.len();
                (own.iter().map(rivers).sum(), all * (all - 1))
            }
        };
        entries as f64 * walked as f64 / all as f64
    }
}
