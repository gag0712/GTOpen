//! Solving on from one decision (`solver::resize`): the branch is the same
//! game as the whole tree from there on, and solving it again with the sizes
//! it already had gives the full solve's EV and play.
use std::sync::Arc;

use solver::{
    parse_sizes,
    query::{HandEdit, LockMode, PostflopStats},
    resize::{Branch, Resized, Worth},
    tree::{Tree, KIND_ACTION, KIND_CHANCE, SENTINEL},
    PathStep, Solver, Spot, SpotConfig, Storage, StreetSizing,
};

fn act(index: usize) -> PathStep {
    PathStep::Action { index }
}
fn card(c: &str) -> PathStep {
    PathStep::Card { card: c.into() }
}

fn config(tree_extra: &str) -> SpotConfig {
    serde_json::from_str(&format!(
        r#"{{"board":"Ks8s4d2c",
        "range_oop":"QQ-99,AQs,KQs,JTs,T9s,AQo,88:0.5",
        "range_ip":"AA-TT,AKs,KQs,QJs,76s,AKo,A5s:0.4",
        "tree":{{"starting_pot":20.0,"effective_stack":90.0,
            "oop":[{{}},{{"bet":[{{"PotPct":66.0}}],"raise":[{{"PotPct":60.0}}]}},
                {{"bet":[{{"PotPct":50.0}}],"raise":[{{"PrevMult":3.0}}],"donk":[{{"PotPct":25.0}}]}}],
            "ip":[{{}},{{"bet":[{{"PotPct":50.0}},{{"PotPct":120.0}}],"raise":[{{"PotPct":60.0}}]}},
                {{"bet":[{{"PotPct":66.0}}],"raise":["AllIn"]}}]{tree_extra}}}}}"#
    ))
    .unwrap()
}

/// A tournament with one more player left.
const PRIZES: &str = r#","icm":{"payouts":[50,30,20],"others":[60.0]}"#;

fn solved(config: SpotConfig, target: f64) -> Solver {
    let pot = config.tree.starting_pot;
    let mut s = Solver::new(Arc::new(Spot::new(config).unwrap()));
    while s.iteration < 6000 {
        for _ in 0..25 {
            s.iterate();
        }
        if s.exploitability() / pot * 100.0 <= target {
            break;
        }
    }
    s.ensure_symmetric();
    s
}

/// What the decision is worth in the solve it was read from.
fn as_played(s: &Solver, branch: &Branch) -> Worth {
    branch.worth(|p, best| branch.value(s, p, best)).unwrap()
}

fn again(branch: &Arc<Branch>, sizes: Option<&str>, target: f64) -> Resized {
    let sizes = sizes.map(|t| parse_sizes(t).unwrap());
    let spot = branch.spot(sizes.as_deref(), None).unwrap();
    let mut r = branch.solver(spot, Storage::F32);
    while r.solver.iteration < 6000 {
        for _ in 0..25 {
            r.solver.iterate();
        }
        if r.gap() / branch.pot * 100.0 <= target {
            break;
        }
    }
    r.solver.ensure_symmetric();
    r
}

/// Both trees node by node, from `a` in one and `b` in the other.
fn same_below(big: &Tree, a: u32, small: &Tree, b: u32, seen: &mut usize) {
    let (x, y) = (&big.nodes[a as usize], &small.nodes[b as usize]);
    *seen += 1;
    assert_eq!((x.kind, x.player, x.street), (y.kind, y.player, y.street));
    assert_eq!(x.num_children, y.num_children);
    for (p, q) in [
        (x.put[0], y.put[0]),
        (x.put[1], y.put[1]),
        (x.t_win, y.t_win),
        (x.t_lose, y.t_lose),
        (x.t_tie, y.t_tie),
    ] {
        assert!((p - q).abs() < 1e-9, "{x:?}\n{y:?}");
    }
    let n = x.num_children as usize;
    let (i, j) = (x.children_start as usize, y.children_start as usize);
    if x.kind == KIND_ACTION {
        let (i, j) = (x.actions_start as usize, y.actions_start as usize);
        assert_eq!(big.actions[i..i + n], small.actions[j..j + n]);
    }
    for c in 0..n {
        let (u, v) = (big.children[i + c], small.children[j + c]);
        if v == SENTINEL {
            continue; // a card that is on the board by now
        }
        same_below(big, u, small, v, seen);
    }
}

