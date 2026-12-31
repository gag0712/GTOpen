//! Saves of the original GTOpen (1.74.3, with locks 1.76.0): what it writes
//! opens here as it was, and goes on. `side_game_saves.rs` has its files with a
//! side game.
//!
//! The numbers are what the original measured in each file: as it was saved,
//! and after 20 rounds more.

use std::sync::Arc;

use solver::{
    multiway::{save as mw_save, MwSolver},
    preflop::{equity::EquityTable, PreflopSolver},
    Solver, Storage,
};

fn fixture(name: &str) -> String {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    format!("{dir}original_{name}.bin")
}

fn near(a: &[f64], b: &[f64], by: f64) {
    let off = a.iter().zip(b).any(|(a, b)| (a - b).abs() > by);
    assert!(a.len() == b.len() && !off, "{a:?} instead of {b:?}");
}

/// The file `save` writes of what was opened.
fn again(name: &str, save: impl FnOnce(&str) -> Result<(), String>) -> Vec<u8> {
    let file = format!("gto_original_{}_{name}", std::process::id());
    let file = std::env::temp_dir().join(file);
    save(file.to_str().unwrap()).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    bytes
}

/// A river with the last player's model trusted at 35% and a lock of its own
/// for the first one.
#[test]
fn two_players_with_the_trust_dial() {
    let file = fixture("trust_two");
    let mut s = Solver::load(&file).unwrap();
    assert_eq!((s.trust(), s.iteration), (Some(0.35), 60));
    let saved = again("trust_two", |path| s.save(path));
    assert!(saved == std::fs::read(&file).unwrap(), "saved it differs");
    for (was, by) in [
        (
            [
                0.06320719896173774,
                40.72482938963403,
                39.44412114416252,
                21.32103758505312,
            ],
            1e-4,
        ),
        (
            [
                0.047898437325037915,
                40.64550403156112,
                39.44642715679157,
                21.261347992933604,
            ],
            1e-3,
        ),
    ] {
        let r = s.trust_readout().unwrap();
        let is = [
            r.exploitability,
            r.hero_ev_vs_read,
            r.hero_ev_vs_mixture,
            r.villain_best_response_ev,
        ];
        near(&is, &was, by);
        (0..20).for_each(|_| s.iterate());
    }
}

/// A river with stacks of 100, 12 and 40: the header says by which rules its
/// tree was built, and here those are ours of today.
#[test]
fn three_players_with_different_stacks() {
    let file = std::fs::read(fixture("stacks_three")).unwrap();
    let open = || mw_save::load(std::io::Cursor::new(&file), Storage::F32).unwrap();
    let (mut s, header) = open();
    assert_eq!((header.iteration, s.spot.tree.nodes.len()), (60, 82));
    for (evs, gaps, by) in [
        (
            [0.44900179407422247, -1.1679917541098164, 0.7189899382994273],
            [
                0.02819009837035552,
                0.008786530236572831,
                0.06472584143889482,
            ],
            1e-5,
        ),
        (
            [0.4394142317522851, -1.1504797613971707, 0.7110657144023029],
            [
                0.02305453772332028,
                0.0034401360173963447,
                0.03358559459023325,
            ],
            1e-4,
        ),
    ] {
        let is = s.exploitability();
        near(&is.0, &evs, by);
        near(&is.1, &gaps, by);
        (0..20).for_each(|_| s.iterate());
        s.ensure_symmetric();
    }
    // saved again it is the same solve
    let (s, _) = open();
    let mut bytes = Vec::new();
    mw_save::save(&s, None, &mut bytes).unwrap();
    let (t, _) = mw_save::load(std::io::Cursor::new(&bytes), Storage::F32).unwrap();
    assert_eq!(t.exploitability(), s.exploitability());
}

