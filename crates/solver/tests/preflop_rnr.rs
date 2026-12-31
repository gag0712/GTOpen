//! "Trust the read" in Preflop Lab hero mode (preflop/rnr.rs): anchors,
//! convergence and the readout.

use std::sync::{Arc, OnceLock};

use solver::{
    preflop::{archetypes, equity::EquityTable, Measured, PreflopConfig, PreflopSolver},
    side_game::SideGame,
};

fn table() -> Arc<EquityTable> {
    static T: OnceLock<Arc<EquityTable>> = OnceLock::new();
    T.get_or_init(|| Arc::new(EquityTable::build(4000))).clone()
}

/// 3-handed 20bb: BTN opens 2.5 or jams, one re-raise level.
fn config() -> PreflopConfig {
    PreflopConfig {
        bb_ante: 0.0,
        splash: 0.0,
        side_game: None,
        leaf_net: None,
        leaf_net_3p: None,
        leaf_net_icm: None,
        card_removal: false,
        folded_cards: false,
        limper_extra: 0.0,
        caller_extra: 0.0,
        raise_mults_oop: None,
        fourbet_mults_oop: None,
        utg_straddle: false,
        straddle: None,
        positions: vec!["BTN".into(), "SB".into(), "BB".into()],
        stack: 20.0,
        stacks: None,
        posts: vec![0.0, 0.5, 1.0],
        ante: 0.0,
        limp: false,
        open_raises: vec![2.5],
        raise_mults: vec![3.0],
        max_raises: 2,
        add_allin: true,
        allin_threshold: 0.85,
        rake_pct: 0.0,
        rake_cap: 0.0,
        no_flop_no_drop: true,
        rake_threebet: false,
        realization: "raw".into(),
        call_only_seats: vec![],
        no_cold_call_seats: vec![],
        no_limp_seats: vec![],
        open_raises_by_seat: None,
        fourbet_mults: None,
        fourbet_mults_by_seat: None,
        raise_mults_by_seat: None,
        icm: None,
    }
}

/// Solved table, then BTN hero against the given seats playing archetype
/// profiles (the rest frozen at their solved play).
fn hero_vs(ruled: &[(usize, &str)]) -> PreflopSolver {
    let mut s = PreflopSolver::new(config(), table()).unwrap();
    s.prune = false;
    with_hero(s, ruled, 300)
}

/// `hero_vs` in the game `s`, with `rounds` for the table before the seats get
/// their profiles and as many after it.
fn with_hero(mut s: PreflopSolver, ruled: &[(usize, &str)], rounds: u32) -> PreflopSolver {
    solve(&mut s, rounds);
    let mut profiles = vec![None; 3];
    for &(seat, name) in ruled {
        let stats = archetypes()
            .into_iter()
            .find(|(n, _)| *n == name)
            .unwrap()
            .1;
        profiles[seat] = Some(s.generate_profile(seat, &stats, name).unwrap().0);
    }
    s.set_table(vec![false; 3], profiles).unwrap();
    // the table adapts to the profiles before the hero is picked
    solve(&mut s, rounds);
    s.set_hero(Some(0)).unwrap();
    s
}

fn solve(s: &mut PreflopSolver, iterations: u32) {
    for _ in 0..iterations {
        s.iterate();
    }
}

fn hero_nodes(s: &PreflopSolver) -> Vec<usize> {
    (0..s.nodes.len())
        .filter(|&i| s.nodes[i].kind == 0 && s.nodes[i].actor == 0)
        .collect()
}