/// The turn spot begun a street earlier, with sizes of the flop's own.
fn from_the_flop(mut config: SpotConfig) -> SpotConfig {
    config.board = "Ks8s4d".into();
    config.range_oop = "QQ,JTs,AQs".into();
    config.range_ip = "AA,KQs,76s".into();
    let flop = |bet: &str, raise: &str| StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        ..Default::default()
    };
    config.tree.oop[0] = flop("33", "50");
    config.tree.ip[0] = flop("75", "2.5x");
    config
}

#[test]
fn the_branch_is_the_same_game_from_every_decision() {
    let extras = [
        "",
        r#","add_allin":true,"rake_pct":0.05,"rake_cap":3.0"#,
        r#","max_raises":1,"allin_threshold":0.5"#,
        r#","carry_aggressor_through_checks":true"#,
        PRIZES,
    ];
    let spots = extras.iter().map(|x| config(x));
    for config in spots.chain(extras.iter().map(|x| from_the_flop(config(x)))) {
        let mut s = Solver::new(Arc::new(Spot::new(config).unwrap()));
        s.iterate();
        s.ensure_symmetric();
        // every decision of the first street, and of two cards on each later one
        let mut todo: Vec<Vec<PathStep>> = vec![vec![]];
        let (mut decisions, mut compared) = (0, 0);
        while let Some(path) = todo.pop() {
            let node = s.walk_path(&path).unwrap().node_idx;
            let tree = &s.spot.tree;
            let n = &tree.nodes[node as usize];
            let step = |st: PathStep| path.iter().cloned().chain([st]).collect::<Vec<_>>();
            if n.kind == KIND_CHANCE {
                let second = path.iter().any(|s| matches!(s, PathStep::Card { .. }));
                let cards = if second { ["9h", "2s"] } else { ["Td", "As"] };
                todo.extend(cards.map(|c| step(card(c))));
            }
            if n.kind != KIND_ACTION {
                continue;
            }
            todo.extend((0..n.num_children as usize).map(|a| step(act(a))));
            let Ok(branch) = s.branch_at(&path) else {
                continue; // no hands that can be held together
            };
            let spot = branch.spot(None, None).unwrap();
            same_below(tree, node, &spot.tree, 0, &mut compared);
            decisions += 1;
        }
        assert!(decisions > 60 && compared > 5000, "{decisions} {compared}");
    }
}

/// The range's average of what each hand is worth, and how often it takes
/// each action.
fn range_of(view: &solver::NodeView, p: usize) -> (f64, Vec<f64>) {
    let (mut ev, mut w, mut all) = (0.0, 0.0, 0.0);
    let mut freqs = vec![0f64; view.actions.len()];
    for h in &view.players[p].hands {
        let m = h.reach as f64 * h.valid as f64;
        if let (Some(e), true) = (h.ev, m > 0.0) {
            ev += e as f64 * m;
            w += m;
        }
        all += h.reach as f64;
        for (f, s) in freqs.iter_mut().zip(h.strategy.iter().flatten()) {
            *f += *s as f64 * h.reach as f64;
        }
    }
    (ev / w, freqs.iter().map(|f| f / all).collect())
}

