//! The kept solve over HTTP: it stays through a build, a load and a solve,
//! with two players and with three, and goes when it is dropped.

mod mw_server;

use mw_server::{strategy, Server};
use serde_json::{json, Value};
use solver::{multiway, Storage};

fn act(index: usize) -> Value {
    json!({"type": "action", "index": index})
}

fn card(card: &str) -> Value {
    json!({"type": "card", "card": card})
}

/// A turn spot of two players.
fn turn(bets: &str) -> Value {
    let sizes = json!({"bet": bets, "raise": "3x", "donk": ""});
    json!({
        "board": "Ks8s4d2c", "range_oop": "QQ-99,AQs,KQs,JTs,AQo", "range_ip": "AA-TT,AKs,KQs,QJs,76s",
        "starting_pot": 20, "effective_stack": 90,
        "oop": [sizes, sizes, sizes], "ip": [sizes, sizes, sizes], "positions": ["BB", "BTN"],
    })
}

/// Solve the two-player spot and wait for the end.
fn solve_two(s: &Server) {
    let req = json!({"max_iterations": 100, "target_exploit_pct": 0.5});
    s.post("/api/solve", req);
    while s.get("/api/status")["state"] == "running" {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn kept_at(s: &Server, path: &Value) -> Value {
    s.post("/api/kept/node", json!({"path": path}))
}

/// The two show the same play (a small save rounds a little).
fn alike(a: &Value, b: &Value) -> bool {
    let (a, b) = (strategy(a), strategy(b));
    assert_eq!(a.len(), b.len());
    let each = a.iter().flatten().zip(b.iter().flatten());
    each.into_iter().all(|(x, y)| (x - y).abs() < 0.02)
}

#[test]
fn a_kept_solve_outlives_a_build_a_load_and_a_solve() {
    let s = Server::start("kept");
    assert_eq!(s.get("/api/kept"), Value::Null);
    let (_, why) = s.refused("/api/kept", json!({}));
    assert_eq!(why, "no spot built yet");
    s.post("/api/spot", turn("50"));
    let (_, why) = s.refused("/api/kept", json!({}));
    assert_eq!(why, "Solve this spot first.");
    solve_two(&s);
    // check, bet, call, 7h, check: BTN's decision on the river
    let river = json!([act(0), act(1), act(1), card("7h"), act(0)]);
    let node = |path: &Value| s.post("/api/node", json!({"path": path}));
    let before = [node(&json!([])), node(&river)];
    s.post("/api/save", json!({"name": "first"}));
    let kept = s.post("/api/kept", json!({}));
    assert_eq!(
        (&kept["board"], &kept["save"]),
        (&json!("Ks8s4d2c"), &json!(""))
    );
    // it is no save
    let saves = std::fs::read_dir(s.dir.join("saves")).unwrap();
    assert_eq!(saves.count(), 1);

    // other bet sizes: built, solved and compared, after a dealt card too
    s.post("/api/spot", turn("33 50"));
    assert_eq!(s.get("/api/kept"), kept);
    solve_two(&s);
    assert_eq!(s.get("/api/kept"), kept);
    let at = kept_at(&s, &json!([]));
    assert!(alike(&at["view"], &before[0]));
    assert_eq!(at["same"], json!([0, null, 1]));
    assert_eq!(
        at["differences"],
        json!(["turn bets 33 50, was 50", "river bets 33 50, was 50"])
    );
    let now = json!([act(0), act(2), act(1), card("7h"), act(0)]);
    let at = kept_at(&s, &now);
    assert!(alike(&at["view"], &before[1]));
    assert_eq!(
        (&at["view"]["board"], &at["view"]["pot"]),
        (&before[1]["board"], &before[1]["pot"])
    );
    // the bet that is new, and what comes after it
    let at = kept_at(&s, &json!([act(0), act(1), act(1), card("7h")]));
    let said = at["note"].as_str().unwrap();
    assert!(
        at["view"].is_null() && said.contains("no \"Bet 6.60 (33%)\" on the turn"),
        "{said}"
    );

    // while a solve runs nothing is compared, and nothing can be kept
    s.post(
        "/api/solve",
        json!({"max_iterations": 100000000, "target_exploit_pct": 0}),
    );
    let at = kept_at(&s, &json!([]));
    assert!(
        at["view"].is_null()
            && at["note"]
                .as_str()
                .unwrap()
                .contains("when this solve is done")
    );
    let (code, why) = s.refused("/api/kept", json!({}));
    assert!(
        code == 409 && why.starts_with("A solve is running"),
        "{why}"
    );
    s.post("/api/stop", Value::Null);
    assert!(kept_at(&s, &json!([]))["view"].is_object());

    // the save of the kept solve is opened: nothing is different
    s.post("/api/load", json!({"name": "first"}));
    assert_eq!(s.get("/api/kept"), kept);
    let at = kept_at(&s, &river);
    assert_eq!(
        (&at["differences"], &at["unchanged"]),
        (&json!([]), &json!(false))
    );
    assert!(alike(&at["view"], &node(&river)));

    // locked now and kept then: it is the save as it was solved
    let was = node(&json!([act(0)]));
    let mode = json!({"kind": "range", "freqs": [1, 0]});
    s.post("/api/lock", json!({"path": [act(0)], "mode": mode}));
    let again = s.post("/api/kept", json!({}));
    assert_eq!(
        (&again["locks"], &again["rounds"]),
        (&json!(0), &kept["rounds"])
    );
    let at = kept_at(&s, &json!([act(0)]));
    assert_eq!(at["differences"], json!(["1 lock, was none"]));
    assert!(alike(&at["view"], &was));

    // a save is kept in its place, and the open solve stays
    s.post("/api/spot", turn("50 100"));
    solve_two(&s);
    let open = node(&json!([]));
    s.refused("/api/kept", json!({"save": "none"}));
    assert_eq!(
        s.get("/api/kept"),
        again,
        "a save that is not there changes nothing"
    );
    let save = s.post("/api/kept", json!({"save": "first"}));
    assert_eq!(
        (&save["save"], &save["sizes"]),
        (&json!("first"), &kept["sizes"])
    );
    assert_eq!(
        (&save["rounds"], &save["seats"]),
        (&kept["rounds"], &json!(["BB", "BTN"]))
    );
    let near = |v: &Value| (v["exploit_pct"].as_f64().unwrap() * 1e6).round();
    assert_eq!(near(&save), near(&kept));
    assert_ne!(save["id"], kept["id"]);
    let at = kept_at(&s, &json!([]));
    assert_eq!(
        (&at["id"], &at["same"]),
        (&save["id"], &json!([0, 1, null]))
    );
    assert!(alike(&at["view"], &before[0]));
    assert!(node(&json!([])) == open, "the open solve is only read");

    // three players on this board: said, not compared
    s.post("spot", three([60, 45, 90], "Ks8s4d2c"));
    let said = kept_at(&s, &json!([]))["note"].clone();
    assert_eq!(
        said,
        "The kept solve has two players and this one three, so there is nothing to compare."
    );
    // four are not kept yet either
    s.post("/api/mw4/spot", four());
    let said = kept_at(&s, &json!([]))["note"].clone();
    assert_eq!(
        said,
        "The kept solve has two players and this one four, so there is nothing to compare."
    );
    let (_, why) = s.refused("/api/kept", json!({}));
    assert_eq!(why, "Solves with four players cannot be compared yet.");
    assert_eq!(s.get("/api/kept"), save);

    s.post("/api/kept/drop", Value::Null);
    assert_eq!(s.get("/api/kept"), Value::Null);
    let at = kept_at(&s, &json!([]));
    assert!(at["id"] == 0 && at["view"].is_null() && at["note"] == "");
}

fn three(stacks: [u32; 3], board: &str) -> Value {
    json!({
        "board": board, "ranges": ["AA,QQ,AK,QJ,T8s", "JJ-99,AK,KQ,JTs", "KK,TT-77,AQ,65s"],
        "starting_pot": 30, "stacks": stacks, "seats": ["SB", "BB", "BTN"],
        "sizes": [{"bet": "", "raise": ""}, {"bet": "", "raise": ""}, {"bet": "75", "raise": "a"}],
    })
}

fn four() -> Value {
    json!({
        "board": "Ks8s4d2c7h", "ranges": ["AA,QQ", "JJ,TT", "KK,99", "88,AKs"],
        "starting_pot": 30, "stacks": [60, 60, 60, 60],
        "sizes": [{"bet": "", "raise": ""}, {"bet": "", "raise": ""}, {"bet": "75", "raise": ""}],
    })
}

#[test]
fn three_players_are_compared_too() {
    let s = Server::start("kept-three");
    let board = "Ks9d4c7h2s";
    s.post("spot", three([60, 45, 90], board));
    s.solve("cpu");
    let lines = [
        json!([]),
        json!([act(0)]),
        json!([act(0), act(1)]),
        json!([act(0), act(1), act(0)]),
    ];
    let node = |path: &Value| s.post("node", json!({"path": path}));
    let before: Vec<Value> = lines.iter().map(node).collect();
    s.post("save", json!({"name": "first"}));
    let kept = s.post("/api/kept", json!({}));
    assert_eq!(
        (&kept["players"], &kept["stacks"]),
        (&json!(3), &json!([60.0, 45.0, 90.0]))
    );
    assert_eq!(kept["sizes"], json!(["river 75, raise a"]));
    assert_eq!(kept_at(&s, &json!([]))["unchanged"], true);

    // BB always checks after a check: another solve, the kept one as it was
    let mode = json!({"kind": "range", "freqs": [1, 0]});
    s.post("lock", json!({"path": [act(0)], "mode": mode}));
    s.solve("cpu");
    for (path, was) in lines.iter().zip(&before) {
        let at = kept_at(&s, path);
        assert_eq!(at["differences"], json!(["1 lock, was none"]));
        assert!(alike(&at["view"], was), "{path}");
        assert_eq!(at["view"]["live"], was["live"]);
    }
    assert!(!alike(&node(&json!([act(0)])), &before[1]));

    // another spot is built and solved, and a save of the old one taken
    s.post("spot", three([60, 45, 60], board));
    s.solve("cpu");
    let at = kept_at(&s, &json!([]));
    assert_eq!(at["differences"], json!(["BTN's stack 60, was 90"]));
    assert!(alike(&at["view"], &before[0]));
    let save = s.post("/api/kept", json!({"save": "first", "players": 3}));
    assert_eq!(
        (&save["save"], &save["seats"]),
        (&json!("first"), &json!(["SB", "BB", "BTN"]))
    );
    assert!(alike(&kept_at(&s, &json!([]))["view"], &before[0]));
    s.post("load", json!({"name": "first"}));
    let at = kept_at(&s, &json!([]));
    assert_eq!((&at["id"], &at["differences"]), (&save["id"], &json!([])));
    // locked first and kept then: the solve from before the lock
    s.post("lock", json!({"path": [act(0)], "mode": mode}));
    assert_eq!(s.post("/api/kept", json!({}))["locks"], 0);
    let at = kept_at(&s, &json!([act(0)]));
    assert_eq!(at["differences"], json!(["1 lock, was none"]));
    assert!(alike(&at["view"], &before[1]));
    assert!(!alike(&node(&json!([act(0)])), &before[1]));
}

/// An older save holds the whole solve, not the small form of it.
#[test]
fn an_older_save_is_kept_too() {
    let s = Server::start("kept-full");
    let file = |name: &str| s.dir.join("saves").join(name);
    s.post("/api/spot", turn("50"));
    solve_two(&s);
    let two = s.post("/api/node", json!({"path": []}));
    s.post("/api/save", json!({"name": "small"}));
    let mut open = solver::Solver::load(file("small.gto").to_str().unwrap()).unwrap();
    open.save(file("full.gto").to_str().unwrap()).unwrap();
    s.post("spot", three([60, 45, 90], "Ks9d4c7h2s"));
    s.solve("cpu");
    let three_way = s.post("node", json!({"path": []}));
    s.post("save", json!({"name": "small"}));
    let small = std::fs::File::open(file("3way/small.gtomw")).unwrap();
    let (open, _) = multiway::save::load(small, Storage::Compressed).unwrap();
    let full = std::fs::File::create(file("3way/full.gtomw")).unwrap();
    multiway::save::save(&open, Some(0.4), full).unwrap();

    for (players, was) in [(3, three_way), (2, two)] {
        let keep = |name| s.post("/api/kept", json!({"save": name, "players": players}));
        let (small, full) = (keep("small"), keep("full"));
        assert_eq!(full["save"], "full");
        for what in ["board", "rounds", "sizes", "stacks", "locks"] {
            assert_eq!(full[what], small[what], "{what}");
        }
        let (a, b) = (full["mb"].as_f64().unwrap(), small["mb"].as_f64().unwrap());
        assert!(a < b * 1.2, "packed: {a} MB, {b} MB");
        if players == 2 {
            s.post("/api/spot", turn("33 50"));
            solve_two(&s);
        } else {
            s.post("spot", three([60, 45, 60], "Ks9d4c7h2s"));
            s.solve("cpu");
        }
        assert!(alike(&kept_at(&s, &json!([]))["view"], &was));
    }
}

/// Kept in any case, and compared only where there is memory for a second
/// solve: the limit leaves room for one.
#[test]
fn without_the_memory_it_says_so() {
    let probe = Server::start("kept-memory");
    let need = probe.post("/api/spot", turn("50"))["arena_mb"].clone();
    drop(probe);
    let limit = format!("{}", need.as_f64().unwrap() * 1.7);
    let s = Server::start_with("kept-memory", &[("SOLVER_MEM_MB", &limit)]);
    s.post("/api/spot", turn("50"));
    solve_two(&s);
    s.post("/api/kept", json!({}));
    let mode = json!({"kind": "range", "freqs": [1, 1]});
    s.post("/api/lock", json!({"path": [act(0)], "mode": mode}));
    let at = kept_at(&s, &json!([]));
    let said = at["note"].as_str().unwrap();
    assert!(
        at["why"] == "memory" && said.starts_with("To compare, the kept solve needs "),
        "{said}"
    );
    assert_eq!(at["differences"], json!(["1 lock, was none"]));
    // it stays kept, and the spot can be built and solved as before
    s.post("/api/spot", turn("50"));
    solve_two(&s);
    assert!(s.get("/api/kept").is_object());
}
