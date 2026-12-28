//! Locks on one preflop spot (preflop/lock.rs): what each way of locking
//! makes of a range, how the table adjusts around a lock, and that locks get
//! along with saves, hero mode, player models, frozen seats and the trust dial.

use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, OnceLock,
};

use solver::{
    datagen::Rng,
    preflop::{
        archetypes,
        deal::PfSpot,
        equity::{class_combos, class_index, EquityTable, NUM_CLASSES},
        PointLockKind, PreflopConfig, PreflopSolver, SeatProfile,
    },
    query::{HandEdit, LockMode},
};

/// Summed gap in bb a solve is done at.
const TARGET: f64 = 0.01;
const BTN: usize = 0;
const BB: usize = 2;
/// The button's open is its second action; the big blind faces it when the
/// small blind folds.
const OPEN: usize = 1;
const FACING_OPEN: [usize; 2] = [OPEN, 0];

fn table() -> Arc<EquityTable> {
    static T: OnceLock<Arc<EquityTable>> = OnceLock::new();
    T.get_or_init(|| Arc::new(EquityTable::build(4000))).clone()
}

/// 3-handed 25bb: BTN opens 2.5 or jams, one re-raise level.
fn game() -> PreflopSolver {
    let cfg: PreflopConfig = serde_json::from_value(serde_json::json!({
        "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 25.0,
        "limp": false, "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 2,
        "add_allin": true, "rake_pct": 0.0, "realization": "balanced"
    }))
    .unwrap();
    PreflopSolver::new(cfg, table()).unwrap()
}

/// Hands `f` a path of its own in the temp folder; the file goes afterwards.
fn with_file<T>(f: impl FnOnce(&str) -> T) -> T {
    static FILES: AtomicU32 = AtomicU32::new(0);
    let n = FILES.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("gtopen_locks_{}_{n}.gtop", std::process::id()));
    let out = f(path.to_str().unwrap());
    std::fs::remove_file(path).unwrap();
    out
}

/// The game solved without a lock (solved once for all tests).
fn solved() -> PreflopSolver {
    static SAVE: OnceLock<Vec<u8>> = OnceLock::new();
    once(&SAVE, || {
        let mut s = game();
        solve(&mut s);
        s
    })
}

/// 3-handed 100bb after 200 rounds, solved once too: deep enough that a bad
/// hand has no business in a 3-bet pot. The button hardly ever opens to 14.
fn deep() -> PreflopSolver {
    static SAVE: OnceLock<Vec<u8>> = OnceLock::new();
    once(&SAVE, || {
        let cfg: PreflopConfig = serde_json::from_value(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 100.0,
            "limp": false, "open_raises": [2.5, 14.0], "raise_mults": [3.5], "fourbet_mults": [2.3],
            "max_raises": 3, "add_allin": false, "rake_pct": 0.0, "realization": "balanced"
        }))
        .unwrap();
        let mut s = PreflopSolver::new(cfg, table()).unwrap();
        (0..200).for_each(|_| s.iterate());
        s
    })
}

/// A copy of the game that `make` makes the first time.
fn once(save: &OnceLock<Vec<u8>>, make: impl FnOnce() -> PreflopSolver) -> PreflopSolver {
    let save = save.get_or_init(|| {
        let s = make();
        with_file(|path| {
            s.save_game(path).unwrap();
            std::fs::read(path).unwrap()
        })
    });
    with_file(|path| {
        std::fs::write(path, save).unwrap();
        PreflopSolver::load_game(path, table()).unwrap()
    })
}

/// Solve on, as a RE-SOLVE does. Returns the rounds to the target.
fn solve(s: &mut PreflopSolver) -> u32 {
    s.restart_after_locks();
    for round in 1..=3000 {
        s.iterate();
        if round % 50 == 0 && gap(s) < TARGET {
            return round;
        }
    }
    panic!("still at {} bb after 3000 rounds", gap(s));
}

/// What the seats that learn could still gain, summed.
fn gap(s: &PreflopSolver) -> f64 {
    let live = s.live_seats();
    let gaps = s.br_gaps();
    gaps.iter()
        .zip(live)
        .filter(|(_, l)| *l)
        .map(|(g, _)| g)
        .sum()
}

fn freqs(s: &PreflopSolver, path: &[usize]) -> Vec<f32> {
    s.node_view(path)
        .unwrap()
        .actions
        .iter()
        .map(|a| a.freq)
        .collect()
}

fn play(s: &PreflopSolver, path: &[usize]) -> Vec<f32> {
    s.node_view(path).unwrap().strategy.unwrap()
}

/// `play` of one hand.
fn hand(play: &[f32], class: usize) -> Vec<f32> {
    play.chunks(NUM_CLASSES)
        .map(|action| action[class])
        .collect()
}

