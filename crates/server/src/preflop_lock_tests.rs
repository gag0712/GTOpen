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

/// Rounds of `solved_session`.
const BEFORE: u32 = 600;
const TARGET: f64 = 0.005;

fn app(state: &Arc<AppState>) -> Router {
    Router::new()
        .route("/api/preflop/spot", post(pf_build))
        .route("/api/preflop/solve", post(pf_solve))
        .route("/api/preflop/stop", post(pf_stop))
        .route("/api/preflop/status", get(pf_status))
        .route("/api/preflop/node", post(pf_node))
        .route("/api/preflop/lock", post(pf_lock))
        .route("/api/preflop/unlock", post(pf_unlock))
        .route("/api/preflop/locks", get(pf_locks))
        .route("/api/preflop/locks/clear", post(pf_locks_clear))
        .route("/api/preflop/locks/undo", post(pf_locks_undo))
        .route("/api/preflop/locks/redo", post(pf_locks_redo))
        .route("/api/preflop/hero", post(pf_hero))
        .route("/api/preflop/generate", post(pf_generate))
        .route("/api/preflop/table", post(pf_table))
        .route("/api/preflop/trust", post(pf_trust))
        .route("/api/preflop/session", get(pf_session_info))
        .route("/api/preflop/save", post(pf_save_game))
        .route("/api/preflop/load", post(pf_load_game))
        .route("/api/preflop/export", post(pf_export))
        .route("/api/preflop/export3", post(pf_export3))
        .route("/api/preflop/action-evs", post(pf_action_evs))
        .layer(axum::middleware::from_fn(preflop_game::note))
        .with_state(state.clone())
}

async fn send(state: &Arc<AppState>, request: Request<Body>) -> (StatusCode, Value) {
    let response = app(state).oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

async fn get_json(state: &Arc<AppState>, path: &str) -> (StatusCode, Value) {
    send(state, Request::get(path).body(Body::empty()).unwrap()).await
}

async fn post_json(state: &Arc<AppState>, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(state, request).await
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

fn test_eq() -> Arc<solver::preflop::equity::EquityTable> {
    static EQ: std::sync::OnceLock<Arc<solver::preflop::equity::EquityTable>> =
        std::sync::OnceLock::new();
    EQ.get_or_init(|| Arc::new(solver::preflop::equity::EquityTable::build(1000)))
        .clone()
}

fn session_with_iters(iters: u32, open_raises: &[f64]) -> (Arc<AppState>, Vec<usize>) {
    let cfg = serde_json::from_value(json!({
        "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 25.0,
        "open_raises": open_raises, "raise_mults": [3.0], "max_raises": 3, "add_allin": false,
        "limp": true, "realization": "raw"
    }))
    .unwrap();
    let mut s = solver::preflop::PreflopSolver::new(cfg, test_eq()).unwrap();
    for _ in 0..iters {
        s.iterate();
    }
    let raise = s.nodes[0]
        .actions
        .iter()
        .position(|a| a.kind == "raise")
        .unwrap();
    let state = Arc::new(AppState::default());
    *state.preflop.lock().unwrap() = Some(PreflopSession {
        solver: Arc::new(Mutex::new(s)),
        stop: Arc::new(AtomicBool::new(false)),
        abandon: Arc::new(AtomicBool::new(false)),
        status: Arc::new(Mutex::new(PreflopStatus {
            state: "idle".into(),
            iteration: iters,
            published_iteration: iters,
            ..Default::default()
        })),
        worker: None,
    });
    (state, vec![raise])
}

/// Small blind against big blind, 25 bb, solved for `BEFORE` rounds. Returns
/// the path to the big blind's answer to a raise, too.
fn solved_session() -> (Arc<AppState>, Vec<usize>) {
    session_with_iters(BEFORE, &[2.5])
}

async fn solve_for(state: &Arc<AppState>, iterations: u32, target_gap: f64) -> PreflopStatus {
    ok(
        state,
        "/api/preflop/solve",
        json!({
            "iterations": iterations,
            "check_every": iterations,
            "target_gap": target_gap
        }),
    )
    .await;
    let handle = {
        let mut guard = state.preflop.lock().unwrap();
        guard.as_mut().unwrap().worker.take().unwrap()
    };
    tokio::task::spawn_blocking(move || handle.join().unwrap())
        .await
        .unwrap();
    let (solver, _, status) = pf_session(state).unwrap();
    assert!(!solver.lock().unwrap().locks_moved(), "left for the next");
    let st = status.lock().unwrap().clone();
    assert_eq!(st.state, "done", "{}", st.error);
    st
}

struct RemoveFile(std::path::PathBuf);
impl Drop for RemoveFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_dir("saves/preflop");
        let _ = std::fs::remove_dir("saves");
    }
}

