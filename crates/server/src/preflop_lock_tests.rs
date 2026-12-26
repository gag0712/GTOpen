//! Locks on one preflop spot over HTTP: the ways to lock, the list of locks in
//! the replies, unlocking, and the solve that starts over around them.
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;

/// The big blind against a button open: BTN raises, SB folds.
const FACING_OPEN: [usize; 2] = [1, 0];

async fn post_json(state: &Arc<AppState>, path: &str, body: Value) -> (StatusCode, Value) {
    let app = Router::new()
        .route("/api/preflop/solve", post(pf_solve))
        .route("/api/preflop/node", post(pf_node))
        .route("/api/preflop/lock", post(pf_lock))
        .route("/api/preflop/unlock", post(pf_unlock))
        .route("/api/preflop/locks/clear", post(pf_clear_locks))
        .with_state(state.clone());
    let request = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

/// `post_json` for a request that must work.
async fn ok(state: &Arc<AppState>, path: &str, body: Value) -> Value {
    let (status, out) = post_json(state, path, body).await;
    assert_eq!(status, StatusCode::OK, "{path}: {out}");
    out
}

/// 3-handed 20bb table after 200 rounds.
fn session() -> Arc<AppState> {
    static EQ: std::sync::OnceLock<Arc<solver::preflop::equity::EquityTable>> =
        std::sync::OnceLock::new();
    let eq = EQ
        .get_or_init(|| Arc::new(solver::preflop::equity::EquityTable::build(1000)))
        .clone();
    let cfg = serde_json::from_value(json!({
        "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 20.0,
        "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 2, "add_allin": true,
        "limp": false, "realization": "raw"
    }))
    .unwrap();
    let mut s = solver::preflop::PreflopSolver::new(cfg, eq).unwrap();
    for _ in 0..200 {
        s.iterate();
    }
    let status = PreflopStatus {
        state: "done".into(),
        iteration: s.iteration,
        accuracy_iteration: Some(s.iteration),
        ..Default::default()
    };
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

fn status(state: &Arc<AppState>) -> PreflopStatus {
    pf_session(state).unwrap().2.lock().unwrap().clone()
}

async fn solve(state: &Arc<AppState>, rounds: u32) -> PreflopStatus {
    solve_to(state, rounds, 0.0).await
}

/// `rounds` more, with one accuracy check at the end.
async fn solve_to(state: &Arc<AppState>, rounds: u32, target: f64) -> PreflopStatus {
    let body = json!({"iterations": rounds, "check_every": rounds, "target_gap": target});
    ok(state, "/api/preflop/solve", body).await;
    let handle = {
        let mut session = state.preflop.lock().unwrap();
        session.as_mut().unwrap().worker.take().unwrap()
    };
    tokio::task::spawn_blocking(move || handle.join().unwrap())
        .await
        .unwrap();
    let st = status(state);
    assert_eq!(st.state, "done", "{}", st.error);
    st
}

/// How often each action is taken where `path` leads.
async fn freqs(state: &Arc<AppState>, path: &[usize]) -> Vec<f64> {
    let view = ok(state, "/api/preflop/node", json!({ "path": path })).await;
    let actions = view["actions"].as_array().unwrap();
    actions
        .iter()
        .map(|a| a["freq"].as_f64().unwrap())
        .collect()
}

#[tokio::test]
async fn a_lock_is_listed_solved_around_and_taken_off() {
    let state = session();
    let opens = freqs(&state, &[]).await[1];
    let actions = freqs(&state, &FACING_OPEN).await.len();
    let mut asked = vec![0.0; actions];
    asked[0] = 1.0;
    let out = ok(
        &state,
        "/api/preflop/lock",
        json!({"path": FACING_OPEN, "mode": {"kind": "range", "freqs": asked}}),
    )
    .await;
    assert_eq!(out["locks_moved"], true);
    let lock = &out["locks"][0];
    assert_eq!(lock["path"], json!(FACING_OPEN));
    assert_eq!((&lock["seat"], &lock["kind"]), (&json!(2), &json!("range")));
    let decision = lock["history"].as_array().unwrap().last().unwrap();
    assert!((decision["actions"][0]["freq"].as_f64().unwrap() - 1.0).abs() < 1e-3);
    let st = status(&state);
    assert_eq!((st.iteration, st.accuracy_iteration), (200, None));

    // the solve counts from a few rounds again, and the button steals
    let st = solve(&state, 100).await;
    assert_eq!(st.iteration, 120);
    assert_eq!(st.accuracy_iteration, Some(120));
    let view = ok(&state, "/api/preflop/node", json!({"path": []})).await;
    assert_eq!(view["locks_moved"], false);
    assert_eq!(view["locks"].as_array().unwrap().len(), 1);
    let open = &view["actions"][1];
    assert!(
        open["freq"].as_f64().unwrap() > opens + 0.05,
        "{opens} -> {open}"
    );
    assert!((open["was"].as_f64().unwrap() - opens).abs() < 1e-5);
    assert_eq!(
        solve(&state, 100).await.iteration,
        220,
        "goes on without a change"
    );

    // freezing two more, then one off, then the rest
    for path in [&[][..], &[0]] {
        let body = json!({"path": path, "mode": {"kind": "freeze"}});
        ok(&state, "/api/preflop/lock", body).await;
    }
    let out = ok(&state, "/api/preflop/unlock", json!({"path": FACING_OPEN})).await;
    assert_eq!(out["removed"], true);
    let kinds = |out: &Value| -> Vec<(Value, Value)> {
        let locks = out["locks"].as_array().unwrap().iter();
        locks
            .map(|l| (l["path"].clone(), l["kind"].clone()))
            .collect()
    };
    assert_eq!(
        kinds(&out),
        [(json!([]), json!("freeze")), (json!([0]), json!("freeze"))]
    );
    let out = ok(&state, "/api/preflop/unlock", json!({"path": FACING_OPEN})).await;
    assert_eq!(out["removed"], false);
    let out = ok(&state, "/api/preflop/locks/clear", json!({})).await;
    assert_eq!((&out["removed"], &out["locks"]), (&json!(2), &json!([])));
    assert_eq!(out["locks_moved"], true);
}

/// A lock with next to nothing to relearn does not send the solve back to round
/// 20, one that changes the game does, and so does taking that one off again.
#[tokio::test]
async fn a_lock_the_old_answer_survives_goes_on_from_it() {
    let state = session();
    let target = 1.5 * status_gap(&solve(&state, 100).await);
    let lock = |mode: Value| json!({"path": FACING_OPEN, "mode": mode});
    let freeze = lock(json!({"kind": "freeze"}));
    ok(&state, "/api/preflop/lock", freeze).await;
    let st = solve_to(&state, 20, target).await;
    assert_eq!((st.iteration, &*st.stop_reason), (320, "target_reached"));
    let view = ok(&state, "/api/preflop/node", json!({"path": []})).await;
    assert_eq!(view["locks_moved"], false);

    // the big blind folds everything to the button's open
    let mut fold = vec![0.0; freqs(&state, &FACING_OPEN).await.len()];
    fold[0] = 1.0;
    let fold = lock(json!({"kind": "range", "freqs": fold}));
    ok(&state, "/api/preflop/lock", fold).await;
    let st = solve_to(&state, 10, target).await;
    assert_eq!((st.iteration, &*st.stop_reason), (30, "iteration_limit"));
    let body = json!({"path": FACING_OPEN});
    ok(&state, "/api/preflop/unlock", body).await;
    assert_eq!(solve_to(&state, 10, target).await.iteration, 30);
}

/// What was measured at the end of a solve, in bb.
fn status_gap(st: &PreflopStatus) -> f64 {
    assert!(st.accuracy_iteration == Some(st.iteration) && st.gap_total > 0.0);
    st.gap_total
}

/// STOP while the solve looks at its old answer: nothing has taken up the lock
/// yet, so the next solve does.
#[tokio::test]
async fn a_stop_before_the_locks_are_taken_up_leaves_them_to_the_next_solve() {
    let state = session();
    let body = json!({"path": FACING_OPEN, "mode": {"kind": "freeze"}});
    ok(&state, "/api/preflop/lock", body).await;
    let (solver, _, status) = pf_session(&state).unwrap();
    let mut s = solver.lock().unwrap();
    pf_take_up_locks(&mut s, &status, &AtomicBool::new(true), 100.0);
    assert!(s.locks_moved());
    assert_eq!(s.iteration, 200);
    pf_take_up_locks(&mut s, &status, &AtomicBool::new(false), 100.0);
    assert!(!s.locks_moved());
    assert_eq!(s.iteration, 200);
}

/// The first way to lock, hand by hand with a policy, or as solved by saying
/// nothing.
#[tokio::test]
async fn locks_without_a_mode_work_as_before() {
    let state = session();
    let policy = json!({"call": vec![1.0; 169], "raise": vec![0.0; 169], "jam": vec![0.0; 169]});
    let body = json!({"path": FACING_OPEN, "policy": policy});
    let out = ok(&state, "/api/preflop/lock", body).await;
    assert_eq!(out["ok"], true);
    assert_eq!(out["locks"][0]["kind"], "policy");
    assert_eq!(freqs(&state, &FACING_OPEN).await[1], 1.0);
    let solved = freqs(&state, &[]).await;
    let out = ok(&state, "/api/preflop/lock", json!({"path": []})).await;
    assert_eq!(out["locks"][0]["kind"], "freeze");
    assert_eq!(freqs(&state, &[]).await, solved);
}

#[tokio::test]
async fn locks_that_make_no_sense_and_locks_mid_solve_are_refused() {
    let state = session();
    let policy = json!({"call": vec![1.0; 169], "raise": vec![0.0; 169], "jam": vec![0.0; 169]});
    for bad in [
        json!({"path": [], "mode": {"kind": "range", "freqs": [1.0]}}),
        json!({"path": [], "mode": {"kind": "range", "freqs": [0.0, 0.0, 0.0]}}),
        json!({"path": [], "mode": {"kind": "hands", "edits": []}}),
        json!({"path": [], "mode": {"kind": "hands", "edits": [{"combo": "AsKs", "freqs": [1.0, 0.0, 0.0]}]}}),
        json!({"path": [], "mode": {"kind": "freeze"}, "policy": policy}),
        json!({"path": [7], "mode": {"kind": "freeze"}}),
        json!({"path": [0, 0], "mode": {"kind": "freeze"}}),
    ] {
        let (code, out) = post_json(&state, "/api/preflop/lock", bad.clone()).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}: {out}");
    }
    let view = ok(&state, "/api/preflop/node", json!({"path": []})).await;
    assert_eq!(view["locks"], json!([]));
    assert_eq!(
        status(&state).accuracy_iteration,
        Some(200),
        "nothing changed"
    );

    pf_session(&state).unwrap().2.lock().unwrap().state = "running".into();
    for (path, body) in [
        (
            "/api/preflop/lock",
            json!({"path": [], "mode": {"kind": "freeze"}}),
        ),
        ("/api/preflop/unlock", json!({"path": []})),
        ("/api/preflop/locks/clear", json!({})),
    ] {
        let (code, out) = post_json(&state, path, body).await;
        assert_eq!(code, StatusCode::CONFLICT, "{path}: {out}");
    }
}