fn close(a: &[f32], b: &[f32], within: f32) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= within)
}

fn range(freqs: &[f32]) -> LockMode {
    LockMode::Range {
        freqs: freqs.to_vec(),
    }
}

fn hands(edits: &[(&str, &[f32])]) -> LockMode {
    let edit = |&(combo, freqs): &(&str, &[f32])| HandEdit {
        combo: combo.into(),
        freqs: freqs.to_vec(),
    };
    LockMode::Hands {
        edits: edits.iter().map(edit).collect(),
    }
}

fn model(s: &PreflopSolver, seat: usize, name: &str) -> Option<SeatProfile> {
    let stats = archetypes()
        .into_iter()
        .find(|(n, _)| *n == name)
        .unwrap()
        .1;
    Some(s.generate_profile(seat, &stats, name).unwrap().0)
}

/// The study the locks are for: the big blind folds 70% against a button
/// open. How should the button open now?
#[test]
fn the_button_opens_wider_when_the_big_blind_is_locked_to_fold() {
    let mut s = solved();
    let (opens, folds) = (freqs(&s, &[])[OPEN], freqs(&s, &FACING_OPEN)[0]);
    let elsewhere = play(&s, &[2, 0]); // the big blind against a jam
    assert!(folds < 0.6, "BB folds {folds} by itself");

    let mut asked = freqs(&s, &FACING_OPEN);
    let rest = 1.0 - asked[0];
    asked.iter_mut().for_each(|f| *f *= 0.3 / rest);
    asked[0] = 0.7;
    s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
    assert!(
        close(&freqs(&s, &FACING_OPEN), &asked, 1e-3),
        "locked at once"
    );
    assert_eq!(play(&s, &[2, 0]), elsewhere, "and only against the open");
    assert!(s.locks_moved(), "nobody has adjusted yet");

    let rounds = solve(&mut s);
    assert!(!s.locks_moved());
    assert!(s.iteration < rounds + 50, "the round count starts over");
    assert!(close(&freqs(&s, &FACING_OPEN), &asked, 1e-3));
    let view = s.node_view(&[]).unwrap();
    let open = &view.actions[OPEN];
    assert!(open.freq > opens + 0.05, "{opens} -> {}", open.freq);
    let was = open.was.expect("what it was before the lock");
    assert!((was - opens).abs() < 1e-5, "{was} for {opens}");
    // the button never goes all-in: what the small blind did then was not solved
    assert!(view.actions[2].was.unwrap() < 1e-3);
    let answers = s.node_view(&[2]).unwrap().actions;
    assert!(answers.iter().all(|a| a.was.is_none()));

    // the lock costs the big blind far more than the target: that is what a
    // frozen seat's bleed counts, and what the gap of a solve must not
    s.set_table_keep(vec![false, false, true], vec![None; 3])
        .unwrap();
    let bleed = s.br_gaps()[BB];
    assert!(bleed > 5.0 * TARGET, "the lock costs {bleed}");
}

#[test]
fn a_range_lock_scales_the_solved_mixes() {
    let mut s = solved();
    let before = play(&s, &FACING_OPEN);
    let na = freqs(&s, &FACING_OPEN).len();
    let mut asked = vec![0.5 / (na - 1) as f32; na];
    asked[0] = 0.5;
    s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
    let locked = play(&s, &FACING_OPEN);
    assert!(close(&freqs(&s, &FACING_OPEN), &asked, 1e-3));
    // every hand keeps its shape: what it never did it still never does
    for class in 0..NUM_CLASSES {
        for (was, is) in hand(&before, class).iter().zip(hand(&locked, class)) {
            assert!(*was > 1e-6 || is < 1e-3, "class {class}: {was} -> {is}");
        }
    }
    let lock = &s.point_lock_list()[0];
    assert_eq!(
        (lock.spot.path.as_slice(), lock.seat),
        (&FACING_OPEN[..], BB)
    );
    assert_eq!((lock.kind, &lock.asked), (PointLockKind::Range, &asked));

    // with the other numbers a second lock starts from the solve again
    let once = {
        let mut s = solved();
        asked.rotate_left(1);
        s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
        play(&s, &FACING_OPEN)
    };
    s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
    assert_eq!(play(&s, &FACING_OPEN), once);
    assert_eq!(s.point_lock_list().len(), 1);
}

