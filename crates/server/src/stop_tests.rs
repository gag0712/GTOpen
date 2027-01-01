//! Postflop STOP: the exploitability shown for a stopped solve is measured on
//! the strategies it stops with, not carried over from an earlier check.
use super::*;

fn session() -> (Arc<AppState>, Arc<Mutex<Solver>>) {
    let config: SpotConfig = serde_json::from_str(r#"{
        "board":"QcJc9c3d2d", "range_oop":"AA,KK,QQ,JJ,AcKc,8h7h,7s6s", "range_ip":"QQ,TT,99,AdKd,KhTh,6d5d",
        "tree":{"starting_pot":100.0,"effective_stack":100.0,
            "oop":[{},{},{"bet":[{"PotPct":50.0},{"PotPct":100.0}]}],"ip":[{},{},{"bet":[{"PotPct":75.0}]}]}
    }"#).unwrap();
    let solver = Arc::new(Mutex::new(Solver::new(Arc::new(
        Spot::new(config).unwrap(),
    ))));
    let state = Arc::new(AppState::default());
    install_session(
        &state,
        Session {
            solver: solver.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            worker: None,
            lock_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        },
        StatusInfo {
            state: "ready".into(),
            ..Default::default()
        },
    );
    // installing replaced nothing that was running; a real solve start clears this too
    state.discard_solve.store(false, Ordering::Relaxed);
    (state, solver)
}

