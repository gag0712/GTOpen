//! "Trust the read" over HTTP: the dial endpoint, the trust sweep on
//! /api/solve, and the trust option of vs-villain reports.
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

use super::*;

/// A small river spot (fast on the CPU) with ranges wide enough for a
/// profile to matter.
fn spot_body() -> serde_json::Value {
    serde_json::json!({
        "board": "Ks7h2d3c4s",
        "range_oop": "QQ,JJ,TT,99,AhKh,AsKs,87s,A5s",
        "range_ip": "AA,KK,AQs,JTs,T9s,65s",
        "starting_pot": 60.0,
        "effective_stack": 300.0,
        "oop": [
            {"bet": "75", "raise": "100", "donk": ""},
            {"bet": "75", "raise": "100", "donk": ""},
            {"bet": "75", "raise": "100", "donk": ""}
        ],
        "ip": [
            {"bet": "75", "raise": "100", "donk": ""},
            {"bet": "75", "raise": "100", "donk": ""},
            {"bet": "75", "raise": "100", "donk": ""}
        ]
    })
}

/// A villain who barrels too much and folds too much.
fn stats() -> serde_json::Value {
    serde_json::json!({
        "cbet": [80.0, 70.0, 70.0], "fold_to_bet": [70.0, 70.0, 70.0],
        "raise_bet": 5.0, "donk": 5.0, "bet_size": "min"
    })
}

fn app(state: &Arc<AppState>) -> Router {
    Router::new()
        .route("/api/spot", post(build_spot))
        .route("/api/solve", post(start_solve))
        .route("/api/trust", post(set_trust))
        .route(
            "/api/profile_locks",
            post(profile_locks).delete(profile_locks_clear),
        )
        .route("/api/reports/run", post(report_run))
        .route("/api/node", post(get_node))
        .route("/api/save", post(save_solve))
        .route("/api/load", post(load_solve))
        .route("/api/kept", post(kept::keep))
        .route("/api/kept/node", post(kept::node))
        .with_state(state.clone())
}

async fn post_json(
    app: Router,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .oneshot(
            Request::post(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)),
    )
}

/// Start a solve and wait for its worker to finish.
async fn solve(state: &Arc<AppState>, body: serde_json::Value) -> StatusInfo {
    let (status, out) = post_json(app(state), "/api/solve", body).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    let handle = lock_unpoisoned(&state.session)
        .as_mut()
        .unwrap()
        .worker
        .take()
        .unwrap();
    tokio::task::spawn_blocking(move || handle.join().unwrap())
        .await
        .unwrap();
    let st = lock_unpoisoned(&state.status).clone();
    assert_eq!(st.state, "done", "{}", st.error);
    st
}