#[test]
fn least_ev_loss_gets_there_for_less() {
    let ev = |mode: &dyn Fn(Vec<f32>) -> LockMode| {
        let mut s = solved();
        let mut asked = freqs(&s, &FACING_OPEN);
        let na = asked.len();
        asked.iter_mut().for_each(|f| *f = 0.35 / (na - 1) as f32);
        asked[0] = 0.65;
        s.lock_spot(&FACING_OPEN, &mode(asked.clone())).unwrap();
        assert!(close(&freqs(&s, &FACING_OPEN), &asked, 5e-3));
        s.evs()[BB]
    };
    let unlocked = solved().evs()[BB];
    let scaled = ev(&|freqs| LockMode::Range { freqs });
    let least = ev(&|freqs| LockMode::Fit { freqs });
    assert!(
        scaled < least && least < unlocked,
        "{scaled} {least} {unlocked}"
    );
}

/// Scaling cannot bring in an action no hand takes; the lock must still give
/// what was typed, and say how: which hands take it is a guess.
#[test]
fn an_action_the_solve_never_plays_comes_in_by_least_loss() {
    let mut s = solved();
    let solved_freqs = freqs(&s, &[]);
    let never = solved_freqs.iter().position(|f| *f < 0.002).unwrap();
    let mut asked: Vec<f32> = solved_freqs.iter().map(|f| f * 0.8).collect();
    asked[never] = 1.0 - (asked.iter().sum::<f32>() - asked[never]);
    s.lock_spot(&[], &range(&asked)).unwrap();
    assert!(close(&freqs(&s, &[]), &asked, 5e-3), "{:?}", freqs(&s, &[]));
    let lock = &s.point_lock_list()[0];
    assert_eq!(lock.kind, PointLockKind::Fit);
    assert_eq!(lock.guessed, [never]);

    // no guess where the solve takes every action, nor for picked hands
    let na = freqs(&s, &FACING_OPEN).len();
    let even = vec![1.0 / na as f32; na];
    s.lock_spot(&FACING_OPEN, &LockMode::Fit { freqs: even })
        .unwrap();
    let all_in: Vec<f32> = (0..asked.len())
        .map(|a| (a == never) as u8 as f32)
        .collect();
    s.lock_spot(&[], &hands(&[("AA", &all_in)])).unwrap();
    assert!(s.point_lock_list().iter().all(|k| k.guessed.is_empty()));
}

#[test]
fn picked_hands_are_set_and_the_others_held() {
    let mut s = solved();
    let before = play(&s, &[]);
    let na = freqs(&s, &[]).len();
    let only = |a: usize| (0..na).map(|i| (i == a) as u8 as f32).collect::<Vec<_>>();
    let (deuce, kings) = (class_index(5, 0, false), class_index(11, 11, false));
    s.lock_spot(&[], &hands(&[("72o", &only(OPEN))])).unwrap();
    s.lock_spot(&[], &hands(&[("KK", &only(0))])).unwrap();
    let locked = play(&s, &[]);
    for class in 0..NUM_CLASSES {
        let expected = match class {
            c if c == deuce => only(OPEN),
            c if c == kings => only(0),
            c => hand(&before, c),
        };
        assert_eq!(hand(&locked, class), expected, "class {class}");
    }
    let lock = &s.point_lock_list()[0];
    assert_eq!(lock.kind, PointLockKind::Hands);
    assert_eq!(lock.hands, ["72o", "KK"]);
    assert!(s.lock_spot(&[], &hands(&[("K7", &only(0))])).is_err());

    // the whole range again: from the solve, without the two
    s.lock_spot(&[], &LockMode::Freeze).unwrap();
    assert_eq!(play(&s, &[]), before);
    assert!(s.point_lock_list()[0].hands.is_empty());
}

#[test]
fn a_lock_needs_a_solve_and_a_decision() {
    let mut s = game();
    let error = s.lock_spot(&FACING_OPEN, &range(&[1.0, 1.0, 1.0, 1.0]));
    assert!(error.unwrap_err().contains("solve first"));
    let mut s = solved();
    assert!(
        s.lock_spot(&[0, 0], &LockMode::Freeze).is_err(),
        "all folded"
    );
    assert!(s.lock_spot(&[], &range(&[0.0, 0.0, 0.0])).is_err());
    assert!(s.lock_spot(&[], &range(&[1.0])).is_err());
    assert!(s.point_lock_list().is_empty());
}

