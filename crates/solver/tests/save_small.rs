//! Small saves (`Solver::save_small`): what each hand does, packed. A loaded
//! one must answer what the solve answered, and go on from there.

use std::{path::PathBuf, sync::Arc};

use solver::{
    tree::{parse_sizes, StreetSizing, TreeConfig, KIND_ACTION},
    Algorithm, LockMode, PathStep, Solver, Spot, SpotConfig, Storage,
};

fn sizing(bet: &str, raise: &str) -> StreetSizing {
    StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: vec![],
    }
}

fn config(board: &str) -> SpotConfig {
    let sizes = || [sizing("50", ""), sizing("50", "60"), sizing("50 a", "60")];
    SpotConfig {
        board: board.to_string(),
        range_oop: "TT,99,88,77,AKs,AQs,AJs:0.5,JTs,T9s,87s,AKo,KQo".to_string(),
        range_ip: "QQ:0.3,JJ,TT,AKs,KQs,QJs,T9s,98s,AQo".to_string(),
        tree: TreeConfig {
            starting_pot: 60.0,
            effective_stack: 200.0,
            oop: sizes(),
            ip: sizes(),
            ..Default::default()
        },
    }
}

/// Unique per test, so the parallel test threads cannot collide.
fn path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gto_save_small_{}_{tag}.gto", std::process::id()))
}

fn solved(board: &str, rounds: u32, storage: Storage) -> Solver {
    let mut s = Solver::with_storage(Arc::new(Spot::new(config(board)).unwrap()), storage);
    for _ in 0..rounds {
        s.iterate();
    }
    s
}

/// Save `s` in the small kind and open it again.
fn through_file(s: &Solver, tag: &str, storage: Storage) -> Solver {
    let path = path(tag);
    s.save_small(path.to_str().unwrap(), Some(0.25)).unwrap();
    let back = Solver::load_with_storage(path.to_str().unwrap(), storage).unwrap();
    std::fs::remove_file(path).unwrap();
    back
}

fn pct(s: &Solver) -> f64 {
    s.exploitability() / s.spot.tree.config.starting_pot * 100.0
}

/// The largest difference of two solves' shares over every decision, and the
/// mean one. Branches left out by suit symmetry are filled in first.
fn apart(a: &mut Solver, b: &mut Solver) -> (f32, f64) {
    a.ensure_symmetric();
    b.ensure_symmetric();
    let (mut most, mut sum, mut n) = (0f32, 0f64, 0u32);
    for (i, node) in a.spot.tree.nodes.iter().enumerate() {
        if node.kind != KIND_ACTION {
            continue;
        }
        let (x, y) = (
            a.average_strategy(i as u32, node),
            b.average_strategy(i as u32, node),
        );
        for (x, y) in x.iter().zip(&y) {
            most = most.max((x - y).abs());
            sum += (x - y).abs() as f64;
            n += 1;
        }
    }
    (most, sum / n as f64)
}

#[test]
fn a_loaded_solve_plays_what_was_saved() {
    // a river, a turn, and flops with a suit swap, two, and none
    for (board, rounds) in [
        ("KsQs2d7h7c", 200),
        ("KsQs2d7h", 100),
        ("KsQs2d", 40),
        ("KsQh2d", 40),
        ("Ks7s2s", 40),
    ] {
        for storage in [Storage::Compressed, Storage::F32] {
            let mut s = solved(board, rounds, storage);
            let before = pct(&s);
            let mut t = through_file(&s, &format!("{board}{storage:?}"), storage);
            assert_eq!((t.iteration, t.algo), (rounds, Algorithm::Dcfr));
            let after = pct(&t);
            assert!(
                (after - before).abs() < 0.02,
                "{board} {storage:?}: {before}% of the pot became {after}%"
            );
            let (most, mean) = apart(&mut s, &mut t);
            // the most is a hand that hardly gets there, in steps of 1/60
            assert!(
                most < 0.02 && mean < 1e-3,
                "{board} {storage:?}: off by {most} at most, {mean} on average"
            );
        }
    }
}