#[test]
fn full_trust_is_the_max_exploit_hero_mode_solves() {
    let mut plain = hero_vs(&[(2, "Calling station")]);
    let mut dial = hero_vs(&[(2, "Calling station")]);
    dial.set_trust(Some(1.0)).unwrap();
    solve(&mut plain, 400);
    solve(&mut dial, 400);
    for node in hero_nodes(&plain) {
        let (a, b) = (plain.average_strategy(node), dial.average_strategy(node));
        let d = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).abs())
            .fold(0f32, f32::max);
        assert!(d < 1e-5, "node {node}: hero strategies differ by {d}");
    }
    let (ga, ea) = plain.gaps_and_evs();
    let (gb, eb) = dial.gaps_and_evs();
    assert!(
        (ea[0] - eb[0]).abs() < 1e-5,
        "hero EV {} vs {}",
        ea[0],
        eb[0]
    );
    assert!((ga[0] - gb[0]).abs() < 1e-5);
    // the free type learned a response of its own meanwhile
    let r = dial.trust_readout().unwrap();
    assert!((r.hero_ev_vs_read - r.hero_ev_vs_mixture).abs() < 1e-6);
    assert!(r.hero_ev_vs_adapting < r.hero_ev_vs_read - 0.01, "{r:?}");
    assert_eq!(r.seats, vec![2]);
    assert!(
        dial.free_strategy(hero_nodes(&dial)[0]).is_none(),
        "the hero has no free type"
    );
}

#[test]
fn less_trust_trades_exploit_ev_for_safety_and_converges() {
    let mut s = hero_vs(&[(1, "Maniac"), (2, "Calling station")]);
    let mut readouts = Vec::new();
    for t in [1.0f32, 0.6, 0.0] {
        s.set_trust(Some(t)).unwrap();
        assert_eq!(s.iteration, 0, "a new level restarts the schedule");
        solve(&mut s, 600);
        let (gaps, _) = s.gaps_and_evs();
        let live = s.live_seats();
        assert_eq!(
            live,
            vec![true, true, true],
            "the hero and both free types learn"
        );
        let total: f64 = gaps
            .iter()
            .zip(&live)
            .filter(|(_, l)| **l)
            .map(|(g, _)| g)
            .sum();
        assert!(total < 0.05, "trust {t}: summed gap {total} bb ({gaps:?})");
        readouts.push(s.trust_readout().unwrap());
    }
    let (full, mid, none) = (&readouts[0], &readouts[1], &readouts[2]);
    assert!(
        full.hero_ev_vs_read > mid.hero_ev_vs_read
            && mid.hero_ev_vs_read > none.hero_ev_vs_read - 1e-3,
        "EV vs the read should fall with trust: {readouts:?}"
    );
    assert!(
        none.hero_ev_vs_adapting > full.hero_ev_vs_adapting + 0.01,
        "less trust should cost less against adapting seats: {readouts:?}"
    );
    // at trust 0 the hero faces only the free types
    assert!((none.hero_ev_vs_mixture - none.hero_ev_vs_adapting).abs() < 1e-6);
    println!("readouts: {readouts:?}");
}

/// Mixing the reach is exact: the hero's EV against the mixture equals the
/// trust-weighted EV over the four type pairs of two independent ruled
/// seats (coupled-deck 3-way pots and side pots included).
#[test]
fn mixed_reach_is_the_expectation_over_independent_types() {
    let mut s = hero_vs(&[(1, "Maniac"), (2, "Calling station")]);
    s.set_trust(Some(0.7)).unwrap();
    solve(&mut s, 200);
    let ev = |a: f32, b: f32| s.hero_ev_with_types(&[a, b]).unwrap();
    for t in [0.7f32, 0.3] {
        let u = 1.0 - t;
        let expected = (t * t) as f64 * ev(1.0, 1.0)
            + (t * u) as f64 * (ev(1.0, 0.0) + ev(0.0, 1.0))
            + (u * u) as f64 * ev(0.0, 0.0);
        let got = ev(t, t);
        assert!(
            (got - expected).abs() < 1e-4,
            "trust {t}: mixture {got} vs expectation {expected}"
        );
    }
}

#[test]
fn trust_needs_hero_mode_and_a_profile_and_leaves_plain_play_alone() {
    let mut s = PreflopSolver::new(config(), table()).unwrap();
    assert!(s.set_trust(Some(1.5)).is_err());
    s.set_trust(Some(0.5)).unwrap();
    // no hero: the dial is stored but inert, plain CFR runs
    solve(&mut s, 50);
    assert!(s.trust_readout().is_err());
    assert_eq!(s.live_seats(), vec![true, true, true]);
    // hero mode without profiles: still inert
    s.set_hero(Some(0)).unwrap();
    solve(&mut s, 20);
    assert!(s.trust_readout().is_err());
    assert!(s.trust_seats().is_empty());
}