/// The next solve answers a lock set before the first round or in a young
/// solve (`<= WARM_CLOCK`), so the one after it goes on instead of restarting
/// back to `WARM_CLOCK`.
#[tokio::test]
async fn lock_at_iter_zero_and_young_solve_does_not_restart_next_solve() {
    let flat = |v: f32| vec![v; 169];
    let policy = json!({
        "call": flat(0.12), "raise": flat(0.03), "jam": flat(0.0), "raise_size": "max"
    });
    for start in [0u32, 10u32] {
        let (state, answer) = session_with_iters(start, &[2.5]);
        ok(
            &state,
            "/api/preflop/lock",
            json!({"path": &answer, "policy": &policy}),
        )
        .await;
        // (before the first round there is no answer to be behind)
        let moved = pf_session(&state).unwrap().0.lock().unwrap().locks_moved();
        assert_eq!(moved, start > 0);

        let first = solve_for(&state, 100, 0.0).await;
        assert_eq!(first.iteration, start + 100, "start={start}");

        // Second solve with no new lock change must continue, not restart to 20.
        let second = solve_for(&state, 50, 0.0).await;
        assert_eq!(second.iteration, start + 150, "start={start}");
    }
}

/// A lock binds the table as well as the hero: one that changes just before or
/// during hero mode restarts the hero's solve, and the table's own once hero
/// mode is off (docs/agents/solving.md).
#[tokio::test]
async fn a_lock_changed_around_hero_mode_restarts_the_hero_and_then_the_table() {
    let flat = |v: f32| vec![v; 169];
    let tight = json!({
        "call": flat(0.12), "raise": flat(0.03), "jam": flat(0.0), "raise_size": "max"
    });
    let hero = |seat: Option<usize>| json!({ "seat": seat });
    let clock = |state: &Arc<AppState>| {
        let (solver, _, _) = pf_session(state).unwrap();
        let s = solver.lock().unwrap();
        (s.iteration, s.locks_moved())
    };
    let restarted = solver::warm::WARM_CLOCK + 50;

    // changed just before: the hero starts from nothing anyway
    let (state, answer) = solved_session();
    let lock = json!({"path": &answer, "policy": &tight});
    ok(&state, "/api/preflop/lock", lock.clone()).await;
    ok(&state, "/api/preflop/hero", hero(Some(0))).await;
    assert_eq!(clock(&state), (0, false));
    assert_eq!(solve_for(&state, 50, 0.0).await.iteration, 50);
    ok(&state, "/api/preflop/hero", hero(None)).await;
    assert_eq!(
        clock(&state),
        (BEFORE, true),
        "the table was not solved since"
    );
    assert_eq!(solve_for(&state, 50, TARGET).await.iteration, restarted);

    // changed during hero mode: the hero starts again from nothing
    let (state, _) = solved_session();
    ok(&state, "/api/preflop/hero", hero(Some(0))).await;
    assert_eq!(solve_for(&state, 100, 0.0).await.iteration, 100);
    ok(&state, "/api/preflop/lock", lock.clone()).await;
    assert_eq!(solve_for(&state, 50, TARGET).await.iteration, 50);
    // another hero: the table is still behind
    ok(&state, "/api/preflop/hero", hero(Some(1))).await;
    assert_eq!(clock(&state), (0, false));
    ok(&state, "/api/preflop/hero", hero(None)).await;
    assert_eq!(clock(&state), (BEFORE, true));
    assert_eq!(solve_for(&state, 50, TARGET).await.iteration, restarted);

    // no change: hero mode leaves the table's answer as it was
    ok(&state, "/api/preflop/hero", hero(Some(0))).await;
    ok(&state, "/api/preflop/lock", lock).await;
    ok(&state, "/api/preflop/hero", hero(None)).await;
    assert_eq!(clock(&state), (restarted, false));
}