#[test]
fn a_small_save_is_small() {
    let mut s = solved("KsQs2d", 40, Storage::Compressed);
    let (small, full) = (path("size_small"), path("size_full"));
    s.save_small(small.to_str().unwrap(), None).unwrap();
    s.save(full.to_str().unwrap()).unwrap();
    let len = |p: &PathBuf| std::fs::metadata(p).unwrap().len();
    let times = len(&full) as f64 / len(&small) as f64;
    std::fs::remove_file(small).unwrap();
    std::fs::remove_file(full).unwrap();
    assert!(times > 20.0, "only {times:.1} times smaller");
}

/// Opening and saving again changes nothing, so a solve does not wear out.
#[test]
fn saving_what_was_loaded_gives_the_same_file() {
    for storage in [Storage::Compressed, Storage::F32] {
        let s = solved("KsQs2d7h", 60, storage);
        let (a, b) = (path("again_a"), path("again_b"));
        let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());
        s.save_small(a, Some(0.4)).unwrap();
        let t = Solver::load_with_storage(a, storage).unwrap();
        t.save_small(b, Some(0.4)).unwrap();
        assert!(
            std::fs::read(a).unwrap() == std::fs::read(b).unwrap(),
            "{storage:?}"
        );
        std::fs::remove_file(a).unwrap();
        std::fs::remove_file(b).unwrap();
    }
}

/// How much longer it takes than going on without the file. DCFR keeps more
/// of what it learned the older it gets, and the file holds the play only, so
/// it loses more than the other two; one board says little about it.
#[test]
fn solving_goes_on_from_a_small_save() {
    for (algo, boards, longer) in [
        (
            Algorithm::Dcfr,
            &["KsQs2d7h", "8h7h3d2s", "Td9s6s4h"][..],
            1.75,
        ),
        (Algorithm::CfrPlus, &["KsQs2d7h"], 1.35),
        (Algorithm::PcfrPlus, &["KsQs2d7h"], 1.35),
    ] {
        let to = |s: &mut Solver, goal: f64| {
            let start = s.iteration;
            while pct(s) > goal && s.iteration < start + 2000 {
                for _ in 0..5 {
                    s.iterate();
                }
            }
            s.iteration - start
        };
        let (mut whole, mut small) = (0, 0);
        for board in boards {
            let mut s = Solver::with_storage(
                Arc::new(Spot::new(config(board)).unwrap()),
                Storage::Compressed,
            );
            s.algo = algo;
            let first = to(&mut s, 0.3);
            let mut t = through_file(&s, &format!("on{algo:?}{board}"), Storage::Compressed);
            assert_eq!(t.algo, algo);
            let (a, b) = (to(&mut s, 0.1), to(&mut t, 0.1));
            println!("{algo:?} {board}: {first} rounds to 0.3%, then {a}, from the small save {b}");
            (whole, small) = (whole + a, small + b);
        }
        assert!(
            small as f64 <= whole as f64 * longer + 10.0,
            "{algo:?}: {whole} rounds from 0.3 to 0.1%, from the small saves {small}"
        );
    }
}

#[test]
fn a_solve_that_never_ran_can_be_saved() {
    let mut s = solved("KsQs2d7h", 0, Storage::Compressed);
    let mut t = through_file(&s, "zero", Storage::Compressed);
    assert_eq!(t.iteration, 0);
    // (a third of a hand's play is written as a third of its weight)
    assert!(apart(&mut s, &mut t).0 < 1e-6);
    for _ in 0..40 {
        s.iterate();
        t.iterate();
    }
    let (s, t) = (pct(&s), pct(&t));
    assert!((s - t).abs() < 1e-5, "{s} from nothing, {t} from the file");
}

/// A player whose play is a model's, not the solver's.
fn against_a_model(s: &mut Solver) {
    let stats = serde_json::from_str(
        r#"{"cbet":[80,60,40],"fold_to_bet":[65,60,55],"raise_bet":8,"donk":10}"#,
    )
    .unwrap();
    s.lock_profile(1, &stats, Some(1)).unwrap();
}

