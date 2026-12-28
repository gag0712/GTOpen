//! Three players on the GPU this is built for, a graphics card's or a Mac's,
//! through the solve worker (`run`): which solves go there, what they leave,
//! and what STOP, locks and a GPU that gives up do.
use super::*;
use solver::{warm::WARM_CLOCK, LockMode};

const RANGES: [&str; 3] = [
    "AA,KK,QQ,JJ,99,AKs,KQs,QJs,JTs,T9s,98s,A5s",
    "QQ,JJ,TT,99,88,77,AQs,KJs,QJs,JTs,98s,A4s",
    "AA,QQ,TT,99,88,AKs,AQs,KQs,KJs,JTs,65s",
];
#[cfg(not(feature = "card"))]
const RIVER: &str = "Ks9d4c7h2s";
const TURN: &str = "Ks9d4c7h";
const FLOP: &str = "Ks9d4c";

fn solver_on(board: &str) -> Arc<Mutex<MwSolver>> {
    solver_for(board, None)
}

fn solver_for(board: &str, prizes: Option<serde_json::Value>) -> Arc<Mutex<MwSolver>> {
    let [bets, raises] = ["66", "a"].map(|t| parse_sizes(t).unwrap());
    let mut tree = MwTreeConfig::uniform(30.0, 90.0, &bets, &raises);
    tree.icm = prizes.map(|p| serde_json::from_value(p).unwrap());
    let spot = MwSpot::new(MwSpotConfig {
        board: board.into(),
        ranges: RANGES.map(String::from),
        tree,
        seats: None,
    })
    .unwrap();
    let solver = MwSolver::new(Arc::new(spot), Storage::Compressed);
    Arc::new(Mutex::new(solver))
}

/// A solve that runs, and what ends it.
struct Solve {
    status: Arc<Mutex<MwStatus>>,
    stop: Arc<AtomicBool>,
    discard: Arc<AtomicBool>,
    worker: std::thread::JoinHandle<Result<&'static str, String>>,
}

impl Solve {
    fn start(solver: &Arc<Mutex<MwSolver>>, engine: &str, target: f64, rounds: u32) -> Solve {
        let status = Arc::new(Mutex::new(MwStatus::default()));
        let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
        let req = SolveRequest {
            max_iterations: rounds,
            target_exploit_pct: target,
            check_every: None,
            engine: None,
            algorithm: None,
        };
        let (solver, st, engine) = (solver.clone(), status.clone(), engine.to_string());
        let ending = Ending::new(stop.clone(), discard.clone());
        let worker = std::thread::spawn(move || run(solver, ending, st, req, engine));
        Solve {
            status,
            stop,
            discard,
            worker,
        }
    }

    fn status(&self) -> MwStatus {
        lock_unpoisoned(&self.status).clone()
    }

