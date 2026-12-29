//! Preflop Lab hero mode's "trust the read" dial over HTTP: the dial
//! endpoint, the status mirror and the readout measured with the gaps.
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

use super::*;

fn app(state: &Arc<AppState>) -> Router {
    Router::new()
        .route("/api/preflop/solve", post(pf_solve))
        .route("/api/preflop/hero", post(pf_hero))
        .route("/api/preflop/trust", post(pf_trust))
        .route("/api/preflop/save", post(pf_save_game))
        .route("/api/preflop/load", post(pf_load_game))
        .with_state(state.clone())
}

async fn post_json(
    state: &Arc<AppState>,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app(state)
        .oneshot(
            Request::post(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let text = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)),
    )
}

fn hero_session() -> Arc<AppState> {
    static EQ: std::sync::OnceLock<Arc<solver::preflop::equity::EquityTable>> =
        std::sync::OnceLock::new();
    let eq = EQ
        .get_or_init(|| Arc::new(solver::preflop::equity::EquityTable::build(1000)))
        .clone();
    hero_session_on(eq)
}

/// 3-handed 20bb table, solved, SB a maniac and BB a calling station, BTN hero.
fn hero_session_on(eq: Arc<solver::preflop::equity::EquityTable>) -> Arc<AppState> {
    let cfg = serde_json::from_value(serde_json::json!({
        "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 20.0,
        "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 2, "add_allin": true,
        "limp": false, "realization": "raw"
    }))
    .unwrap();
    let mut s = solver::preflop::PreflopSolver::new(cfg, eq).unwrap();
    for _ in 0..150 {
        s.iterate();
    }
    let mut profiles = vec![None; 3];
    for (seat, name) in [(1, "Maniac"), (2, "Calling station")] {
        let stats = solver::preflop::archetypes()
            .into_iter()
            .find(|(n, _)| *n == name)
            .unwrap()
            .1;
        profiles[seat] = Some(s.generate_profile(seat, &stats, name).unwrap().0);
    }
    s.set_table(vec![false; 3], profiles).unwrap();
    for _ in 0..150 {
        s.iterate();
    }
    s.set_hero(Some(0)).unwrap();
    let mut status = PreflopStatus {
        state: "idle".into(),
        ..Default::default()
    };
    status.hero = s.hero;
    status.frozen = s.seat_frozen.clone();
    let state = Arc::new(AppState::default());
    *state.preflop.lock().unwrap() = Some(PreflopSession {
        solver: Arc::new(Mutex::new(s)),
        stop: Arc::new(AtomicBool::new(false)),
        abandon: Arc::new(AtomicBool::new(false)),
        status: Arc::new(Mutex::new(status)),
        worker: None,
    });
    state
}

async fn solve(state: &Arc<AppState>) -> PreflopStatus {
    solve_to(state, 0.0).await
}

