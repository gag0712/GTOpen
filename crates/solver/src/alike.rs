//! Finding a decision of one solve in another solve of the same board.
//!
//! The two trees may differ (other bet sizes, another pot, other stacks), so
//! an action's place in the list says nothing: the line is walked by what the
//! actions are. Checks, calls, folds and all-ins go by their kind, a bet or a
//! raise by the amount it is made to, counted in pots of the root. With one
//! and the same pot that is the amount itself; with two, the 75% bet of the one
//! is still the 75% bet of the other.

use crate::{
    multiway::{self, MwSolver},
    query::{ActionView, HistoryStep, PathStep},
    Solver,
};

/// A solve with two players or three, whose lines can be followed.
pub trait Lines {
    /// The steps of a line as Browse shows them, and where it leads.
    fn line(&self, path: &[PathStep]) -> Result<Vec<HistoryStep>, String>;
}

impl Lines for Solver {
    fn line(&self, path: &[PathStep]) -> Result<Vec<HistoryStep>, String> {
        self.walk_path(path)?; // the history is not for a path that leads nowhere
        self.build_history(path)
    }
}

impl Lines for MwSolver {
    fn line(&self, path: &[PathStep]) -> Result<Vec<HistoryStep>, String> {
        multiway::query::build_history(self, path).map(|(steps, ..)| steps)
    }
}

/// The most two amounts may differ, times each other, to be one bet: 33% and
/// 33.3% of the pot are one, 33% and 34% are two.
const ONE_BET: f64 = 1.015;

/// A decision found in the other tree.
#[derive(Debug, Clone)]
pub struct Found {
    /// How to get to it there.
    pub path: Vec<PathStep>,
    /// For each action at the decision, the index of the same one there.
    pub same: Vec<Option<usize>>,
}

/// Why a decision is not in the other tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Missing {
    /// An action of the line is not offered there.
    Action { label: String, street: u8 },
    /// The same actions lead to something else there: another player is to
    /// act, or nobody any more.
    Elsewhere,
}

/// Find the decision that `line` of the one solve leads to in the `other`.
pub fn find(line: &[HistoryStep], other: &impl Lines) -> Result<Result<Found, Missing>, String> {
    let mut path = Vec::new();
    for step in line {
        let there = other.line(&path)?;
        let (Some(root), Some(at)) = (there.first(), there.last()) else {
            break;
        };
        if (&step.kind, step.player, step.street) != (&at.kind, at.player, at.street) {
            return Ok(Err(Missing::Elsewhere));
        }
        let same = same_actions(&step.actions, &at.actions, root.pot / line[0].pot);
        path.push(match (step.chosen, &step.card) {
            (Some(a), _) => match same[a] {
                Some(index) => PathStep::Action { index },
                None => {
                    return Ok(Err(Missing::Action {
                        label: step.actions[a].label.clone(),
                        street: step.street,
                    }))
                }
            },
            (None, Some(card)) => PathStep::Card { card: card.clone() },
            // the decision itself
            (None, None) => return Ok(Ok(Found { path, same })),
        });
    }
    Err("the line has no end".into())
}

