//! Solves on an Apple silicon GPU through the server: which go there, what
//! they leave, and how locks, trust and STOP reach a running one. (Solve
//! Postflop with three players: metal_three_tests.rs.)
use super::*;
use crate::resize::Of;
use solver::{warm::WARM_CLOCK, LockMode, PathStep, Storage};

const OOP: &str = "TT,99,88,77,AKs,AQs,AJs,KQs,QJs,JTs,T9s,98s,87s,AKo,AQo,KQo";
const IP: &str = "QQ,JJ,TT,99,88,AKs,AQs,AJs,KQs,QJs,JTs,T9s,98s,87s,AKo,AQo,KQo";

fn request(board: &str) -> SpotRequest {
    let street = || SizesRequest {
        bet: "50".into(),
        raise: "60".into(),
        donk: String::new(),
    };
    SpotRequest {
        board: board.into(),
        range_oop: OOP.into(),
        range_ip: IP.into(),
        starting_pot: 60.0,
        effective_stack: 200.0,
        rake_pct: 0.0,
        rake_cap: 0.0,
        allin_threshold: 67.0,
        add_allin: false,
        max_raises: 2,
        oop: (0..3).map(|_| street()).collect(),
        ip: (0..3).map(|_| street()).collect(),
        icm: None,
        positions: None,
    }
}

async fn build(state: &Arc<AppState>, board: &str) -> Arc<Mutex<Solver>> {
    let req = request(board);
    let _ = build_spot(State(state.clone()), Json(req)).await.unwrap();
    let guard = lock_unpoisoned(&state.session);
    guard.as_ref().unwrap().solver.clone()
}

async fn start(state: &Arc<AppState>, target: f64, rounds: u32) {
    let req = SolveRequest {
        max_iterations: rounds,
        target_exploit_pct: target,
        check_every: None,
        algorithm: None,
        trust: None,
        sweep: None,
    };
    let _ = start_solve(State(state.clone()), Json(req)).await.unwrap();
}

fn status(state: &Arc<AppState>) -> StatusInfo {
    lock_unpoisoned(&state.status).clone()
}

async fn pause() {
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
}

async fn end(state: &Arc<AppState>) -> StatusInfo {
    while status(state).state == "running" {
        pause().await;
    }
    status(state)
}

/// The accuracy on show is that of the strategies the solve left.
fn assert_shown_is_real(solver: &Arc<Mutex<Solver>>, st: &StatusInfo) {
    let s = lock_unpoisoned(solver);
    assert_eq!(s.iteration, st.iteration);
    let real = s.exploitability() / 60.0 * 100.0;
    assert!(
        (real - st.exploit_pct).abs() < 0.02,
        "{} shown, really {real}",
        st.exploit_pct
    );
}

fn bets_little(solver: &Arc<Mutex<Solver>>) {
    let freqs = vec![0.9, 0.1];
    lock_unpoisoned(solver)
        .lock_node(&[], LockMode::Range { freqs }, "x".into())
        .unwrap();
}

#[tokio::test]
async fn a_flop_and_its_lock_solve_on_the_gpu() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d").await;
    assert!(status(&state).tree.unwrap().gpu_available);
    start(&state, 0.5, 2000).await;
    let st = end(&state).await;
    assert!(st.gpu && st.gpu_note.is_empty(), "{}", st.gpu_note);
    assert_eq!(st.state, "done", "{}", st.error);
    assert!(st.exploit_pct <= 0.5);
    assert_shown_is_real(&solver, &st);

    // a lock: from the last answer, on the GPU again
    bets_little(&solver);
    start(&state, 0.2, 2000).await;
    let st = end(&state).await;
    assert!(st.gpu && st.state == "done", "{}", st.gpu_note);
    assert!(st.exploit_pct <= 0.2);
    assert_shown_is_real(&solver, &st);
    let s = lock_unpoisoned(&solver);
    assert!(s.node_view(&[]).unwrap().locked);
}

#[tokio::test]
async fn small_trees_stay_on_the_cpu() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d7h4c").await;
    assert!(!status(&state).tree.unwrap().gpu_available);
    start(&state, 0.3, 2000).await;
    let st = end(&state).await;
    assert!(!st.gpu && st.gpu_note.is_empty(), "{}", st.gpu_note);
    assert_shown_is_real(&solver, &st);
}