async fn locked_session() -> Arc<AppState> {
    let state = Arc::new(AppState::default());
    let (status, out) = post_json(app(&state), "/api/spot", spot_body()).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    solve(
        &state,
        serde_json::json!({"max_iterations": 200, "target_exploit_pct": 0.05}),
    )
    .await;
    let (status, out) = post_json(
        app(&state),
        "/api/profile_locks",
        serde_json::json!({"player": 1, "stats": stats(), "aggressor": 1, "name": "Barreler"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert!(out["locked"].as_u64().unwrap() > 0, "{out}");
    state
}

#[tokio::test]
async fn trust_sweep_records_one_readout_per_level() {
    let state = locked_session().await;
    let st = solve(
        &state,
        serde_json::json!({"max_iterations": 400, "target_exploit_pct": 0.05, "sweep": [1.0, 0.5, 0.0]}),
    )
    .await;
    let sweep = st.trust_sweep.expect("sweep in the status");
    assert!(!sweep.running);
    assert_eq!(sweep.current, 3);
    let trusts: Vec<f64> = sweep.points.iter().map(|p| p.readout.trust).collect();
    assert_eq!(trusts, vec![1.0, 0.5, 0.0]);
    assert_eq!(st.trust, Some(0.0));
    for p in &sweep.points {
        assert!(p.iterations > 0 && p.iterations <= 400, "{}", p.iterations);
        assert_eq!(p.readout.villain, 1);
    }
    // less trust: less EV against the read, less for a best-responding villain
    let (full, none) = (&sweep.points[0].readout, &sweep.points[2].readout);
    assert!(
        full.hero_ev_vs_read > none.hero_ev_vs_read + 0.1,
        "{} vs {}",
        full.hero_ev_vs_read,
        none.hero_ev_vs_read
    );
    assert!(
        full.villain_best_response_ev > none.villain_best_response_ev + 0.1,
        "{} vs {}",
        full.villain_best_response_ev,
        none.villain_best_response_ev
    );
    // the status readout is the last level's
    assert_eq!(st.trust_readout.unwrap().trust, 0.0);
    // and the solver ends at the last level
    let s = lock_unpoisoned(&state.session)
        .as_ref()
        .unwrap()
        .solver
        .clone();
    assert_eq!(lock_unpoisoned(&s).trust(), Some(0.0));
    // a plain solve keeps the curve (pick a level, then RE-SOLVE) ...
    let st = solve(
        &state,
        serde_json::json!({"max_iterations": 400, "target_exploit_pct": 0.05, "trust": 0.5}),
    )
    .await;
    assert_eq!(st.trust_sweep.unwrap().points.len(), 3);
    // ... and a lock edit drops it: it described the old read
    let response = app(&state)
        .oneshot(
            Request::delete("/api/profile_locks")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(lock_unpoisoned(&state.status).trust_sweep.is_none());
}

#[tokio::test]
async fn trust_dial_endpoint_sets_validates_and_resolves() {
    let state = locked_session().await;
    for bad in [serde_json::json!(1.5), serde_json::json!(-0.1)] {
        let (status, out) =
            post_json(app(&state), "/api/trust", serde_json::json!({"trust": bad})).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{out}");
    }
    let (status, out) =
        post_json(app(&state), "/api/trust", serde_json::json!({"trust": 0.8})).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["villain"], 1);
    assert_eq!(lock_unpoisoned(&state.status).trust, Some(0.8));
    let st = solve(
        &state,
        serde_json::json!({"max_iterations": 400, "target_exploit_pct": 0.05}),
    )
    .await;
    let r = st.trust_readout.expect("readout after a solve with a read");
    assert!((r.trust - 0.8).abs() < 1e-6);
    assert!(r.hero_worst_case_ev.is_some(), "no rake: zero-sum");
    // a trust on the solve request wins over the dial
    let st = solve(
        &state,
        serde_json::json!({"max_iterations": 400, "target_exploit_pct": 0.05, "trust": 0.3}),
    )
    .await;
    assert!((st.trust_readout.unwrap().trust - 0.3).abs() < 1e-6);
    assert_eq!(st.trust, Some(0.3));
    // unset: full trust again
    let (status, _) = post_json(
        app(&state),
        "/api/trust",
        serde_json::json!({"trust": null}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let st = solve(
        &state,
        serde_json::json!({"max_iterations": 400, "target_exploit_pct": 0.05}),
    )
    .await;
    assert_eq!(st.trust_readout.unwrap().trust, 1.0);
    // locks changing under the readout clear it
    let response = app(&state)
        .oneshot(
            Request::delete("/api/profile_locks")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(lock_unpoisoned(&state.status).trust_readout.is_none());
}

/// A new level starts the averages again, but nobody has played the locks that
/// were set before it.
#[tokio::test]
async fn a_trust_level_does_not_make_a_lock_solved() {
    let state = locked_session().await;
    let trust = |level: f32| {
        let level = serde_json::json!({"trust": level});
        post_json(app(&state), "/api/trust", level)
    };
    let moved = || {
        let (solver, _) = session_solver(&state).unwrap();
        let history = lock_unpoisoned(&solver).lock_history();
        history.locks_moved
    };
    assert!(moved(), "the model has not been played yet");
    assert_eq!(trust(0.5).await.0, StatusCode::OK);
    assert!(moved());
    solve(&state, serde_json::json!({"max_iterations": 5})).await;
    assert!(!moved());
    assert_eq!(trust(0.8).await.0, StatusCode::OK);
    assert!(!moved(), "no lock has changed since");
}

/// STOP before the first round with a new trust level, which has emptied the
/// averages: one round is played, so that the solve ends with an answer.
#[tokio::test]
async fn stop_right_after_a_trust_level_keeps_the_solve() {
    let state = locked_session().await;
    let (solver, _) = session_solver(&state).unwrap();
    let base = {
        let mut s = lock_unpoisoned(&solver);
        s.set_trust(Some(0.5)).unwrap();
        s.iteration
    };
    let req: SolveRequest = serde_json::from_value(serde_json::json!({})).unwrap();
    cpu_solve_loop(&solver, &AtomicBool::new(true), &state, &req, base);
    let st = lock_unpoisoned(&state.status).clone();
    assert_eq!((st.state.as_str(), st.iteration), ("stopped", 1));
    let s = lock_unpoisoned(&solver);
    let real = s.exploitability();
    assert_eq!((s.iteration, st.exploit_chips), (1, real));
    // what every action as often would give away
    let mut nothing = Solver::new(s.spot.clone());
    nothing.iteration = 1;
    let blank = nothing.exploitability();
    assert!(
        real < blank / 4.0,
        "{real} of the pot's 60, {blank} at random"
    );
}

#[tokio::test]
async fn trust_sweep_needs_a_profile_and_valid_levels() {
    let state = Arc::new(AppState::default());
    let (status, _) = post_json(app(&state), "/api/spot", spot_body()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, out) =
        post_json(app(&state), "/api/solve", serde_json::json!({"sweep": []})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(out.as_str().unwrap().contains("profile"), "{out}");
    let state = locked_session().await;
    let (status, out) = post_json(
        app(&state),
        "/api/solve",
        serde_json::json!({"sweep": [1.0, 2.0]}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{out}");
    assert!(lock_unpoisoned(&state.status).trust_sweep.is_none());
}

#[tokio::test]
async fn report_villain_trust_is_validated() {
    let state = Arc::new(AppState::default());
    let villain =
        serde_json::json!({"player": 1, "name": "Barreler", "stats": stats(), "trust": 1.5});
    let (status, out) = post_json(
        app(&state),
        "/api/reports/run",
        serde_json::json!({"name": "unit-trust-check", "spot": spot_body(), "villain": villain}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{out}");
    assert!(out.as_str().unwrap().contains("trust"), "{out}");
    assert!(!lock_unpoisoned(&state.report).running);
}

#[test]
fn report_villain_trust_round_trips_and_stays_optional() {
    let v: ReportVillain =
        serde_json::from_value(serde_json::json!({"player": 1, "name": "X", "stats": stats()}))
            .unwrap();
    assert!(v.trust.is_none());
    assert!(
        serde_json::to_value(&v).unwrap().get("trust").is_none(),
        "old reports keep their shape"
    );
    let v: ReportVillain = serde_json::from_value(
        serde_json::json!({"player": 1, "name": "X", "stats": stats(), "trust": 0.7}),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&v).unwrap()["trust"],
        serde_json::json!(0.7f32)
    );
}

#[test]
fn board_solve_reports_what_the_dial_bought() {
    let spot: SpotRequest = serde_json::from_value(spot_body()).unwrap();
    let villain: ReportVillain = serde_json::from_value(
        serde_json::json!({"player": 1, "name": "X", "stats": stats(), "aggressor": 1, "trust": 0.5}),
    )
    .unwrap();
    let stop = AtomicBool::new(false);
    let b = solve_board(
        &stop,
        &spot,
        "Ks7h2d3c4s",
        Some(&villain),
        400,
        0.05,
        StoragePolicy::Fixed(Storage::F32),
        4000.0,
        None,
        false,
        None,
        None,
    )
    .unwrap_or_else(|_| panic!("board solve failed"));
    let t = &b.villain_lock["trust"];
    assert_eq!(t["trust"], 0.5);
    assert!(t["hero_ev_vs_read"].as_f64().is_some(), "{t}");
}

/// SAVE and LOAD of a solve with the dial at 50%.
#[test]
fn a_save_keeps_the_dial() {
    crate::save_resume_tests::in_its_own_folder("trust_tests::a_save_keeps_the_dial_child");
}

#[tokio::test]
#[ignore = "invoked by a_save_keeps_the_dial"]
async fn a_save_keeps_the_dial_child() {
    if std::env::var("GTO_SAVES_CHILD").as_deref() != Ok("1") {
        return;
    }
    let state = locked_session().await;
    let ask = |path: &'static str, body: serde_json::Value| {
        let app = app(&state);
        async move {
            let (status, out) = post_json(app, path, body).await;
            assert_eq!(status, StatusCode::OK, "{path}: {out}");
            out
        }
    };
    let named = |name: &str| serde_json::json!({ "name": name });
    let shown = || lock_unpoisoned(&state.status).clone();
    let open = || {
        let session = lock_unpoisoned(&state.session);
        session.as_ref().unwrap().solver.clone()
    };
    // what a player does at the first decision, all hands
    let root = |view: &serde_json::Value| -> Vec<f64> {
        let hands = view["players"][0]["hands"].as_array().unwrap();
        (hands.iter())
            .flat_map(|h| h["strategy"].as_array().unwrap().clone())
            .map(|x| x.as_f64().unwrap())
            .collect()
    };
    let at_root = serde_json::json!({ "path": [] });
    let near = |a: f64, b: f64, by: f64| assert!((a - b).abs() < by, "{a} and {b}");

    let half = serde_json::json!({"max_iterations": 300, "target_exploit_pct": 0.05, "trust": 0.5});
    let st = solve(&state, half).await;
    let readout = st.trust_readout.clone().unwrap();
    let play = root(&ask("/api/node", at_root.clone()).await);
    ask("/api/save", named("half")).await;
    lock_unpoisoned(&open()).save("saves/full.gto").unwrap();

    for (name, by) in [("half", 0.02), ("full", 1e-6)] {
        // GTOpen was used for something else, then the save is opened
        ask("/api/spot", spot_body()).await;
        assert_eq!(shown().trust, None);
        ask("/api/load", named(name)).await;
        let back = shown();
        assert_eq!(
            (back.state.as_str(), back.iteration),
            ("done", st.iteration)
        );
        assert_eq!(back.trust, Some(0.5));
        let is = root(&ask("/api/node", at_root.clone()).await);
        assert_eq!(is.len(), play.len());
        is.iter().zip(&play).for_each(|(a, b)| near(*a, *b, by));
        // the full kind has no room for what was measured
        if name == "half" {
            let r = back.trust_readout.unwrap();
            near(r.hero_ev_vs_read, readout.hero_ev_vs_read, 1e-9);
            near(
                r.villain_best_response_ev,
                readout.villain_best_response_ev,
                1e-9,
            );
            near(back.exploit_pct, st.exploit_pct, 1e-9);
            assert_eq!(back.history.len(), 1);
        }
    }

    // the solve kept beside it, from the page or from the disk, is the same game
    ask("/api/load", named("half")).await;
    for from_disk in [false, true] {
        let what = match from_disk {
            true => serde_json::json!({"save": "half"}),
            false => serde_json::json!({}),
        };
        let about = ask("/api/kept", what).await;
        near(about["exploit_pct"].as_f64().unwrap(), st.exploit_pct, 1e-9);
        let at = ask("/api/kept/node", at_root.clone()).await;
        assert_eq!(at["differences"], serde_json::json!([]));
        assert_eq!(at["unchanged"], !from_disk, "{at}");
        assert_eq!(at["view"].is_object(), from_disk, "{at}");
    }

    // a file that was cut short is refused, and what is open stays
    let before = open();
    let whole = |name: &str| std::fs::read(format!("saves/{name}.gto")).unwrap();
    for name in ["half", "full"] {
        let file = whole(name);
        std::fs::write("saves/cut.gto", &file[..file.len() - 9]).unwrap();
        let (code, out) = post_json(app(&state), "/api/load", named("cut")).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{name}: {out}");
        assert!(Arc::ptr_eq(&open(), &before));
        assert_eq!(shown().trust, Some(0.5));
    }
    // and so is one that says something impossible
    let file = whole("full");
    let end = 10 + file[10..].iter().position(|&b| b == b'\n').unwrap();
    for (field, value) in [
        ("trust", serde_json::json!(2.0)),
        ("free_villain", serde_json::json!(0)),
        ("trust", serde_json::Value::Null),
    ] {
        let mut header: serde_json::Value = serde_json::from_slice(&file[10..end]).unwrap();
        assert!(!header[field].is_null(), "{field}");
        if value.is_null() {
            // without a level at all the file must not open at 100%
            header["free_villain"] = serde_json::Value::Null;
        }
        header[field] = value;
        let header = header.to_string();
        let bad = [&file[..10], header.as_bytes(), &file[end..]].concat();
        std::fs::write("saves/bad.gto", bad).unwrap();
        let (code, out) = post_json(app(&state), "/api/load", named("bad")).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{field}: {out}");
        assert!(Arc::ptr_eq(&open(), &before), "{field}");
    }

    // SOLVE goes on from there, still with the dial
    let on = solve(
        &state,
        serde_json::json!({"max_iterations": 50, "target_exploit_pct": 0.0}),
    )
    .await;
    assert_eq!(on.iteration, st.iteration + 50);
    let r = on.trust_readout.clone().unwrap();
    assert_eq!(r.trust, 0.5);
    near(r.hero_ev_vs_read, readout.hero_ev_vs_read, 0.3);
    assert!(on.exploit_pct < st.exploit_pct * 1.5, "{}", on.exploit_pct);

    // stopped later on, the line on screen is that of the solve before: the
    // save has how accurate it is, not what the level buys
    lock_unpoisoned(&state.status).state = "stopped".into();
    ask("/api/save", named("stopped")).await;
    ask("/api/load", named("stopped")).await;
    let back = shown();
    assert_eq!(back.trust, Some(0.5));
    assert!(back.trust_readout.is_none() && back.exploit_pct > 0.0);

    // another level, not solved yet: neither
    ask("/api/trust", serde_json::json!({"trust": 0.8})).await;
    let at = ask("/api/kept/node", at_root).await;
    let differs = serde_json::json!(["trust the read 80%, was 50%"]);
    assert_eq!(at["differences"], differs);
    ask("/api/save", named("moved")).await;
    ask("/api/load", named("moved")).await;
    let back = shown();
    assert_eq!((back.trust, back.iteration), (Some(0.8), 0));
    assert!(back.trust_readout.is_none() && back.history.is_empty());

    // and at 100% nothing of it but the level
    ask("/api/trust", serde_json::json!({"trust": 1.0})).await;
    ask("/api/save", named("full trust")).await;
    assert!(whole("full trust").starts_with(b"GTOSOLVER\n"));
    ask("/api/load", named("full trust")).await;
    assert_eq!(shown().trust, Some(1.0));
}

/// The memory a save needs is counted with the villain who learns.
#[test]
fn the_look_at_a_save_counts_the_learning_villain() {
    let spot: SpotRequest = serde_json::from_value(spot_body()).unwrap();
    let mut s = Solver::new(Arc::new(Spot::new(spot.to_spot_config().unwrap()).unwrap()));
    for _ in 0..20 {
        s.iterate();
    }
    let stats = serde_json::from_value(stats()).unwrap();
    s.lock_profile(1, &stats, Some(1)).unwrap();
    s.set_trust(Some(0.5)).unwrap();
    s.iterate();
    let path = std::env::temp_dir().join(format!("gtopen-trust-peek-{}.gto", std::process::id()));
    let file = path.to_str().unwrap();
    for small in [true, false] {
        if small {
            s.save_small(file, None).unwrap();
        } else {
            s.save(file).unwrap();
        }
        for storage in [Storage::F32, Storage::Compressed] {
            let save = peek_save(file, 1000.0, storage).unwrap();
            assert_eq!(save.trust.as_ref().unwrap().level, 0.5);
            let loaded = Solver::load_with_storage(file, storage).unwrap();
            assert_eq!(
                save.arena_bytes(storage),
                loaded.arena_bytes(),
                "{storage:?}"
            );
        }
    }
    std::fs::remove_file(path).unwrap();
}
