//! Saves of games with a side game (stand-up, squid, a prize for one seat).
//! They start with lines of their own, because an older GTOpen would drop the
//! side game without a word, and hold whatever else a solve has. What the
//! original GTOpen (1.74.0) writes opens too, under its lines.

use std::{io::Cursor, sync::Arc};

use solver::{
    game::Dealt,
    multiway::{save as mw_save, solver::MwSolver, tree::MwTreeConfig, MwSpot, MwSpotConfig},
    preflop::{equity::EquityTable, PreflopSolver},
    save::Kind,
    side_game::Gains,
    tree::{parse_sizes, StreetSizing, TreeConfig},
    LockMode, PathStep, Solver, Spot, SpotConfig, Storage,
};

fn fixture(name: &str) -> String {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    format!("{dir}original_side_game_{name}.bin")
}

/// Both players' EVs from the start, and what is left to gain, in chips.
fn measured(s: &Solver) -> (f64, [f64; 2]) {
    let w = &s.spot.weights;
    let ev = std::array::from_fn(|p| {
        let v = s.traverse_avg(0, p, &w[1 - p], Dealt::default());
        let all = w[p].iter().zip(&v);
        all.map(|(&w, &v)| w as f64 * v as f64).sum::<f64>() / s.pair_weight_sum()
    });
    (s.exploitability(), ev)
}

fn near(a: &[f64], b: &[f64], by: f64) {
    let off = a.iter().zip(b).any(|(a, b)| (a - b).abs() > by);
    assert!(a.len() == b.len() && !off, "{a:?} instead of {b:?}");
}

/// Files of the original GTOpen 1.74.0, and what it measured in them there: as
/// they were saved (40 rounds), and after 20 rounds more.
#[test]
fn what_the_original_wrote_opens_and_goes_on_here() {
    let mut s = Solver::load(&fixture("two")).unwrap();
    let gains = Some(vec![vec![4.0, -4.0], vec![-1.0, 2.5]]);
    assert_eq!((s.iteration, &s.spot.config.tree.side_gains), (40, &gains));
    let (gap, ev) = measured(&s);
    near(&[gap], &[0.0054659613951004715], 1e-6);
    near(&ev, &[8.497602738161138, -8.996945875851228], 1e-5);
    (0..20).for_each(|_| s.iterate());
    let (gap, ev) = measured(&s);
    near(&[gap], &[0.00167931337407623], 1e-5);
    near(&ev, &[8.499263457435974, -8.99906205366002], 1e-5);

    let file = std::fs::File::open(fixture("three")).unwrap();
    let (mut s, header) = mw_save::load(file, Storage::F32).unwrap();
    assert_eq!(header.iteration, 40);
    assert_eq!(
        s.spot.config.tree.side_gains,
        Some(vec![
            vec![6.0, -4.0, -2.0],
            vec![-1.0, 1.0, 0.0],
            vec![-5.0, -5.0, 10.0]
        ])
    );
    let (ev, _) = s.exploitability();
    let was = [3.505781443105579, -1.3300426648386006, -2.5757387811405734];
    near(&ev, &was, 1e-5);
    (0..20).for_each(|_| s.iterate());
    let (ev, _) = s.exploitability();
    let was = [3.48314877957274, -1.3417916163212835, -2.541357252332899];
    near(&ev, &was, 1e-4);

    let table = Arc::new(EquityTable::build(200));
    let mut s = PreflopSolver::load_game(&fixture("lab"), table).unwrap();
    assert!(s.cfg.side_game.is_some() && s.iteration == 40);
    let was = [
        0.2442790638046042,
        0.026393336993620453,
        -0.16830600154457276,
    ];
    near(&s.gaps_and_evs().1, &was, 1e-5);
    (0..20).for_each(|_| s.iterate());
    let was = [
        0.24366840257378067,
        0.026495858740389677,
        -0.1681344293906868,
    ];
    near(&s.gaps_and_evs().1, &was, 1e-3);
}

fn sizing(bet: &str, raise: &str) -> StreetSizing {
    StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: vec![],
    }
}

fn two(gains: Option<Gains>) -> Solver {
    let sizes = || [sizing("50", ""), sizing("50", "60"), sizing("50 a", "60")];
    let config = SpotConfig {
        board: "KsQs2d7h7c".into(),
        range_oop: "TT,99,88,AKs,AQs,AJs:0.5,JTs,T9s,87s,KQo".into(),
        range_ip: "QQ:0.3,JJ,TT,AKs,KQs,QJs,T9s,98s,AQo".into(),
        tree: TreeConfig {
            starting_pot: 60.0,
            effective_stack: 200.0,
            oop: sizes(),
            ip: sizes(),
            side_gains: gains,
            ..Default::default()
        },
    };
    let mut s = Solver::with_storage(Arc::new(Spot::new(config).unwrap()), Storage::Compressed);
    (0..60).for_each(|_| s.iterate());
    s
}