/// The button sits already; who else wins a pot sits down too.
fn stand_up() -> SideGame {
    SideGame::StandUp {
        amount: 3.0,
        standing: vec![false, true, true],
    }
}

/// Side pots (a short SB), ICM payouts and side games: the trust game still
/// converges.
#[test]
fn side_pot_and_icm_games_still_solve_with_the_dial() {
    let mut short = config();
    short.stacks = Some(vec![20.0, 6.0, 14.0]);
    let mut icm = short.clone();
    icm.icm = Some(solver::preflop::IcmConfig {
        payouts: vec![50.0, 30.0, 20.0],
        field: vec![],
        field_groups: vec![],
        stack_off: 1.0,
        stack_off_3p: None,
        bounties: None,
    });
    let side = PreflopConfig {
        side_game: Some(stand_up()),
        rake_pct: 5.0,
        rake_cap: 1.0,
        ..short.clone()
    };
    for (label, cfg) in [("side pots", short), ("ICM", icm), ("a side game", side)] {
        let mut s = PreflopSolver::new(cfg, table()).unwrap();
        s.prune = false;
        assert!(s.nodes.iter().any(|n| !n.side_pots.is_empty()));
        solve(&mut s, 200);
        let mut profiles = vec![None; 3];
        for (seat, name) in [(1, "Maniac"), (2, "Calling station")] {
            let stats = archetypes()
                .into_iter()
                .find(|(n, _)| *n == name)
                .unwrap()
                .1;
            profiles[seat] = Some(s.generate_profile(seat, &stats, name).unwrap().0);
        }
        s.set_table(vec![false; 3], profiles).unwrap();
        solve(&mut s, 200);
        s.set_hero(Some(0)).unwrap();
        s.set_trust(Some(0.5)).unwrap();
        solve(&mut s, 600);
        let (gaps, _) = s.gaps_and_evs();
        let total: f64 = gaps.iter().sum();
        assert!(total < 0.05, "{label}: summed gap {total} ({gaps:?})");
        let r = s.trust_readout().unwrap();
        // the mixture sits between its pure cases (under ICM free seats that
        // adapt can help the hero: prize equity is shared three ways)
        let (lo, hi) = (
            r.hero_ev_vs_read.min(r.hero_ev_vs_adapting),
            r.hero_ev_vs_read.max(r.hero_ev_vs_adapting),
        );
        assert!(
            r.hero_ev_vs_mixture > lo - 1e-3 && r.hero_ev_vs_mixture < hi + 1e-3,
            "{label}: {r:?}"
        );
        println!("{label}: {r:?}");
    }
}

/// What the prize for 7-2 costs a hand at a flop depends on the seat's own
/// range: that of the one who plays, the learner's and not its model's. Between
/// two players of whom one is always the learner (trust 0) the money then adds
/// up to nothing.
#[test]
fn seven_deuce_goes_by_the_range_of_the_one_who_plays() {
    let cfg = PreflopConfig {
        positions: vec!["SB".into(), "BB".into()],
        posts: vec![0.5, 1.0],
        stack: 40.0,
        limp: true,
        add_allin: false,
        side_game: Some(SideGame::SevenDeuce {
            amount: 20.0,
            suited: true,
            everyone: true,
        }),
        ..config()
    };
    let mut s = PreflopSolver::new(cfg, table()).unwrap();
    solve(&mut s, 50);
    let (name, stats) = archetypes().remove(1);
    assert_eq!(name, "Nit / OMC");
    let nit = s.generate_profile(1, &stats, name).unwrap().0;
    s.set_table(vec![false; 2], vec![None, Some(nit)]).unwrap();
    s.set_hero(Some(0)).unwrap();
    s.set_trust(Some(0.0)).unwrap();
    solve(&mut s, 50);
    let (_, evs) = s.gaps_and_evs();
    println!("{evs:?}");
    assert!((evs[0] + evs[1]).abs() < 1e-4, "{evs:?}");
}

/// A file of this test alone, deleted when it is done.
struct File(std::path::PathBuf);