/// Start a solve that never ends by itself (no check ever comes due) and wait for some iterations.
async fn solve_until(state: &Arc<AppState>, iterations: u32) {
    let req = SolveRequest {
        max_iterations: 100_000_000,
        target_exploit_pct: 0.0,
        check_every: Some(100_000_000),
        algorithm: None,
        trust: None,
        sweep: None,
    };
    let _ = start_solve(State(state.clone()), Json(req)).await.unwrap();
    while lock_unpoisoned(&state.status).iteration < iterations {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn stop_measures_what_the_solve_leaves() {
    let (state, solver) = session();
    solve_until(&state, 20).await;
    assert!(
        lock_unpoisoned(&state.status).history.is_empty(),
        "no check has run"
    );
    let _ = stop_solve(State(state.clone())).await;
    let st = lock_unpoisoned(&state.status).clone();
    assert_eq!(st.state, "stopped", "{}", st.error);
    let s = lock_unpoisoned(&solver);
    assert!(s.iteration >= 20);
    assert_eq!(st.iteration, s.iteration);
    let last = st.history.last().expect("measured at the stop");
    assert_eq!(last.iteration, s.iteration);
    let e = s.exploitability();
    assert!(e > 0.0);
    // a graphics card measures in single precision
    let tolerance = if cfg!(feature = "card") {
        1e-3 * e.max(1.0)
    } else {
        1e-9
    };
    assert!(
        (st.exploit_chips - e).abs() < tolerance,
        "{} vs {e}",
        st.exploit_chips
    );
    assert!(
        (st.exploit_pct - st.exploit_chips / 100.0 * 100.0).abs() < 1e-9,
        "percent of the 100 pot"
    );
    assert!((last.exploit_pct - st.exploit_pct).abs() < 1e-12);
}

/// A lock that comes between the last accuracy check and STOP, before any round
/// with it: the number on show is that of the spot with the lock, and the
/// restart is left to the next SOLVE.
#[test]
fn a_lock_right_before_stop_counts() {
    let (state, solver) = session();
    let (rounds, without) = {
        let mut s = lock_unpoisoned(&solver);
        (0..60).for_each(|_| s.iterate());
        let without = s.exploitability();
        let freqs = vec![0.1, 0.8, 0.1];
        s.lock_node(&[], solver::LockMode::Range { freqs }, "x".into())
            .unwrap();
        (s.iteration, without)
    };
    lock_unpoisoned(&state.status).history.push(HistoryPoint {
        iteration: rounds,
        exploit_pct: without,
    });
    let req: SolveRequest = serde_json::from_value(serde_json::json!({})).unwrap();
    cpu_solve_loop(&solver, &AtomicBool::new(true), &state, &req, rounds);
    let st = lock_unpoisoned(&state.status).clone();
    let s = lock_unpoisoned(&solver);
    assert_eq!((st.state.as_str(), st.iteration), ("stopped", rounds));
    assert_eq!(
        (s.iteration, st.exploit_chips),
        (rounds, s.exploitability())
    );
    assert!(
        st.exploit_chips > without + 1.0,
        "{} with the lock, {without} without",
        st.exploit_chips
    );
    assert_eq!(st.history.len(), 1);
    assert!(s.locks_moved(), "the next solve restarts");
    assert!(s.lock_history().locks_moved, "and the page says so");
}

/// A request can wait for the solver, which SAVE has until its file is
/// written. When another spot is opened meanwhile, the request is refused, and
/// it leaves the new one alone.
#[tokio::test]
async fn what_was_asked_of_a_spot_is_not_done_to_the_next_one() {
    type Reply = Result<Json<serde_json::Value>, ApiError>;
    type Ask = fn(State<Arc<AppState>>) -> std::pin::Pin<Box<dyn Future<Output = Reply> + Send>>;
    fn json<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Json<T> {
        Json(serde_json::from_value(v).unwrap())
    }
    let asks: [(&str, Ask); 6] = [
        ("solve", |app| {
            Box::pin(start_solve(app, json(serde_json::json!({}))))
        }),
        ("lock", |app| {
            let lock = serde_json::json!({"path": [], "mode": {"kind": "freeze"}});
            Box::pin(lock_node(app, json(lock)))
        }),
        ("fit", |app| {
            let fit = serde_json::json!({"path": [], "freqs": [0.5, 0.25, 0.25]});
            Box::pin(start_fit(app, json(fit)))
        }),
        ("clear", |app| Box::pin(clear_locks(app))),
        ("undo", |app| Box::pin(lock_undo(app))),
        ("trust", |app| {
            Box::pin(set_trust(app, json(serde_json::json!({"trust": 0.5}))))
        }),
    ];
    for (what, ask) in asks {
        let (state, solver) = session();
        {
            let mut s = lock_unpoisoned(&solver);
            (0..3).for_each(|_| s.iterate());
            s.record_lock_edit(|s| {
                let mode = solver::LockMode::Freeze;
                s.lock_node(&[], mode, "x".into())?;
                Ok(((), "x".into()))
            })
            .unwrap();
        }
        let (written, saving) = std::sync::mpsc::channel::<()>();
        let (its, (has_it, had)) = (solver.clone(), std::sync::mpsc::channel());
        let save = std::thread::spawn(move || {
            let _file = lock_unpoisoned(&its);
            has_it.send(()).unwrap();
            saving.recv().unwrap();
        });
        had.recv().unwrap();
        let asked = tokio::spawn(ask(State(state.clone())));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!asked.is_finished(), "{what} waits for the solver");
        let (other, _) = session();
        let next = lock_unpoisoned(&other.session).take().unwrap();
        let status = StatusInfo {
            state: "ready".into(),
            trust: Some(0.3),
            ..Default::default()
        };
        install_session(&state, next, status);
        written.send(()).unwrap();
        save.join().unwrap();
        let refused = asked.await.unwrap().unwrap_err();
        assert_eq!(refused, why::conflict(OTHER_SPOT), "{what}");
        let st = lock_unpoisoned(&state.status);
        assert_eq!((st.state.as_str(), st.trust), ("ready", Some(0.3)));
        assert!(st.solves == 0 && st.fits.is_empty(), "{what}");
        let open = lock_unpoisoned(&state.session);
        assert!(open.as_ref().unwrap().worker.is_none(), "{what}");
    }
}

#[test]
fn no_last_measurement_when_it_would_be_wasted() {
    let (state, _) = session();
    assert!(!measure_at_stop(&state, 0), "nothing solved");
    assert!(measure_at_stop(&state, 37));
    // the number on show already belongs to this iteration
    lock_unpoisoned(&state.status).history.push(HistoryPoint {
        iteration: 37,
        exploit_pct: 1.5,
    });
    assert!(!measure_at_stop(&state, 37));
    assert!(measure_at_stop(&state, 41));
    // the session is being replaced: nobody will read it
    state.discard_solve.store(true, Ordering::Relaxed);
    assert!(!measure_at_stop(&state, 41));
}

#[tokio::test]
async fn replacing_the_session_marks_the_solve_as_discarded() {
    let (state, _) = session();
    solve_until(&state, 5).await;
    assert!(!state.discard_solve.load(Ordering::Relaxed));
    let st = state.clone();
    tokio::task::spawn_blocking(move || stop_current(&st, true))
        .await
        .unwrap();
    assert!(state.discard_solve.load(Ordering::Relaxed));
    assert!(lock_unpoisoned(&state.session).is_none());
}

/// A solve that is at its last accuracy check until `end` is told, and its stop flag.
fn last_check(
    state: &AppState,
    then: impl FnOnce() + Send + 'static,
) -> (std::sync::mpsc::Sender<()>, Arc<AtomicBool>) {
    let (end, ended) = std::sync::mpsc::channel::<()>();
    let mut open = lock_unpoisoned(&state.session);
    let session = open.as_mut().unwrap();
    session.stop.store(false, Ordering::Relaxed);
    session.worker = Some(std::thread::spawn(move || {
        ended.recv().unwrap();
        then();
    }));
    (end, session.stop.clone())
}

fn wait_for(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// STOP waits for the solve to end, and so does what replaces the spot. Every
/// request takes the session for a moment on one of the few threads that
/// answer the page, so it has to be free all that time.
#[test]
fn the_session_is_free_while_a_solve_is_waited_for() {
    let (state, _) = session();
    for goes in [false, true] {
        let (end, stop) = last_check(&state, || ());
        std::thread::scope(|s| {
            let stopping = s.spawn(|| stop_current(&state, goes).is_some());
            wait_for(&stop);
            let free = (0..500).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(2));
                state.session.try_lock().is_ok()
            });
            let waits = !stopping.is_finished();
            end.send(()).unwrap();
            assert!(free, "the session is held until the solve has ended");
            assert!(waits, "the end of the solve was not waited for");
            assert_eq!(stopping.join().unwrap(), goes);
        });
    }
}

/// A new spot waits for the end of a solve that somebody else is stopping: it
/// still writes into the status they share.
#[test]
fn a_new_spot_waits_for_a_solve_that_is_being_stopped() {
    let (state, solver) = session();
    let its = state.clone();
    let (end, stop) = last_check(&state, move || {
        lock_unpoisoned(&its.status).state = "stopped".into();
    });
    let new = Session {
        solver,
        stop: Arc::new(AtomicBool::new(false)),
        worker: None,
        lock_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
    };
    let ready = StatusInfo {
        state: "ready".into(),
        ..Default::default()
    };
    std::thread::scope(|s| {
        s.spawn(|| stop_current(&state, false));
        wait_for(&stop);
        let opening = s.spawn(|| install_session(&state, new, ready));
        std::thread::sleep(std::time::Duration::from_millis(100));
        let waits = !opening.is_finished();
        end.send(()).unwrap();
        assert!(
            waits,
            "the new spot moved in beside a solve that still runs"
        );
    });
    assert_eq!(lock_unpoisoned(&state.status).state, "ready");
}