/// Taking a lock off shows what was solved there, however long the solve
/// went on with it, and the table has to adjust again.
#[test]
fn unlocking_goes_back_to_the_solved_play() {
    let mut s = solved();
    let before = play(&s, &FACING_OPEN);
    let na = freqs(&s, &FACING_OPEN).len();
    let mut asked = vec![0.0; na];
    asked[0] = 1.0;
    s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
    s.unlock_point(&FACING_OPEN).unwrap();
    assert!(
        !s.locks_moved(),
        "locked and unlocked: nothing to adjust to"
    );
    assert_eq!(s.iteration, solved().iteration);

    s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
    solve(&mut s);
    s.lock_spot(&[], &LockMode::Freeze).unwrap();
    assert_eq!(s.clear_point_locks(), 2);
    assert!(s.locks_moved());
    assert!(close(&play(&s, &FACING_OPEN), &before, 1e-4));
    let folds = freqs(&solved(), &FACING_OPEN)[0];
    solve(&mut s);
    assert!((freqs(&s, &FACING_OPEN)[0] - folds).abs() < 0.03);
    assert_eq!(s.node_view(&[]).unwrap().actions[0].was, None);
}

/// Ranges that a lock shaped are partly the user's own input: they never go
/// to the public pool, not even after the lock came off until the game is
/// solved without it. And Practice does not deal a decision that is locked.
#[test]
fn a_locked_game_is_not_shared_and_its_locks_not_practised() {
    let mut s = solved();
    let flop = [OPEN, 0, 1]; // the big blind calls the open
    let deal = |s: &PreflopSolver| {
        let mut rng = Rng::new(3);
        let dealt = (0..40).map(|_| s.deal_decision(Some(BB), PfSpot::Open, false, &mut rng));
        dealt
            .map(|d| d.unwrap().path)
            .filter(|p| *p == FACING_OPEN)
            .count()
    };
    s.share_situation(&flop).unwrap();
    assert!(deal(&s) > 0);
    s.lock_spot(&FACING_OPEN, &hands(&[("AA", &[1.0, 0.0, 0.0, 0.0])]))
        .unwrap();
    assert!(s.share_situation(&flop).is_err());
    assert_eq!(deal(&s), 0);
    solve(&mut s);
    s.unlock_point(&FACING_OPEN).unwrap();
    assert!(s.share_situation(&flop).is_err(), "solved with the lock");
    solve(&mut s);
    s.share_situation(&flop).unwrap();
    assert!(deal(&s) > 0);

    // the button has no other decision of this kind
    s.lock_spot(&[], &LockMode::Freeze).unwrap();
    let error = s
        .deal_decision(Some(BTN), PfSpot::First, false, &mut Rng::new(3))
        .err()
        .unwrap();
    assert!(error.contains("locked"), "{error}");
}

#[test]
fn a_saved_game_keeps_its_locks() {
    let mut s = solved();
    let na = freqs(&s, &FACING_OPEN).len();
    let asked = vec![1.0 / na as f32; na];
    s.lock_spot(&FACING_OPEN, &range(&asked)).unwrap();
    s.lock_spot(&[0], &hands(&[("AA", &[1.0, 0.0, 0.0])]))
        .unwrap();
    // the button never goes all-in by itself
    s.lock_spot(&[], &range(&[0.5, 0.4, 0.1])).unwrap();
    assert_eq!(s.point_lock_list()[0].guessed, [2]);
    let load = |path: &str| PreflopSolver::load_game(path, table());
    with_file(|path| {
        for solve_first in [false, true] {
            if solve_first {
                solve(&mut s);
            }
            s.save_game(path).unwrap();
            let l = load(path).unwrap();
            assert_eq!(l.locks_moved(), !solve_first);
            // plain yes, or nothing: other versions read it too
            let yes = serde_json::json!(true);
            header(path, |h| {
                assert_eq!(h.get("locks_moved"), (!solve_first).then_some(&yes));
            });
            let made = |s: &PreflopSolver| {
                let locks = s.point_lock_list().into_iter();
                locks
                    .map(|k| (k.spot.path, k.kind, k.asked, k.hands, k.guessed))
                    .collect::<Vec<_>>()
            };
            assert_eq!(made(&l), made(&s));
            assert_eq!(play(&l, &FACING_OPEN), play(&s, &FACING_OPEN));
        }

        // a save from before: the locks alone, and nothing said about them
        header(path, |h| {
            h.remove("lock_notes").unwrap();
            h.remove("point_hands").unwrap();
        });
        let l = load(path).unwrap();
        assert!(!l.locks_moved());
        assert!(l
            .point_lock_list()
            .iter()
            .all(|k| k.kind == PointLockKind::Policy));
        assert_eq!(play(&l, &FACING_OPEN), play(&s, &FACING_OPEN));

        // a pair of answers: this table's and that of the table behind HERO
        for moved in [true, false] {
            header(path, |h| {
                h.insert("locks_moved".into(), serde_json::json!([moved, false]));
            });
            assert_eq!(load(path).unwrap().locks_moved(), moved);
        }

        // a note no list of locks could show
        for (what, past_the_end) in [("hands", 169), ("guessed", 99)] {
            s.save_game(path).unwrap();
            header(path, |h| {
                h["lock_notes"][0][1][what] = serde_json::json!([past_the_end])
            });
            let error = load(path).err().unwrap();
            assert!(error.contains("lock"), "{error}");
        }
    });
}

