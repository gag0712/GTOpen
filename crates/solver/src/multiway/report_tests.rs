//! A flop report's line summaries (`MwSolver::report_lines`) against what
//! Browse shows at the same points.

use std::sync::Arc;

use super::{
    query::{node_view, MwNodeView},
    MwSolver, MwSpot, MwSpotConfig, MwTreeConfig, NP,
};
use crate::{
    query::{LockMode, PathStep},
    report::LineSummary,
    store::Storage,
    tree::parse_sizes,
};

fn act(index: usize) -> PathStep {
    PathStep::Action { index }
}

fn solved(isomorphism: bool, lock: Option<&[PathStep]>) -> MwSolver {
    solved_for(None, isomorphism, lock)
}

fn solved_for(prizes: Option<&str>, isomorphism: bool, lock: Option<&[PathStep]>) -> MwSolver {
    let bets = parse_sizes("75").unwrap();
    let mut tree = MwTreeConfig::uniform(30.0, 60.0, &bets, &[]);
    tree.icm = prizes.map(|p| serde_json::from_str(p).unwrap());
    let spot = MwSpot::new(MwSpotConfig {
        board: "AhKhQh".into(),
        ranges: ["JJ,AKs", "JJ,AKs,TT", "AA,JJ"].map(String::from),
        tree,
        seats: None,
    });
    let mut s = MwSolver::new(Arc::new(spot.unwrap()), Storage::F32);
    s.use_isomorphism = isomorphism;
    if let Some(path) = lock {
        let freqs = vec![0.0, 1.0];
        s.lock_node(path, LockMode::Range { freqs }, "lock".into())
            .unwrap();
    }
    (0..12).for_each(|_| s.iterate());
    s.ensure_symmetric();
    s
}

/// The views a line pools: its actions on every card.
fn views(s: &MwSolver, key: &str) -> Vec<MwNodeView> {
    let mut paths = vec![Vec::new()];
    for step in key.split(',').filter(|x| !x.is_empty()) {
        paths = match step.strip_prefix('a') {
            Some(k) => paths
                .into_iter()
                .map(|p| [p, vec![act(k.parse().unwrap())]].concat())
                .collect(),
            None => paths
                .into_iter()
                .flat_map(|p| {
                    let cards = node_view(s, &p).unwrap().available_cards.unwrap();
                    cards
                        .into_iter()
                        .map(move |card| [p.clone(), vec![PathStep::Card { card }]].concat())
                })
                .collect(),
        };
    }
    paths.iter().map(|p| node_view(s, p).unwrap()).collect()
}

/// A line's numbers are its views' hands, each counted by how often it is
/// there.
fn check(s: &MwSolver, key: &str, line: &LineSummary) {
    let views = views(s, key);
    let who = views[0].player.unwrap() as usize;
    assert_eq!(line.actor, Some(who as u8));
    assert!((line.pot - views[0].pot).abs() < 1e-6);
    let mean = |p: usize, of: &dyn Fn(&crate::query::HandView) -> Option<f32>| {
        let hands = views.iter().flat_map(|v| &v.players[p].hands);
        let (mut sum, mut mass) = (0.0, 0.0);
        for h in hands {
            if let Some(x) = of(h) {
                let w = h.reach as f64 * h.valid as f64;
                sum += w * x as f64;
                mass += w;
            }
        }
        (sum / mass, mass)
    };
    for (a, &f) in line.freqs.iter().enumerate() {
        let (want, _) = mean(who, &|h| h.strategy.as_ref().map(|x| x[a]));
        assert!((f as f64 - want).abs() < 1e-3, "{key} {f} {want}");
    }
    let mut evs = 0.0;
    for p in 0..NP {
        let there = &line.players[p];
        assert_eq!(there.out, !views[0].live[p], "{key}");
        if there.out {
            assert!(there.eq.is_none() && there.w == 0.0);
            continue;
        }
        let (ev, mass) = mean(p, &|h| h.ev);
        assert!((there.ev as f64 - ev).abs() < 5e-3, "{key} {there:?} {ev}");
        assert!((there.w as f64 - mass).abs() < 1e-3 * mass.max(1.0));
        evs += there.ev as f64;
        if let Some(eq) = there.eq {
            assert!((eq as f64 - mean(p, &|h| h.eq).0).abs() < 1e-3, "{key}");
            // how much of its share of the pot it gets, or of what that is worth
            let worth = views[0].worth.map_or(line.pot, |w| w[p]);
            let eqr = there.ev as f64 / (worth * eq as f64);
            assert!((there.eqr.unwrap() as f64 - eqr).abs() < 5e-3, "{key}");
        }
        if let Some(cats) = &there.cats {
            let made: f32 = cats.made.iter().map(|c| c.w).sum();
            assert!((made - there.w).abs() < 1e-2 * there.w.max(1.0));
        }
    }
    // no rake: the EVs share the pot (prizes change with who loses it, too)
    let prizes = s.spot.icm.is_some();
    assert!(prizes || (evs - line.pot).abs() < 0.05, "{key} {evs}");
}

