//! Solving on from one decision with three players (`resize.rs`): the branch
//! is the same game as the whole tree from there on, whoever has folded or is
//! all-in, and the same play is worth the same in it.

use std::sync::Arc;

use super::{
    query::{node_view, walk},
    resize::{MwBranch, MwResized, MwWorth},
    tree::{KIND_ACTION, KIND_CHANCE, KIND_TERM_FOLD, KIND_TERM_SHOWDOWN},
    MwSolver, MwSpot, MwSpotConfig, MwTreeConfig, NP,
};
use crate::{
    query::{HandEdit, LockMode, PathStep},
    store::Storage,
    tree::{parse_sizes, StreetSizing, SENTINEL},
};

fn act(index: usize) -> PathStep {
    PathStep::Action { index }
}

fn card(card: &str) -> PathStep {
    PathStep::Card { card: card.into() }
}

/// A menu per seat, and stacks that make side pots.
fn config(board: &str) -> MwSpotConfig {
    let menu = |bet: &str, raise: &str| {
        std::array::from_fn(|_| StreetSizing {
            bet: parse_sizes(bet).unwrap(),
            raise: parse_sizes(raise).unwrap(),
            donk: Vec::new(),
        })
    };
    let mut tree = MwTreeConfig::uniform(30.0, 60.0, &[], &[]);
    tree.stacks = [47.0, 90.0, 26.5];
    tree.sizing = [menu("60", "a"), menu("40 110", "60"), menu("75", "2.5x")];
    MwSpotConfig {
        board: board.into(),
        ranges: [
            "AA,99,AK,QJs,T8s:0.5",
            "QQ,JJ,AKs,KQ:0.7,JTs",
            "KK,TT,77,AQs,65s:0.3",
        ]
        .map(String::from),
        tree,
        seats: Some(["SB", "BB", "BTN"].map(String::from)),
    }
}