/// Against a player model a solve begins again at round 0, but plays as before
/// until the first round is over. Stopped before that, it is saved as it plays.
#[test]
fn a_solve_stopped_before_its_first_round_keeps_its_play() {
    let mut s = solved("KsQs2d7h", 120, Storage::Compressed);
    against_a_model(&mut s);
    s.restart_after_locks(s.iteration);
    assert_eq!(s.iteration, 0);
    let mut t = through_file(&s, "restarted", Storage::Compressed);
    let (most, _) = apart(&mut s, &mut t);
    assert!(most < 0.02, "off by {most}");
}

/// How far the user trusts a model is not saved. The accuracy such a solve was
/// measured at is another game's than the one that is loaded, so it is left out.
#[test]
fn the_accuracy_of_a_half_trusted_model_is_not_saved() {
    let mut s = solved("KsQs2d7h", 20, Storage::Compressed);
    against_a_model(&mut s);
    let path = path("trust");
    for (trust, kept) in [(None, true), (Some(1.0), true), (Some(0.5), false)] {
        s.set_trust(trust).unwrap();
        s.save_small(path.to_str().unwrap(), Some(0.25)).unwrap();
        let file = std::fs::read(&path).unwrap();
        let header = file.split(|b| *b == b'\n').nth(1).unwrap();
        let header: serde_json::Value = serde_json::from_slice(header).unwrap();
        assert_eq!(header["exploit_pct"] == 0.25, kept, "{trust:?}");
    }
    std::fs::remove_file(path).unwrap();
}

/// Locks are kept to the last digit, and so is the play under them: taking
/// a lock off shows what was solved.
#[test]
fn locks_names_and_labels_ride_along() {
    let mut s = solved("KsQs2d7h", 60, Storage::Compressed);
    s.positions = Some(["BB".into(), "BTN".into()]);
    let act = |index| PathStep::Action { index };
    // the first player always bets; the second folds a third to it
    let lock = |freqs: &[f32]| LockMode::Range {
        freqs: freqs.to_vec(),
    };
    s.lock_node(&[], lock(&[0.0, 1.0]), "OOP bets".into())
        .unwrap();
    s.lock_node(&[act(1)], lock(&[1.0, 2.0, 0.0]), "IP to the bet".into())
        .unwrap();
    let mut t = through_file(&s, "locks", Storage::Compressed);
    assert_eq!(t.locks, s.locks);
    assert_eq!(t.lock_labels, s.lock_labels);
    assert_eq!(t.positions, s.positions);
    assert!(t.locks_moved(), "the next solve still restarts for them");
    let (most, _) = apart(&mut s, &mut t);
    assert!(most < 0.02, "off by {most}");
    s.locks.clear();
    t.locks.clear();
    let (most, _) = apart(&mut s, &mut t);
    assert!(most < 0.02, "under the locks: off by {most}");
}

/// Without the suit shortcut every branch has a life of its own, so every
/// branch is written.
#[test]
fn a_solve_without_suit_symmetry_keeps_every_branch() {
    let mut s = Solver::with_storage(
        Arc::new(Spot::new(config("KsQs2d7h")).unwrap()),
        Storage::Compressed,
    );
    s.use_isomorphism = false;
    for _ in 0..40 {
        s.iterate();
    }
    let mut t = through_file(&s, "every", Storage::Compressed);
    assert!(!t.use_isomorphism);
    let (most, mean) = apart(&mut s, &mut t);
    assert!(most < 0.02 && mean < 1e-3, "off by {most}, {mean}");
}

