//! The play without locks beside a solve that has some
//! (`solver::without_locks`): it must stay what Browse showed before the
//! first lock, for two, three and four players, and through a save.

use std::sync::Arc;

use serde_json::{json, Value};
use solver::{
    multiway::{self, MwSolver, MwSpot, MwSpotConfig},
    multiway4::{Mw4Solver, Mw4Spot, Mw4SpotConfig, Mw4TreeConfig},
    parse_sizes,
    tree::{StreetSizing, TreeConfig},
    without_locks::KeepsPlay,
    LockMode, PathStep, Solver, Spot, SpotConfig, Storage,
};

fn a(index: usize) -> PathStep {
    PathStep::Action { index }
}

fn card(card: &str) -> PathStep {
    PathStep::Card { card: card.into() }
}

fn range(freqs: &[f32]) -> LockMode {
    LockMode::Range {
        freqs: freqs.to_vec(),
    }
}

/// The most that the hands of two views differ in what `of` says of them.
fn apart(a: &Value, b: &Value, of: &str) -> f64 {
    let all = |view: &Value| -> Vec<f64> {
        let players = view["players"].as_array().unwrap().iter();
        let hands = players.flat_map(|p| p["hands"].as_array().unwrap());
        let said = hands.flat_map(|h| match &h[of] {
            Value::Array(shares) => shares.clone(),
            one => vec![one.clone()],
        });
        said.map(|x| x.as_f64().unwrap_or(-1.0)).collect()
    };
    let (a, b) = (all(a), all(b));
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(&b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max)
}

/// The same play: shares and EVs (chips) as close as 16 bits keep them, or as
/// a small save does.
fn same_play(kept: &[Value], before: &[Value], saved: bool) {
    let (share, chips) = if saved { (0.02, 1.0) } else { (1e-4, 0.05) };
    for (i, (kept, before)) in kept.iter().zip(before).enumerate() {
        assert_eq!(
            (&kept["locked"], &kept["actions"]),
            (&before["locked"], &before["actions"])
        );
        for (of, most) in [("strategy", share), ("reach", share), ("ev", chips)] {
            let apart = apart(kept, before, of);
            assert!(apart < most, "view {i}: {of} is {apart} apart");
        }
    }
}

fn two_players(storage: Storage) -> Solver {
    let sizes = || {
        [50, 50, 75].map(|pct| StreetSizing {
            bet: parse_sizes(&pct.to_string()).unwrap(),
            raise: vec![],
            donk: vec![],
        })
    };
    let config = SpotConfig {
        // three suits are alike: of three such river cards one is solved
        board: "KsQs7s2s".to_string(),
        range_oop: "TT,99,88,AKs,AQs,JTs,T9s,KQo".to_string(),
        range_ip: "JJ,TT,AKs,KQs,QJs,98s,AQo".to_string(),
        tree: TreeConfig {
            starting_pot: 60.0,
            effective_stack: 100.0,
            oop: sizes(),
            ip: sizes(),
            ..Default::default()
        },
    };
    Solver::with_storage(Arc::new(Spot::new(config).unwrap()), storage)
}

fn rounds(s: &mut Solver, n: u32) {
    (0..n).for_each(|_| s.iterate());
    s.ensure_symmetric();
}

/// Some decisions of the two-player game, and one below a lock of its own.
fn lines() -> Vec<Vec<PathStep>> {
    let river = |c| vec![a(0), a(0), card(c)];
    let below = |c| [river(c), vec![a(1)]].concat();
    vec![
        vec![],
        vec![a(0)],
        vec![a(1)],
        river("3h"),
        river("3c"),
        below("3h"),
        below("3c"),
    ]
}

fn views(s: &mut Solver) -> Vec<Value> {
    s.ensure_symmetric();
    let views = lines().into_iter().map(|line| s.node_view(&line).unwrap());
    views.map(|v| serde_json::to_value(v).unwrap()).collect()
}

/// The play in `s` without its locks is `before`, and its own is left alone.
fn holds(s: &mut Solver, before: &[Value], saved: bool) {
    let own = views(s);
    let kept = s.without_locks(views).expect("the play is kept");
    same_play(&kept, before, saved);
    assert_eq!(views(s), own);
}