async fn solve_to(state: &Arc<AppState>, target_gap: f64) -> PreflopStatus {
    let (code, out) = post_json(
        state,
        "/api/preflop/solve",
        serde_json::json!({"iterations": 300, "check_every": 100, "target_gap": target_gap}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{out}");
    let handle = state
        .preflop
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .worker
        .take()
        .unwrap();
    tokio::task::spawn_blocking(move || handle.join().unwrap())
        .await
        .unwrap();
    let (_, _, status) = pf_session(state).unwrap();
    let st = status.lock().unwrap().clone();
    assert_eq!(st.state, "done", "{}", st.error);
    st
}

fn status(state: &Arc<AppState>) -> PreflopStatus {
    pf_session(state).unwrap().2.lock().unwrap().clone()
}

#[tokio::test]
async fn preflop_trust_dial_sets_validates_and_reports() {
    let state = hero_session();
    for bad in [serde_json::json!(1.5), serde_json::json!(-0.2)] {
        let (code, out) = post_json(
            &state,
            "/api/preflop/trust",
            serde_json::json!({"trust": bad}),
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{out}");
    }
    let (code, out) = post_json(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.5}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{out}");
    assert_eq!(out["seats"], serde_json::json!([1, 2]));
    let st = status(&state);
    assert_eq!((st.trust, st.trust_seats.clone()), (Some(0.5), vec![1, 2]));
    let st = solve(&state).await;
    let r = st.trust_readout.expect("readout measured with the gaps");
    assert_eq!(r.trust, 0.5);
    assert_eq!(r.seats, vec![1, 2]);
    assert!(
        r.hero_ev_vs_mixture.is_finite()
            && r.hero_ev_vs_read.is_finite()
            && r.hero_ev_vs_adapting.is_finite()
    );
    assert_eq!(st.gaps.len(), 3);
    // a new level restarts the hero's average and drops the old readout
    let (code, _) = post_json(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.8}),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let st = status(&state);
    assert!(st.trust_readout.is_none() && st.accuracy_iteration.is_none());
    assert_eq!(pf_session(&state).unwrap().0.lock().unwrap().iteration, 0);
    // unset: plain hero mode, no readout after a solve
    let (code, _) = post_json(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": null}),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let st = solve(&state).await;
    assert!(st.trust.is_none() && st.trust_readout.is_none());
    // hero off: the dial has nothing to act on
    let (code, _) = post_json(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.5}),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let (code, out) = post_json(
        &state,
        "/api/preflop/hero",
        serde_json::json!({"seat": null}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{out}");
    let st = status(&state);
    assert_eq!(st.trust, Some(0.5));
    assert!(st.trust_seats.is_empty());
}

#[tokio::test]
async fn preflop_trust_dial_is_refused_mid_solve() {
    let state = hero_session();
    pf_session(&state).unwrap().2.lock().unwrap().state = "running".into();
    let (code, _) = post_json(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.5}),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert!(status(&state).trust.is_none());
}

#[tokio::test]
async fn pf_load_game_restores_the_trust_level_and_its_seats() {
    struct RemoveFile(std::path::PathBuf);
    impl Drop for RemoveFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_dir("saves/preflop");
            let _ = std::fs::remove_dir("saves");
        }
    }
    let state = hero_session();
    let (code, out) = post_json(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.5}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{out}");
    let solved = solve(&state).await;
    let _save_guard = crate::PF_SAVE_TEST_LOCK.lock().await;
    let save_name = format!("pf-trust-load-{}", std::process::id());
    let _cleanup = RemoveFile(pf_game_path(&save_name).unwrap());
    let (code, out) = post_json(
        &state,
        "/api/preflop/save",
        serde_json::json!({"name": &save_name}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{out}");

    let fresh = Arc::new(AppState::default());
    let (code, out) = post_json(
        &fresh,
        "/api/preflop/load",
        serde_json::json!({"name": &save_name}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{out}");
    let st = status(&fresh);
    assert_eq!(st.hero, Some(0));
    assert_eq!(
        st.trust_seats,
        vec![1, 2],
        "loaded hero-mode game with profiled opponents must populate trust_seats"
    );
    // the level comes back too, and the next solve goes on with it (issue 348)
    assert_eq!((st.trust, st.iteration), (Some(0.5), solved.iteration));
    let again = solve(&fresh).await;
    assert!(again.iteration > solved.iteration, "no new start");
    let (a, b) = (
        solved.trust_readout.unwrap(),
        again.trust_readout.expect("the readout is back"),
    );
    assert_eq!(b.trust, 0.5);
    assert!(
        (a.hero_ev_vs_read - b.hero_ev_vs_read).abs() < 0.01,
        "{a:?} vs {b:?}"
    );
}

/// SAVE and LOAD of a game with the dial at 50%, also after a restart.
#[test]
fn a_saved_game_keeps_the_dial() {
    crate::save_resume_tests::in_its_own_folder(
        "preflop_trust_tests::a_saved_game_keeps_the_dial_child",
    );
}

#[tokio::test]
#[ignore = "invoked by a_saved_game_keeps_the_dial"]
async fn a_saved_game_keeps_the_dial_child() {
    if std::env::var("GTO_SAVES_CHILD").as_deref() != Ok("1") {
        return;
    }
    // (with the equities a loaded game gets, not the rough ones of the others)
    let state = hero_session_on(preflop_equity());
    let ask = |state: &Arc<AppState>, path: &'static str, body: serde_json::Value| {
        let state = state.clone();
        async move {
            let (code, out) = post_json(&state, path, body).await;
            assert_eq!(code, StatusCode::OK, "{path}: {out}");
            out
        }
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} and {b}");
    ask(
        &state,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.5}),
    )
    .await;
    let st = solve(&state).await;
    let readout = st.trust_readout.clone().unwrap();
    let name = serde_json::json!({"name": "half"});
    ask(&state, "/api/preflop/save", name.clone()).await;

    let fresh = Arc::new(AppState::default());
    ask(&fresh, "/api/preflop/load", name.clone()).await;
    let back = status(&fresh);
    assert_eq!((back.trust, &back.trust_seats), (Some(0.5), &vec![1, 2]));
    assert_eq!(back.accuracy_iteration, Some(st.iteration));
    near(back.gap_total, st.gap_total);
    let r = back.trust_readout.unwrap();
    assert_eq!((r.trust, r.hero, &r.seats), (0.5, 0, &readout.seats));
    near(r.hero_ev_vs_read, readout.hero_ev_vs_read);
    near(r.hero_ev_vs_mixture, readout.hero_ev_vs_mixture);
    near(r.hero_ev_vs_adapting, readout.hero_ev_vs_adapting);
    // it is known as the save it came from, until the dial moves
    let saved_as = |state: &Arc<AppState>| {
        let state = state.clone();
        async move { pf_session_info(State(state)).await.unwrap().0["saved"].clone() }
    };
    assert_eq!(saved_as(&fresh).await, "half");

    // cut in the tables of the seats that adapt: refused, what is open stays
    let file = std::fs::read("saves/preflop/half.gtop").unwrap();
    std::fs::write("saves/preflop/cut.gtop", &file[..file.len() - 9]).unwrap();
    let open = pf_session(&fresh).unwrap().0;
    let (code, _) = post_json(
        &fresh,
        "/api/preflop/load",
        serde_json::json!({"name": "cut"}),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(Arc::ptr_eq(&pf_session(&fresh).unwrap().0, &open));

    // both go on alike, to the last bit
    let (a, b) = (solve(&state).await, solve(&fresh).await);
    assert_eq!(a.iteration, st.iteration + 300);
    assert_eq!(
        (a.iteration, &a.gaps, &a.evs),
        (b.iteration, &b.gaps, &b.evs)
    );
    let (x, y) = (a.trust_readout.unwrap(), b.trust_readout.unwrap());
    assert_eq!(x, y);
    ask(&fresh, "/api/preflop/load", name).await;
    ask(
        &fresh,
        "/api/preflop/trust",
        serde_json::json!({"trust": 0.7}),
    )
    .await;
    assert_eq!(saved_as(&fresh).await, serde_json::Value::Null);
}

/// The dial at 100% plays the same as no dial, and its check measures more
/// (the readout): what was measured without it is not the check it asks for.
#[tokio::test]
async fn the_dial_at_full_trust_is_measured_apart_from_no_dial() {
    let state = hero_session();
    let set = |value: Option<f32>| {
        post_json(
            &state,
            "/api/preflop/trust",
            serde_json::json!({ "trust": value }),
        )
    };
    for trust in [Some(1.0), None] {
        let before = solve_to(&state, 100.0).await;
        assert!(before.publication().converged);
        // sent again as it is, the dial changes nothing
        assert_eq!(set(before.trust).await.0, StatusCode::OK);
        assert!(status(&state).publication().converged);
        assert_eq!(set(trust).await.0, StatusCode::OK);
        let st = status(&state);
        assert_eq!(st.iteration, before.iteration);
        assert!(st.accuracy_iteration.is_none() && st.gaps.is_empty());
        assert!(st.publication().gap_total.is_none() && !st.publication().converged);
    }
}