/// A lock set while the GPU solves: it picks it up and starts its averages
/// again. STOP then measures what it leaves.
#[tokio::test]
async fn a_running_solve_takes_a_lock_and_stops() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d").await;
    start(&state, 0.0, 1_000_000).await;
    while status(&state).iteration < 300 {
        pause().await;
    }
    assert!(status(&state).gpu);
    bets_little(&solver);
    let (_, lock_gen) = session_solver(&state).unwrap();
    lock_gen.fetch_add(1, Ordering::Relaxed);
    // the clock went back
    while status(&state).iteration >= 300 {
        pause().await;
    }
    while status(&state).iteration < WARM_CLOCK + 100 {
        pause().await;
    }
    let _ = stop_solve(State(state.clone())).await;
    let st = end(&state).await;
    assert!(st.gpu && st.state == "stopped", "{}", st.gpu_note);
    assert_shown_is_real(&solver, &st);
    let s = lock_unpoisoned(&solver);
    let view = s.node_view(&[]).unwrap();
    assert!(view.locked);
    let hand = view.players[0].hands.iter().find(|h| h.reach > 0.0);
    let bets = hand.unwrap().strategy.as_ref().unwrap()[1];
    assert!(bets < 0.9, "the lock holds: bets {bets}");
}

/// A lock and STOP within the same round: the accuracy on show is that of the
/// spot with the lock.
#[tokio::test]
async fn a_lock_right_before_stop_counts() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d").await;
    start(&state, 0.0, 1_000_000).await;
    while status(&state).iteration < WARM_CLOCK + 10 {
        pause().await;
    }
    let (_, lock_gen) = session_solver(&state).unwrap();
    let stop = lock_unpoisoned(&state.session)
        .as_ref()
        .unwrap()
        .stop
        .clone();
    bets_little(&solver);
    lock_gen.fetch_add(1, Ordering::Relaxed);
    stop.store(true, Ordering::Relaxed);
    let st = end(&state).await;
    assert!(st.gpu && st.state == "stopped", "{}", st.gpu_note);
    assert_shown_is_real(&solver, &st);
}

/// A lock set in the last round: the solve does not end without it.
#[tokio::test]
async fn a_lock_in_the_last_round_counts() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d").await;
    let rounds = WARM_CLOCK + 10;
    let req = SolveRequest {
        max_iterations: rounds,
        target_exploit_pct: 0.0,
        check_every: Some(rounds),
        algorithm: None,
        trust: None,
        sweep: None,
    };
    let _ = start_solve(State(state.clone()), Json(req)).await.unwrap();
    while status(&state).iteration + 1 < rounds {
        pause().await;
    }
    let (_, lock_gen) = session_solver(&state).unwrap();
    {
        // the only check, after the last round, waits for this
        let mut s = lock_unpoisoned(&solver);
        std::thread::sleep(std::time::Duration::from_millis(20));
        let freqs = vec![0.9, 0.1];
        s.lock_node(&[], LockMode::Range { freqs }, "x".into())
            .unwrap();
        lock_gen.fetch_add(1, Ordering::Relaxed);
    }
    let st = end(&state).await;
    assert!(st.gpu && st.state == "done", "{}", st.gpu_note);
    assert_shown_is_real(&solver, &st);
}

/// Trust in a player model below 100% is the CPU's: a running solve goes on
/// there, and says so.
#[tokio::test]
async fn trust_moves_a_running_solve_to_the_cpu() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d").await;
    // a player model starts from a solve
    start(&state, 1.0, 2000).await;
    let first = end(&state).await.iteration;
    start(&state, 0.0, 1_000_000).await;
    while status(&state).iteration < first + 20 {
        pause().await;
    }
    assert!(status(&state).gpu);
    let stats: solver::query::PostflopStats = serde_json::from_value(serde_json::json!({
        "cbet": [0.6, 0.5, 0.4], "fold_to_bet": [0.5, 0.4, 0.4], "raise_bet": 0.1, "donk": 0.1
    }))
    .unwrap();
    {
        let mut s = lock_unpoisoned(&solver);
        s.lock_profile_context(1, &stats, None, None).unwrap();
        s.set_trust(Some(0.5)).unwrap();
    }
    let (_, lock_gen) = session_solver(&state).unwrap();
    lock_gen.fetch_add(1, Ordering::Relaxed);
    while status(&state).gpu {
        pause().await;
    }
    assert!(status(&state).gpu_note.contains("CPU"));
    let moved = status(&state).iteration;
    while status(&state).iteration < moved + 3 {
        pause().await;
    }
    let _ = stop_solve(State(state.clone())).await;
    let st = end(&state).await;
    assert_eq!(st.state, "stopped", "{}", st.error);
    assert_shown_is_real(&solver, &st);
}

/// Reports, with and without a player model to answer.
#[test]
fn reports_solve_on_the_gpu() {
    let villain: ReportVillain = serde_json::from_value(serde_json::json!({
        "player": 1, "name": "X", "aggressor": 1,
        "stats": {
            "cbet": [75.0, 60.0, 50.0], "fold_to_bet": [30.0, 30.0, 30.0],
            "raise_bet": 3.0, "donk": 10.0, "bet_size": "min"
        }
    }))
    .unwrap();
    let stop = AtomicBool::new(false);
    for villain in [None, Some(&villain)] {
        let b = solve_board(
            &stop,
            &request("KsQs2d"),
            "KsQs2d",
            villain,
            400,
            0.5,
            StoragePolicy::Fixed(Storage::Compressed),
            4000.0,
            None,
            false,
            None,
            None,
        )
        .unwrap_or_else(|_| panic!("board solve failed"));
        assert_eq!(b.engine, "gpu");
        assert!(b.exploit_pct <= 0.5, "{}", b.exploit_pct);
        assert!(b.adapt_exploit_pct.is_none_or(|e| e <= 0.5));
    }
}