#[test]
fn the_play_without_locks_stays_what_it_was() {
    for storage in [Storage::F32, Storage::Compressed] {
        let mut s = two_players(storage);
        assert!(s.keep_play(None, |_| true) && s.kept().is_none());
        rounds(&mut s, 60);
        let before = views(&mut s);

        // on one of the river cards that are alike, read before the next solve
        // starts: the others hold the lock too from then on
        s.lock_node(
            &[a(0), a(0), card("3h")],
            range(&[0.2, 0.8]),
            "river".into(),
        )
        .unwrap();
        views(&mut s);
        assert!(!s.keep_play(None, |_| false) && s.kept().is_none());
        let mut bytes = 0;
        assert!(s.keep_play(Some(0.3), |n| {
            bytes = n;
            true
        }));
        assert!(bytes > 0 && bytes <= s.arena_bytes() * 51 / 100);
        s.restart_after_locks(s.iteration);
        rounds(&mut s, 30);
        holds(&mut s, &before, false);

        // a second lock changes nothing in it
        s.lock_node(&[a(0)], range(&[0.9, 0.1]), "turn".into())
            .unwrap();
        assert!(s.keep_play(Some(0.1), |_| panic!("it is there")));
        s.restart_after_locks(s.iteration);
        rounds(&mut s, 30);
        holds(&mut s, &before, false);
        assert_eq!(s.kept().unwrap().pct, Some(0.3));

        // a solve without locks needs no other play beside it
        s.clear_all_locks();
        holds(&mut s, &before, false);
        assert!(s.keep_play(None, |_| true) && s.kept().is_none());
    }
}

#[test]
fn a_read_that_panics_leaves_the_solve_as_it_was() {
    let mut s = two_players(Storage::F32);
    rounds(&mut s, 10);
    s.lock_node(&[], range(&[0.5, 0.5]), "root".into()).unwrap();
    s.keep_play(None, |_| true);
    rounds(&mut s, 5);
    let own = views(&mut s);
    let read = std::panic::AssertUnwindSafe(|| s.without_locks(|_| panic!("as meant")));
    assert!(std::panic::catch_unwind(read).is_err());
    assert_eq!(views(&mut s), own);
    assert!(s.kept().is_some());
}

/// Save `s` and open it again.
fn through_file(s: &Solver, tag: &str, room: bool) -> Solver {
    let name = format!("gto_without_locks_{}_{tag}.gto", std::process::id());
    let path = std::env::temp_dir().join(name);
    s.save_small(path.to_str().unwrap(), None).unwrap();
    let back = Solver::load_with_room(path.to_str().unwrap(), Storage::F32, |_| room).unwrap();
    std::fs::remove_file(path).unwrap();
    back
}

/// A copy of `s` as it was solved, written by itself in the form of a small
/// save and read back from memory.
fn kept_solve(s: &mut Solver) -> Option<Solver> {
    let aside = s.kept_slot().take();
    let mut bytes = Vec::new();
    let wrote = s.as_solved(|s| s.write_small(&mut bytes, None));
    *s.kept_slot() = aside;
    wrote?.unwrap();
    Some(Solver::read_from(&bytes[..], Storage::Compressed, |_| panic!("no other play")).unwrap())
}