/// Every change of the locks can be taken back and made again. Back at the
/// locks the game was solved with, there is nothing to adjust to.
#[test]
fn changes_of_the_locks_are_taken_back_and_made_again() {
    let mut s = solved();
    let mut fold = vec![0.0; freqs(&s, &FACING_OPEN).len()];
    fold[0] = 1.0;
    let mut call = vec![0.0; fold.len()];
    call[1] = 1.0;
    type Change<'a> = &'a dyn Fn(&mut PreflopSolver);
    let changes: [Change; 6] = [
        &|s| s.lock_spot(&FACING_OPEN, &range(&fold)).unwrap(),
        // over the lock that is there
        &|s| s.lock_spot(&FACING_OPEN, &hands(&[("AA", &call)])).unwrap(),
        &|s| s.lock_spot(&[], &LockMode::Freeze).unwrap(),
        &|s| assert_eq!(s.clear_point_locks(), 2),
        &|s| {
            s.lock_spot(&[0], &hands(&[("KK", &[1.0, 0.0, 0.0])]))
                .unwrap()
        },
        &|s| assert!(s.unlock_point(&[0]).unwrap()),
    ];
    let state = |s: &PreflopSolver| {
        let list = serde_json::to_value(s.point_lock_list()).unwrap();
        let plays = [&[][..], &[0], &FACING_OPEN].map(|path| play(s, path));
        (list, plays, s.locks_moved())
    };
    assert_eq!(s.lock_steps(), (false, false));
    assert!(!s.undo_locks() && !s.redo_locks());
    let mut states = vec![state(&s)];
    for change in changes {
        change(&mut s);
        states.push(state(&s));
        assert_eq!(s.lock_steps(), (true, false));
    }
    for round in 0..2 {
        for i in (0..changes.len()).rev() {
            assert!(s.undo_locks());
            assert!(state(&s) == states[i], "round {round}, back to {i}");
            assert_eq!(s.lock_steps(), (i > 0, true));
        }
        assert!(!s.undo_locks() && !s.locks_moved());
        for (i, then) in states.iter().enumerate().skip(1) {
            assert!(s.redo_locks());
            assert!(state(&s) == *then, "round {round}, on to {i}");
            assert_eq!(s.lock_steps(), (true, i < changes.len()));
        }
        assert!(!s.redo_locks());
    }

    // what changes nothing is no step, and leaves the ones there are
    s.undo_locks();
    s.lock_spot(&[0], &hands(&[("KK", &[1.0, 0.0, 0.0])]))
        .unwrap();
    assert!(!s.unlock_point(&FACING_OPEN).unwrap());
    assert_eq!(s.lock_steps(), (true, true));
    // a change of its own ends those that were taken back
    s.lock_spot(&[], &LockMode::Freeze).unwrap();
    assert_eq!(s.lock_steps(), (true, false));

    // solved with the locks: taking one back is a change to adjust to
    solve(&mut s);
    assert!(s.undo_locks() && s.locks_moved());
    assert!(s.redo_locks() && !s.locks_moved());
    // a save has the locks, not the steps to them
    let loaded = with_file(|path| {
        s.save_game(path).unwrap();
        PreflopSolver::load_game(path, table()).unwrap()
    });
    assert_eq!(loaded.point_lock_list().len(), 2);
    assert_eq!(loaded.lock_steps(), (false, false));
}

/// The hands set one by one also stand in a save as the original GTOpen notes
/// them, and are read from there when a lock says nothing else.
#[test]
fn hands_set_one_by_one_are_known_to_both_programs() {
    let mut s = solved();
    let fold = [1.0, 0.0, 0.0, 0.0];
    s.lock_spot(&FACING_OPEN, &hands(&[("AA", &fold), ("72o", &fold)]))
        .unwrap();
    s.lock_spot(&[], &LockMode::Freeze).unwrap();
    let locks = s.point_lock_list();
    let load = |path: &str| PreflopSolver::load_game(path, table());
    with_file(|path| {
        s.save_game(path).unwrap();
        let mut node = String::new();
        header(path, |h| {
            let hands = h["point_hands"].as_object().unwrap();
            assert_eq!(hands.len(), 1, "a lock held as solved has none");
            let (at, named) = hands.iter().next().unwrap();
            let aces = class_index(12, 12, false);
            let trash = class_index(5, 0, false);
            assert_eq!(*named, serde_json::json!([trash, aces]));
            node = at.clone();
            h.remove("lock_notes").unwrap();
        });
        let loaded = load(path).unwrap().point_lock_list();
        assert_eq!(loaded.len(), 2);
        for (was, is) in locks.iter().zip(loaded) {
            assert_eq!(was.spot.path, is.spot.path);
            let set = !was.hands.is_empty();
            let kind = [PointLockKind::Policy, PointLockKind::Hands][set as usize];
            assert_eq!(is.kind, kind);
            assert_eq!(is.hands, if set { vec!["72o", "AA"] } else { vec![] });
        }
        // hands there are none of, and a decision without a lock
        for (at, named) in [(node.as_str(), 169), ("1000000", 0)] {
            header(path, |h| {
                h["point_hands"] = serde_json::json!({ at: [named] });
            });
            let error = load(path).err().unwrap();
            assert!(error.contains("lock"), "{error}");
        }
    });
}