impl File {
    fn new(tag: &str) -> File {
        let name = format!("gto_pf_trust_{}_{tag}.gtop", std::process::id());
        File(std::env::temp_dir().join(name))
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    fn save(&self, s: &PreflopSolver) -> Vec<u8> {
        s.save_game(self.path()).unwrap();
        std::fs::read(&self.0).unwrap()
    }

    fn open(&self) -> (PreflopSolver, Option<Measured>) {
        PreflopSolver::load_measured(self.path(), table()).unwrap()
    }

    /// Why a file of these bytes is refused.
    fn refused(&self, bytes: &[u8]) -> String {
        std::fs::write(&self.0, bytes).unwrap();
        let opened = PreflopSolver::load_game(self.path(), table());
        opened.map(drop).expect_err("the file was opened")
    }
}

impl Drop for File {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

const MAGIC: usize = 12;

/// The file with another magic and a changed header.
fn edited(file: &[u8], magic: &[u8], edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let end = MAGIC + file[MAGIC..].iter().position(|&b| b == b'\n').unwrap();
    let mut header = serde_json::from_slice(&file[MAGIC..end]).unwrap();
    edit(&mut header);
    [
        magic,
        serde_json::to_string(&header).unwrap().as_bytes(),
        &file[end..],
    ]
    .concat()
}

/// `hero_vs` as the app solves it: with pruning, which a loaded game has too.
fn game_vs(ruled: &[(usize, &str)]) -> PreflopSolver {
    game_with(None, ruled)
}

fn game_with(side_game: Option<SideGame>, ruled: &[(usize, &str)]) -> PreflopSolver {
    let config = PreflopConfig {
        side_game,
        ..config()
    };
    with_hero(PreflopSolver::new(config, table()).unwrap(), ruled, 100)
}

/// What the check at the end of a solve finds.
fn measured(s: &PreflopSolver) -> Measured {
    let (gaps, evs) = s.gaps_and_evs();
    Measured {
        iteration: s.iteration,
        gap_total: gaps.iter().sum(),
        gaps,
        evs,
        target_gap: Some(0.005),
        stop_reason: "iteration_limit".into(),
        trust: s.trust_readout().ok(),
    }
}

/// A save has the dial and what the free types learned: what is loaded says
/// and plays the same, and goes on to the last bit as if it had never been
/// saved. At 100% they learn too, for the "if they adapt" number.
#[test]
fn a_saved_game_keeps_the_dial_and_goes_on_from_there() {
    let both = [(1, "Maniac"), (2, "Calling station")];
    for (level, seats, side, before) in [
        (0.5f32, &both[..], None, b"GTOPREFLOPT\n"),
        (1.0, &both[1..], None, b"GTOPREFLOPT\n"),
        (0.0, &both[..1], None, b"GTOPREFLOPT\n"),
        (0.75, &both, Some(stand_up()), b"GTOPREFLOPU\n"),
    ] {
        let file = File::new(&format!("on{level}"));
        let mut s = game_with(side.clone(), seats);
        s.set_trust(Some(level)).unwrap();
        solve(&mut s, 120);
        let measured = measured(&s);
        let readout = measured.trust.clone().unwrap();
        s.save_measured(file.path(), Some(measured.clone()))
            .unwrap();
        let saved = std::fs::read(&file.0).unwrap();
        assert!(saved.starts_with(b"GTOPREFLOPG\n"));
        // (1.118.4 to 1.122.1 had other lines, and one entry for the dial)
        let was = edited(&saved, before, |h| {
            assert_eq!(h["free_seats"], serde_json::json!(s.trust_seats()));
            h.as_object_mut().unwrap().remove("free_seats");
            h["trust"] = serde_json::json!({ "level": level, "free": true });
        });
        std::fs::write(&file.0, was).unwrap();
        let (t, _) = file.open();
        assert_eq!((t.save_mark(), &t.cfg.side_game), (s.save_mark(), &side));
        let again = File::new(&format!("again{level}"));
        std::fs::write(&file.0, &saved).unwrap();
        assert!(again.save(&t) == again.save(&file.open().0));
        let (mut t, found) = file.open();
        assert_eq!(t.cfg.side_game, side);
        // (a number read from text may be off in its last digit)
        let found = found.unwrap();
        assert_eq!(
            (found.iteration, found.stop_reason),
            (120, "iteration_limit".into())
        );
        let shown = found.trust.unwrap();
        assert!((shown.hero_ev_vs_read - readout.hero_ev_vs_read).abs() < 1e-12);
        assert!((shown.hero_ev_vs_adapting - readout.hero_ev_vs_adapting).abs() < 1e-12);
        assert_eq!((shown.trust, &shown.seats), (level as f64, &readout.seats));

        assert_eq!(
            (t.trust(), t.hero, t.iteration),
            (Some(level), Some(0), 120)
        );
        assert_eq!(t.trust_seats(), s.trust_seats());
        for node in (0..s.nodes.len()).filter(|&i| s.nodes[i].kind == 0) {
            assert_eq!(s.average_strategy(node), t.average_strategy(node));
            assert_eq!(s.free_strategy(node), t.free_strategy(node), "{node}");
        }
        assert_eq!(
            t.gaps_and_evs(),
            (measured.gaps.clone(), measured.evs.clone())
        );
        assert_eq!(t.trust_readout().unwrap(), readout);
        assert_eq!(t.save_mark(), s.save_mark(), "it is the saved game");

        solve(&mut s, 60);
        solve(&mut t, 60);
        assert!(
            file.save(&s) == file.save(&t),
            "trust {level}: solving on went elsewhere"
        );

        // another level is another game than the one on the disk
        let mark = t.save_mark();
        t.set_trust(Some(0.25)).unwrap();
        assert_ne!(t.save_mark(), mark);
        // what was measured at the old level does not go with the new one
        let old = Measured {
            iteration: 0,
            ..measured
        };
        t.save_measured(file.path(), Some(old)).unwrap();
        assert!(file.open().1.is_none());
        // out of hero mode the table is as it was before the hero was picked
        t.set_hero(None).unwrap();
        s.set_hero(None).unwrap();
        assert!(
            file.save(&t) == {
                s.set_trust(t.trust()).unwrap();
                file.save(&s)
            }
        );
    }
}

/// What the nets say about the flops is not in a file. It is worked out again
/// from the play, and a game that was solved to its end is left with just that:
/// it says the same as before, and goes on to the last bit too.
#[test]
fn a_dialed_game_with_learned_flop_values_goes_on_from_there() {
    let config = PreflopConfig {
        stack: 40.0,
        realization: "leafnet".into(),
        leaf_net: Some("v4".into()),
        leaf_net_3p: Some("v1".into()),
        ..config()
    };
    let new = PreflopSolver::new(config, table()).unwrap();
    let mut s = with_hero(new, &[(2, "Calling station")], 60);
    s.set_trust(Some(0.5)).unwrap();
    solve(&mut s, 90);
    s.leaf_settle(false); // as the app leaves it
    let file = File::new("leafnet");
    s.save_measured(file.path(), Some(measured(&s))).unwrap();
    let (mut t, found) = file.open();
    assert!(found.unwrap().trust.is_some());
    assert_eq!(t.gaps_and_evs(), s.gaps_and_evs());
    assert_eq!(t.trust_readout().unwrap(), s.trust_readout().unwrap());
    for x in [&mut s, &mut t] {
        solve(x, 70);
        x.leaf_settle(false);
    }
    assert_eq!(t.trust_readout().unwrap(), s.trust_readout().unwrap());
    assert!(file.save(&s) == file.save(&t), "solving on went elsewhere");
}

/// A game that counts folded cards has a format of its own, with the dial in it
/// or not. It opens with what the free types learned and goes on to the last
/// bit, and what does not fit together is refused there too.
#[test]
fn a_dialed_game_that_counts_folded_cards_goes_on_from_there() {
    let config = PreflopConfig {
        card_removal: true,
        folded_cards: true,
        ..config()
    };
    let new = PreflopSolver::new(config, table()).unwrap();
    let mut s = with_hero(new, &[(2, "Calling station")], 40);
    let file = File::new("folded");
    assert!(file.save(&s).starts_with(b"GTOPREFLOPJ\n"));
    assert_eq!(file.open().0.trust(), None);
    s.set_trust(Some(0.5)).unwrap();
    solve(&mut s, 40);
    let whole = file.save(&s);
    assert!(whole.starts_with(b"GTOPREFLOPJ\n"));
    let (mut t, _) = file.open();
    assert!(t.cfg.folded_cards);
    assert_eq!((t.trust(), t.trust_seats()), (Some(0.5), s.trust_seats()));
    assert_eq!(t.trust_readout().unwrap(), s.trust_readout().unwrap());
    for x in [&mut s, &mut t] {
        solve(x, 40);
    }
    assert!(file.save(&s) == file.save(&t), "solving on went elsewhere");

    let magic = &whole[..MAGIC];
    for (field, value) in [
        ("trust", 1.5.into()),
        ("trust", serde_json::Value::Null), // (their tables are still there)
        ("free_seats", serde_json::json!([1])),
    ] {
        file.refused(&edited(&whole, magic, |h| h[field] = value));
    }
    file.refused(&whole[..whole.len() - 1]);
    let err = file.refused(&edited(&whole, b"GTOPREFLOPG\n", |_| ()));
    assert!(err.contains("folded cards"), "{err}");
}

/// The dial has a level in few digits, what was measured has it in all of
/// them, and the last one may change in a file: they still belong together.
#[test]
fn what_was_measured_is_kept_at_any_level() {
    let file = File::new("level");
    let mut s = game_vs(&[(2, "Calling station")]);
    for level in [0.46f32, 0.91, 0.123] {
        s.set_trust(Some(level)).unwrap();
        solve(&mut s, 3);
        let mut found = Some(measured(&s));
        // also when what was read is saved again
        for _ in 0..2 {
            s.save_measured(file.path(), found).unwrap();
            found = file.open().1;
            let shown = found.as_ref().and_then(|m| m.trust.as_ref());
            assert_eq!(shown.map(|t| t.trust as f32), Some(level));
        }
    }
}

/// Where the dial does nothing the save is the one it always was, and has its
/// level for later. The free types begin as copies of the seats at the first
/// round with the dial: saved before that, they do so when it is loaded.
#[test]
fn a_dial_with_nothing_to_do_changes_no_format() {
    let file = File::new("idle");
    let mut s = PreflopSolver::new(config(), table()).unwrap();
    solve(&mut s, 30);
    let table_mode = file.save(&s);
    s.set_trust(Some(0.5)).unwrap();
    let magic = &table_mode[..MAGIC];
    let kept = edited(&table_mode, magic, |h| h["trust"] = 0.5.into());
    assert!(edited(&file.save(&s), magic, |_| ()) == kept);
    assert_eq!(file.open().0.trust(), Some(0.5));
    s.set_hero(Some(0)).unwrap();
    assert!(file.save(&s).starts_with(magic), "nobody is read");
    assert_eq!(file.open().0.trust(), Some(0.5));

    let mut s = game_vs(&[(2, "Calling station")]);
    let plain = file.save(&s);
    s.set_trust(Some(0.5)).unwrap();
    let early = file.save(&s);
    assert!(early.starts_with(b"GTOPREFLOPG\n"));
    let (mut t, _) = file.open();
    assert_eq!(t.trust(), Some(0.5));
    solve(&mut s, 40);
    solve(&mut t, 40);
    assert!(file.save(&s) == file.save(&t));
    s.set_trust(None).unwrap();
    assert_eq!(plain[..MAGIC], file.save(&s)[..MAGIC]);
}

/// What a GTOpen from before the dial was kept wrote of such a game: the hero
/// against the reads alone. It opens as it did there.
#[test]
fn an_old_save_without_the_dial_opens_as_before() {
    let file = File::new("old");
    let mut s = game_vs(&[(2, "Calling station")]);
    let old = file.save(&s)[..MAGIC].to_vec();
    s.set_trust(Some(0.5)).unwrap();
    solve(&mut s, 40);
    let new = file.save(&s);
    let free: usize = (s.nodes.iter())
        .filter(|n| n.kind == 0 && n.actor == 2)
        .map(|n| 2 * 4 * 169 * n.actions.len())
        .sum();
    let old = edited(&new[..new.len() - 2 * 8 - free], &old, |h| {
        let h = h.as_object_mut().unwrap();
        h.remove("trust").unwrap();
        h.remove("free_seats").unwrap();
    });
    std::fs::write(file.path(), old).unwrap();
    let (mut t, _) = file.open();
    assert_eq!((t.trust(), t.hero), (None, Some(0)));
    assert!(t.trust_readout().is_err());
    for node in hero_nodes(&s) {
        assert_eq!(s.average_strategy(node), t.average_strategy(node));
    }
    solve(&mut t, 5);
}

#[test]
fn a_damaged_game_with_the_dial_is_refused() {
    let file = File::new("bad");
    let mut s = game_vs(&[(1, "Maniac"), (2, "Calling station")]);
    let plain = file.save(&s)[..MAGIC].to_vec();
    s.set_trust(Some(0.5)).unwrap();
    solve(&mut s, 20);
    let whole = file.save(&s);
    for cut in [whole.len() / 2, whole.len() * 9 / 10, whole.len() - 1] {
        file.refused(&whole[..cut]);
    }
    let magic = &whole[..MAGIC];
    for level in [1.5.into(), (-0.1).into(), serde_json::Value::Null] {
        file.refused(&edited(&whole, magic, |h| h["trust"] = level));
    }
    // the level without its format, and the format without the level
    let err = file.refused(&edited(&whole, &plain, |_| ()));
    assert!(err.contains("trust dial"), "{err}");
    let err = file.refused(&edited(&whole, magic, |h| {
        h.as_object_mut().unwrap().remove("trust").unwrap();
    }));
    assert!(err.contains("trust dial"), "{err}");
    // nobody it could be about
    file.refused(&edited(&whole, magic, |h| {
        h["seat_profiles"] = serde_json::json!([null, null, null])
    }));

    // a side game under a line that says nothing of it, and the other way round
    let before = |h: &mut serde_json::Value| {
        h.as_object_mut().unwrap().remove("free_seats").unwrap();
        h["trust"] = serde_json::json!({ "level": 0.5, "free": true });
    };
    let err = file.refused(&edited(&whole, b"GTOPREFLOPU\n", before));
    assert!(err.contains("side game"), "{err}");
    let mut s = game_with(Some(stand_up()), &[(2, "Calling station")]);
    s.set_trust(Some(0.5)).unwrap();
    solve(&mut s, 5);
    let whole = file.save(&s);
    let err = file.refused(&edited(&whole, b"GTOPREFLOPT\n", before));
    assert!(err.contains("side game"), "{err}");
    let err = file.refused(&edited(&whole, b"GTOPREFLOPF\n", |_| ()));
    assert!(err.contains("trust dial"), "{err}");
}

/// A save keeps the trust level and the players that adapt: the loaded game
/// reads the same and goes on as if it had never been closed (issue 348: it
/// came back as plain hero mode, with the rounds played at the old level still
/// in the hero's averages).
#[test]
fn a_save_keeps_the_trust_level_and_the_adapting_players() {
    let path = std::env::temp_dir().join(format!("gtopen-rnr-{}.gtop", std::process::id()));
    let name = path.to_str().unwrap();
    let view = |s: &PreflopSolver| {
        let play: Vec<_> = hero_nodes(s)
            .iter()
            .map(|&node| s.average_strategy(node))
            .collect();
        let readout = s.trust_readout().ok();
        (
            play,
            s.gaps_and_evs(),
            serde_json::to_string(&readout).unwrap(),
        )
    };
    for level in [0.5, 1.0] {
        let mut s = hero_vs(&[(1, "Maniac"), (2, "Calling station")]);
        s.set_trust(Some(level)).unwrap();
        solve(&mut s, 100);
        s.save_game(name).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            bytes.starts_with(b"GTOPREFLOPG\n"),
            "an older version has to refuse it"
        );
        let mut back = PreflopSolver::load_game(name, table()).unwrap();
        assert_eq!((back.trust(), back.iteration), (Some(level), 100));
        assert_eq!(back.trust_seats(), vec![1, 2]);
        for _ in 0..2 {
            assert_eq!(view(&s), view(&back));
            solve(&mut s, 60);
            solve(&mut back, 60);
        }
        // saved again it is the same file
        s.save_game(name).unwrap();
        let first = std::fs::read(&path).unwrap();
        let again = PreflopSolver::load_game(name, table()).unwrap();
        again.save_game(name).unwrap();
        assert!(first == std::fs::read(&path).unwrap());
        // hero off: both are back at the same table
        s.set_hero(None).unwrap();
        back.set_hero(None).unwrap();
        assert_eq!(view(&s), view(&back));
        // cut off inside the adapting players' arenas
        std::fs::write(&path, &bytes[..bytes.len() - 4]).unwrap();
        assert!(PreflopSolver::load_game(name, table()).is_err());
    }
    std::fs::remove_file(path).unwrap();
}

/// Where the level does not shape the solve the file stays one that every
/// version reads. A game's own format still counts below the level's.
#[test]
fn a_save_where_the_dial_does_nothing_keeps_its_old_format() {
    let path = std::env::temp_dir().join(format!("gtopen-rnr-plain-{}.gtop", std::process::id()));
    let name = path.to_str().unwrap();
    let saved = |s: &PreflopSolver| {
        s.save_game(name).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let end = 12 + bytes[12..].iter().position(|&b| b == b'\n').unwrap();
        let header: serde_json::Value = serde_json::from_slice(&bytes[12..end]).unwrap();
        (bytes[10], header, bytes[end..].to_vec())
    };
    let write = |version: u8, header: &serde_json::Value, rest: &[u8]| {
        let mut bytes = b"GTOPREFLOP".to_vec();
        bytes.extend([version, b'\n']);
        bytes.extend(serde_json::to_vec(header).unwrap());
        bytes.extend_from_slice(rest);
        std::fs::write(&path, bytes).unwrap();
        PreflopSolver::load_game(name, table()).err()
    };
    let mut s = hero_vs(&[(2, "Calling station")]);
    let (version, header, _) = saved(&s);
    assert_eq!(version, b'2');
    assert!(header.get("trust").is_none() && header.get("free_seats").is_none());
    // a level without a hero waits for one
    s.set_hero(None).unwrap();
    s.set_trust(Some(0.4)).unwrap();
    let (version, header, _) = saved(&s);
    assert_eq!(version, b'2');
    assert!(header.get("free_seats").is_none());
    let back = PreflopSolver::load_game(name, table()).unwrap();
    assert_eq!(back.trust(), Some(0.4));
    // with one, saved before its first round, nobody has adapted yet
    s.set_hero(Some(0)).unwrap();
    let (version, header, _) = saved(&s);
    assert_eq!(version, b'G');
    assert!(header.get("free_seats").is_none());
    let mut back = PreflopSolver::load_game(name, table()).unwrap();
    solve(&mut s, 30);
    solve(&mut back, 30);
    assert_eq!(s.average_strategy(0), back.average_strategy(0));
    // a damaged level or list of players is refused
    let (_, good, rest) = saved(&s);
    assert_eq!(good["free_seats"], serde_json::json!([2]));
    assert_eq!(write(b'G', &good, &rest), None);
    for (field, value) in [
        ("trust", serde_json::json!(1.5)),
        ("trust", serde_json::Value::Null),
        ("free_seats", serde_json::json!([1])),
        ("free_seats", serde_json::json!([])),
        ("hero", serde_json::Value::Null),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        assert!(write(b'G', &bad, &rest).is_some(), "{field}");
    }
    // a side game and a straddle ride along under the level's format
    let mut cfg = config();
    cfg.side_game = serde_json::from_value(
        serde_json::json!({"kind": "stand_up", "amount": 1.0, "standing": [true, true, false]}),
    )
    .unwrap();
    let mut s = PreflopSolver::new(cfg.clone(), table()).unwrap();
    solve(&mut s, 20);
    let stats = archetypes().into_iter().find(|(n, _)| *n == "Maniac");
    let profile = s.generate_profile(2, &stats.unwrap().1, "Maniac").unwrap();
    s.set_table(vec![false; 3], vec![None, None, Some(profile.0)])
        .unwrap();
    solve(&mut s, 20);
    s.set_hero(Some(0)).unwrap();
    s.set_trust(Some(0.6)).unwrap();
    solve(&mut s, 20);
    assert_eq!(saved(&s).0, b'G');
    let mut back = PreflopSolver::load_game(name, table()).unwrap();
    assert_eq!(back.cfg.side_game, cfg.side_game);
    solve(&mut s, 20);
    solve(&mut back, 20);
    assert_eq!(s.average_strategy(0), back.average_strategy(0));
    std::fs::remove_file(path).unwrap();
}
