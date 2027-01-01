//! "Closer from here" and "Other bet sizes" at a decision of a three-player
//! solve, over HTTP. The calls are the two-player ones: which spot is loaded
//! says what they work on.

mod mw_server;

use mw_server::{strategy, Server};
use serde_json::{json, Value};

fn line(path: &[usize]) -> Value {
    path.iter()
        .map(|index| json!({"type": "action", "index": index}))
        .collect()
}

fn spot(board: &str, river_bet: &str) -> Value {
    json!({
        "board": board,
        "ranges": ["AA,KK,AK,QJ,T8s", "QQ-99,AK,KQ,JTs", "KK,TT-77,AQ,65s"],
        "starting_pot": 30, "stacks": [60, 45, 90],
        "sizes": [{"bet": "", "raise": ""}, {"bet": "", "raise": ""}, {"bet": river_bet, "raise": "a"}],
        "seats": ["SB", "BB", "BTN"],
    })
}

/// The answer when the work has ended.
fn ended(s: &Server) -> Value {
    loop {
        let st = s.get("/api/resize");
        if st["running"] == false {
            return st;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn labels(node: &Value) -> Vec<&str> {
    let actions = node["actions"].as_array().unwrap().iter();
    actions.map(|a| a["label"].as_str().unwrap()).collect()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v}"))
}

/// A line whose last step is taken now and then, but under 1% of the time,
/// with a decision after it.
fn rare_line(s: &Server) -> Vec<usize> {
    let mut todo = vec![vec![]];
    while let Some(path) = todo.pop() {
        let node = s.post("node", json!({"path": line(&path)}));
        let p = node["player"].as_u64().unwrap() as usize;
        let hands = node["players"][p]["hands"].as_array().unwrap();
        let reach: Vec<f64> = hands.iter().map(|h| num(&h["reach"])).collect();
        let plays = strategy(&node);
        for (a, next) in node["next"].as_array().unwrap().iter().enumerate() {
            let taken: f64 = reach.iter().zip(&plays).map(|(r, x)| r * x[a]).sum();
            let share = taken / reach.iter().sum::<f64>();
            if next == "action" && share > 1e-4 {
                let on = [&path[..], &[a]].concat();
                if share < 0.01 {
                    return on;
                }
                todo.push(on);
            }
        }
    }
    panic!("every step is played");
}

#[test]
fn solving_on_with_three_players_over_http() {
    let s = Server::start("mw-resize");
    let at = |path: &[usize]| json!({"path": line(path)});
    let closer = |path: &[usize]| json!({"path": line(path), "closer": true});
    let sizes = |path: &[usize], menus: &[&str]| json!({"path": line(path), "menus": menus});
    s.post("spot", spot("Ks9d4c7h2s", "75"));
    let (code, why) = s.refused("/api/resize", closer(&[0]));
    assert_eq!((code, why.as_str()), (400, "Solve this spot first."));
    s.solve("cpu");
    // everything the page could read, before and after
    let picture = || {
        let lines = [&[][..], &[0], &[1], &[0, 1], &[0, 0], &[1, 0], &[0, 1, 1]];
        lines.map(|path| s.post("node", at(path)))
    };
    let before = picture();

    // a line that is hardly played: how far off, and closer
    let rare = rare_line(&s);
    let now = s.post("/api/resize/loaded", at(&rare));
    assert_eq!(
        (&now["id"], &now["running"], &now["rows"]),
        (&json!(0), &json!(false), &json!([]))
    );
    let said = now["hands"].as_str().unwrap();
    assert!(
        ["SB", "BB", "BTN"].iter().any(|who| said.starts_with(who))
            && said.contains(" takes \"")
            && said.contains("so the hands that get here are not reliable"),
        "{said}"
    );
    let (_, why) = s.refused("/api/resize", sizes(&rare, &["50"]));
    assert!(why.starts_with("Nothing after \""), "{why}");
    let first = s.post("/api/resize", closer(&rare));
    assert_eq!(
        (&first["closer"], &first["gap"]),
        (&json!(true), &now["gap"])
    );
    let st = ended(&s);
    assert_eq!((&st["error"], &st["menus"]), (&json!(""), &json!([""])));
    let (gap, pot) = (num(&st["rows"][0]["gap"]), num(&st["pot"]));
    assert!(gap / pot * 100.0 <= num(&st["target_pct"]) + 1e-6, "{st}");
    assert!(gap < num(&st["gap"]) / 1.9, "{st}");
    let show = |path: &[usize], row: usize| json!({"id": st["id"], "row": row, "path": line(path)});
    let (own, full) = (
        s.post("/api/resize/node", show(&rare, 0)),
        s.post("node", at(&rare)),
    );
    assert_eq!(labels(&own), labels(&full));
    for same in [
        "board",
        "pot",
        "put",
        "live",
        "player",
        "node_type",
        "history",
    ] {
        assert_eq!(own[same], full[same], "{same}");
    }

    // where one has folded it goes on with the other two
    let two_left = [0, 1, 0];
    s.post("/api/resize", closer(&two_left));
    let st = ended(&s);
    assert_eq!((&st["error"], &st["player"]), (&json!(""), &json!(0)));
    let show = json!({"id": st["id"], "row": 0, "path": line(&two_left)});
    let own = s.post("/api/resize/node", show);
    assert_eq!(own["live"], json!([true, true, false]));

    // other sizes, compared and shown at the decision and after it
    s.post(
        "/api/resize",
        sizes(&[0], &["33", "75", "33 75", "500", "600"]),
    );
    let st = ended(&s);
    assert_eq!(st["error"], "");
    let rows = st["rows"].as_array().unwrap();
    let menus: Vec<&str> = rows.iter().map(|r| r["menu"].as_str().unwrap()).collect();
    assert_eq!(menus, ["33", "75", "33 75", "500"], "600% is all-in too");
    assert_eq!(rows[2]["freqs"].as_array().unwrap().len(), 2);
    let show = |path: &[usize]| json!({"id": st["id"], "row": 2, "path": line(path)});
    let own = s.post("/api/resize/node", show(&[0]));
    assert_eq!(labels(&own), ["Check", "Bet 9.90 (33%)", "Bet 22.50 (75%)"]);
    let own = s.post("/api/resize/node", show(&[0, 1, 0]));
    assert_eq!(
        (&own["player"], &own["live"][2]),
        (&json!(0), &json!(false))
    );
    s.refused("/api/resize/node", show(&[1]));
    assert!(picture() == before, "the solve is only read");

    // a lock changes: the answers go. Behind a check it comes along with any
    // sizes, behind a bet only where the bet is still there.
    let lock = |path: &[usize], freqs: &[u32]| {
        let mode = json!({"kind": "range", "freqs": freqs});
        s.post("lock", json!({"path": line(path), "mode": mode}));
    };
    lock(&[0, 0], &[1, 3]);
    let (code, _) = s.refused("/api/resize/node", show(&[0]));
    assert_eq!(code, 409);
    s.post("/api/resize", sizes(&[0], &["33"]));
    let st = ended(&s);
    let own = s.post(
        "/api/resize/node",
        json!({"id": st["id"], "row": 0, "path": line(&[0, 0])}),
    );
    assert_eq!(own["locked"], true);
    lock(&[0, 1], &[1, 1, 1]);
    let (code, why) = s.refused("/api/resize", sizes(&[0], &["75", "33"]));
    assert!(
        code == 400 && why.contains("after \"Bet 22.50 (75%)\"") && why.len() <= 180,
        "{why}"
    );
    assert_eq!(s.get("/api/resize")["id"], 0, "nothing was started");

    // a solve starts, or another spot is opened: the answers go, and while it
    // runs nothing is solved beside it
    s.post("/api/resize", closer(&[0]));
    let endless = json!({"max_iterations": 100000000, "target_exploit_pct": 0});
    s.post("solve", endless);
    assert_eq!(s.get("/api/resize")["id"], 0);
    for path in ["/api/resize", "/api/resize/loaded"] {
        let body = if path == "/api/resize" {
            closer(&[0])
        } else {
            at(&[0])
        };
        let (code, why) = s.refused(path, body);
        assert!(code == 409 && why.contains("A solve is running"), "{why}");
    }
    s.post("stop", Value::Null);
    s.post("/api/resize", closer(&[0]));
    assert_ne!(s.get("/api/resize")["id"], 0);
    s.post(
        "/api/spot",
        json!({
            "board": "Ks8s4d2c7h", "range_oop": "QQ-99,AQs,KQs", "range_ip": "AA-TT,AKs,KQs",
            "starting_pot": 20, "effective_stack": 90,
            "oop": vec![json!({"bet": "50", "raise": "60", "donk": ""}); 3],
            "ip": vec![json!({"bet": "50", "raise": "60", "donk": ""}); 3],
        }),
    );
    assert_eq!(s.get("/api/resize")["id"], 0);
    // and now it is the two-player spot that is asked
    let (_, why) = s.refused("/api/resize", closer(&[0]));
    assert_eq!(why, "Solve this spot first.");
}

/// STOP ends the work within a round and keeps what is done, and asking for
/// the numbers of the loaded play holds nobody up.
#[test]
fn it_can_be_stopped_and_browsed_beside() {
    let s = Server::start("mw-resize-stop");
    let mut turn = spot("Ks9d4c7h", "75");
    turn["sizes"][1] = json!({"bet": "60", "raise": "a"});
    turn["ranges"] = vec!["22+,A2s+,K9s+,QTs+,JTs,AJo+,KQo"; 3].into();
    s.post("spot", turn);
    let brief = json!({"max_iterations": 5, "target_exploit_pct": 0, "engine": "cpu"});
    s.post("solve", brief);
    while s.get("status")["state"] == "running" {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let menus = ["20", "30", "45", "65", "95", "140"];
    let st = s.post("/api/resize", json!({"path": [], "menus": menus}));
    assert_eq!(st["running"], true);
    s.post("node", json!({"path": []}));
    let st = s.post("/api/resize/stop", Value::Null);
    assert_eq!(st["running"], false);
    let done = st["rows"].as_array().unwrap().len();
    assert!(done < menus.len());
    std::thread::sleep(std::time::Duration::from_millis(300));
    let later = s.get("/api/resize");
    assert_eq!(later["rows"].as_array().unwrap().len(), done);
    assert_eq!(
        (&later["running"], &later["error"]),
        (&json!(false), &json!(""))
    );
    // unasked nothing starts that takes more than a moment, and what does not
    // start leaves the answers there are
    let checks = line(&[0, 0, 0]);
    let card = json!({"type": "card", "card": "2s"});
    let river = json!([&checks.as_array().unwrap()[..], &[card]].concat());
    let asked = s.post("/api/resize", json!({"path": river, "closer": true}));
    while s.get("/api/resize")["running"] == true {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for (path, starts) in [(json!([]), false), (river.clone(), true)] {
        let itself = json!({"path": path, "menus": ["33"], "by_itself": true});
        let st = s.post("/api/resize", itself);
        assert_eq!(st["id"] != 0, starts, "{st}");
        let held = s.get("/api/resize");
        assert_eq!(held["id"] == asked["id"], !starts, "{held}");
        if !starts {
            assert_eq!(held["rows"].as_array().unwrap().len(), 1);
            let at = json!({"id": asked["id"], "row": 0, "path": river});
            s.post("/api/resize/node", at);
        }
    }
}