/// A strategy that is none is refused, and not shown or solved on with.
#[test]
fn a_save_with_broken_strategies_is_refused() {
    let mut s = solved();
    s.set_hero(Some(BTN)).unwrap();
    with_file(|path| {
        s.save_game(path).unwrap();
        let good = std::fs::read(path).unwrap();
        PreflopSolver::load_game(path, table()).unwrap();
        // behind the header: regrets and sums of the table, and then those of
        // the hero as it was solved before, each after its length
        let own = s.nodes.iter().filter(|n| n.actor as usize == BTN);
        let own = own.map(|n| n.actions.len()).sum::<usize>() * NUM_CLASSES;
        let all = s.nodes.iter().map(|n| n.actions.len()).sum::<usize>() * NUM_CLASSES;
        let end = good.len() - 2 * (8 + 4 * own);
        for (what, at) in [
            ("the first", end - 4 * all),
            ("the last", end - 4),
            ("the hero's last before", good.len() - 4),
        ] {
            for bad in [f32::NAN, f32::INFINITY, -1.0] {
                let mut bytes = good.clone();
                bytes[at..at + 4].copy_from_slice(&bad.to_le_bytes());
                std::fs::write(path, bytes).unwrap();
                let error = PreflopSolver::load_game(path, table()).err();
                let error = error.unwrap_or_else(|| panic!("{what} strategy with {bad}"));
                assert!(error.contains("damaged"), "{error}");
            }
        }
    });
}

/// In hero mode every other seat is held. Which ones the table holds of its
/// own is still known, and comes back with a save.
#[test]
fn seats_frozen_behind_hero_mode_are_known() {
    let mut s = solved();
    let frozen = [false, true, false];
    s.set_table(frozen.to_vec(), vec![None; 3]).unwrap();
    assert_eq!(s.table_frozen(), frozen);
    solve(&mut s);
    s.set_hero(Some(BB)).unwrap();
    let loaded = with_file(|path| {
        s.save_game(path).unwrap();
        PreflopSolver::load_game(path, table()).unwrap()
    });
    for mut s in [s, loaded] {
        assert_eq!(s.seat_frozen, [true, true, false]);
        assert_eq!(s.table_frozen(), frozen);
        s.set_hero(None).unwrap();
        assert_eq!(s.seat_frozen, frozen);
        assert_eq!(s.table_frozen(), frozen);
    }
}

/// Rewrite the JSON line a save starts with after its magic.
fn header(path: &str, edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) {
    let bytes = std::fs::read(path).unwrap();
    let magic = 1 + bytes.iter().position(|b| *b == b'\n').unwrap();
    let end = magic + bytes[magic..].iter().position(|b| *b == b'\n').unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&bytes[magic..end]).unwrap();
    edit(json.as_object_mut().unwrap());
    let line = serde_json::to_vec(&json).unwrap();
    std::fs::write(path, [&bytes[..magic], &line, &bytes[end..]].concat()).unwrap();
}

#[test]
fn a_lock_wins_over_a_player_model_and_a_frozen_seat() {
    let mut s = solved();
    let station = model(&s, BB, "Calling station");
    s.set_table(vec![false; 3], vec![None, None, station])
        .unwrap();
    solve(&mut s);
    let modeled = play(&s, &FACING_OPEN);
    let na = freqs(&s, &FACING_OPEN).len();
    let mut fold = vec![0.0; na];
    fold[0] = 1.0;
    s.lock_spot(&FACING_OPEN, &range(&fold)).unwrap();
    assert!(close(&freqs(&s, &FACING_OPEN), &fold, 1e-3));
    solve(&mut s);
    s.unlock_point(&FACING_OPEN).unwrap();
    assert_eq!(play(&s, &FACING_OPEN), modeled, "the model plays on");

    let mut s = solved();
    s.set_table(vec![false, false, true], vec![None; 3])
        .unwrap();
    let pinned = play(&s, &FACING_OPEN);
    s.lock_spot(&FACING_OPEN, &range(&fold)).unwrap();
    solve(&mut s);
    assert!(freqs(&s, &[])[OPEN] > 0.5, "steals from a blind that folds");
    s.unlock_point(&FACING_OPEN).unwrap();
    assert_eq!(play(&s, &FACING_OPEN), pinned, "frozen as solved");
}