/// Everybody checks the flop; a bet and one fold; and a river.
const LINES: [&str; 7] = [
    "",
    "a0",
    "a1",
    "a1,a0",
    "a0,a0,a0,c",
    "a1,a0,a1,c",
    "a1,a0,a1,c,a0,a0,c",
];

#[test]
fn a_line_is_what_browse_shows_there() {
    for isomorphism in [true, false] {
        let s = solved(isomorphism, None);
        let lines = s.report_lines();
        // (the river pools 2352 pairs of cards: once will do)
        for key in &LINES[..if isomorphism { 7 } else { 6 }] {
            check(&s, key, &lines[*key]);
        }
        // the flop and the turn's first decisions have equities and classes
        for key in &LINES[..6] {
            let seat = lines[*key].players.iter().find(|p| !p.out).unwrap();
            assert!(seat.eq.is_some() && seat.cats.is_some(), "{key}");
        }
        // every action leads to a line of its own, whoever folded
        for (key, line) in &lines {
            for a in 0..line.actions.len() {
                let next = match key.as_str() {
                    "" => format!("a{a}"),
                    key => format!("{key},a{a}"),
                };
                let deep = line.street == 2 && key.rsplit(",").next() != Some("c");
                assert!(deep || lines.contains_key(&next), "{next}");
            }
        }
        assert_eq!(lines["a1,a0,a0"].kind, "terminal_fold");
        // the turn split by its card, a number per player
        let turn = &lines["a0,a0,a0,c"];
        assert_eq!(turn.turns.len(), 6);
        assert!(turn.turns.iter().any(|t| t.cards > 0 && t.w.len() == NP));
    }
}

/// With prizes too, where a player who can fold is counted from that.
#[test]
fn with_prizes_a_line_is_what_browse_shows_there() {
    let prizes = r#"{"payouts":[50,30],"others":[45.0]}"#;
    let s = solved_for(Some(prizes), true, None);
    let lines = s.report_lines();
    for key in &LINES[..6] {
        check(&s, key, &lines[*key]);
    }
    assert!(node_view(&s, &[act(1)]).unwrap().worth.is_some());
}

#[test]
fn a_line_that_is_never_played_can_still_be_read() {
    // the first player always bets: the rest of a check is empty
    let s = solved(true, Some(&[]));
    let lines = s.report_lines();
    assert_eq!(lines[""].freqs, [0.0, 1.0]);
    check(&s, "", &lines[""]);
    check(&s, "a1", &lines["a1"]);
    let never = &lines["a0,a0,a0,c"];
    assert_eq!(never.actions.len(), 2);
    assert!(never.players.iter().all(|p| p.w == 0.0 && p.ev == 0.0));
}
