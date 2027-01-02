use super::*;
use crate::{build_spot, lock_node, start_solve, unlock_node, SpotRequest};
use serde_json::{json, Value};
use solver::Spot;

fn act(index: usize) -> PathStep {
    PathStep::Action { index }
}

fn read<T: serde::de::DeserializeOwned>(body: Value) -> Json<T> {
    Json(serde_json::from_value(body).unwrap())
}

fn spot(ip: &str, bets: &str) -> SpotRequest {
    let sizes = json!({"bet": bets, "raise": "3x", "donk": ""});
    let Json(spot) = read(json!({
        "board": "Ks8s4d2c7h", "range_oop": "QQ-99,AQs,KQs,JTs,AQo,88:0.5", "range_ip": ip,
        "starting_pot": 20, "effective_stack": 90,
        "oop": [sizes, sizes, sizes], "ip": [sizes, sizes, sizes],
        "positions": ["BB", "BTN"],
    }));
    spot
}

const IP: &str = "AA-TT,AKs,KQs,QJs,76s,AKo";

async fn build(state: &Arc<AppState>, req: SpotRequest) {
    let _ = build_spot(State(state.clone()), Json(req)).await.unwrap();
}

async fn solve(state: &Arc<AppState>) {
    let req = read(json!({"max_iterations": 200, "target_exploit_pct": 0.3}));
    let _ = start_solve(State(state.clone()), req).await.unwrap();
    while solving(state) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The player to act there always takes the first action.
async fn lock(state: &Arc<AppState>, path: &[PathStep]) {
    let mode = json!({"kind": "range", "freqs": [1, 0, 0]});
    let req = read(json!({"path": path, "mode": mode}));
    let _ = lock_node(State(state.clone()), req).await.unwrap();
}

async fn unlock(state: &Arc<AppState>, path: &[PathStep]) {
    let req = read(json!({"path": path}));
    let _ = unlock_node(State(state.clone()), req).await.unwrap();
}

async fn keep_it(state: &Arc<AppState>) -> Result<About, ApiError> {
    let req = Json(KeepRequest::default());
    keep(State(state.clone()), req).await.map(|j| j.0)
}

async fn what_is_kept(state: &Arc<AppState>) -> Option<About> {
    status(State(state.clone())).await.0
}

async fn ask(state: &Arc<AppState>, path: &[PathStep]) -> AtReply {
    let path = path.to_vec();
    let req = Json(AtRequest { path });
    node(State(state.clone()), req).await.unwrap().0
}

/// What the open solve shows.
fn open(state: &Arc<AppState>, path: &[PathStep]) -> NodeView {
    let (solver, _) = crate::session_solver(state).unwrap();
    let mut s = lock_unpoisoned(&solver);
    s.ensure_symmetric();
    s.node_view(path).unwrap()
}

fn two(reply: AtReply) -> NodeView {
    match reply.view {
        Some(Of::Two(view)) => view,
        _ => panic!("no view: {}", reply.note),
    }
}

fn is_unpacked(state: &AppState) -> bool {
    lock_unpoisoned(&state.kept.unpacked).is_some()
}

/// Whether two views show the same play: a small save rounds a little.
fn alike(a: &NodeView, b: &NodeView) -> bool {
    let plays = |v: &NodeView| -> Vec<f32> {
        let hands = v.players.iter().flat_map(|p| &p.hands);
        let plays = hands.flat_map(|h| h.strategy.clone().unwrap_or_default());
        plays.collect()
    };
    let (x, y) = (plays(a), plays(b));
    assert_eq!(x.len(), y.len());
    x.iter().zip(&y).all(|(x, y)| (x - y).abs() < 0.02)
}

/// EV of the first player's range, in chips.
fn ev(v: &NodeView) -> f64 {
    let hands = v.players[0].hands.iter().filter(|h| h.ev.is_some());
    let sums = hands.map(|h| (h.reach as f64 * h.ev.unwrap() as f64, h.reach as f64));
    let (ev, all) = sums.fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    ev / all
}

#[tokio::test]
async fn a_lock_is_compared_with_the_solve_before_it() {
    let state = Arc::new(AppState::default());
    build(&state, spot(IP, "50 100")).await;
    assert_eq!(keep_it(&state).await.unwrap_err().1, UNSOLVED);
    assert!(what_is_kept(&state).await.is_none());
    assert_eq!(ask(&state, &[]).await.id, 0);
    solve(&state).await;
    let lines = [vec![], vec![act(0)], vec![act(1)], vec![act(0), act(1)]];
    let before: Vec<_> = lines.iter().map(|p| open(&state, p)).collect();

    let about = keep_it(&state).await.unwrap();
    assert_eq!(what_is_kept(&state).await.as_ref(), Some(&about));
    assert_eq!((about.id, about.players, about.locks), (1, 2, 0));
    assert_eq!((about.board.as_str(), about.pot), ("Ks8s4d2c7h", 20.0));
    assert_eq!(about.seats, ["BB", "BTN"]);
    assert_eq!(about.stacks, [90.0]);
    assert_eq!(about.sizes, ["river 50 100, raise 3x"]);
    assert!(about.exploit_pct.unwrap() <= 0.3 && about.rounds > 0);
    // it is the open solve still: nothing to read
    let same = ask(&state, &[]).await;
    assert!(same.unchanged && same.view.is_none() && same.differences.is_empty());
    assert!(!is_unpacked(&state));

    // the button checks every hand: at once the lock is what is different
    lock(&state, &[act(0)]).await;
    let reply = ask(&state, &[act(0)]).await;
    assert!(!reply.unchanged && reply.id == 1);
    assert_eq!(reply.differences, ["1 lock, was none"]);
    assert_eq!(reply.same, [Some(0), Some(1), Some(2)]);
    assert!(alike(&two(reply), &before[1]));

    // solved again: the kept one shows the play from before everywhere, and
    // reading it leaves the open one alone
    solve(&state).await;
    assert!(!is_unpacked(&state), "a solve wants the memory");
    let now: Vec<_> = lines.iter().map(|p| open(&state, p)).collect();
    for (path, was) in lines.iter().zip(&before) {
        assert!(alike(&two(ask(&state, path).await), was), "{path:?}");
    }
    assert!(!alike(&now[0], &before[0]), "BB bets more into a check");
    for (path, now) in lines.iter().zip(&now) {
        assert!(alike(&open(&state, path), now), "{path:?}");
    }
    assert!(is_unpacked(&state), "held while it is used");
    let kept = ev(&two(ask(&state, &[]).await));
    assert!((kept - ev(&before[0])).abs() < 0.05);
    assert!(ev(&now[0]) > kept - 0.05, "BB can only gain by the lock");

    // a report measures what is free too; a look brings the kept one back
    crate::claim_report(&state, "a report", 1).unwrap();
    assert!(!is_unpacked(&state));
    assert!(ask(&state, &[]).await.view.is_some());

    // while a solve runs nothing is read or kept
    lock_unpoisoned(&state.status).state = "running".into();
    let e = keep_it(&state).await.unwrap_err();
    assert_eq!(e, conflict(KEEP_WHILE_SOLVING));
    let reply = ask(&state, &[]).await;
    assert!(reply.note == LATER && reply.why == "later" && reply.view.is_none());
    lock_unpoisoned(&state.status).state = "done".into();
    // nor while a spot is built
    let room = make_room(&state).await;
    assert!(!is_unpacked(&state));
    assert_eq!(ask(&state, &[]).await.note, LATER);
    drop(room);
    assert_eq!(ask(&state, &[]).await.note, "");

    let _ = discard(State(state.clone())).await;
    assert!(what_is_kept(&state).await.is_none() && !is_unpacked(&state));
    assert_eq!(ask(&state, &[]).await.id, 0);
}

#[tokio::test]
async fn a_solve_is_kept_with_the_locks_it_was_solved_with() {
    let state = Arc::new(AppState::default());
    build(&state, spot(IP, "50 100")).await;
    solve(&state).await;
    let [root, btn] = [vec![], vec![act(0)]];
    let before = open(&state, &btn);
    // locked first and kept then: it is the solve from before the lock
    lock(&state, &btn).await;
    let about = keep_it(&state).await.unwrap();
    assert!(about.locks == 0 && about.exploit_pct.unwrap() <= 0.3);
    let reply = ask(&state, &btn).await;
    assert_eq!(reply.differences, ["1 lock, was none"]);
    assert!(!reply.unchanged && alike(&two(reply), &before));
    // ... and the open one has its lock still
    let now = open(&state, &btn);
    assert!(now.locked && !alike(&now, &before));
    // the lock taken back, it is the solve that would be kept
    unlock(&state, &btn).await;
    keep_it(&state).await.unwrap();
    assert!(ask(&state, &btn).await.unchanged);

    lock(&state, &btn).await;
    solve(&state).await;
    let with = open(&state, &root);
    assert_eq!(keep_it(&state).await.unwrap().locks, 1);
    assert!(ask(&state, &root).await.unchanged);
    // the same with a lock that was there and is gone
    unlock(&state, &btn).await;
    assert_eq!(keep_it(&state).await.unwrap().locks, 1);
    let reply = ask(&state, &root).await;
    assert_eq!(reply.differences, ["no locks, was 1"]);
    assert!(alike(&two(reply), &with));
    let reply = two(ask(&state, &btn).await);
    assert!(reply.locked && !open(&state, &btn).locked);

    // nobody knows what it was solved with: refused, and nothing is lost
    let (solver, _) = crate::session_solver(&state).unwrap();
    lock_unpoisoned(&solver).mark_locks_moved();
    assert_eq!(keep_it(&state).await.unwrap_err(), conflict(LOCKS_MOVED));
    assert!(what_is_kept(&state).await.is_some());
    solve(&state).await;
    assert_eq!(keep_it(&state).await.unwrap().locks, 0);
}

#[tokio::test]
async fn other_sizes_and_ranges_are_compared_and_named() {
    let state = Arc::new(AppState::default());
    build(&state, spot(IP, "50 100")).await;
    solve(&state).await;
    let before = open(&state, &[act(0)]);
    keep_it(&state).await.unwrap();
    build(&state, spot("AA-TT,AKs,KQs,QJs,76s,AKo,65s", "33 50")).await;
    // not solved yet: what is different is said already
    let reply = ask(&state, &[]).await;
    assert_eq!(
        reply.differences,
        ["river bets 33 50, was 50 100", "another range for BTN"]
    );
    assert_eq!(reply.why, "unsolved");
    assert!(reply.note.starts_with("Solve this spot"), "{}", reply.note);
    solve(&state).await;
    let reply = ask(&state, &[act(0)]).await;
    assert_eq!(reply.same, [Some(0), None, Some(1)]);
    assert!(alike(&two(reply), &before));
    // after the bet that only this solve has there is nothing
    let reply = ask(&state, &[act(0), act(1)]).await;
    assert_eq!(reply.why, "missing");
    let said = "no \"Bet 6.60 (33%)\" on the river";
    assert!(reply.note.contains(said), "{}", reply.note);
    let reply = ask(&state, &[act(0), act(2)]).await;
    assert_eq!((reply.same.len(), two(reply).history.len()), (3, 3));
    // a path that leads nowhere is refused, not read
    let req = Json(AtRequest { path: vec![act(9)] });
    assert!(node(State(state.clone()), req).await.is_err());

    // another board has nothing in common
    let mut req = spot(IP, "50 100");
    req.board = "Ks8s4d2c7d".into();
    build(&state, req).await;
    let reply = ask(&state, &[]).await;
    assert!(reply.why == "apart" && reply.differences.is_empty());
    let said = "The kept solve is of another board, so there is nothing to compare.";
    assert_eq!(reply.note, said);
}

fn game(board: &str) -> Game {
    let mut req = spot(IP, "50");
    req.board = board.into();
    let spot = Spot::new(req.to_spot_config().unwrap()).unwrap();
    let mut solver = Solver::new(Arc::new(spot));
    solver.positions = req.positions;
    Game::two(&solver)
}

fn river() -> Game {
    game("Ks8s4d2c7h")
}

#[test]
fn what_is_different_is_said_in_the_words_of_the_form() {
    let kept = river();
    assert!(differences(&river(), &kept).is_empty());
    let mut now = river();
    now.pot = 24.5;
    now.stacks = vec![120.0];
    now.menus[1][2].bet = solver::parse_sizes("33 75 a").unwrap();
    now.menus[0][2].raise.clear();
    // (a street that is not played any more says nothing)
    now.menus[0][0].bet.clear();
    now.rake = (0.05, 3.0);
    now.max_raises = 2;
    now.allin = (1.0, true);
    now.locks = Locks {
        own: 2,
        model: true,
        print: 7,
    };
    now.trust = Some(0.6);
    now.names = vec!["SB".into(), "BTN".into()];
    assert_eq!(
        differences(&now, &kept),
        [
            "2 locks, was none",
            "with a player model (trust the read 60%), was without",
            "BTN's river bets 33 75 a, was 50",
            "SB's river raises none, was 3x",
            "pot 24.5, was 20",
            "stack 120, was 90",
            "rake 5% up to 3, was none",
            "max raises 2, was 10",
            "all-in threshold 100%, was 67%",
            "add all-in on, was off",
            "players SB and BTN, was BB and BTN",
        ]
    );
    // the dial says nothing where only one has a model
    now.trust = None;
    let said = |now, kept| differences(now, kept)[1].clone();
    assert_eq!(said(&now, &kept), "with a player model, was without");
    assert_eq!(said(&kept, &now), "without a player model, was with");
    let dial = |trust| Game {
        trust,
        locks: Locks {
            own: 0,
            model: true,
            print: 7,
        },
        ..river()
    };
    let said = differences(&dial(Some(0.5)), &dial(None));
    assert_eq!(said, ["trust the read 50%, was 100%"]);
    // the same number of locks: the same ones, others, or not to tell
    let with = |print, pot| Game {
        locks: Locks {
            own: 1,
            model: false,
            print,
        },
        pot,
        ..river()
    };
    let said = |print, pot| differences(&with(print, pot), &with(1, 20.0));
    assert!(said(1, 20.0).is_empty());
    assert_eq!(said(2, 20.0), ["locks set differently"]);
    assert_eq!(said(2, 30.0), ["maybe other locks", "pot 30, was 20"]);
}

#[test]
fn a_side_game_is_told_apart() {
    let with = |gain: Option<f64>| Game {
        side_gains: gain.map(|g| vec![vec![g, -g], vec![-g, g]]),
        ..river()
    };
    let said = |now, kept| differences(&with(now), &with(kept));
    assert_eq!(said(Some(6.0), None), ["with a side game, was without"]);
    assert_eq!(said(None, Some(6.0)), ["without a side game, was with"]);
    assert_eq!(said(Some(6.0), Some(3.0)), ["other side game amounts"]);
    assert!(said(Some(6.0), Some(6.0)).is_empty() && said(None, None).is_empty());
    // and so is a prize for 7-2
    let prize = |gain: f64, suited| Game {
        seven_deuce: Some(SevenDeucePrize {
            gain,
            pay: 5.0,
            suited,
        }),
        ..river()
    };
    let now = prize(25.0, true);
    assert!(differences(&now, &prize(25.0, true)).is_empty());
    for other in [prize(20.0, true), prize(25.0, false)] {
        assert_eq!(differences(&now, &other), ["other side game amounts"]);
    }
    let said = |now: &Game, kept: &Game| differences(now, kept).join("; ");
    assert_eq!(said(&now, &with(Some(6.0))), "another side game");
    assert_eq!(said(&now, &river()), "with a side game, was without");
    assert_eq!(said(&river(), &now), "without a side game, was with");
}

#[test]
fn a_range_is_what_the_board_leaves_of_it() {
    let kept = river();
    let mut now = river();
    now.ranges[1] = "AA-TT,AKs,KQs,QJs,76s,AKo,KsKd".into(); // (KK is in it)
    assert!(differences(&now, &kept).is_empty());
    now.ranges[1] = "AA-TT,AKs,KQs,QJs,76s,AKo:0.5".into();
    assert_eq!(differences(&now, &kept), ["another range for BTN"]);
    now.ranges[0] = "AA".into();
    assert_eq!(differences(&now, &kept), ["another range for BB and BTN"]);
}

#[test]
fn a_board_is_its_cards() {
    let kept = river();
    assert_eq!(no_match(&game("4d8sKs7h2c"), &kept), None);
    let why = |board| no_match(&game(board), &kept).unwrap();
    assert!(why("Ks8s4d2c7d").starts_with("The kept solve is of another board"));
    let said = "The kept solve starts on the river and this one on the turn";
    assert!(why("Ks8s4d2c").starts_with(said));
}