/// In hero mode a lock on another seat changes who the hero plays against, a
/// lock on the hero's own spot what it may do. The table behind it has seen
/// neither.
#[test]
fn hero_mode_and_the_trust_dial_solve_around_locks() {
    let mut s = solved();
    let station = model(&s, BB, "Calling station");
    s.set_table(vec![false; 3], vec![None, None, station])
        .unwrap();
    solve(&mut s);
    s.set_hero(Some(BTN)).unwrap();
    solve(&mut s);
    let na = freqs(&s, &FACING_OPEN).len();
    let mut fold = vec![0.0; na];
    fold[0] = 1.0;
    let opens = freqs(&s, &[])[OPEN];
    s.lock_spot(&FACING_OPEN, &range(&fold)).unwrap();
    assert!(s.locks_moved());
    solve(&mut s);
    let wider = freqs(&s, &[])[OPEN];
    assert!(wider > opens + 0.05, "{opens} -> {wider}");

    // the hero's own spot: it opens 40% and no more, and that is no gap
    s.lock_spot(&[], &range(&[0.6, 0.4, 0.0])).unwrap();
    solve(&mut s);
    assert!(close(&freqs(&s, &[]), &[0.6, 0.4, 0.0], 1e-3));
    s.set_trust(Some(0.5)).unwrap();
    solve(&mut s);
    assert!(close(&freqs(&s, &[]), &[0.6, 0.4, 0.0], 1e-3));

    s.set_hero(None).unwrap();
    assert!(s.locks_moved(), "the table was solved without the locks");
    s.clear_point_locks();
    assert!(!s.locks_moved(), "and is as it was without them");
}

/// Hands a lock brings to later decisions play there as the solve would, not
/// at random, wherever the seat is held: hero mode, a frozen seat, one after
/// the other, a decision locked as solved or for some of its hands.
#[test]
fn hands_a_lock_brings_along_are_not_played_at_random() {
    let solved = deep();
    let opens = play(&solved, &[]);
    for size in [OPEN, OPEN + 1] {
        // the button's answer to the big blind's 3-bet, and what its actions
        // are worth against the others as solved
        let vs3bet = [size, 0, 2];
        let answer = play(&solved, &vs3bet);
        let values = solved.action_values(&vs3bet).unwrap();
        let freeze = |s: &mut PreflopSolver| {
            s.set_table(vec![true, false, false], vec![None; 3])
                .unwrap()
        };
        type Hold<'a> = &'a dyn Fn(&mut PreflopSolver);
        let hold: [(&str, Hold); 5] = [
            ("hero", &|s| s.set_hero(Some(BB)).unwrap()),
            ("frozen", &freeze),
            ("frozen, then hero", &|s| {
                freeze(s);
                s.iterate();
                s.set_hero(Some(BB)).unwrap();
            }),
            ("as solved", &|s| {
                s.lock_spot(&vs3bet, &LockMode::Freeze).unwrap()
            }),
            ("aces locked", &|s| {
                s.lock_spot(&vs3bet, &hands(&[("AA", &[0.0, 0.0, 1.0])]))
                    .unwrap()
            }),
        ];
        for (how, hold) in hold {
            let what = format!("open {size}, {how}");
            let mut s = deep();
            hold(&mut s);
            // most hands it folded now open to this size
            let mut wide = opens.clone();
            for h in 0..NUM_CLASSES {
                let more = 0.7 * wide[h];
                wide[h] -= more;
                wide[size * NUM_CLASSES + h] += more;
            }
            s.lock_point_strategy(&[], wide).unwrap();
            let now = play(&s, &vs3bet);
            let (mut new, mut lost) = (0.0, 0.0);
            for h in 0..NUM_CLASSES {
                let (was, plays) = (hand(&opens, h)[size], hand(&now, h));
                if was < 0.001 {
                    let ev = |a: usize| values[a * NUM_CLASSES + h].unwrap();
                    let best = (0..plays.len()).map(ev).fold(f32::MIN, f32::max);
                    let got: f32 = plays.iter().enumerate().map(|(a, p)| p * ev(a)).sum();
                    new += class_combos(h);
                    lost += class_combos(h) * (best - got);
                } else if was > 0.2 && how != "aces locked" {
                    // the hands that did get there play as they did
                    assert!(close(&plays, &hand(&answer, h), 1e-4), "{what}: {h}");
                }
            }
            let lost = lost / new;
            println!("{what}: the new hands lose {lost:.3} bb each");
            let most = if size == OPEN { 0.01 } else { 0.2 };
            assert!(lost < most, "{what}: the new hands lose {lost} bb each");
        }
    }
}