#[test]
fn a_damaged_or_foreign_file_is_refused() {
    let s = solved("KsQs2d7h", 20, Storage::Compressed);
    let path = path("damaged");
    let path = path.to_str().unwrap();
    s.save_small(path, None).unwrap();
    let whole = std::fs::read(path).unwrap();
    let start = whole.iter().enumerate().filter(|b| *b.1 == b'\n').nth(1);
    let start = start.unwrap().0 + 1; // behind the header line
    let open = |bytes: &[u8]| {
        std::fs::write(path, bytes).unwrap();
        Solver::load_with_storage(path, Storage::Compressed).map(drop)
    };
    open(&whole).unwrap();

    // the look before the loaded spot goes for it (`peek_save` of the server)
    let t = &s.spot.tree;
    let shape = Some([t.nodes.len() as u64, t.data_size[0], t.data_size[1]]);
    let look = |mut rest: &[u8]| solver::save::check_small(&s.spot, shape, &mut rest);
    look(&whole[start..]).unwrap();
    // one bit anywhere in the packed play
    for at in (start..whole.len()).step_by(whole.len() / 40) {
        let mut bad = whole.clone();
        bad[at] ^= 16;
        assert!(open(&bad).is_err(), "a flipped bit at {at} went unnoticed");
        assert!(look(&bad[start..]).is_err(), "a look at {at} saw nothing");
    }
    // cut short, also right at the end
    for cut in [start, start + 5, whole.len() / 2, whole.len() - 1] {
        assert!(open(&whole[..cut]).is_err(), "cut at {cut}");
    }
    // a tree of another size: the play would land on the wrong decisions
    let text = String::from_utf8_lossy(&whole[..start])
        .replace("\"effective_stack\":200.0", "\"effective_stack\":90.0");
    let mut other = text.into_bytes();
    other.extend_from_slice(&whole[start..]);
    let err = open(&other).unwrap_err();
    assert!(err.contains("does not fit its tree"), "{err}");
    std::fs::remove_file(path).unwrap();
}

/// Where the file of `a_file_of_the_first_version_opens` is kept.
const FIRST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/small_save_v1.bin"
);

/// Everything behind the magic and the header line.
fn packed(file: &[u8]) -> &[u8] {
    let ends = file.iter().enumerate().filter(|b| *b.1 == b'\n');
    &file[ends.map(|b| b.0).nth(1).unwrap() + 1..]
}

/// A file written by the first version that had small saves (1.72.0). When
/// this fails, people's saves no longer open: give the new kind a magic of its
/// own and keep the old way of reading.
#[test]
fn a_file_of_the_first_version_opens() {
    let s = Solver::load(FIRST).unwrap();
    assert_eq!((s.iteration, s.algo), (60, Algorithm::Dcfr));
    assert_eq!(
        s.lock_labels.values().collect::<Vec<_>>(),
        ["IP to a check"]
    );
    let gap = pct(&s);
    assert!((gap - FIRST_GAP).abs() < 0.002, "{gap}% of the pot");
    // and is packed the same way again
    let path = path("first");
    s.save_small(path.to_str().unwrap(), None).unwrap();
    let again = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(packed(&again) == packed(&std::fs::read(FIRST).unwrap()));
}

/// Its accuracy, % of the pot.
const FIRST_GAP: f64 = 0.0769;

#[test]
#[ignore = "writes the file of a_file_of_the_first_version_opens"]
fn write_the_first_file() {
    let mut c = config("KsQs2d7h");
    c.range_oop = "TT,88:0.5,AJs,T9s".into();
    c.range_ip = "QQ:0.3,JJ,KQs,98s".into();
    let sizes = || [sizing("", ""), sizing("50", ""), sizing("70", "a")];
    (c.tree.oop, c.tree.ip) = (sizes(), sizes());
    let mut s = Solver::new(Arc::new(Spot::new(c).unwrap()));
    let freqs = vec![0.4, 0.6];
    let check = [PathStep::Action { index: 0 }];
    s.lock_node(&check, LockMode::Range { freqs }, "IP to a check".into())
        .unwrap();
    for _ in 0..60 {
        s.iterate();
    }
    s.save_small(FIRST, None).unwrap();
    println!("{}% of the pot", pct(&Solver::load(FIRST).unwrap()));
}