#[test]
fn the_same_sizes_give_the_full_solves_answer() {
    // the largest differences seen: range EV (of the pot), an action's share
    let mut most = (0f64, 0f64);
    for (extra, name) in [
        ("", "chips"),
        (r#","rake_pct":0.05,"rake_cap":2.0"#, "raked"),
        (PRIZES, "prizes"),
    ] {
        let s = solved(config(extra), 0.01);
        for path in [
            vec![],
            vec![act(0)],
            vec![act(0), act(1)],
            vec![act(0), act(1), act(1), card("Td")],
            vec![act(0), act(1), act(1), card("9h"), act(0)],
        ] {
            assert!(s.rare_step(&path).unwrap().is_none(), "{name} {path:?}");
            let branch = Arc::new(s.branch_at(&path).unwrap());
            let r = again(&branch, None, 0.01);
            let (before, after) = (s.node_view(&path).unwrap(), r.view(&[]).unwrap());
            let (was, now) = (as_played(&s, &branch), r.worth().unwrap());
            let p = branch.player as usize;
            for q in 0..2 {
                let (full, own) = (range_of(&before, q).0, range_of(&after, q).0);
                let near = 0.001 * branch.pot;
                most.0 = most.0.max((full - own).abs() / branch.pot);
                assert!(
                    (full - own).abs() < near,
                    "{name} {path:?} {q}: {full} {own}"
                );
                assert!((was.ev[q] - full).abs() < 1e-3 * branch.pot);
                assert!((now.ev[q] - own).abs() < 1e-3 * branch.pot);
            }
            let (full, own) = (range_of(&before, p).1, range_of(&after, p).1);
            for (a, b) in full.iter().zip(&own) {
                most.1 = most.1.max((a - b).abs());
                assert!((a - b).abs() < 0.02, "{name} {path:?}: {full:?} {own:?}");
            }
            // hand by hand, where the hand gets here
            let mut seen = 0;
            for h in &after.players[p].hands {
                let was = before.players[p].hands.iter().find(|x| x.combo == h.combo);
                let was = was.unwrap();
                assert!((h.reach - was.reach).abs() < 1e-5 && h.weight == was.weight);
                assert!((h.valid - was.valid).abs() < 1e-2);
                if h.reach < 0.05 {
                    continue;
                }
                let gap = (h.ev.unwrap() - was.ev.unwrap()).abs() as f64;
                assert!(
                    gap < 0.03 * branch.pot,
                    "{name} {path:?} {}: {gap}",
                    h.combo
                );
                seen += 1;
            }
            assert!(seen > 5, "{path:?}");
            // the line on top is the whole one
            assert_eq!(after.history.len(), path.len() + 1);
            assert_eq!(after.board, before.board);
            assert_eq!((after.pot, after.put), (before.pot, before.put));
        }
    }
    println!(
        "largest difference: EV {:.5} of the pot, share {:.4}",
        most.0, most.1
    );
}

/// Behind a step the solve hardly ever takes, its own play is rough. The gap
/// measured there says so, a solve of its own gets far closer, and the gap
/// covers what that makes of it.
#[test]
fn a_line_that_is_hardly_played_is_solved_closer() {
    let s = solved(config(""), 0.02);
    let path = [act(0), act(0), card("Td")];
    assert!(s.rare_step(&path).unwrap().is_some());
    let branch = Arc::new(s.branch_at(&path).unwrap());
    let r = again(&branch, None, 0.02);
    let (was, now) = (as_played(&s, &branch), r.worth().unwrap());
    assert!(was.gap > 5.0 * now.gap, "{was:?} {now:?}");
    for p in 0..2 {
        assert!((was.ev[p] - now.ev[p]).abs() <= 2.0 * (was.gap + now.gap));
    }
}

/// A step is looked at by how often it is taken, and one the user locked can
/// be left out: its hands are the user's choice, however few.
#[test]
fn a_rare_step_can_be_the_users_own() {
    let mut s = solved(config(""), 0.5);
    let freqs = vec![0.996, 0.004];
    s.lock_node(&[], LockMode::Range { freqs }, "OOP".into())
        .unwrap();
    let bet = [act(1)];
    let share = s.rare_step(&bet).unwrap().unwrap().share;
    assert!((share - 0.004).abs() < 1e-4, "{share}");
    assert!(s.step_under(&bet, 0.003, true).unwrap().is_none());
    assert!(s.step_under(&bet, 0.01, true).unwrap().is_some());
    assert!(s.step_under(&bet, 0.01, false).unwrap().is_none());
    s.clear_locks();
}

#[test]
fn other_sizes_change_that_decision_only_and_leave_the_solve_alone() {
    let s = solved(config(""), 0.3);
    let path = [act(0)];
    let before = serde_json::to_string(&s.node_view(&path).unwrap()).unwrap();
    let branch = Arc::new(s.branch_at(&path).unwrap());
    let r = again(&branch, Some("33 75 a"), 0.3);
    let v = r.view(&[]).unwrap();
    let labels: Vec<&str> = v.actions.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Check", "Bet 6.60 (33%)", "Bet 15 (75%)", "All-in 90"]
    );
    // OOP's raises over it are Setup's own, and so are the river's bets
    let raise = r.view(&[act(2)]).unwrap();
    assert_eq!(raise.actions.len(), 3);
    assert_eq!(raise.actions[2].label, "Raise 45"); // 15 + 60% of 50
    let river = r.view(&[act(0), card("Td")]).unwrap();
    assert_eq!(river.actions[1].label, "Bet 10 (50%)");
    assert_eq!(river.history.len(), 4);
    // a menu with a size on top cannot do worse, beyond the solves' accuracy
    let one = again(&branch, Some("75"), 0.05).worth().unwrap();
    let two = again(&branch, Some("33 75"), 0.05).worth().unwrap();
    assert!(two.ev[1] >= one.ev[1] - one.gap - two.gap - 1e-3);
    let after = serde_json::to_string(&s.node_view(&path).unwrap()).unwrap();
    assert!(before == after, "the solve is only read");
}