/// KEEP TO COMPARE puts a solve aside with the locks its averages answer, also
/// when others were set before somebody thought of keeping it.
#[test]
fn a_solve_is_kept_with_the_locks_it_was_solved_with() {
    let river = [a(0), a(0), card("3h")];
    let mut s = two_players(Storage::F32);
    rounds(&mut s, 60);
    let before = views(&mut s);
    let same = |s: &mut Solver, was: &[Value]| {
        let (own, moved) = (views(s), s.locks_moved());
        let mut kept = kept_solve(s).expect("nobody knows its locks");
        same_play(&views(&mut kept), was, true);
        assert!(kept.kept().is_none() && !kept.locks_moved());
        // ... and the open one has its locks still
        assert_eq!((views(s), s.locks_moved()), (own, moved));
    };
    same(&mut s, &before);
    s.lock_node(&river, range(&[0.2, 0.8]), "river".into())
        .unwrap();
    same(&mut s, &before);
    s.keep_play(None, |_| true);
    rounds(&mut s, 30);
    let with = views(&mut s);
    same(&mut s, &with);

    // one more lock, another play of the first and none at all, one by one
    s.lock_node(&[a(0)], range(&[0.9, 0.1]), "turn".into())
        .unwrap();
    same(&mut s, &with);
    s.lock_node(&river, range(&[0.6, 0.4]), "river".into())
        .unwrap();
    same(&mut s, &with);
    s.clear_all_locks();
    same(&mut s, &with);
    // solved without any: there is nothing else to show
    rounds(&mut s, 30);
    let without = views(&mut s);
    same(&mut s, &without);

    // the same in a save from between a lock and the next solve ...
    s.lock_node(&river, range(&[0.2, 0.8]), "river".into())
        .unwrap();
    let mut early = through_file(&s, "kept-early", true);
    assert!(early.locks_moved());
    same(&mut early, &without);
    // ... but not when it had others before: the file does not name them
    rounds(&mut s, 30);
    s.clear_all_locks();
    let mut late = through_file(&s, "kept-late", true);
    assert!(kept_solve(&mut late).is_none());
    rounds(&mut late, 1);
    assert!(kept_solve(&mut late).is_some());
}

/// The same with a player model and the level it is trusted at.
#[test]
fn a_solve_is_kept_with_its_player_model() {
    let mut s = two_players(Storage::F32);
    rounds(&mut s, 60);
    let stats = serde_json::from_value(json!({
        "cbet": [80, 80, 80], "fold_to_bet": [70, 70, 70], "raise_bet": 5, "donk": 5,
    }));
    s.lock_profile(1, &stats.unwrap(), None).unwrap();
    s.set_trust(Some(0.6)).unwrap();
    rounds(&mut s, 30);
    let with = views(&mut s);
    s.clear_profile_locks();
    s.set_trust(Some(0.2)).unwrap();
    let mut kept = kept_solve(&mut s).unwrap();
    assert_eq!((kept.read_villain(), kept.trust()), (Some(1), Some(0.6)));
    same_play(&views(&mut kept), &with, true);
    assert!(s.locks.is_empty() && s.trust() == Some(0.2) && s.locks_moved());
}

#[test]
fn a_save_holds_both_plays() {
    let mut s = two_players(Storage::F32);
    rounds(&mut s, 60);
    let before = views(&mut s);
    s.lock_node(
        &[a(0), a(0), card("3h")],
        range(&[0.2, 0.8]),
        "river".into(),
    )
    .unwrap();

    // saved between the lock and the next solve: that one still keeps it
    let mut early = through_file(&s, "early", true);
    assert!(early.keep_play(None, |_| true));
    rounds(&mut early, 5);
    holds(&mut early, &before, true);

    s.keep_play(Some(0.3), |_| true);
    rounds(&mut s, 30);
    let mut late = through_file(&s, "late", true);
    holds(&mut late, &before, true);
    assert_eq!(late.kept().unwrap().pct, Some(0.3));
    // what it says now is no longer a play without locks
    assert!(!late.answers_without_locks());
    assert!(through_file(&s, "full", false).kept().is_none());
}

