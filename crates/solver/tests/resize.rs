//! Other bet sizes at one decision (`solver::resize`): the branch is the same
//! game as the whole tree from there on, and solving it again with the sizes
//! it already had gives the full solve's EV and play.
use std::sync::Arc;

use solver::{
    parse_sizes,
    query::LockMode,
    resize::{Branch, Resized},
    tree::{Tree, KIND_ACTION, KIND_CHANCE, SENTINEL},
    PathStep, Solver, Spot, SpotConfig, Storage,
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

#[test]
fn the_branch_is_the_same_game_from_every_decision() {
    for extra in [
        "",
        r#","add_allin":true,"rake_pct":0.05,"rake_cap":3.0"#,
        r#","max_raises":1,"allin_threshold":0.5"#,
        r#","carry_aggressor_through_checks":true"#,
        PRIZES,
    ] {
        let mut s = Solver::new(Arc::new(Spot::new(config(extra)).unwrap()));
        s.iterate();
        s.ensure_symmetric();
        // every decision of the turn, and of two rivers
        let mut todo: Vec<Vec<PathStep>> = vec![vec![]];
        let (mut decisions, mut compared) = (0, 0);
        while let Some(path) = todo.pop() {
            let node = s.walk_path(&path).unwrap().node_idx;
            let tree = &s.spot.tree;
            let n = &tree.nodes[node as usize];
            let step = |st: PathStep| path.iter().cloned().chain([st]).collect::<Vec<_>>();
            if n.kind == KIND_CHANCE {
                todo.push(step(card("Td")));
                todo.push(step(card("As")));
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
            let worth = r.worth().unwrap();
            let p = branch.player as usize;
            for q in 0..2 {
                let (full, own) = (range_of(&before, q).0, range_of(&after, q).0);
                let near = 0.001 * branch.pot;
                most.0 = most.0.max((full - own).abs() / branch.pot);
                assert!(
                    (full - own).abs() < near,
                    "{name} {path:?} {q}: {full} {own}"
                );
                assert!((branch.before.ev[q] - full).abs() < 1e-3 * branch.pot);
                assert!((worth.ev[q] - own).abs() < 1e-3 * branch.pot);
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
/// measured there says so, and covers what a new solve makes of it. (The app
/// refuses such a line.)
#[test]
fn the_gap_covers_a_line_that_is_hardly_played() {
    let s = solved(config(""), 0.02);
    let path = [act(0), act(0), card("Td")];
    assert!(s.rare_step(&path).unwrap().is_some());
    let branch = Arc::new(s.branch_at(&path).unwrap());
    let r = again(&branch, None, 0.02);
    let (was, now) = (branch.before, r.worth().unwrap());
    assert!(was.gap > 5.0 * now.gap, "{was:?} {now:?}");
    for p in 0..2 {
        assert!((was.ev[p] - now.ev[p]).abs() <= 2.0 * (was.gap + now.gap));
    }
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

#[test]
fn a_lock_from_here_on_is_refused_and_one_before_is_carried() {
    let mut s = solved(config(""), 0.5);
    let freqs = vec![0.5, 0.5];
    s.lock_node(&[], LockMode::Range { freqs }, "OOP".into())
        .unwrap();
    for _ in 0..100 {
        s.iterate();
    }
    s.ensure_symmetric();
    // before the decision: it is in the ranges that get there
    assert!(s.branch_at(&[act(0)]).is_ok());
    let e = s.branch_at(&[]).err().unwrap();
    assert!(e.contains("locked"), "{e}");
    s.clear_locks();
    // after it
    let path = [act(0), act(0), card("Td")];
    s.lock_node(&path, LockMode::Freeze, "river".into())
        .unwrap();
    assert!(s.branch_at(&[act(0)]).err().unwrap().contains("locked"));
    assert!(s.branch_at(&[act(1)]).is_ok(), "not on that line");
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
}