/// Other sizes take along the locks behind an action they still have, and are
/// refused, in words, where a lock would lose its place.
#[test]
fn other_sizes_keep_the_locks_that_have_a_place() {
    let mut s = solved(config(""), 0.5);
    let with = |s: &Solver, path: &[PathStep], sizes: &str| {
        let branch = Arc::new(s.branch_at(path).unwrap());
        let spot = branch.spot(Some(&parse_sizes(sizes).unwrap()), None);
        spot.map(|spot| branch.solver(spot, Storage::F32))
    };
    let refused = |s: &Solver, path: &[PathStep], sizes: &str| {
        let e = with(s, path, sizes).err().unwrap();
        assert!(e.len() <= 180, "the page cuts it: {e}");
        e
    };
    let range = |freqs: &[f32]| LockMode::Range {
        freqs: freqs.to_vec(),
    };
    s.lock_node(&[], range(&[0.5, 0.5]), "OOP".into()).unwrap();
    // at the decision there is no place; before it, it is in the ranges
    assert!(refused(&s, &[], "40").contains("This decision is locked"));
    assert!(with(&s, &[act(0)], "40").unwrap().solver.locks.is_empty());
    s.clear_locks();

    // behind a check it has its place whatever the sizes
    let at = [act(0)];
    let river = [act(0), act(0), card("Td")];
    s.lock_node(&river, range(&[0.2, 0.8]), "river".into())
        .unwrap();
    assert!(with(&s, &[act(1)], "40").unwrap().solver.locks.is_empty());
    let r = with(&s, &at, "40").unwrap();
    let (v, full) = (r.view(&river[1..]).unwrap(), s.node_view(&river).unwrap());
    assert!(v.locked && r.solver.locks.len() == 1);
    for h in &v.players[0].hands {
        let was = full.players[0].hands.iter().find(|x| x.combo == h.combo);
        assert_eq!(h.strategy, was.unwrap().strategy, "{}", h.combo);
    }

    // behind a bet only where that bet is still there
    let facing = [act(0), act(1)];
    s.lock_node(&facing, range(&[0.1, 0.9, 0.0]), "facing".into())
        .unwrap();
    assert!(refused(&s, &at, "40").contains("after \"Bet 10 (50%)\""));
    assert!(refused(&s, &at, "120").contains("after \"Bet 10 (50%)\""));
    let r = with(&s, &at, "40 50").unwrap();
    assert_eq!(r.solver.locks.len(), 2);
    assert!(r.view(&[act(2)]).unwrap().locked && !r.view(&[act(1)]).unwrap().locked);

    // the solve's sizes typed in are the solve's own game, locks and all
    let typed = with(&s, &at, "50 120").unwrap().solver;
    let branch = Arc::new(s.branch_at(&at).unwrap());
    let own = branch.solver(branch.spot(None, None).unwrap(), Storage::F32);
    assert_eq!(typed.spot.tree.actions, own.solver.spot.tree.actions);
    assert!(typed.locks == own.solver.locks && typed.locks.len() == 2);
}

