//! Load compatibility for pre-validation .gto saves.
//!
//! A save written before the raise-only-size build validation existed can
//! carry a "2.5x" token in a consumed bet/donk list: the builder of that era
//! silently dropped the size, so the saved arenas were sized against the
//! dropped-size tree. The load path must rebuild that exact tree (leniently)
//! and load the file, while the strict build path keeps rejecting the same
//! config for NEW builds.

use std::sync::Arc;

use solver::{
    tree::{parse_sizes, StreetSizing, TreeConfig},
    LockMode, PathStep, Solver, Spot, SpotConfig, Storage,
};

fn sizing(bet: &str, raise: &str) -> StreetSizing {
    StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: vec![],
    }
}

/// Regression: pre-fix save whose stored config still contains the 'x' token
/// in the OOP flop bet list (the finding's "2.5x, 50" scenario). Built the
/// OLD way — the spot is constructed WITHOUT the token, exactly as the
/// pre-fix builder ended up doing, then the token is injected back into the
/// stored config JSON to make the file byte-equivalent to a real pre-fix
/// save.
#[test]
fn pre_fix_save_with_raise_multiple_in_bet_list_still_loads() {
    // 1. Solve + save what the pre-fix builder actually produced for a user
    //    who typed "2.5x, 50": a tree with just the "50".
    let config = SpotConfig {
        board: "Th9h2c".to_string(),
        range_oop: "QQ,JJ,TT,99".to_string(),
        range_ip: "AA,KK".to_string(),
        tree: TreeConfig {
            starting_pot: 60.0,
            effective_stack: 200.0,
            oop: [sizing("50", "60"), sizing("50", ""), sizing("50", "")],
            ip: [sizing("50", "60"), sizing("50", ""), sizing("50", "")],
            ..Default::default()
        },
    };
    let spot = Spot::new(config).unwrap();
    let mut solver = Solver::new(Arc::new(spot));
    for _ in 0..20 {
        solver.iterate();
    }
    let e_before = solver.exploitability();
    let path = std::env::temp_dir().join("gto_test_prefix_prevmult.gto");
    let path_str = path.to_str().unwrap();
    solver.save(path_str).unwrap();

    // 2. Doctor the stored config into what a pre-fix save really holds: the
    //    bet list still CONTAINS the 2.5x token ahead of the 50.
    let bytes = std::fs::read(path_str).unwrap();
    let nl = 10 + bytes[10..].iter().position(|&b| b == b'\n').unwrap();
    let mut hdr: serde_json::Value = serde_json::from_slice(&bytes[10..nl]).unwrap();
    hdr["config"]["tree"]["oop"][0]["bet"]
        .as_array_mut()
        .unwrap()
        .insert(0, serde_json::json!({ "PrevMult": 2.5 }));
    let mut doctored = bytes[..10].to_vec();
    doctored.extend_from_slice(serde_json::to_string(&hdr).unwrap().as_bytes());
    doctored.extend_from_slice(&bytes[nl..]);
    std::fs::write(path_str, doctored).unwrap();

    // 3. The strict path must keep rejecting this config for new builds...
    let stored_config: SpotConfig = serde_json::from_value(hdr["config"].clone()).unwrap();
    let err = Spot::new(stored_config.clone())
        .err()
        .expect("strict build must reject the stored config");
    assert!(
        err.contains("2.5x"),
        "strict rejection should name the token: {err}"
    );

    // 4. ...but the load path rebuilds leniently: the arena length checks
    //    pass and the solve comes back intact.
    let loaded = Solver::load(path_str).expect("pre-fix save must keep loading");
    assert_eq!(loaded.iteration, solver.iteration);
    let e_after = loaded.exploitability();
    assert!(
        (e_before - e_after).abs() < 1e-9,
        "loaded solve differs: {e_before} vs {e_after}"
    );

    // 5. The capped lenient constructor (the save-vetting path) must agree
    //    with the real load on the tree layout.
    let vetted = Spot::new_lenient_with_limit(stored_config, Some(10_000_000))
        .expect("lenient vetting rebuild must succeed");
    assert_eq!(vetted.tree.data_size, loaded.spot.tree.data_size);
    assert_eq!(vetted.tree.nodes.len(), loaded.spot.tree.nodes.len());

    std::fs::remove_file(path).ok();
}

/// A river in tournament chips, 7.2 million in the pot, saved when a rounding
/// error could still be raised over an all-in (`TreeBuilder::eps`). The spot
/// has another tree today, and both kinds of save keep the one they were
/// solved on.
#[test]
fn a_save_in_chips_with_a_raise_over_an_all_in_still_loads() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/small_save_chips.bin"
    );
    let mut old = Solver::load(file).expect("the old save must keep loading");
    let nodes = old.spot.tree.nodes.len();
    let now = Spot::new(old.spot.config.clone()).unwrap();
    assert_eq!((nodes, now.tree.nodes.len()), (15, 12));
    let gap = old.exploitability();
    assert!(gap < 0.002 * old.spot.config.tree.starting_pot, "{gap}");

    let path = std::env::temp_dir().join(format!("gto_test_chips_{}.gto", std::process::id()));
    let name = path.to_str().unwrap();
    old.save_small(name, None).unwrap();
    let small = Solver::load(name).unwrap();
    old.save(name).unwrap();
    let full = Solver::load(name).unwrap();
    std::fs::remove_file(&path).ok();
    for again in [small, full] {
        assert_eq!(again.spot.tree.nodes.len(), nodes);
        assert!((again.exploitability() - gap).abs() < 1e-3 * gap);
    }
}

/// Other sizes in such a save are solved on its tree too, so a lock behind
/// them stands where it stood.
#[test]
fn other_sizes_in_a_save_in_chips_keep_its_tree() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/small_save_chips.bin"
    );
    let mut old = Solver::load(file).unwrap();
    // check, bet, all-in: the answer has the raise that is none
    let line = [0, 1, 2].map(|index| PathStep::Action { index });
    let freqs = vec![0.2, 0.3, 0.5];
    old.lock_node(&line, LockMode::Range { freqs }, "to the all-in".into())
        .unwrap();
    let branch = Arc::new(old.branch_at(&line[..1]).unwrap());
    for sizes in [None, Some(parse_sizes("33 50").unwrap())] {
        let spot = branch.spot(sizes.as_deref(), None).unwrap();
        let mut other = branch.solver(spot, Storage::F32);
        for _ in 0..20 {
            other.solver.iterate();
        }
        let (_, plays) = other.solver.action_shares(&line[1..], &[]).unwrap();
        assert_eq!(plays.len(), 3);
        assert!((plays[2] - 0.5).abs() < 0.05, "{plays:?}");
    }
}