/// HTTP E2E for per-hand raise-size `strategy` locks, mutual exclusion,
/// `GET /api/preflop/locks`, `/session`, `/load`, `/locks/clear`, no-op lock
/// accuracy preservation, and `PfPathRequest` rejecting unknown fields.
#[tokio::test]
async fn http_point_locks_strategy_list_clear_and_load_roundtrip() {
    use solver::preflop::equity::{class_index, NUM_CLASSES};

    let (state, answer) = session_with_iters(0, &[2.0, 2.5]);
    let (code, body) = get_json(&state, "/api/preflop/locks").await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["locks"], json!([]));

    // PfPathRequest rejects unknown keys with 422.
    for ep in ["/api/preflop/node", "/api/preflop/unlock"] {
        let (code, _) = post_json(&state, ep, json!({"path": [], "extra": 1})).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY, "{ep}");
    }

    let (na, fold, small, big) = {
        let (solver, _, _) = pf_session(&state).unwrap();
        let s = solver.lock().unwrap();
        let nd = &s.nodes[0];
        let fold = nd.actions.iter().position(|a| a.kind == "fold").unwrap();
        let mut raises: Vec<(f64, usize)> = nd
            .actions
            .iter()
            .enumerate()
            .filter(|(_, a)| a.kind == "raise")
            .map(|(i, a)| (a.to, i))
            .collect();
        raises.sort_by(|a, b| a.0.total_cmp(&b.0));
        (nd.actions.len(), fold, raises[0].1, raises[1].1)
    };
    let aa = class_index(12, 12, false);
    let kk = class_index(11, 11, false);
    let mut strat = vec![0f32; na * NUM_CLASSES];
    for h in 0..NUM_CLASSES {
        strat[fold * NUM_CLASSES + h] = 1.0;
    }
    strat[fold * NUM_CLASSES + aa] = 0.0;
    strat[big * NUM_CLASSES + aa] = 1.0;
    strat[fold * NUM_CLASSES + kk] = 0.0;
    strat[small * NUM_CLASSES + kk] = 1.0;

    // Mutual exclusion: policy + strategy together -> 400.
    let flat = |v: f32| vec![v; 169];
    let policy = json!({
        "call": flat(0.2), "raise": flat(0.3), "jam": flat(0.0), "raise_size": "max"
    });
    let (code, _) = post_json(
        &state,
        "/api/preflop/lock",
        json!({"path": [], "policy": &policy, "strategy": &strat}),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // Per-hand raise-size lock works at iteration 0 and returns active locks.
    let (code, body) = post_json(
        &state,
        "/api/preflop/lock",
        json!({"path": [], "strategy": &strat}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(body["locks"].as_array().unwrap().len(), 1);
    assert_eq!(body["locks"][0]["path"], json!([]));
    assert_eq!(body["locks"][0]["reachable"], true);

    let (code, listed) = get_json(&state, "/api/preflop/locks").await;
    assert_eq!(code, StatusCode::OK, "{listed}");
    assert_eq!(listed["locks"].as_array().unwrap().len(), 1);

    let (code, sess) = get_json(&state, "/api/preflop/session").await;
    assert_eq!(code, StatusCode::OK, "{sess}");
    assert_eq!(sess["locks"].as_array().unwrap().len(), 1);

    let (code, node) = post_json(&state, "/api/preflop/node", json!({"path": []})).await;
    assert_eq!(code, StatusCode::OK, "{node}");
    assert_eq!(node["point_locked"], true);
    let node_strat = node["strategy"].as_array().unwrap();
    assert!((node_strat[big * NUM_CLASSES + aa].as_f64().unwrap() - 1.0).abs() < 1e-6);
    assert!((node_strat[small * NUM_CLASSES + kk].as_f64().unwrap() - 1.0).abs() < 1e-6);

    // No-op re-lock does not invalidate measured accuracy; changing it does.
    let st = solve_for(&state, 50, 0.0).await;
    assert_eq!(st.accuracy_iteration, Some(50));
    ok(
        &state,
        "/api/preflop/lock",
        json!({"path": [], "strategy": &strat}),
    )
    .await;
    assert_eq!(
        pf_session(&state)
            .unwrap()
            .2
            .lock()
            .unwrap()
            .accuracy_iteration,
        Some(50),
        "identical re-lock must keep accuracy_iteration"
    );
    let mut strat2 = strat.clone();
    strat2[big * NUM_CLASSES + aa] = 0.5;
    strat2[small * NUM_CLASSES + aa] = 0.5;
    ok(
        &state,
        "/api/preflop/lock",
        json!({"path": [], "strategy": &strat2}),
    )
    .await;
    assert_eq!(
        pf_session(&state)
            .unwrap()
            .2
            .lock()
            .unwrap()
            .accuracy_iteration,
        None,
        "changed lock must invalidate accuracy_iteration"
    );

    // Save + unlock + load restores locks in the /load response.
    {
        let _save_guard = crate::PF_SAVE_TEST_LOCK.lock().await;
        let save_name = format!("pf-locks-e2e-{}", std::process::id());
        let _cleanup = RemoveFile(pf_game_path(&save_name).unwrap());
        ok(&state, "/api/preflop/save", json!({"name": &save_name})).await;
        let (code, unlocked) = post_json(&state, "/api/preflop/unlock", json!({"path": []})).await;
        assert_eq!(code, StatusCode::OK, "{unlocked}");
        assert_eq!(unlocked["removed"], true);
        assert_eq!(unlocked["locks"], json!([]));

        let (code, loaded) =
            post_json(&state, "/api/preflop/load", json!({"name": &save_name})).await;
        assert_eq!(code, StatusCode::OK, "{loaded}");
        assert_eq!(loaded["locks"].as_array().unwrap().len(), 1);
        assert_eq!(loaded["locks"][0]["path"], json!([]));
    }

    // Lock a second node, check 409 while running, then clear all locks.
    ok(
        &state,
        "/api/preflop/lock",
        json!({"path": &answer, "policy": &policy}),
    )
    .await;
    let (_, listed) = get_json(&state, "/api/preflop/locks").await;
    assert_eq!(listed["locks"].as_array().unwrap().len(), 2);

    pf_session(&state).unwrap().2.lock().unwrap().state = "running".into();
    let (code, _) = post_json(&state, "/api/preflop/locks/clear", json!(null)).await;
    assert_eq!(code, StatusCode::CONFLICT);
    pf_session(&state).unwrap().2.lock().unwrap().state = "idle".into();

    let (code, cleared) = post_json(&state, "/api/preflop/locks/clear", json!(null)).await;
    assert_eq!(code, StatusCode::OK, "{cleared}");
    let nothing = json!({
        "ok": true, "removed": 2, "locks": [], "locks_moved": true,
        "can_undo": true, "can_redo": false
    });
    assert_eq!(cleared, nothing);
    let (_, listed) = get_json(&state, "/api/preflop/locks").await;
    assert_eq!(listed["locks"], json!([]));
}

/// An unsolved three-way flop must report `exportable3: false` in `/node` and
/// be refused by `/export3`, matching two-way `/export`.
#[tokio::test]
async fn unsolved_three_way_flop_is_not_exportable_and_export3_rejects_it() {
    let cfg = serde_json::from_value(json!({
        "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 20.0,
        "open_raises": [2.5], "raise_mults": [], "max_raises": 1, "add_allin": false,
        "limp": true, "realization": "raw"
    }))
    .unwrap();
    let s = solver::preflop::PreflopSolver::new(cfg, test_eq()).unwrap();
    let act = |node: usize, kind: &str| {
        s.nodes[node]
            .actions
            .iter()
            .position(|a| a.kind == kind)
            .unwrap()
    };
    let btn_raise = act(0, "raise");
    let sb_node = s.child(0, btn_raise);
    let sb_call = act(sb_node, "call");
    let bb_node = s.child(sb_node, sb_call);
    let bb_call = act(bb_node, "call");
    let flop3 = vec![btn_raise, sb_call, bb_call];

    let state = Arc::new(AppState::default());
    *state.preflop.lock().unwrap() = Some(PreflopSession {
        solver: Arc::new(Mutex::new(s)),
        stop: Arc::new(AtomicBool::new(false)),
        abandon: Arc::new(AtomicBool::new(false)),
        status: Arc::new(Mutex::new(PreflopStatus {
            state: "idle".into(),
            ..Default::default()
        })),
        worker: None,
    });

    let (code, view) = post_json(&state, "/api/preflop/node", json!({"path": &flop3})).await;
    assert_eq!(code, StatusCode::OK, "{view}");
    assert!(view["strategy_note"].is_string(), "{view}");
    assert_eq!(view["exportable"], false);
    assert_eq!(view["exportable3"], false);

    let (code, _) = post_json(&state, "/api/preflop/export3", json!({"path": &flop3})).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // Once solved, the same 3-way flop becomes exportable.
    pf_session(&state).unwrap().0.lock().unwrap().iterate();
    let (code, view) = post_json(&state, "/api/preflop/node", json!({"path": &flop3})).await;
    assert_eq!(code, StatusCode::OK, "{view}");
    assert!(view["strategy_note"].is_null(), "{view}");
    assert_eq!(view["exportable3"], true);
    let (code, exported) = post_json(&state, "/api/preflop/export3", json!({"path": &flop3})).await;
    assert_eq!(code, StatusCode::OK, "{exported}");
}

/// UNDO and REDO over HTTP. Back at the locks of the last accuracy check its
/// numbers hold again, and nothing has to be solved for them.
#[tokio::test]
async fn undoing_a_lock_brings_its_accuracy_back() {
    let state = session();
    let measured = solve(&state, 100).await;
    assert!(measured.gap_total > 0.0);
    let check = |st: &PreflopStatus| {
        let gaps = (st.accuracy_iteration, st.gaps.clone(), st.evs.clone());
        (gaps, st.gap_total, st.stop_reason.clone())
    };
    let steps = |out: &Value| (out["can_undo"].clone(), out["can_redo"].clone());
    let edit = |route: &'static str, body: Value| {
        let state = state.clone();
        async move {
            let out = ok(&state, &format!("/api/preflop/{route}"), body).await;
            let view = ok(&state, "/api/preflop/node", json!({"path": []})).await;
            let (_, session) = get_json(&state, "/api/preflop/session").await;
            let told = |reply: &Value| {
                let locks = reply["locks"].as_array().unwrap().iter();
                let paths: Vec<Value> = locks.map(|l| l["path"].clone()).collect();
                (paths, reply["locks_moved"].clone(), steps(reply))
            };
            assert_eq!(told(&view), told(&out), "{route}");
            assert_eq!(told(&session), told(&out), "{route}");
            out
        }
    };
    let mut fold = vec![0.0; freqs(&state, &FACING_OPEN).await.len()];
    fold[0] = 1.0;
    let folds = json!({"path": FACING_OPEN, "mode": {"kind": "range", "freqs": fold}});
    let freeze = json!({"path": [], "mode": {"kind": "freeze"}});

    // nothing to take back: that is no error, and changes nothing
    for route in ["locks/undo", "locks/redo"] {
        let out = edit(route, json!(null)).await;
        assert_eq!(steps(&out), (json!(false), json!(false)));
    }
    let out = edit("lock", folds.clone()).await;
    assert_eq!(steps(&out), (json!(true), json!(false)));
    edit("lock", freeze).await;
    assert_eq!(status(&state).accuracy_iteration, None);
    let out = edit("locks/undo", json!(null)).await;
    assert_eq!(steps(&out), (json!(true), json!(true)));
    assert_eq!(status(&state).accuracy_iteration, None);
    let out = edit("locks/undo", json!(null)).await;
    assert_eq!(
        (&out["locks"], &out["locks_moved"]),
        (&json!([]), &json!(false))
    );
    assert_eq!(check(&status(&state)), check(&measured));
    let out = edit("locks/redo", json!(null)).await;
    assert_eq!(out["locks"][0]["path"], json!(FACING_OPEN));
    assert_eq!(status(&state).accuracy_iteration, None);
    // taking the lock off by hand leads back there as well
    edit("unlock", json!({"path": FACING_OPEN})).await;
    assert_eq!(check(&status(&state)), check(&measured));

    // solved with the lock: that check holds with the lock alone
    edit("lock", folds).await;
    let locked = solve(&state, 100).await;
    assert_ne!(check(&locked), check(&measured));
    edit("locks/undo", json!(null)).await;
    assert_eq!(status(&state).accuracy_iteration, None);
    edit("locks/redo", json!(null)).await;
    assert_eq!(check(&status(&state)), check(&locked));
    // other words for the same play
    let trash = json!([{"combo": "72o", "freqs": fold}]);
    let same = json!({"path": FACING_OPEN, "mode": {"kind": "hands", "edits": trash}});
    let out = edit("lock", same).await;
    assert_eq!(out["locks"][0]["kind"], "hands");
    assert_eq!(check(&status(&state)), check(&locked));

    // a check waits for its locks no longer than the play it was made of
    edit("unlock", json!({"path": FACING_OPEN})).await;
    pf_session(&state).unwrap().0.lock().unwrap().iterate();
    edit("locks/undo", json!(null)).await;
    assert_eq!(status(&state).accuracy_iteration, None);
}

/// A window that shows another game than the open one: GTOpen was started
/// again since, or another window opened a game of its own. None of its
/// requests may do anything to the open one.
#[tokio::test]
async fn a_request_for_another_game_is_refused() {
    let state = Arc::new(AppState::default());
    let cfg = |stack: f64| {
        json!({
            "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": stack,
            "open_raises": [2.5], "raise_mults": [], "max_raises": 1, "realization": "raw"
        })
    };
    let requests = [
        ("spot", cfg(12.0)),
        ("load", json!({"name": "none"})),
        ("solve", json!({"iterations": 1})),
        ("stop", json!(null)),
        ("node", json!({"path": []})),
        ("lock", json!({"path": [], "mode": {"kind": "freeze"}})),
        ("unlock", json!({"path": []})),
        ("locks/clear", json!(null)),
        ("locks/undo", json!(null)),
        ("locks/redo", json!(null)),
        ("hero", json!({"seat": 0})),
        ("table", json!({"seats": [{}, {}]})),
        ("trust", json!({"trust": 0.5})),
        ("save", json!({"name": "another game"})),
        ("export", json!({"path": []})),
        ("export3", json!({"path": []})),
        ("action-evs", json!({"path": []})),
    ];
    let refused = |meant: String, why: &'static str| {
        let (state, requests) = (state.clone(), requests.clone());
        async move {
            for (route, body) in requests {
                let path = format!("/api/preflop/{route}?game={meant}");
                let (code, out) = post_json(&state, &path, body).await;
                // a save there is none of is said first
                if route != "load" {
                    assert_eq!(code, StatusCode::GONE, "{path}: {out}");
                    assert!(out.as_str().unwrap().contains(why), "{path}: {out}");
                }
            }
            for route in ["locks", "session"] {
                let path = format!("/api/preflop/{route}?game={meant}");
                assert_eq!(get_json(&state, &path).await.0, StatusCode::GONE);
            }
        }
    };
    let status = || async { get_json(&state, "/api/preflop/status").await.1 };

    // no game is open: a page that knows it can build one, one that shows a
    // game learns that GTOpen was started again
    assert_eq!(status().await["game"], "");
    refused("18f00-1".into(), "started again").await;
    let body = json!({"path": []});
    let (code, why) = post_json(&state, "/api/preflop/node?game=none", body).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{why}");
    let built = ok(&state, "/api/preflop/spot?game=none", cfg(10.0)).await;
    let first = built["game"].as_str().unwrap().to_string();
    assert_eq!(status().await["game"], built["game"]);
    let (_, session) = get_json(&state, &format!("/api/preflop/session?game={first}")).await;
    assert_eq!(session["game"], built["game"]);
    let path = format!("/api/preflop/solve?game={first}");
    ok(&state, &path, json!({"iterations": 3})).await;

    // another window builds its own
    refused("none".into(), "another window").await;
    let built = ok(&state, "/api/preflop/spot", cfg(11.0)).await;
    assert_ne!(built["game"], first);
    refused(first, "another window").await;
    let (_, session) = get_json(&state, "/api/preflop/session").await;
    assert_eq!(session["game"], built["game"]);
    assert_eq!(session["config"]["stack"], 11.0);
    assert_eq!(
        (&session["iteration"], &session["hero"]),
        (&json!(0), &json!(null))
    );
    let second = built["game"].as_str().unwrap();
    ok(
        &state,
        &format!("/api/preflop/spot?game={second}"),
        cfg(12.0),
    )
    .await;
}