/// A decision that was locked all through the solve was never learned. A seat
/// that is held goes on there as it was locked, whichever way the lock goes.
#[test]
fn a_held_seat_goes_on_as_it_was_locked() {
    for undo in [false, true] {
        let mut s = game();
        // the button opens every hand
        let mut lock = vec![0.0; 3 * NUM_CLASSES];
        lock[OPEN * NUM_CLASSES..(OPEN + 1) * NUM_CLASSES].fill(1.0);
        s.lock_point_strategy(&[], lock.clone()).unwrap();
        (0..100).for_each(|_| s.iterate());
        s.set_hero(Some(BB)).unwrap();
        assert!(if undo {
            s.undo_locks()
        } else {
            s.unlock_point(&[]).unwrap()
        });
        assert!(close(&play(&s, &[]), &lock, 1e-6), "undo: {undo}");
    }
}

/// A decision locked once more after a solve is locked from the same play as
/// the first time: which hands hardly got there is still known.
#[test]
fn a_lock_set_again_after_a_solve_is_the_same() {
    let mut s = deep();
    let vs3bet = [OPEN, 0, 2];
    s.lock_spot(&vs3bet, &LockMode::Freeze).unwrap();
    let first = play(&s, &vs3bet);
    s.restart_after_locks();
    (0..20).for_each(|_| s.iterate());
    s.lock_spot(&vs3bet, &LockMode::Freeze).unwrap();
    assert!(close(&play(&s, &vs3bet), &first, 1e-3));
}

/// A lock keeps the average it was made from. That is no solve of the seat.
#[test]
fn a_lock_does_not_make_a_seat_solved() {
    let mut s = solved();
    s.lock_spot(&[OPEN, 0, 2], &LockMode::Freeze).unwrap();
    let station = model(&s, 1, "Calling station");
    let models = vec![None, station, None];
    s.set_table(vec![false; 3], models.clone()).unwrap();
    assert_eq!(s.iteration, 0);
    let e = s
        .set_table(vec![true, false, false], models.clone())
        .unwrap_err();
    assert!(e.contains("solve first"), "{e}");
    solve(&mut s);
    s.set_table(vec![true, false, false], models).unwrap();
}

/// A seat with a player model goes on as that plays when its lock is taken
/// off in hero mode, also once it is frozen as solved.
#[test]
fn a_lock_taken_off_in_hero_mode_is_gone() {
    let mut s = solved();
    let station = model(&s, BB, "Calling station");
    s.set_table(vec![false; 3], vec![None, None, station])
        .unwrap();
    solve(&mut s);
    let plays = freqs(&s, &FACING_OPEN);
    s.set_hero(Some(BTN)).unwrap();
    let mut fold = vec![0.0; plays.len()];
    fold[0] = 1.0;
    s.lock_spot(&FACING_OPEN, &range(&fold)).unwrap();
    s.unlock_point(&FACING_OPEN).unwrap();
    s.set_hero(None).unwrap();
    s.set_table(vec![false, false, true], vec![None; 3])
        .unwrap();
    let frozen = freqs(&s, &FACING_OPEN);
    assert!(close(&frozen, &plays, 1e-4), "{frozen:?}, was {plays:?}");
}

/// The table has adjusted to its locks once a round was run with them, and a
/// save knows which locks it was solved with.
#[test]
fn locks_count_as_learned_after_a_round() {
    let mut s = solved();
    s.lock_spot(&FACING_OPEN, &LockMode::Freeze).unwrap();
    // SOLVE, and STOP before a round was over
    assert!(s.restart_after_locks());
    assert!(s.locks_moved());
    let mut back = with_file(|path| {
        s.save_game(path).unwrap();
        PreflopSolver::load_game(path, table()).unwrap()
    });
    for s in [&mut s, &mut back] {
        assert!(s.locks_moved());
        s.unlock_point(&FACING_OPEN).unwrap();
        assert!(!s.locks_moved(), "it was solved without locks");
        s.lock_spot(&FACING_OPEN, &LockMode::Freeze).unwrap();
        assert!(s.restart_after_locks());
        s.iterate();
        assert!(!s.locks_moved());
        s.unlock_point(&FACING_OPEN).unwrap();
        assert!(s.locks_moved(), "now it was solved with one");
    }
}