/// For each action of `now` the index of the same one in `other`, whose
/// amounts are `scale` times as large.
fn same_actions(now: &[ActionView], other: &[ActionView], scale: f64) -> Vec<Option<usize>> {
    let apart = |a: &ActionView, b: &ActionView| -> Option<f64> {
        if kind(a) != kind(b) {
            return None;
        }
        let sized = matches!(kind(a), "bet" | "raise");
        let times = match sized {
            true => (a.amount * scale / b.amount).max(b.amount / (a.amount * scale)),
            false => 1.0,
        };
        (times <= ONE_BET).then_some(times)
    };
    // the closest, and only where neither has a closer one: no action of the
    // other tree stands for two
    let closest = |of: &[Option<f64>]| {
        (0..of.len()).filter(|&i| of[i].is_some()).min_by(|&i, &j| {
            of[i]
                .partial_cmp(&of[j])
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    };
    (0..now.len())
        .map(|a| {
            let there: Vec<_> = other.iter().map(|b| apart(&now[a], b)).collect();
            let b = closest(&there)?;
            let back: Vec<_> = now.iter().map(|x| apart(x, &other[b])).collect();
            (closest(&back) == Some(a)).then_some(b)
        })
        .collect()
}

/// The kind of an action, with all-in as a kind of its own.
fn kind(a: &ActionView) -> &str {
    match a.label.starts_with("All-in") {
        true => "all-in",
        false => &a.kind,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        multiway::{MwSpot, MwSpotConfig, MwTreeConfig},
        tree::parse_sizes,
        Spot, SpotConfig, Storage, StreetSizing, TreeConfig,
    };

    fn act(index: usize) -> PathStep {
        PathStep::Action { index }
    }

    fn card(card: &str) -> PathStep {
        PathStep::Card { card: card.into() }
    }

    /// The tree of a turn spot; `bets` for both players on both streets.
    fn turn(pot: f64, stack: f64, bets: &str) -> Solver {
        let street = || StreetSizing {
            bet: parse_sizes(bets).unwrap(),
            raise: parse_sizes("3x").unwrap(),
            donk: vec![],
        };
        let streets = || [street(), street(), street()];
        let spot = Spot::new(SpotConfig {
            board: "Ks8s4d2c".into(),
            range_oop: "QQ,JTs".into(),
            range_ip: "AA,KQs".into(),
            tree: TreeConfig {
                starting_pot: pot,
                effective_stack: stack,
                oop: streets(),
                ip: streets(),
                allin_threshold: 1.0,
                ..Default::default()
            },
        });
        Solver::new(Arc::new(spot.unwrap()))
    }

    fn look(now: &impl Lines, kept: &impl Lines, path: &[PathStep]) -> Result<Found, Missing> {
        find(&now.line(path).unwrap(), kept).unwrap()
    }

    /// What the actions taken on the way are called, and those at the end.
    fn labels(s: &Solver, path: &[PathStep]) -> (Vec<String>, Vec<String>) {
        let steps = s.build_history(path).unwrap();
        let taken = steps
            .iter()
            .filter_map(|h| h.chosen.map(|a| h.actions[a].label.clone()));
        let end = steps.last().unwrap().actions.iter();
        (taken.collect(), end.map(|a| a.label.clone()).collect())
    }

    #[test]
    fn a_line_is_found_where_its_actions_are_elsewhere_in_the_list() {
        let (now, kept) = (turn(20.0, 400.0, "33 75"), turn(20.0, 400.0, "10 75 150"));
        // at the root: check and 75% are in both
        let at = look(&now, &kept, &[]).unwrap();
        assert!(at.path.is_empty());
        assert_eq!(at.same, [Some(0), None, Some(2)]);
        // check, bet 15, call, 7h, check, bet 75% of what is in now
        let path = [act(0), act(2), act(1), card("7h"), act(0), act(2)];
        let at = look(&now, &kept, &path).unwrap();
        assert_eq!(labels(&now, &path).0, labels(&kept, &at.path).0);
        assert_eq!(at.path.len(), path.len());
        // fold, call, raise to 3x
        assert_eq!(at.same, [Some(0), Some(1), Some(2)]);
        // the other way round
        let back = look(&kept, &now, &at.path).unwrap();
        assert_eq!(labels(&now, &back.path), labels(&now, &path));
    }

    #[test]
    fn a_size_the_other_does_not_have_is_named() {
        let (now, kept) = (turn(20.0, 400.0, "33 75"), turn(20.0, 400.0, "75"));
        let e = look(&now, &kept, &[act(0), act(1), act(1)]).unwrap_err();
        let label = "Bet 6.60 (33%)".to_string();
        assert_eq!(e, Missing::Action { label, street: 1 });
        // there it is only a choice that is new
        let at = look(&now, &kept, &[act(0)]).unwrap();
        assert_eq!(at.same, [Some(0), None, Some(1)]);
    }

    /// 33.3% is typed for 33%, and bets after it grow a little apart.
    #[test]
    fn sizes_that_differ_by_a_rounding_are_one() {
        let (now, kept) = (turn(20.0, 400.0, "33 75"), turn(20.0, 400.0, "33.3 75"));
        let path = [act(1), act(2), act(1), card("7h"), act(0), act(2)];
        let at = look(&now, &kept, &path).unwrap();
        assert_eq!(at.same, [Some(0), Some(1), Some(2)]);
        assert_eq!(
            serde_json::to_value(&at.path).unwrap(),
            serde_json::to_value(path).unwrap()
        );
        // two sizes close to one: only the closer one is it
        let two = turn(20.0, 400.0, "33 33.4");
        let one = turn(20.0, 400.0, "33.3");
        let at = look(&two, &one, &[]).unwrap();
        assert_eq!(at.same, [Some(0), None, Some(1)]);
        assert_eq!(look(&one, &two, &[]).unwrap().same, [Some(0), Some(2)]);
    }

    #[test]
    fn with_another_pot_a_bet_goes_by_its_share() {
        let (now, kept) = (turn(24.0, 480.0, "33 75"), turn(20.0, 400.0, "75"));
        let path = [act(2), act(2)]; // bet 18, raise to 54
        let at = look(&now, &kept, &path).unwrap();
        assert_eq!(labels(&kept, &at.path).0, ["Bet 15 (75%)", "Raise 45"]);
        // a bet of 18 in a pot of 20 is another one
        let other = turn(20.0, 400.0, "90");
        assert_eq!(look(&now, &other, &[]).unwrap().same, [Some(0), None, None]);
    }

    #[test]
    fn all_in_is_all_in_whatever_it_costs() {
        let (now, kept) = (turn(20.0, 90.0, "75 a"), turn(20.0, 60.0, "75 a"));
        let path = [act(0), act(2)];
        let at = look(&now, &kept, &path).unwrap();
        assert_eq!(labels(&kept, &at.path).0, ["Check", "All-in 60"]);
        assert_eq!(at.same, [Some(0), Some(1)]);
        // called, the rest of the cards come: a card, then the end
        let path = [act(0), act(2), act(1), card("7h")];
        assert!(look(&now, &kept, &path).is_ok());
        // where one is all-in with the bet and the other is not, it is not the same
        let deep = turn(20.0, 400.0, "300");
        assert_eq!(look(&kept, &deep, &[]).unwrap().same, [Some(0), None, None]);
    }

    /// The hand goes on in one and is over in the other.
    #[test]
    fn what_leads_elsewhere_is_said() {
        let short = turn(20.0, 15.0, "75");
        let deep = turn(20.0, 400.0, "75 a");
        // all-in and a call: cards to come in both; with cards out, betting in none
        let path = [act(0), act(2), act(1)];
        assert!(look(&deep, &short, &path).is_ok());
        let e = look(&deep, &short, &[act(0), act(1), act(1), card("7h")]);
        let label = "Bet 15 (75%)".to_string();
        assert_eq!(e.unwrap_err(), Missing::Action { label, street: 1 });
        // the other player's turn there
        struct Others(Solver);
        impl Lines for Others {
            fn line(&self, path: &[PathStep]) -> Result<Vec<HistoryStep>, String> {
                let mut steps = self.0.line(path)?;
                steps[0].player = Some(1);
                Ok(steps)
            }
        }
        let e = look(&deep, &Others(short), &[]).unwrap_err();
        assert_eq!(e, Missing::Elsewhere);
    }

    #[test]
    fn three_players_go_by_the_same_rules() {
        let spot = |stacks: [f64; 3], bets: &str| {
            let sizes = parse_sizes(bets).unwrap();
            let mut tree = MwTreeConfig::uniform(30.0, 100.0, &sizes, &parse_sizes("3x").unwrap());
            (tree.stacks, tree.allin_threshold) = (stacks, 1.0);
            let config = MwSpotConfig {
                board: "Ks8s4d2c".into(),
                ranges: ["AA,JTs", "KQs,99", "QQ,T9s"].map(String::from),
                tree,
                seats: None,
            };
            MwSolver::new(Arc::new(MwSpot::new(config).unwrap()), Storage::Compressed)
        };
        let now = spot([400.0, 300.0, 500.0], "33 75");
        let kept = spot([400.0; 3], "75 150");
        // check, bet 22.50, call, fold, 7h: the first to act of the two left
        let path = [act(0), act(2), act(1), act(0), card("7h")];
        let at = look(&now, &kept, &path).unwrap();
        let there = kept.line(&at.path).unwrap();
        for (a, b) in now.line(&path).unwrap().iter().zip(&there) {
            assert_eq!((&a.kind, a.player, a.pot), (&b.kind, b.player, b.pot));
        }
        assert_eq!(at.same, [Some(0), None, Some(1)]);
        let e = look(&now, &kept, &[act(1)]).unwrap_err();
        assert!(matches!(e, Missing::Action { label, .. } if label.starts_with("Bet 9.90")));
    }
}