/// A river whose three other suits mirror each other: the first player's range
/// was locked and solved with, then the second player's JJ, which was not.
#[test]
fn three_players_with_locks() {
    let file = std::fs::read(fixture("locks_three")).unwrap();
    let (mut s, header) = mw_save::load(std::io::Cursor::new(&file), Storage::F32).unwrap();
    assert_eq!((header.iteration, header.exploit_pct_pot), (60, None));
    assert!(s.locks_moved() && s.use_isomorphism);
    assert_eq!(s.list_locks(), ["AhKhQh2h5h Check", "AhKhQh2h5h root"]);
    let locks = |s: &MwSolver| {
        let mut locks: Vec<_> = s.locks.clone().into_iter().collect();
        locks.sort_by_key(|lock| lock.0);
        locks
    };
    let was = mw_save::peek(&file[..]).unwrap().locks;
    assert_eq!(locks(&s), was);

    // saved again it has the same first line and is the same solve
    let mut bytes = Vec::new();
    mw_save::save(&s, None, &mut bytes).unwrap();
    assert_eq!(bytes[..7], file[..7]);
    let (t, _) = mw_save::load(std::io::Cursor::new(&bytes), Storage::F32).unwrap();
    assert_eq!(t.exploitability(), s.exploitability());
    assert!(t.locks_moved() && locks(&t) == was);

    for (evs, gaps, by) in [
        (
            [
                -0.5785497157417949,
                -0.13194681292203203,
                0.7104969887278187,
            ],
            [
                0.13261428909685147,
                0.03905774600541771,
                0.053117097122984736,
            ],
            1e-5,
        ),
        (
            [
                -0.5641675019384029,
                -0.14203425268432004,
                0.7062014223542844,
            ],
            [
                0.036541579356744625,
                0.005839822280347046,
                0.022941269866585623,
            ],
            1e-4,
        ),
    ] {
        let is = s.exploitability();
        near(&is.0, &evs, by);
        near(&is.1, &gaps, by);
        s.restart_after_locks();
        (0..20).for_each(|_| s.iterate());
        assert_eq!(locks(&s), was);
    }
}

/// A game of the Preflop Lab, 10 bb with a side game: the button is the hero
/// and trusts the big blind's model at 60%.
#[test]
fn the_lab_with_the_trust_dial_and_a_side_game() {
    let file = fixture("trust_lab");
    let table = Arc::new(EquityTable::build(200));
    let mut s = PreflopSolver::load_game(&file, table).unwrap();
    assert!(s.cfg.side_game.is_some());
    assert_eq!((s.trust(), s.trust_seats()), (Some(0.6), vec![2]));
    let saved = again("trust_lab", |path| s.save_game(path));
    let line = |file: &[u8]| file[..12].to_vec();
    let theirs = std::fs::read(&file).unwrap();
    assert_eq!(line(&saved), line(&theirs));
    for (evs, readout, by) in [
        (
            [
                0.03993343220721307,
                0.04220143439059801,
                -0.08028092152348815,
            ],
            [
                0.020274731400719226,
                0.03993343220721307,
                0.06947907643232085,
            ],
            1e-5,
        ),
        (
            [
                0.03995709666780786,
                0.0421714813921302,
                -0.08027812470813414,
            ],
            [
                0.020291595262114714,
                0.03995709666780786,
                0.06951107283654505,
            ],
            1e-4,
        ),
    ] {
        near(&s.gaps_and_evs().1, &evs, by);
        let r = s.trust_readout().unwrap();
        let is = [
            r.hero_ev_vs_read,
            r.hero_ev_vs_mixture,
            r.hero_ev_vs_adapting,
        ];
        near(&is, &readout, by);
        (0..20).for_each(|_| s.iterate());
    }
}

/// A game of 6 bb with calls off by seat, saved by the original's 1.132.3: the
/// button may not limp, the small blind not call a raise cold.
#[test]
fn the_lab_with_seats_that_may_not_call() {
    let file = fixture("calls_lab");
    let table = Arc::new(EquityTable::build(200));
    let mut s = PreflopSolver::load_game(&file, table).unwrap();
    assert_eq!(s.cfg.no_limp_seats, vec![0]);
    assert_eq!(s.cfg.no_cold_call_seats, vec![1]);
    let menu = |node: usize| -> Vec<&str> {
        let actions = s.nodes[node].actions.iter();
        actions.map(|a| a.kind.as_str()).collect()
    };
    let open = s.child(0, 1);
    assert_eq!(menu(0), ["fold", "raise"]);
    assert_eq!(menu(open), ["fold", "jam"]);
    assert_eq!(menu(s.child(open, 0)), ["fold", "call", "jam"]);
    assert!(s.cfg.side_game.is_some());
    assert_eq!((s.trust(), s.trust_seats()), (Some(0.6), vec![2]));
    let saved = again("calls_lab", |path| s.save_game(path));
    let line = |file: &[u8]| file[..12].to_vec();
    let theirs = std::fs::read(&file).unwrap();
    assert_eq!(line(&saved), line(&theirs));
    for (evs, readout, by) in [
        (
            [0.664458749440267, 0.23952762871478225, -0.8905910984349389],
            [0.7242341496517806, 0.664458749440267, 0.5747974254311539],
            1e-5,
        ),
        (
            [0.6647989281995459, 0.2397573141323413, -0.8911490584700534],
            [0.7245857453955404, 0.6647989281995459, 0.5751179342543453],
            1e-4,
        ),
    ] {
        near(&s.gaps_and_evs().1, &evs, by);
        let r = s.trust_readout().unwrap();
        let is = [
            r.hero_ev_vs_read,
            r.hero_ev_vs_mixture,
            r.hero_ev_vs_adapting,
        ];
        near(&is, &readout, by);
        (0..20).for_each(|_| s.iterate());
    }
}