/// With its own sizes the solve's locks hold in the branch too: on the same
/// decisions, for the same hands, and on both cards of a pair the solver
/// takes for one (hearts and clubs can be swapped on this board).
#[test]
fn the_solves_own_locks_come_along() {
    let board = "Ks8s4s2d".into();
    let config = SpotConfig {
        board,
        ..config("")
    };
    let pot = config.tree.starting_pot;
    let mut s = Solver::new(Arc::new(Spot::new(config).unwrap()));
    let river = |c: &str| [act(0), act(0), card(c)];
    let edits = [("AhQh", [1.0, 0.0]), ("AcQc", [0.0, 1.0])].map(|(combo, freqs)| HandEdit {
        combo: combo.into(),
        freqs: freqs.to_vec(),
    });
    let edits = edits.to_vec();
    s.lock_node(&river("Th"), LockMode::Hands { edits }, "river".into())
        .unwrap();
    let facing = [act(0), act(2)];
    let freqs = vec![0.7, 0.2, 0.1];
    s.lock_node(&facing, LockMode::Range { freqs }, "facing".into())
        .unwrap();
    while s.exploitability() / pot * 100.0 > 0.02 {
        for _ in 0..25 {
            s.iterate();
        }
    }
    s.ensure_symmetric();

    // (the decision, a locked one from there)
    let after = |path: &[PathStep], at: usize| path[at..].to_vec();
    for (path, locked) in [
        (vec![], river("Th").to_vec()),
        (vec![], river("Tc").to_vec()),
        (vec![], facing.to_vec()),
        (vec![act(0)], after(&river("Th"), 1)),
        (vec![act(0)], after(&river("Tc"), 1)),
        (river("Th").to_vec(), vec![]),
        (river("Tc").to_vec(), vec![]),
    ] {
        let branch = Arc::new(s.branch_at(&path).unwrap());
        assert!(branch.lock_bytes() > 0);
        let r = again(&branch, None, 0.02);
        let whole: Vec<PathStep> = path.iter().chain(&locked).cloned().collect();
        let (full, own) = (s.node_view(&whole).unwrap(), r.view(&locked).unwrap());
        assert!(full.locked && own.locked, "{whole:?}");
        let p = full.player.unwrap() as usize;
        let on = match whole.last() {
            Some(PathStep::Card { card }) => card.as_str(),
            _ => "",
        };
        let mut seen = 0;
        for h in &own.players[p].hands {
            let was = full.players[p].hands.iter().find(|x| x.combo == h.combo);
            let (is, was) = (h.strategy.as_ref(), was.unwrap().strategy.as_ref());
            for (a, b) in is.unwrap().iter().zip(was.unwrap()) {
                assert!(
                    (a - b).abs() < 1e-5,
                    "{whole:?} {}: {is:?} {was:?}",
                    h.combo
                );
            }
            // the hand named at the ten of hearts is its twin at the ten of clubs
            let bets = match (h.combo.as_str(), on) {
                ("AhQh", "Th") | ("AcQc", "Tc") => 0.0,
                ("AhQh", "Tc") | ("AcQc", "Th") => 1.0,
                _ => continue,
            };
            assert_eq!(is.unwrap()[1], bets, "{whole:?} {}", h.combo);
            seen += 1;
        }
        assert_eq!(seen, if on.is_empty() { 0 } else { 2 });
        // and the rest is the same game: it comes to the same, as closely as
        // the solve plays it (the river after two checks is rarely seen)
        let (was, now) = (as_played(&s, &branch), r.worth().unwrap());
        for q in 0..2 {
            let off = (was.ev[q] - now.ev[q]).abs();
            assert!(
                off <= 2.0 * (was.gap + now.gap),
                "{path:?}: {was:?} {now:?}"
            );
        }
        if path.len() < 2 {
            assert!(was.gap < 0.001 * branch.pot, "{path:?}: {was:?}");
        }
    }
    // how far the solve's own play is off does not depend on the twin
    let [h, c] = ["Th", "Tc"].map(|c| as_played(&s, &s.branch_at(&river(c)).unwrap()).gap);
    assert!((h - c).abs() < 1e-6 * pot, "{h} on Th, {c} on Tc");
    // no lock on this line
    assert_eq!(s.branch_at(&[act(1)]).unwrap().lock_bytes(), 0);
}