/// The numbers of the last player's model, trusted `trust`.
fn read(s: &mut Solver, trust: f32) {
    let stats = r#"{"cbet":[80,60,40],"fold_to_bet":[65,60,55],"raise_bet":8,"donk":10}"#;
    let stats = serde_json::from_str(stats).unwrap();
    s.lock_profile(1, &stats, Some(1)).unwrap();
    s.set_trust(Some(trust)).unwrap();
    (0..60).for_each(|_| s.iterate());
}

struct File(std::path::PathBuf);

impl File {
    fn new(tag: &str) -> File {
        let name = format!("gto_side_game_{}_{tag}.gto", std::process::id());
        File(std::env::temp_dir().join(name))
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.0).unwrap()
    }

    fn refused(&self, bytes: &[u8]) -> String {
        std::fs::write(&self.0, bytes).unwrap();
        let opened = Solver::load(self.path());
        opened.map(drop).expect_err("the file was opened")
    }
}

impl Drop for File {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

/// Small and full, with the trust dial and without it: the side game is in the
/// file, and so is all the rest.
#[test]
fn two_players_keep_the_side_game_and_the_dial() {
    let gains = Some(vec![vec![25.0, -10.0], vec![-5.0, 30.0]]);
    for trust in [None, Some(0.5)] {
        let mut s = two(gains.clone());
        if let Some(level) = trust {
            read(&mut s, level);
        }
        let file = File::new(&format!("two{trust:?}"));
        s.save_small(file.path(), Some(0.25)).unwrap();
        let small = file.bytes();
        let t = Solver::load_with_storage(file.path(), Storage::Compressed).unwrap();
        t.save_small(file.path(), Some(0.25)).unwrap();
        assert!(file.bytes() == small, "opened and saved it is another file");
        assert_eq!((t.trust(), &t.spot.config.tree.side_gains), (trust, &gains));
        let (a, b) = (measured(&s), measured(&t));
        near(&b.1, &a.1, 0.02);
        near(&[b.0], &[a.0], 0.02);

        s.save(file.path()).unwrap();
        let full = file.bytes();
        let mut t = Solver::load_with_storage(file.path(), Storage::Compressed).unwrap();
        assert_eq!((t.trust(), &t.spot.config.tree.side_gains), (trust, &gains));
        for x in [&mut s, &mut t] {
            (0..10).for_each(|_| x.iterate());
        }
        t.save(file.path()).unwrap();
        let on = file.bytes();
        s.save(file.path()).unwrap();
        assert!(file.bytes() == on, "solving on went elsewhere");

        // no line that a GTOpen opens which would drop something
        let with_line = |bytes: &[u8], line: &[u8; 10]| [line, &bytes[10..]].concat();
        let (small_lines, full_lines) = match trust {
            None => (
                [
                    b"GTOSOLVER\n",
                    b"GTOSOLVE4\n",
                    b"GTOSOLVEV\n",
                    b"GTOSOLVEW\n",
                ],
                [b"GTOSOLVE4\n", b"GTOSOLVE5\n"],
            ),
            Some(_) => (
                [
                    b"GTOSOLVEW\n",
                    b"GTOSOLVE5\n",
                    b"GTOSOLVEV\n",
                    b"GTOSOLVER\n",
                ],
                [b"GTOSOLVE5\n", b"GTOSOLVE4\n"],
            ),
        };
        let never = [b"GTOSOLVE2\n", b"GTOSOLVE3\n", b"GTOSOLVEU\n"];
        for (bytes, line, others) in [
            (&small, small_lines[0], &small_lines[1..]),
            (&full, full_lines[0], &[&full_lines[1..], &never].concat()),
        ] {
            assert!(bytes.starts_with(line));
            for other in others {
                let why = file.refused(&with_line(bytes, other));
                assert!(why.contains("bad header"), "{other:?}: {why}");
            }
        }
        // (1.119.2 to 1.122.0 had this one with the dial and without. That of
        // their small saves is in `save_small.rs` and `save_trust.rs`)
        std::fs::write(file.path(), with_line(&full, b"GTOSOLVEG\n")).unwrap();
        let t = Solver::load(file.path()).unwrap();
        assert_eq!((t.trust(), &t.spot.config.tree.side_gains), (trust, &gains));
    }
    // nor does a game without a side game open as one
    let mut plain = two(None);
    let file = File::new("plain");
    for (kind, line) in [
        (true, b"GTOSOLVES\n"),
        (true, b"GTOSOLVEW\n"),
        (false, b"GTOSOLVEG\n"),
        (false, b"GTOSOLVE4\n"),
    ] {
        match kind {
            true => plain.save_small(file.path(), None).unwrap(),
            false => plain.save(file.path()).unwrap(),
        }
        let mut wrong = file.bytes();
        wrong[..10].copy_from_slice(line);
        let why = file.refused(&wrong);
        assert!(why.contains("side game"), "{why}");
    }
}

/// Two lines were this program's for small saves and are the original's for full
/// ones: what is in the header tells them apart, whichever comes.
#[test]
fn the_lines_both_programs_had_are_read_by_their_header() {
    let small = |line: &[u8; 10], shape, side_game: bool, dial| {
        let tree = TreeConfig {
            side_gains: side_game.then(Vec::new),
            ..Default::default()
        };
        let kind = Kind::of(line, shape, &tree, dial).ok()?;
        assert_eq!((kind.side_game, kind.trust), (side_game, dial));
        Some(kind.small)
    };
    let (four, five) = (b"GTOSOLVE4\n", b"GTOSOLVE5\n");
    assert_eq!(small(four, true, false, false), Some(true));
    assert_eq!(small(four, false, true, false), Some(false));
    for side_game in [false, true] {
        assert_eq!(small(five, true, side_game, false), Some(true));
        assert_eq!(small(five, false, side_game, true), Some(false));
        // and nothing else that would lose what the header has
        assert_eq!(small(four, false, side_game, true), None);
        assert_eq!(small(five, false, side_game, false), None);
    }
    assert_eq!(small(four, true, true, false), None);
    assert_eq!(small(four, false, false, false), None);
}

/// Three players: with stacks that differ, a menu of each seat's own and a
/// lock, all of which had a line of their own before.
#[test]
fn three_players_keep_the_side_game_and_the_rest() {
    let gains: Gains = vec![
        vec![6.0, -4.0, -2.0],
        vec![-1.0, 1.0, 0.0],
        vec![-5.0, -5.0, 10.0],
    ];
    let streets = |bet: &str| [(); 3].map(|_| sizing(bet, "a"));
    let config = |stacks, more: &str| MwSpotConfig {
        board: "Kh9d5c2h7s".into(),
        ranges: ["AA,JJ,65s", "AK,TT,A3s", "QQ,88,QJs"].map(String::from),
        tree: MwTreeConfig {
            starting_pot: 9.0,
            stacks,
            rake_pct: 0.05,
            rake_cap: 0.4,
            sizing: [streets("50"), streets(more), streets("50")],
            allin_threshold: 0.85,
            add_allin: false,
            max_raises: 2,
            icm: None,
            side_gains: Some(gains.clone()),
        },
        seats: None,
    };
    for (stacks, more, lock) in [
        ([20.0; 3], "50", false),
        ([20.0; 3], "33 75", false),
        ([20.0; 3], "50", true),
        ([12.0, 30.0, 20.0], "33 75", true),
    ] {
        let spot = MwSpot::new(config(stacks, more)).unwrap();
        let mut s = MwSolver::new(Arc::new(spot), Storage::F32);
        (0..40).for_each(|_| s.iterate());
        if lock {
            let freqs = vec![0.5, 0.5];
            s.lock_node(&[], LockMode::Range { freqs }, "half".into())
                .unwrap();
            (0..20).for_each(|_| s.iterate());
        }
        let evs = s.exploitability().0;
        let (mut small, mut full) = (Vec::new(), Vec::new());
        mw_save::save_small(&s, Some(0.5), &mut small).unwrap();
        mw_save::save(&s, Some(0.5), &mut full).unwrap();
        for (bytes, line, off) in [
            (small, &b"GTOMWS\n"[..], 0.02),
            (full, &b"GTOMWG\n"[..], 1e-9),
        ] {
            assert!(bytes.starts_with(line), "{stacks:?} {more} {lock}");
            mw_save::check(Cursor::new(&bytes), None).unwrap();
            let (t, _) = mw_save::load(Cursor::new(&bytes), Storage::F32).unwrap();
            let tree = &t.spot.tree;
            assert_eq!(tree.config.side_gains.as_ref(), Some(&gains));
            assert_eq!((tree.rules, t.locks.len()), (s.spot.tree.rules, lock as _));
            assert_eq!(tree.nodes.len(), s.spot.tree.nodes.len());
            near(&t.exploitability().0, &evs, off);
        }
    }
}

/// A look at one river decision: the files the tests write are of games the
/// side game changes.
#[test]
fn the_side_game_changes_the_play() {
    let gains = Some(vec![vec![25.0, -10.0], vec![-5.0, 30.0]]);
    let (with, without) = (two(gains), two(None));
    let after = [PathStep::Action { index: 0 }];
    let play = |s: &Solver| {
        let node = s.walk_path(&after).unwrap().node_idx;
        s.average_strategy(node, &s.spot.tree.nodes[node as usize])
    };
    let (a, b) = (play(&with), play(&without));
    let most = a.iter().zip(&b).map(|(a, b)| (a - b).abs());
    assert!(most.fold(0.0, f32::max) > 0.2);
}