/// The spot with other rules: rake, one raise, an early all-in, prizes.
fn kinds(board: &str) -> [(&'static str, MwSpotConfig); 4] {
    let of = |change: fn(&mut MwTreeConfig)| {
        let mut c = config(board);
        change(&mut c.tree);
        c
    };
    [
        ("chips", of(|_| {})),
        (
            "raked, all-in added",
            of(|t| (t.rake_pct, t.rake_cap, t.add_allin) = (0.05, 3.0, true)),
        ),
        (
            "one raise, all-in early",
            of(|t| (t.max_raises, t.allin_threshold) = (1, 0.5)),
        ),
        (
            "prizes",
            of(|t| {
                let prizes = r#"{"payouts":[50,30,20],"others":[60.0]}"#;
                t.icm = Some(serde_json::from_str(prizes).unwrap())
            }),
        ),
    ]
}

fn solver(config: MwSpotConfig, rounds: u32) -> MwSolver {
    let mut s = MwSolver::new(Arc::new(MwSpot::new(config).unwrap()), Storage::F32);
    (0..rounds).for_each(|_| s.iterate());
    s.ensure_symmetric();
    s
}

/// Every decision of the first street, and of two cards on each later one.
fn decisions(s: &MwSolver, cards: [&str; 2]) -> Vec<Vec<PathStep>> {
    let mut todo: Vec<Vec<PathStep>> = vec![vec![]];
    let mut out = Vec::new();
    while let Some(path) = todo.pop() {
        let node = &s.spot.tree.nodes[walk(s, &path).unwrap().0 as usize];
        let step = |st: PathStep| [&path[..], &[st]].concat();
        if node.kind == KIND_CHANCE {
            let out = |c: &str| {
                path.iter()
                    .any(|s| matches!(s, PathStep::Card { card } if card == c))
            };
            todo.extend(cards.iter().filter(|c| !out(c)).map(|c| step(card(c))));
        } else if node.kind == KIND_ACTION {
            todo.extend((0..node.num_children as usize).map(|a| step(act(a))));
            out.push(path);
        }
    }
    out
}

/// Both trees node by node, from `a` in one and `b` in the other.
fn same_below(big: &MwSpot, a: u32, small: &MwSpot, b: u32, seen: &mut usize) {
    let (x, y) = (&big.tree.nodes[a as usize], &small.tree.nodes[b as usize]);
    *seen += 1;
    assert_eq!(
        (x.kind, x.player, x.street, x.live, x.num_children),
        (y.kind, y.player, y.street, y.live, y.num_children)
    );
    assert_eq!(x.put.map(f32::to_bits), y.put.map(f32::to_bits));
    if matches!(x.kind, KIND_TERM_FOLD | KIND_TERM_SHOWDOWN) {
        for p in 0..NP {
            assert_eq!(big.payoff_table(x, p), small.payoff_table(y, p));
            if let (Some(big), Some(small)) = (&big.icm, &small.icm) {
                assert_eq!(big.order(x, p), small.order(y, p));
            }
        }
    }
    if x.kind == KIND_ACTION {
        assert_eq!(big.tree.node_actions(x), small.tree.node_actions(y));
    }
    for slot in 0..x.num_children as usize {
        let (u, v) = (big.tree.child(x, slot), small.tree.child(y, slot));
        // (a card that is out by now has no branch in either)
        assert_eq!(u == SENTINEL, v == SENTINEL);
        if u != SENTINEL {
            same_below(big, u, small, v, seen);
        }
    }
}

#[test]
fn the_branch_is_the_same_game_from_every_decision() {
    // on the flop short stacks and few hands, or the tree is a large one
    let flop = |(name, mut c): (&'static str, MwSpotConfig)| {
        c.board = "Ks9d4c".into();
        c.ranges = ["AA,QJs", "QQ,JTs", "KK,65s"].map(String::from);
        c.tree.stacks = [22.0, 40.0, 14.0];
        c.tree.sizing = std::array::from_fn(|p| {
            [["100", "a"], ["", ""], ["60", "a"]].map(|[bet, raise]| StreetSizing {
                bet: parse_sizes(if p == 1 && bet == "100" { "50" } else { bet }).unwrap(),
                raise: parse_sizes(raise).unwrap(),
                donk: Vec::new(),
            })
        });
        (name, c, 20)
    };
    let turn = |(name, c)| (name, c, 100);
    let turns = kinds("Ks9d4c7h").map(turn);
    let [chips, _, _, prizes] = kinds("Ks9d4c");
    for (name, config, least) in turns.into_iter().chain([chips, prizes].map(flop)) {
        let s = solver(config, 1);
        let (mut alone, mut compared, mut two_left, mut all_in) = (0, 0, 0, 0);
        for path in decisions(&s, ["Td", "As"]) {
            let Ok(branch) = s.branch_at(&path) else {
                continue; // no hands get here
            };
            let spot = branch.spot(None, None).unwrap();
            let node = walk(&s, &path).unwrap().0;
            same_below(&s.spot, node, &spot, 0, &mut compared);
            alone += 1;
            let (n, cfg) = (&s.spot.tree.nodes[node as usize], &s.spot.tree.config);
            two_left += (n.live.count_ones() == 2) as usize;
            let behind = |p: usize| cfg.stacks[p] + s.spot.tree.root_put() - n.put[p] as f64;
            all_in += (0..NP).any(|p| n.live & 1 << p != 0 && behind(p) < 1e-3) as usize;
        }
        assert!(
            alone > least && compared > 3000 && two_left > 5 && all_in > 5,
            "{name}: {alone} {compared} {two_left} {all_in}"
        );
    }
}

/// What the decision is worth in the solve it was read from.
fn as_played(s: &MwSolver, branch: &MwBranch) -> MwWorth {
    branch.worth(|p| branch.value(s, p)).unwrap()
}

/// The branch with the play of the solve it was read from, not solved on.
fn with_the_same_play(s: &MwSolver, branch: &Arc<MwBranch>, path: &[PathStep]) -> MwResized {
    let r = branch.solver(branch.spot(None, None).unwrap(), Storage::F32);
    let (big, small) = (&*s.spot, &*r.solver.spot);
    let mut todo = vec![(walk(s, path).unwrap().0, 0u32)];
    while let Some((a, b)) = todo.pop() {
        let (x, y) = (&big.tree.nodes[a as usize], &small.tree.nodes[b as usize]);
        for slot in 0..x.num_children as usize {
            let kids = (big.tree.child(x, slot), small.tree.child(y, slot));
            todo.extend((kids.0 != SENTINEL).then_some(kids));
        }
        if x.kind == KIND_ACTION {
            let p = x.player as usize;
            let sigma = s.average_strategy(a);
            let own: Vec<f32> = sigma
                .chunks_exact(big.hands[p].len())
                .flat_map(|row| {
                    let of = |&k: &u16| row[big.combo_hand[p][k as usize] as usize];
                    small.hand_combo[p].iter().map(of)
                })
                .collect();
            // SAFETY: nothing else reads or writes the arena
            unsafe { r.solver.strat[p].write_f32(b, y.data_offset, own.len(), &own) };
        }
    }
    r
}

/// The whole solve's play put into the branch gives the whole solve's numbers,
/// hand by hand and for the best play against it: the pots, the payouts and the
/// cards of a player who has folded are all as they were.
#[test]
fn the_same_play_is_worth_the_same_in_the_branch() {
    let mut most = (0f64, 0f64);
    let [.., prizes] = kinds("Ks9d4c7h");
    for (name, config) in kinds("Ks9d4c7h2s").into_iter().chain([prizes]) {
        let s = solver(config, 30);
        let (mut seen, mut folded) = (0, 0);
        for path in decisions(&s, ["Td", "2s"]).into_iter().step_by(2) {
            let Ok(branch) = s.branch_at(&path).map(Arc::new) else {
                continue; // no hands get here
            };
            let r = with_the_same_play(&s, &branch, &path);
            let (was, now) = (as_played(&s, &branch), r.worth().unwrap());
            let at = |x: f64, y: f64| (x - y).abs() / branch.pot;
            for p in 0..NP {
                most.0 = most.0.max(at(was.ev[p], now.ev[p]));
            }
            most.1 = most.1.max(at(was.gap, now.gap)).max(at(was.gap, r.gap()));
            assert!(
                most.0 < 1e-4 && most.1 < 1e-4,
                "{name} {path:?}: {was:?} {now:?}"
            );

            let (full, own) = (node_view(&s, &path).unwrap(), r.view(&[]).unwrap());
            assert_eq!(
                (full.live, full.pot, full.put),
                (own.live, own.pot, own.put)
            );
            assert_eq!(full.board, own.board);
            assert_eq!(own.history.len(), path.len() + 1);
            folded += (full.live != [true; NP]) as usize;
            for p in 0..NP {
                for h in &own.players[p].hands {
                    let mut hands = full.players[p].hands.iter();
                    let was = hands.find(|x| x.combo == h.combo).unwrap();
                    assert_eq!(h.weight, was.weight);
                    assert!((h.reach - was.reach).abs() < 1e-5);
                    assert!((h.valid - was.valid).abs() < 1e-3 * was.valid.max(1.0));
                    for (x, y) in [(h.ev, was.ev), (h.eq, was.eq)] {
                        // (none for a hand the others leave no room for)
                        let (Some(x), Some(y)) = (x, y) else {
                            assert!(x.is_none() || was.valid < 1e-6);
                            continue;
                        };
                        assert!((x - y).abs() < 2e-2, "{name} {path:?} {}: {x} {y}", h.combo);
                    }
                }
            }
            seen += 1;
        }
        assert!(seen > 6 && folded > 3, "{name}: {seen} {folded}");
    }
    println!(
        "largest difference in % of the pot: {:e}",
        100.0 * most.0.max(most.1)
    );
}

fn again(branch: &Arc<MwBranch>, sizes: Option<&str>, target: f64) -> MwResized {
    let sizes = sizes.map(|t| parse_sizes(t).unwrap());
    let spot = branch.spot(sizes.as_deref(), None).unwrap();
    let mut r = branch.solver(spot, Storage::Compressed);
    while r.solver.iteration < 2000 {
        (0..25).for_each(|_| r.solver.iterate());
        if r.gap() / branch.pot * 100.0 <= target {
            break;
        }
    }
    r.solver.ensure_symmetric();
    r
}

/// Behind a step the solve hardly ever takes its own play is rough. The gap
/// measured there says so, and a solve of its own gets far closer, with all
/// three in and with two.
#[test]
fn a_line_that_is_hardly_played_is_solved_closer() {
    let s = solver(config("Ks9d4c7h2s"), 300);
    let whole = s.progress(0.0).exploit_pct_pot;
    let mut rare = [0; 2];
    for path in decisions(&s, ["", ""]) {
        if !path.is_empty() && s.step_under(&path, 0.01, false).unwrap().is_some() {
            let Ok(branch) = s.branch_at(&path).map(Arc::new) else {
                continue;
            };
            let live = node_view(&s, &path).unwrap().live;
            let r = again(&branch, None, 0.05);
            let (was, now) = (as_played(&s, &branch), r.worth().unwrap());
            assert!(now.gap / branch.pot <= 0.0005 + 1e-6, "{path:?} {now:?}");
            rare[live.iter().filter(|x| !**x).count()] += (was.gap > 5.0 * now.gap) as usize;
        }
    }
    assert!(
        whole < 0.3 && rare.iter().all(|&n| n >= 2),
        "{whole} {rare:?}"
    );
}

/// A step is looked at by how often it is taken, and one the user locked can
/// be left out: its hands are the user's choice, however few.
#[test]
fn a_rare_step_can_be_the_users_own() {
    let mut s = solver(config("Ks9d4c7h2s"), 5);
    let freqs = vec![0.996, 0.004];
    s.lock_node(&[], LockMode::Range { freqs }, "SB".into())
        .unwrap();
    let bet = [act(1)];
    let share = s.rare_step(&bet).unwrap().unwrap().share;
    assert!((share - 0.004).abs() < 1e-4, "{share}");
    assert!(s.step_under(&bet, 0.003, true).unwrap().is_none());
    assert!(s.step_under(&bet, 0.01, true).unwrap().is_some());
    assert!(s.step_under(&bet, 0.01, false).unwrap().is_none());
}

#[test]
fn other_sizes_change_that_decision_only_and_leave_the_solve_alone() {
    let s = solver(config("Ks9d4c7h"), 60);
    let path = [act(0)];
    let before = serde_json::to_string(&node_view(&s, &path).unwrap()).unwrap();
    let branch = Arc::new(s.branch_at(&path).unwrap());
    let r = again(&branch, Some("33 75 a"), 0.5);
    let labels = |path: &[PathStep]| -> Vec<String> {
        let actions = r.view(path).unwrap().actions.into_iter();
        actions.map(|a| a.label).collect()
    };
    // (BB covers both: all-in is what the deeper of them can call)
    assert_eq!(
        labels(&[]),
        [
            "Check",
            "Bet 9.90 (33%)",
            "Bet 22.50 (75%)",
            "Bet 47 (157%)"
        ]
    );
    // every seat keeps its own sizes from Setup after it: BTN's raise over the
    // bet is 2.5 times it, SB's bets on the river are 60%
    assert_eq!(labels(&[act(1)]), ["Fold", "Call", "All-in 26.50"]);
    let river = [act(0), act(0), card("Td")];
    assert_eq!(labels(&river), ["Check", "Bet 18 (60%)"]);
    assert_eq!(r.view(&river).unwrap().history.len(), 5);
    let after = serde_json::to_string(&node_view(&s, &path).unwrap()).unwrap();
    assert!(before == after, "the solve is only read");
}

/// Who plays what in both views, for the hands that get there.
fn same_play(full: &super::query::MwNodeView, own: &super::query::MwNodeView, at: &str) {
    let p = full.player.unwrap() as usize;
    assert_eq!(full.player, own.player);
    for h in &own.players[p].hands {
        let mut hands = full.players[p].hands.iter();
        let was = hands.find(|x| x.combo == h.combo).unwrap();
        let (is, was) = (h.strategy.as_ref(), was.strategy.as_ref());
        for (a, b) in is.unwrap().iter().zip(was.unwrap()) {
            assert!((a - b).abs() < 1e-5, "{at} {}: {is:?} {was:?}", h.combo);
        }
    }
}

/// On a flop of one suit the other three can be swapped, so a lock two cards
/// on stands for six pairs of cards. The branch has it on all of them, for the
/// right hands, wherever it starts.
#[test]
fn a_lock_is_on_every_card_it_stands_for() {
    let mut c = config("Ks9s4s");
    c.ranges = ["AA,AQs,QJs", "QQ,JTs", "KK,65s"].map(String::from);
    c.tree.stacks = [20.0; 3];
    c.tree.sizing = std::array::from_fn(|_| {
        ["", "", "a"].map(|bet| StreetSizing {
            bet: parse_sizes(bet).unwrap(),
            ..Default::default()
        })
    });
    let mut s = solver(c, 1);
    let river = |turn: &str, last: &str| {
        let checks = [act(0), act(0), act(0)];
        let [t, r] = [turn, last].map(card);
        [&checks[..], &[t], &checks, &[r]].concat()
    };
    // the ace-queen of the turn's suit always checks, that of the river's bets
    let edits = [("AhQh", [1.0, 0.0]), ("AcQc", [0.0, 1.0])].map(|(combo, freqs)| HandEdit {
        combo: combo.into(),
        freqs: freqs.to_vec(),
    });
    let edits = edits.to_vec();
    s.lock_node(&river("Th", "9c"), LockMode::Hands { edits }, "SB".into())
        .unwrap();
    s.iterate();
    s.ensure_symmetric();
    for turn in ["Th", "Tc", "Td"] {
        for start in [vec![], vec![act(0)], river(turn, "9h")[..5].to_vec()] {
            let branch = Arc::new(s.branch_at(&start).unwrap());
            let mut r = branch.solver(branch.spot(None, None).unwrap(), Storage::F32);
            r.solver.iterate();
            r.solver.ensure_symmetric();
            for last in ["9h", "9c", "9d"] {
                let path = river(turn, last);
                let (full, own) = (node_view(&s, &path), r.view(&path[start.len()..]));
                let (full, own) = (full.unwrap(), own.unwrap());
                let suits = [&turn[1..], &last[1..]];
                assert_eq!(own.locked, suits[0] != suits[1], "{path:?}");
                assert_eq!(own.locked, full.locked, "{path:?}");
                if !own.locked {
                    continue;
                }
                same_play(&full, &own, &format!("{path:?}"));
                for (suit, bets) in suits.iter().zip([0.0, 1.0]) {
                    let combo = format!("A{suit}Q{suit}");
                    let h = own.players[0].hands.iter().find(|x| x.combo == combo);
                    assert_eq!(h.unwrap().strategy.as_ref().unwrap()[1], bets, "{path:?}");
                }
            }
        }
    }
}

/// Of cards that are alike one is solved, and a lock sits there. How far the
/// solve is off is the same on all of them: the best play keeps to the lock.
#[test]
fn a_lock_is_met_on_the_twins_of_its_card() {
    // hearts, diamonds and clubs can be swapped, and clubs are solved
    let mut s = solver(config("Ks8s4s2s"), 60);
    let river = |c: &str| [act(0), act(0), act(0), card(c)];
    let freqs = vec![0.0, 1.0];
    s.lock_node(&river("9h"), LockMode::Range { freqs }, "SB bets".into())
        .unwrap();
    s.restart_after_locks();
    (0..120).for_each(|_| s.iterate());
    s.ensure_symmetric();
    let gap = |c: &str| {
        let branch = s.branch_at(&river(c)).unwrap();
        branch.worth(|p| branch.value(&s, p)).unwrap().gap / branch.pot
    };
    let [clubs, hearts, diamonds] = ["9c", "9h", "9d"].map(gap);
    assert!(clubs < 0.01, "{clubs}");
    for twin in [hearts, diamonds] {
        assert!((twin - clubs).abs() < 1e-5, "{twin}, {clubs} on the 9c");
    }
}

/// Ranges that get to the turn untouched can be alike in two suits which the
/// solve tells apart: after 9c5s2s the 9d makes clubs and diamonds the same.
/// A lock on one of two such rivers is still none on the other.
#[test]
fn a_lock_stays_on_its_own_card() {
    let mut c = config("9c5s2s");
    c.ranges = ["AA,QJs", "QQ,JTs", "KK,65s"].map(String::from);
    c.tree.stacks = [20.0; 3];
    c.tree.sizing = std::array::from_fn(|_| {
        ["", "", "a"].map(|bet| StreetSizing {
            bet: parse_sizes(bet).unwrap(),
            ..Default::default()
        })
    });
    let mut s = solver(c, 1);
    let turn = [act(0), act(0), act(0), card("9d")];
    let alike = s.branch_at(&turn).unwrap().spot(None, None).unwrap();
    assert_eq!(alike.suit_perms.len(), 2, "what this is about");
    for on in ["3c", "3d"] {
        let river = |last: &str| [&turn[..], &[act(0), act(0), act(0), card(last)]].concat();
        let freqs = vec![0.1, 0.9];
        s.clear_all_locks();
        s.lock_node(&river(on), LockMode::Range { freqs }, "SB".into())
            .unwrap();
        s.iterate();
        s.ensure_symmetric();
        let branch = Arc::new(s.branch_at(&turn).unwrap());
        let mut r = branch.solver(branch.spot(None, None).unwrap(), Storage::F32);
        r.solver.iterate();
        r.solver.ensure_symmetric();
        for last in ["3c", "3d"] {
            let v = r.view(&river(last)[4..]).unwrap();
            assert_eq!(v.locked, last == on, "{last}, locked on {on}");
            let mut hands = v.players[0].hands.iter().filter(|h| h.valid > 0.0);
            let held = hands.all(|h| (h.strategy.as_ref().unwrap()[1] - 0.9).abs() < 1e-5);
            assert_eq!(held, last == on, "{last}, locked on {on}");
        }
    }
}

/// With its own sizes the solve's locks hold in the branch, at the decision
/// and after it. Other sizes take along those behind an action they still
/// have, and are refused, in words, where one would lose its place.
#[test]
fn locks_come_along_where_they_have_a_place() {
    let mut s = solver(config("Ks9d4c7h2s"), 1);
    let half = |n: usize| LockMode::Range {
        freqs: vec![1.0 / n as f32; n],
    };
    // BB's decision after a check: 0 check, 1 bet 40%, 2 bet 110%. BTN's
    // answers to a check and to the smaller bet are locked.
    let (at, checks, bets) = ([act(0)], [act(0), act(0)], [act(0), act(1)]);
    s.lock_node(&checks, half(2), "BTN".into()).unwrap();
    s.iterate();
    let with = |s: &MwSolver, path: &[PathStep], sizes: &str| {
        let branch = Arc::new(s.branch_at(path).unwrap());
        let spot = branch.spot(Some(&parse_sizes(sizes).unwrap()), None);
        spot.map(|spot| branch.solver(spot, Storage::F32))
    };
    let locked_as = |s: &MwSolver, r: &MwResized, there: &[PathStep], here: &[PathStep]| {
        let (full, own) = (node_view(s, there).unwrap(), r.view(here).unwrap());
        assert!(full.locked && own.locked);
        same_play(&full, &own, &format!("{there:?}"));
    };
    // behind the check it has its place whatever the sizes
    let r = with(&s, &at, "33 75").unwrap();
    assert_eq!(r.solver.locks.len(), 1);
    locked_as(&s, &r, &checks, &[act(0)]);
    s.lock_node(&bets, half(3), "BTN".into()).unwrap();
    s.iterate();
    let e = with(&s, &at, "33 75").err().unwrap();
    assert!(e.contains("\"Bet 12 (40%)\"") && e.len() <= 180, "{e}");
    // with that bet beside the new one both are there, at their new places
    let r = with(&s, &at, "33 40").unwrap();
    assert_eq!(r.solver.locks.len(), 2);
    locked_as(&s, &r, &bets, &[act(2)]);
    assert!(!r.view(&[act(1)]).unwrap().locked);
    // the solve's own sizes keep them all
    let branch = Arc::new(s.branch_at(&at).unwrap());
    let r = again(&branch, None, 0.5);
    locked_as(&s, &r, &bets, &[act(1)]);
    locked_as(&s, &r, &checks, &[act(0)]);
    // before the decision a lock is in the ranges; at it there is no place
    assert!(s.branch_at(&bets).unwrap().lock_bytes() > 0);
    assert_eq!(s.branch_at(&[act(1)]).unwrap().lock_bytes(), 0);
    s.lock_node(&at, half(3), "BB".into()).unwrap();
    let e = with(&s, &at, "40 110").err().unwrap();
    assert!(e.contains("This decision is locked"), "{e}");
}

#[test]
fn what_cannot_be_done_is_said() {
    let mut c = config("Ks9d4c7h");
    c.tree.max_raises = 1;
    let s = solver(c, 1);
    let e = s.branch_at(&[act(0), act(0), act(0)]).err().unwrap();
    assert!(e.contains("Nobody acts"), "{e}");
    // SB bets, BB makes the one raise: no other raise size to try
    let sizes = parse_sizes("50").unwrap();
    let b = s.branch_at(&[act(1), act(2)]).unwrap();
    let e = b.spot(Some(&sizes), None).err().unwrap();
    assert!(e.contains("no bet or raise"), "{e}");
    let b = s.branch_at(&[]).unwrap();
    assert!(b.spot(Some(&sizes), Some(20)).is_err());
    // nothing to raise yet, and an all-in over its limit: the stacks are not in
    for sizes in ["3x", "a50"] {
        let e = b.takes(&parse_sizes(sizes).unwrap()).unwrap_err();
        assert!(
            e.starts_with("One of these sizes is no bet"),
            "{sizes}: {e}"
        );
    }
    assert!(b.takes(&parse_sizes("a5000").unwrap()).is_ok());
}