/// Against a player model everything the model does is locked, on the cards
/// that are solved. On their twins the solve is as good.
#[test]
fn a_modelled_player_is_met_on_every_twin_card() {
    let board = "Ks8s4s2d".into();
    let mut s = Solver::new(Arc::new(
        Spot::new(SpotConfig {
            board,
            ..config("")
        })
        .unwrap(),
    ));
    let stats: PostflopStats = serde_json::from_str(
        r#"{"cbet":[80,60,40],"fold_to_bet":[65,60,55],"raise_bet":8,"donk":10}"#,
    )
    .unwrap();
    // (the model bends what was solved)
    (0..60).for_each(|_| s.iterate());
    s.lock_profile(1, &stats, Some(1)).unwrap();
    s.restart_after_locks(s.iteration);
    (0..150).for_each(|_| s.iterate());
    s.ensure_symmetric();
    let gap = |c: &str| {
        let branch = s.branch_at(&[act(1), act(1), card(c)]).unwrap();
        as_played(&s, &branch).gap / branch.pot
    };
    let [h, c] = ["Th", "Tc"].map(gap);
    assert!((h - c).abs() < 1e-6 && h < 0.005, "{h} on Th, {c} on Tc");
}

/// On a flop of one suit the other three can be swapped, so a lock two cards
/// on stands for six pairs of cards. The branch has it on all of them, for the
/// right hands, wherever it starts.
#[test]
fn a_lock_two_cards_on_is_on_every_card_it_stands_for() {
    let mut config = from_the_flop(config(""));
    config.board = "Ks8s4s".into();
    let mut s = Solver::new(Arc::new(Spot::new(config).unwrap()));
    s.iterate();
    let river = |turn: &str, last: &str| {
        let [t, r] = [turn, last].map(card);
        vec![act(0), act(0), t, act(0), act(0), r]
    };
    // the ace-queen of the turn's suit always checks, that of the river's bets
    let edits = [("AhQh", [1.0, 0.0]), ("AcQc", [0.0, 1.0])].map(|(combo, freqs)| HandEdit {
        combo: combo.into(),
        freqs: freqs.to_vec(),
    });
    let edits = edits.to_vec();
    s.lock_node(
        &river("Th", "9c"),
        LockMode::Hands { edits },
        "river".into(),
    )
    .unwrap();
    s.iterate();
    s.ensure_symmetric();
    for turn in ["Th", "Tc", "Td"] {
        for start in [vec![], vec![act(0)], vec![act(0), act(0), card(turn)]] {
            let branch = Arc::new(s.branch_at(&start).unwrap());
            let mut r = branch.solver(branch.spot(None, None).unwrap(), Storage::F32);
            r.solver.iterate();
            r.solver.ensure_symmetric();
            for last in ["9h", "9c", "9d"] {
                let path = river(turn, last);
                let full = s.node_view(&path).unwrap();
                let own = r.view(&path[start.len()..]).unwrap();
                let suits = [&turn[1..], &last[1..]];
                assert_eq!(own.locked, suits[0] != suits[1], "{path:?}");
                assert_eq!(own.locked, full.locked, "{path:?}");
                if !own.locked {
                    continue;
                }
                for h in &own.players[0].hands {
                    let was = full.players[0].hands.iter().find(|x| x.combo == h.combo);
                    assert_eq!(h.strategy, was.unwrap().strategy, "{path:?} {}", h.combo);
                }
                for (suit, bets) in suits.iter().zip([0.0, 1.0]) {
                    let combo = format!("A{suit}Q{suit}");
                    let h = own.players[0].hands.iter().find(|x| x.combo == combo);
                    assert_eq!(h.unwrap().strategy.as_ref().unwrap()[1], bets, "{path:?}");
                }
            }
        }
    }
}