    fn wait_for(&self, there: impl Fn(&MwStatus) -> bool) {
        while !there(&self.status()) {
            assert!(!self.worker.is_finished(), "it ended before that");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn end(self) -> (Result<&'static str, String>, MwStatus) {
        let end = self.worker.join().unwrap();
        let st = lock_unpoisoned(&self.status).clone();
        (end, st)
    }
}

/// The accuracy on show is that of the strategies the solve left.
fn assert_shown_is_real(solver: &Mutex<MwSolver>, st: &MwStatus) {
    let s = lock_unpoisoned(solver);
    assert_eq!(s.iteration, st.iteration);
    let real = s.progress(0.0).exploit_pct_pot;
    assert!(
        (real - st.exploit_pct).abs() < 0.02,
        "{} shown, really {real}",
        st.exploit_pct
    );
}

/// The memory told before a solve is what it took. A card's number has a
/// reserve in it.
fn assert_told_before(st: &MwStatus, told: f64) {
    let took = st.gpu_used_mb;
    let right = match cfg!(feature = "card") {
        true => took > 0.0 && took < told,
        false => (took / told - 1.0).abs() < 0.05,
    };
    assert!(right, "{told} MB told, {took} MB taken");
}

#[test]
fn a_turn_and_its_lock_solve_on_the_gpu() {
    let solver = solver_on(TURN);
    let info = tree_info(&lock_unpoisoned(&solver).spot, 0.0);
    assert!(info.gpu_available);
    let (end, st) = Solve::start(&solver, "auto", 0.3, 2000).end();
    assert_eq!(end, Ok("done"));
    assert!(st.gpu && st.gpu_note.is_empty(), "{}", st.gpu_note);
    assert!(st.exploit_pct <= 0.3);
    assert_eq!(st.shown_pct, Some(st.exploit_pct));
    assert_told_before(&st, info.vram_mb);
    assert_shown_is_real(&solver, &st);

    // a lock: from the last answer, on the GPU again
    let rounds = st.iteration;
    assert!(rounds > WARM_CLOCK, "too short for a warm start: {rounds}");
    let lock = |path: &[PathStep], mode| {
        let mut s = lock_unpoisoned(&solver);
        s.lock_node(path, mode, "x".into()).unwrap()
    };
    let freqs = vec![0.9, 0.1];
    lock(&[], LockMode::Range { freqs });
    let locked = lock_unpoisoned(&solver).average_strategy(0);
    let (end, st) = Solve::start(&solver, "auto", 0.2, 2000).end();
    assert_eq!(end, Ok("done"));
    assert!(st.gpu && st.gpu_note.is_empty(), "{}", st.gpu_note);
    assert!(st.exploit_pct <= 0.2 && st.iteration > WARM_CLOCK);
    assert_eq!(st.history[0].iteration % 10, 0);
    assert_shown_is_real(&solver, &st);
    assert_eq!(lock_unpoisoned(&solver).average_strategy(0), locked);

    // one that keeps a decision as it is played: the answer is still good, so
    // the solve goes on from its last round
    let rounds = st.iteration;
    lock(&[PathStep::Action { index: 0 }], LockMode::Freeze);
    let (end, st) = Solve::start(&solver, "gpu", 0.25, 2000).end();
    assert_eq!((end, st.gpu), (Ok("done"), true));
    assert!(st.iteration > rounds, "{} after {rounds}", st.iteration);
    assert_shown_is_real(&solver, &st);

    // and without them
    lock_unpoisoned(&solver).clear_all_locks();
    let (end, st) = Solve::start(&solver, "auto", 0.2, 2000).end();
    assert_eq!((end, st.gpu), (Ok("done"), true));
    assert!(st.exploit_pct <= 0.2);
    assert_shown_is_real(&solver, &st);
    assert_ne!(lock_unpoisoned(&solver).average_strategy(0), locked);
}

/// STOP before the first round with a new lock: the accuracy on show is that
/// with the lock, and the next solve still starts over for it.
#[test]
fn a_lock_right_before_stop_is_left_to_the_next_solve() {
    let solver = solver_on(TURN);
    let rounds = WARM_CLOCK + 30;
    let _ = Solve::start(&solver, "auto", 0.0, rounds).end();
    {
        let mut s = lock_unpoisoned(&solver);
        let freqs = vec![0.1, 0.9];
        s.lock_node(&[], LockMode::Range { freqs }, "x".into())
            .unwrap();
    }
    let solve = Solve::start(&solver, "auto", 0.0, 1000);
    solve.stop.store(true, Ordering::Relaxed);
    let (end, st) = solve.end();
    assert_eq!((end, st.iteration), (Ok("stopped"), rounds));
    // (a card that was stopped before it had the spot has measured nothing)
    if !cfg!(feature = "card") || !st.history.is_empty() {
        assert_shown_is_real(&solver, &st);
    }
    assert!(lock_unpoisoned(&solver).locks_moved());
    let (end, st) = Solve::start(&solver, "auto", 0.0, 10).end();
    assert_eq!((end, st.gpu), (Ok("done"), true));
    assert_eq!(st.iteration, WARM_CLOCK + 10);
    assert!(!lock_unpoisoned(&solver).locks_moved());
}

/// Tournament prizes with bounties solve there like chips.
#[test]
fn a_final_table_solves_on_the_gpu() {
    let solver = solver_for(
        TURN,
        Some(serde_json::json!({
            "payouts": [50, 30, 20], "others": [200, 75],
            "bounties": {"seats": [12, 3, 6], "elsewhere": 21, "paid": 0.5},
        })),
    );
    let info = tree_info(&lock_unpoisoned(&solver).spot, 0.0);
    assert!(info.gpu_available);
    let (end, st) = Solve::start(&solver, "auto", 0.2, 2000).end();
    assert_eq!(end, Ok("done"));
    assert!(st.gpu && st.gpu_note.is_empty(), "{}", st.gpu_note);
    assert!(st.exploit_pct <= 0.2);
    assert_told_before(&st, info.vram_mb);
    assert_shown_is_real(&solver, &st);
}

/// Small trees are the CPU's unless a Mac's GPU is asked for, and so is every
/// spot when the CPU is.
#[cfg(not(feature = "card"))]
#[test]
fn the_engine_asked_for_solves() {
    let river = solver_on(RIVER);
    let info = tree_info(&lock_unpoisoned(&river).spot, 0.0);
    assert!(!info.gpu_available && info.vram_mb == 0.0);
    for (solver, engine, gpu) in [
        (&river, "auto", false),
        (&river, "gpu", true),
        (&solver_on(TURN), "cpu", false),
    ] {
        let (end, st) = Solve::start(solver, engine, 0.0, 30).end();
        assert_eq!((end, st.gpu), (Ok("done"), gpu), "{engine}");
        assert!(st.gpu_note.is_empty(), "{}", st.gpu_note);
        assert_shown_is_real(solver, &st);
    }
}

/// STOP: the round under way is given up, and the accuracy of what is left is
/// measured. Before that Browse can read the solve, and it is known about how
/// long it still takes.
#[test]
fn stop_ends_a_flop_at_once() {
    let solver = solver_on(FLOP);
    let solve = Solve::start(&solver, "auto", 0.0, 1_000_000);
    solve.wait_for(|st| st.shown_pct.is_some() && st.ends.is_some());
    assert!(lock_unpoisoned(&solver).iteration > 0);
    let before = solve.status();
    assert!(before.gpu);
    solve.wait_for(|st| st.iteration > before.iteration + 3);
    let asked = Instant::now();
    solve.stop.store(true, Ordering::Relaxed);
    let (end, st) = solve.end();
    let took = asked.elapsed();
    println!("stopped after {} ms", took.as_millis());
    assert_eq!(end, Ok("stopped"));
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert_eq!(st.history.last().map(|h| h.iteration), Some(st.iteration));
    assert_shown_is_real(&solver, &st);
}

/// STOP that comes before a solve that goes on has begun a round: the answer is
/// the one from before then, and nothing is measured again.
#[test]
fn stop_before_a_round_leaves_the_accuracy_alone() {
    let solver = solver_on(TURN);
    let (end, had) = Solve::start(&solver, "auto", 0.0, 10).end();
    assert_eq!((end, had.gpu, had.iteration), (Ok("done"), true, 10));
    let status = Arc::new(Mutex::new(had.clone()));
    let [stop, discard] = [true, false].map(|asked| Arc::new(AtomicBool::new(asked)));
    let req = SolveRequest {
        max_iterations: 100,
        target_exploit_pct: 0.0,
        check_every: None,
        engine: None,
        algorithm: None,
    };
    let ending = Ending::new(stop, discard);
    let end = run(solver.clone(), ending, status.clone(), req, "auto".into());
    assert_eq!(end, Ok("stopped"));
    let st = lock_unpoisoned(&status);
    let checks = |st: &MwStatus| -> Vec<(u32, f64, f64)> {
        let check = |h: &MwHistoryPoint| (h.iteration, h.exploit_pct, h.elapsed_secs);
        st.history.iter().map(check).collect()
    };
    assert_eq!(checks(&st), checks(&had));
    assert_shown_is_real(&solver, &st);
}

/// STOP right after a round was copied for Browse, as every one is that takes a
/// second and more: the accuracy is measured once more all the same.
#[test]
fn stop_right_after_a_copy_still_measures_the_accuracy() {
    let solver = solver_on(TURN);
    let solve = Solve::start(&solver, "auto", 0.0, 100_000_000);
    solve.wait_for(|st| st.iteration > 0);
    // The copy waits for whoever browses. Once the solve stands still there,
    // STOP is pressed before it can go on.
    let browsing = lock_unpoisoned(&solver);
    let mut last = (solve.status().iteration, Instant::now());
    while last.1.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
        let round = solve.status().iteration;
        if round != last.0 {
            last = (round, Instant::now());
        }
    }
    solve.stop.store(true, Ordering::Relaxed);
    drop(browsing);
    let (end, st) = solve.end();
    assert_eq!(end, Ok("stopped"));
    assert!(st.gpu && st.iteration == last.0);
    assert_eq!(st.history.last().map(|h| h.iteration), Some(st.iteration));
    assert_shown_is_real(&solver, &st);
}

/// ... and in the round after that copy, made between two checks: what is left
/// has what that round changed by then, and so has the accuracy.
#[test]
fn stop_in_the_round_after_a_copy_counts_what_it_changed() {
    let solver = solver_on(FLOP);
    let copied = || lock_unpoisoned(&solver).iteration;
    let solve = Solve::start(&solver, "auto", 0.0, 1_000_000);
    solve.wait_for(|_| copied() % 10 != 0);
    let pace = solve.status().iters_per_sec;
    std::thread::sleep(Duration::from_secs_f64(0.7 / pace));
    solve.stop.store(true, Ordering::Relaxed);
    let (end, st) = solve.end();
    assert_eq!(end, Ok("stopped"));
    assert_eq!(st.history.last().map(|h| h.iteration), Some(st.iteration));
    assert_shown_is_real(&solver, &st);
}

/// Another spot takes its place: nothing is measured or copied any more.
#[test]
fn a_new_spot_ends_it_without_last_words() {
    let solver = solver_on(FLOP);
    let copied = || lock_unpoisoned(&solver).iteration;
    let solve = Solve::start(&solver, "auto", 0.0, 1_000_000);
    // a round past a copy for Browse: the next one is about a second away
    solve.wait_for(|_| copied() > 0);
    let shown = copied();
    solve.wait_for(|st| st.iteration > shown);
    solve.discard.store(true, Ordering::Relaxed);
    let (end, st) = solve.end();
    assert_eq!(end, Ok("stopped"));
    assert_eq!(copied(), shown);
    assert!(shown < st.iteration, "{shown} of {}", st.iteration);
}

/// What a Mac's GPU does not cover is solved on the CPU, which says why, or not
/// at all when the GPU was asked for.
#[cfg(not(feature = "card"))]
#[test]
fn what_the_gpu_leaves_goes_to_the_cpu() {
    let solver = solver_on(TURN);
    lock_unpoisoned(&solver).algo = Algorithm::PcfrPlus;
    let (end, st) = Solve::start(&solver, "auto", 0.0, 20).end();
    assert_eq!((end, st.gpu), (Ok("done"), false));
    assert_eq!(st.gpu_note, "on the CPU: pcfr+ runs on the CPU only");
    assert_eq!(st.iteration, 20);
    assert_shown_is_real(&solver, &st);
    let (end, _) = Solve::start(&solver, "gpu", 0.0, 20).end();
    let why = end.unwrap_err();
    assert!(why.starts_with("GPU solve unavailable: pcfr+"), "{why}");
    assert_eq!(lock_unpoisoned(&solver).iteration, 20);
}

/// Browse holds the solver when it reads the status (`answer_id`). A solve that
/// changes engines at that moment must not wait for it the other way round.
#[test]
fn browse_never_blocks_a_change_of_engine() {
    let solver = solver_on(TURN);
    lock_unpoisoned(&solver).algo = Algorithm::PcfrPlus;
    // It starts, finds that the GPU cannot do this and waits to say so ...
    let held = lock_unpoisoned(&solver);
    let solve = Solve::start(&solver, "auto", 0.0, 1);
    let status = lock_unpoisoned(&solve.status);
    drop(held);
    std::thread::sleep(Duration::from_millis(100));
    // ... and by the time it may, Browse has the solver and wants the status.
    let held = lock_unpoisoned(&solver);
    drop(status);
    std::thread::sleep(Duration::from_millis(100));
    let asked = Instant::now();
    while solve.status.try_lock().is_err() {
        let waits = asked.elapsed();
        assert!(waits < Duration::from_secs(5), "each waits for the other");
    }
    drop(held);
    assert_eq!(solve.end().0, Ok("done"));
}

/// A GPU that gives up on the way: the solve goes on from the last copy, and
/// what was measured since is not shown any more.
#[test]
fn a_solve_the_gpu_gave_up_counts_from_the_last_copy() {
    let checks = |rounds: &[u32]| -> Vec<MwHistoryPoint> {
        let point = |&iteration: &u32| MwHistoryPoint {
            iteration,
            exploit_pct: 100.0 / iteration as f64,
            elapsed_secs: 0.0,
        };
        rounds.iter().map(point).collect()
    };
    let running = || MwStatus {
        gpu: true,
        gpu_used_mb: 900.0,
        ends: Some(Instant::now()),
        iteration: 57,
        exploit_pct: 2.0,
        history: checks(&[10, 25, 50]),
        ..Default::default()
    };
    let mut st = running();
    back_to(&mut st, 0, 33);
    assert!(!st.gpu && st.gpu_used_mb == 0.0 && st.ends.is_none());
    assert_eq!((st.iteration, st.exploit_pct), (33, 4.0));
    assert_eq!(st.history.len(), 2);
    // ... from the very start, when nothing was copied yet
    let mut st = running();
    back_to(&mut st, 0, 0);
    assert_eq!((st.iteration, st.exploit_pct), (0, 0.0));
    assert!(st.history.is_empty());
    // nothing was measured either: back to the solve before this one, whose
    // accuracy is on show until the first check
    let mut st = running();
    (st.exploit_pct, st.history) = (0.7, Vec::new());
    back_to(&mut st, 40, 40);
    assert_eq!((st.iteration, st.exploit_pct), (40, 0.7));
}