/// The seats the table holds as solved, behind the ones hero mode holds, and
/// the game's name: in the reply of a load as in that of the open game.
#[tokio::test]
async fn frozen_seats_are_told_apart_from_those_of_hero_mode() {
    let state = session();
    let (solver, _, _) = pf_session(&state).unwrap();
    solver
        .lock()
        .unwrap()
        .set_table(vec![false, true, false], vec![None; 3])
        .unwrap();
    solve(&state, 20).await;
    ok(&state, "/api/preflop/hero", json!({"seat": 2})).await;
    let _save_guard = crate::PF_SAVE_TEST_LOCK.lock().await;
    let name = format!("pf-frozen-behind-{}", std::process::id());
    let _cleanup = RemoveFile(pf_game_path(&name).unwrap());
    ok(&state, "/api/preflop/save", json!({"name": &name})).await;
    let loaded = ok(&state, "/api/preflop/load", json!({"name": &name})).await;
    let (_, open) = get_json(&state, "/api/preflop/session").await;
    assert_eq!(loaded["game"], open["game"]);
    assert!(!loaded["game"].as_str().unwrap().is_empty());
    for reply in [loaded, open] {
        assert_eq!(reply["table_frozen"], json!([false, true, false]));
    }
}

#[tokio::test]
async fn preflop_four_bet_profile_survives_generate_table_and_node() {
    let (state, mut path) = solved_session();
    let mut req = json!({"seat":1,"adaptive_from":null,"stats":{
        "vpip":42,"pfr":38,"threebet":12,"fold_to_3bet":35,"squeeze":10,
        "cont_vs_raise":45,"fourbet":10,"flatten":0.2,"raise_size":"min"
    }});
    let generate = "/api/preflop/generate";
    let (code, old) = post_json(&state, generate, req.clone()).await;
    assert_eq!(code, StatusCode::OK, "{old}");
    assert!(old["profile"]["response"].get("vs_4bet").is_none());
    assert!(old["implied"].get("cont_vs_4bet").is_none());
    for bad in [-0.1, 100.1] {
        req["stats"]["fold_to_4bet"] = json!(bad);
        let (code, error) = post_json(&state, generate, req.clone()).await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert!(error.to_string().contains("fold_to_4bet"));
    }
    req["stats"]["fold_to_4bet"] = json!(75);
    let (code, out) = post_json(&state, generate, req).await;
    assert_eq!(code, StatusCode::OK, "{out}");
    let profile = &out["profile"];
    assert_eq!(profile["buckets"], old["profile"]["buckets"]);
    assert_eq!(profile["response"]["source_stats"]["fold_to_4bet"], 75.0);
    assert_eq!(
        out["implied"]["model_evidence"]["vs_4bet"]["kind"],
        "stat_derived"
    );
    check_profile_file(profile).unwrap();
    ok(
        &state,
        "/api/preflop/table",
        json!({"seats":[
            {"frozen":false}, {"frozen":false,"profile":profile}
        ]}),
    )
    .await;
    for _ in 0..2 {
        let view = ok(&state, "/api/preflop/node", json!({"path":path})).await;
        let actions = view["actions"].as_array().unwrap();
        path.push(
            actions
                .iter()
                .position(|a| a["kind"] == "raise" || a["kind"] == "jam")
                .unwrap(),
        );
    }
    let node = ok(&state, "/api/preflop/node", json!({"path":path})).await;
    assert_eq!(node["model_evidence"]["policy_key"], "vs_4bet");
    let fold = node["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "fold")
        .unwrap();
    // All in for 25 over 7.5 costs more than the usual 2.5x.
    let folds = fold["freq"].as_f64().unwrap();
    assert!((folds - 0.904).abs() < 0.005, "{folds}");
}