/// Ranges that get to the turn untouched can be alike in two suits which the
/// solve tells apart: after 9c5s2s the 9d makes clubs and diamonds the same.
/// A lock on one of two such rivers is still none on the other.
#[test]
fn a_lock_stays_on_its_own_card() {
    let mut config = from_the_flop(config(""));
    config.board = "9c5s2s".into();
    config.tree.oop[0] = StreetSizing::default();
    config.tree.ip[0] = StreetSizing::default();
    let mut s = Solver::new(Arc::new(Spot::new(config).unwrap()));
    s.iterate();
    let turn = [act(0), act(0), card("9d")];
    let alike = s.branch_at(&turn).unwrap().spot(None, None).unwrap();
    assert_eq!(alike.suit_perms.len(), 2, "what this is about");
    for on in ["3c", "3d"] {
        let river = |last: &str| [&turn[..], &[act(0), act(0), card(last)]].concat();
        let freqs = vec![0.1, 0.9];
        s.clear_locks();
        s.lock_node(&river(on), LockMode::Range { freqs }, "river".into())
            .unwrap();
        s.iterate();
        s.ensure_symmetric();
        let branch = Arc::new(s.branch_at(&turn).unwrap());
        let mut r = branch.solver(branch.spot(None, None).unwrap(), Storage::F32);
        r.solver.iterate();
        r.solver.ensure_symmetric();
        for last in ["3c", "3d"] {
            let v = r.view(&river(last)[3..]).unwrap();
            assert_eq!(v.locked, last == on, "{last}, locked on {on}");
            let mut hands = v.players[0].hands.iter().filter(|h| h.valid > 0.0);
            let held = hands.all(|h| (h.strategy.as_ref().unwrap()[1] - 0.9).abs() < 1e-5);
            assert_eq!(held, last == on, "{last}, locked on {on}");
        }
    }
}

#[test]
fn what_cannot_be_done_is_said() {
    let s = solved(config(r#","max_raises":1"#), 1.0);
    // a card is next
    let e = s.branch_at(&[act(0), act(0)]).err().unwrap();
    assert!(e.contains("Nobody acts"), "{e}");
    // the one raise is made: no other raise size to try
    let b = s.branch_at(&[act(0), act(1), act(2)]).unwrap();
    let e = b
        .spot(Some(&parse_sizes("50").unwrap()), None)
        .err()
        .unwrap();
    assert!(e.contains("no bet or raise"), "{e}");
    let b = s.branch_at(&[]).unwrap();
    assert!(b.spot(Some(&parse_sizes("50").unwrap()), Some(20)).is_err());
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