/// SOLVE CLOSER and OTHER BET SIZES from a flop decision: the GPU gets there as
/// the CPU does, and leaves the solver alone when it is told to end.
#[tokio::test]
async fn a_decision_is_solved_on_on_the_gpu() {
    let state = Arc::new(AppState::default());
    let solver = build(&state, "KsQs2d").await;
    start(&state, 1.0, 2000).await;
    end(&state).await;
    let act = |index| PathStep::Action { index };
    // the first player checks, the second bets
    let branch = lock_unpoisoned(&solver).branch_at(&[act(0), act(1)]);
    let branch = Arc::new(branch.unwrap());
    let make = || Of::Two(branch.solver(branch.spot(None, None).unwrap(), Storage::Compressed));

    let (mut gpu, last) = (make(), std::cell::Cell::new((0, 0.0)));
    let watch = |pct: f64, _| {
        last.set((last.get().0 + 1, pct));
        true
    };
    let done = metal::branch_solve(&mut gpu, branch.pot, 0.1, 1000, &|| true, &watch);
    assert_eq!(done, Some(true));
    let Of::Two(gpu) = gpu else { unreachable!() };
    let (checks, shown) = last.get();
    let real = gpu.gap() / branch.pot * 100.0;
    assert!(checks > 1 && shown <= 0.1, "{checks} checks, {shown}");
    assert!((real - shown).abs() < 0.02, "{shown} shown, really {real}");
    assert!(gpu.solver.iteration > 20 && gpu.solver.iteration <= 1000);

    let mut told = make();
    let done = metal::branch_solve(&mut told, branch.pot, 0.1, 1000, &|| false, &watch);
    let Of::Two(told) = told else { unreachable!() };
    assert_eq!((done, told.solver.iteration), (Some(false), 0));

    // a river decision is the CPU's
    let river = build(&state, "KsQs2d7h4c").await;
    start(&state, 0.5, 2000).await;
    end(&state).await;
    let branch = Arc::new(lock_unpoisoned(&river).branch_at(&[act(0)]).unwrap());
    let mut small = Of::Two(branch.solver(branch.spot(None, None).unwrap(), Storage::Compressed));
    let done = metal::branch_solve(&mut small, branch.pot, 0.1, 1000, &|| true, &watch);
    let Of::Two(small) = small else {
        unreachable!()
    };
    assert_eq!((done, small.solver.iteration), (None, 0));
}

/// A flop of a three-player report, and one that is stopped.
#[test]
fn a_three_player_report_solves_on_the_gpu() {
    let spot = serde_json::json!({
        "board": "", "ranges": ["AA,QQ,99,AKs,KQs,QJs", "JJ,TT,88,AQs,KJs,JTs", "KK,TT,77,AJs,KTs,T9s"],
        "starting_pot": 9.0, "stacks": [20.0, 24.0, 20.0], "max_raises": 1,
        "sizes": [{"bet": "50", "raise": ""}, {"bet": "50", "raise": ""}, {"bet": "a", "raise": ""}],
    });
    let spot: multiway_api::MwSpotRequest = serde_json::from_value(spot).unwrap();
    let (stop, two) = (AtomicBool::new(false), request("KsQs2d"));
    let job = BoardJob {
        stop: &stop,
        spot: &two,
        villain: None,
        max_iterations: 400,
        target: 0.5,
        storage: StoragePolicy::Fixed(Storage::Compressed),
        cap_mb: 4000.0,
        lines_dir: None,
        why: false,
        share: None,
        batch: None,
    };
    let set_up =
        || three_reports::set_up(&job, &spot, "KsQs2d").unwrap_or_else(|_| panic!("no tree"));
    let played = three_reports::play(&job, set_up()).unwrap_or_else(|_| panic!("no solve"));
    let b = three_reports::read(&job, "KsQs2d", played).unwrap_or_else(|_| panic!("no answer"));
    assert_eq!(b.engine, "gpu");
    assert!(
        b.exploit_pct <= 0.5 && b.iterations < 400,
        "{}",
        b.exploit_pct
    );
    assert!(b.n_lines > 0 && b.players.len() == 3);
    let ready = set_up();
    stop.store(true, Ordering::Relaxed);
    let end = three_reports::play(&job, ready);
    assert!(matches!(end, Err(BoardErr::Stopped)));
}