#[test]
fn three_players() {
    let street = serde_json::json!({"bet": [{"PotPct": 75.0}], "raise": [], "donk": []});
    let config: MwSpotConfig = serde_json::from_value(serde_json::json!({
        "board": "Ks9s4d7h",
        "ranges": ["TT,99,AKs,87s", "JJ,KQs,T9s,AKo", "QQ,KJs,98s,AQs"],
        "tree": {
            "starting_pot": 30.0,
            "stacks": [60.0, 60.0, 60.0],
            "sizing": vec![vec![street; 3]; 3],
        },
    }))
    .unwrap();
    let mut s = MwSolver::new(Arc::new(MwSpot::new(config).unwrap()), Storage::F32);
    let lines = [
        vec![],
        vec![a(0)],
        vec![a(0), a(1)],
        vec![a(0), a(0), a(0), card("2c")],
    ];
    let views = |s: &mut MwSolver| -> Vec<Value> {
        s.ensure_symmetric();
        let view = |line: &Vec<PathStep>| multiway::query::node_view(s, line).unwrap();
        let views = lines.iter().map(view);
        views.map(|v| serde_json::to_value(v).unwrap()).collect()
    };
    (0..40).for_each(|_| s.iterate());
    let before = views(&mut s);
    s.lock_node(&[a(0)], range(&[0.1, 0.9]), "one".into())
        .unwrap();
    assert!(s.keep_play(Some(0.5), |_| true));
    s.restart_after_locks(s.iteration);
    (0..20).for_each(|_| s.iterate());
    let own = views(&mut s);
    assert!(apart(&own[0], &before[0], "strategy") > 0.05);

    let mut file = Vec::new();
    multiway::save::save_small(&s, None, &mut file).unwrap();
    multiway::save::check(std::io::Cursor::new(&file), None).unwrap();
    let (mut loaded, _) = multiway::save::load(&file[..], Storage::F32).unwrap();
    assert!(!loaded.answers_without_locks());
    for (s, saved) in [(&mut s, false), (&mut loaded, true)] {
        let kept = s.without_locks(views).expect("the play is kept");
        same_play(&kept, &before, saved);
    }
    assert_eq!(views(&mut s), own);

    // put aside by itself: with the locks it was solved with (`as_solved`)
    let kept = |s: &mut MwSolver| -> Option<Vec<Value>> {
        s.kept_slot().take();
        let mut bytes = Vec::new();
        s.as_solved(|s| multiway::save::save_small(s, None, &mut bytes))?
            .unwrap();
        let (mut kept, _) = multiway::save::load(&bytes[..], Storage::Compressed).unwrap();
        assert!(kept.kept().is_none() && !kept.locks_moved());
        Some(views(&mut kept))
    };
    same_play(&kept(&mut s).unwrap(), &own, true);
    s.lock_node(&[], range(&[0.1, 0.9]), "two".into()).unwrap();
    s.lock_node(&[a(0)], range(&[0.5, 0.5]), "one".into())
        .unwrap();
    same_play(&kept(&mut s).unwrap(), &own, true);
    let now = views(&mut s);
    assert!(s.locks_moved() && s.locks.len() == 2 && now[0]["locked"] == true);
    s.clear_all_locks();
    same_play(&kept(&mut s).unwrap(), &own, true);
    // ... which a save does not say
    let mut file = Vec::new();
    multiway::save::save_small(&s, None, &mut file).unwrap();
    let (mut loaded, _) = multiway::save::load(&file[..], Storage::F32).unwrap();
    assert!(kept(&mut loaded).is_none());
}

#[test]
fn four_players() {
    let sizes = parse_sizes("50").unwrap();
    let mut config = Mw4SpotConfig::new(
        "KsQs2d7h",
        ["AA,AKs", "KK,JJ", "QQ,AJs", "TT,KJs"],
        Mw4TreeConfig::uniform(20.0, 32.0, &sizes, &[]),
    );
    config.tree.max_raises = 1;
    let spot = Arc::new(Mw4Spot::new(config).unwrap());
    let mut s = Mw4Solver::new(spot, Storage::F32);
    let lines = [
        vec![],
        vec![a(0)],
        vec![a(1)],
        vec![a(0), a(0), a(0), a(0), card("3c")],
    ];
    let views = |s: &mut Mw4Solver| -> Vec<Value> {
        let views = lines.iter().map(|line| s.node_view(line).unwrap());
        views.map(|v| serde_json::to_value(v).unwrap()).collect()
    };
    (0..6).for_each(|_| assert!(s.iterate()));
    let before = views(&mut s);
    s.lock_node(&[a(0)], range(&[0.1, 0.9])).unwrap();
    assert!(s.keep_play(Some(0.5), |_| true));
    (0..4).for_each(|_| assert!(s.iterate()));
    let own = views(&mut s);

    let mut file = Vec::new();
    s.save(&mut file).unwrap();
    let mut loaded = Mw4Solver::load(&file[..], 1 << 24, u64::MAX).unwrap();
    let full = Mw4Solver::load(&file[..], 1 << 24, s.arena_bytes()).unwrap();
    assert!(full.kept().is_none() && !full.answers_without_locks());
    for s in [&mut s, &mut loaded] {
        let kept = s.without_locks(views).expect("the play is kept");
        same_play(&kept, &before, false);
        assert_eq!(views(s), own);
    }
}
