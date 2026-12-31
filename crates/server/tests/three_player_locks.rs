//! Node locks of a three-player spot over HTTP, against a server of its own:
//! the spot is one per program, and other tests build two-player spots, which
//! drop it. It runs in a folder of its own, so its saves touch nobody's.

mod mw_server;

use mw_server::{strategy, Server};
use serde_json::{json, Value};

#[test]
fn three_player_locks_over_http() {
    let s = Server::start("mw-locks");
    let root = json!({"path": []});
    let (code, why) = s.refused("lock", json!({"path": [], "mode": {"kind": "freeze"}}));
    assert_eq!(code, 400);
    assert_eq!(why, "no 3-way spot built yet");

    s.post(
        "spot",
        json!({
            "board": "Ks9d4c7h2s",
            "ranges": ["AA,KK,AK,QJ,T8s", "QQ-99,AK,KQ,JTs", "KK,TT-77,AQ,65s"],
            "starting_pot": 30, "stacks": [60, 60, 60],
            "sizes": [{"bet": "", "raise": ""}, {"bet": "", "raise": ""}, {"bet": "75", "raise": "a"}],
            "seats": ["SB", "BB", "BTN"],
        }),
    );
    assert_eq!(s.get("status")["solves"], 0);
    let st = s.solve("auto");
    assert_eq!(
        (&st["state"], &st["solves"]),
        (&json!("done"), &json!(1)),
        "{st}"
    );
    let free = strategy(&s.post("node", root.clone()));
    // whether the solve on screen is from before the last change of the locks
    let moved = || s.get("locks/history")["locks_moved"] == true;

    // refused locks say why and change nothing
    for (body, why) in [
        (
            json!({"path": [], "mode": {"kind": "range", "freqs": [1]}}),
            "expected 2 action",
        ),
        (
            json!({"path": [{"type": "action", "index": 7}], "mode": {"kind": "freeze"}}),
            "out of range",
        ),
        (
            json!({"path": [], "mode": {"kind": "hands", "edits": [{"combo": "3h3d", "freqs": [1, 0]}]}}),
            "3h3d is not in SB's range",
        ),
    ] {
        let (code, reply) = s.refused("lock", body);
        assert!(code == 400 && reply.contains(why), "{code} {reply}");
    }
    let (code, _) = s.refused(
        "lock",
        json!({"path": [], "mode": {"kind": "freeze"}, "x": 1}),
    );
    assert_eq!(code, 422, "an unknown field");
    assert_eq!(s.get("locks"), json!([]));
    assert!(!moved());

    // SB checks, BB bets, BTN folds: SB always folds, his check stays as it is
    let at = json!([0, 1, 0].map(|i| json!({"type": "action", "index": i})));
    let out = s.post(
        "lock",
        json!({"path": at, "mode": {"kind": "range", "freqs": [100, 0, 0]}, "lock_path_own": true}),
    );
    assert_eq!(out["frozen"], 1);
    assert_eq!(out["history"]["locks_moved"], true);
    let edit = out["history"]["undo"][0].as_str().unwrap();
    assert!(
        edit.starts_with("Lock frequencies · Ks9d4c7h2s Check > Bet")
            && edit.ends_with("(+1 earlier decision frozen)"),
        "{edit}"
    );
    let list = s.get("locks/list");
    let locks = list["locks"].as_array().unwrap();
    assert_eq!(locks.len(), 2, "{list}");
    assert_eq!(
        (&locks[0]["kind"], &locks[1]["kind"]),
        (&json!("kept"), &json!("manual"))
    );
    assert_eq!((&locks[1]["path"], &locks[1]["player"]), (&at, &json!(0)));
    assert_eq!(s.get("locks").as_array().unwrap().len(), 2);

    // one undoable edit each
    assert_eq!(s.post("locks/clear", Value::Null)["removed"], 2);
    assert_eq!(
        s.post("locks/undo", Value::Null)["label"],
        "Clear all locks"
    );
    s.post("locks/undo", Value::Null);
    assert_eq!(s.get("locks"), json!([]));
    assert_eq!(s.post("locks/undo", Value::Null)["label"], Value::Null);
    s.post("locks/redo", Value::Null);
    assert_eq!(s.get("locks/history")["locked_nodes"], 2);

    // while a solve runs the locks stay as they are
    let endless = json!({"max_iterations": 100000000, "target_exploit_pct": 0});
    s.post("solve", endless);
    for (path, body) in [
        ("lock", json!({"path": [], "mode": {"kind": "freeze"}})),
        ("unlock", root.clone()),
        ("locks/clear", Value::Null),
        ("locks/undo", Value::Null),
        ("locks/redo", Value::Null),
    ] {
        let (code, why) = s.refused(path, body);
        assert!(
            code == 409 && why.contains("stop it first"),
            "{path}: {code} {why}"
        );
    }
    assert_eq!(s.get("locks").as_array().unwrap().len(), 2, "reading works");
    s.post("stop", Value::Null);

    // the locked decisions come out of a solve as they went in
    let st = s.solve("auto");
    assert_eq!(
        (&st["state"], &st["solves"]),
        (&json!("done"), &json!(3)),
        "{st}"
    );
    assert_eq!(st["gpu"], false);
    assert!(!moved(), "all three have adapted");
    let node = s.post("node", json!({"path": at}));
    assert_eq!(node["locked"], true);
    for row in strategy(&node) {
        assert!((row[0] - 1.0).abs() < 1e-6, "{row:?}");
    }
    let kept = s.post("node", root.clone());
    assert_eq!(kept["locked"], true);
    assert_eq!(strategy(&kept), free);
    let reply = s.post("exploit", json!({"path": at, "exploiter": 0}));
    assert_eq!(reply["locked"], true);

    // and through a save
    s.post("save", json!({"name": "locked"}));
    s.post("locks/clear", Value::Null);
    let st = s.post("load", json!({"name": "locked"}));
    assert_eq!(st["state"], "done");
    assert_eq!(s.get("locks").as_array().unwrap().len(), 2);
    assert_eq!(strategy(&s.post("node", root.clone())), free);
    let out = s.post("unlock", json!({"path": at}));
    assert_eq!(out["removed"], true);
    assert_eq!(s.post("unlock", json!({"path": at}))["removed"], false);
    assert_eq!(s.post("node", json!({"path": at}))["locked"], false);

    // the accuracy on hand is from before a lock that changed: a save made now
    // does not claim it
    let always = json!({"path": [], "mode": {"kind": "range", "freqs": [0, 100]}});
    s.post("lock", always.clone());
    s.post("save", json!({"name": "changed"}));
    let st = s.post("load", json!({"name": "changed"}));
    assert_eq!(st["exploit_pct"], 0.0, "{st}");
    assert!(moved(), "the save says that it is from before the lock");

    // Individual models survive a small save alongside a manual lock.
    for player in [1, 2] {
        let out = s.post("profile_locks", json!({
            "player":player, "aggressor":2, "name":"Reader",
            "stats":{"cbet":[70,60,50],"fold_to_bet":[60,55,50],"raise_bet":8,"donk":10,"bet_size":"min"}
        }));
        assert!(out["locked"].as_u64().unwrap() > 0);
    }
    let list = s.get("locks/list");
    assert_eq!(list["locks"].as_array().unwrap().len(), 1);
    assert_eq!(s.get("locks/history")["profile_players"], json!([1, 2]));
    s.post("save", json!({"name":"models"}));
    s.post("locks/clear", Value::Null);
    assert_eq!(s.get("locks/list")["profile"], json!([0, 0, 0]));
    s.post("load", json!({"name":"models"}));
    assert_eq!(s.get("locks/list")["profile"], list["profile"]);
    let (code, _) = s.call("DELETE", "profile_locks?player=2", &json!({"player":1}));
    assert_eq!(code, 400);
    let (code, reply) = s.call("DELETE", "profile_locks?player=2", &Value::Null);
    assert_eq!(code, 200, "{reply}");
    assert_eq!(s.get("locks/history")["profile_players"], json!([1]));
    s.post("locks/undo", Value::Null);
    assert_eq!(s.get("locks/list")["profile"], list["profile"]);
    s.post("locks/redo", Value::Null);
    assert_eq!(s.get("locks/history")["profile_players"], json!([1]));
    assert_eq!(s.get("locks/list")["locks"].as_array().unwrap().len(), 1);

    // nor does the screen when the solve that takes the lock up is stopped at
    // once (on a turn that is before its first round)
    let row = json!({"bet": "66", "raise": "60"});
    s.post(
        "spot",
        json!({
            "board": "Ks9d4c7h",
            "ranges": ["22+,A2s+,K7s+,Q8s+,J8s+,A9o+,KTo+", "22+,A2s+,K7s+,T8s+,97s+,A9o+", "22+,A2s+,Q8s+,J8s+,87s,76s,KTo+,QJo"],
            "starting_pot": 30, "stacks": [60, 60, 60], "sizes": [row, row, row],
        }),
    );
    let free = s.solve("cpu");
    s.post("lock", always);
    s.post(
        "solve",
        json!({"max_iterations": 1000, "target_exploit_pct": 0.01, "engine": "cpu"}),
    );
    s.post("stop", Value::Null);
    let st = s.get("status");
    assert_eq!(st["state"], "stopped");
    let pct = |st: &Value| st["exploit_pct"].as_f64().unwrap();
    assert!(pct(&st) > 1.5 * pct(&free), "{st}, free {free}");
    // nobody has adapted to the lock then, which is not taken for an answer to
    // it, not from a save either
    for loaded in [false, true] {
        if loaded {
            s.post("save", json!({"name": "stopped"}));
            let saved = s.post("load", json!({"name": "stopped"}));
            assert_eq!(saved["iteration"], free["iteration"]);
        }
        assert!(moved());
        let (_, why) = s.refused("/api/kept", json!({}));
        assert!(why.contains("Solve it again"), "{why}");
        let (_, why) = s.refused("why", json!({"path": [], "groups": [[], [], []]}));
        assert!(why.contains("Solve again"), "{why}");
    }
    s.post("solve", json!({"max_iterations": 2, "engine": "cpu"}));
    while s.get("status")["state"] == "running" {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!moved());
    assert_eq!(s.post("/api/kept", json!({}))["locks"], 1);
}

/// `SOLVER_GPU=0`, which the servers here have, keeps three-player solves off
/// the card too. Where the user asked for the card the page says why.
#[test]
fn a_card_that_is_switched_off_is_left_alone() {
    let s = Server::start("mw-switched-off");
    s.post(
        "spot",
        json!({
            "board": "Ks9d4c7h2s",
            "ranges": ["AA,KK,AK,QJ,T8s", "QQ-99,AK,KQ,JTs", "KK,TT-77,AQ,65s"],
            "starting_pot": 30, "stacks": [60, 60, 60],
            "sizes": [{"bet": "", "raise": ""}, {"bet": "", "raise": ""}, {"bet": "75", "raise": ""}],
        }),
    );
    let st = s.solve("gpu");
    let why = st["error"].as_str().unwrap_or_default();
    assert_eq!(st["state"], "error", "{st}");
    // (a GTOpen built without a card's engine has another reason)
    let card = cfg!(any(
        feature = "card",
        all(feature = "metal", target_os = "macos")
    ));
    let said = if card {
        "it is switched off (SOLVER_GPU=0)"
    } else {
        "cannot use a GPU"
    };
    assert!(why.contains(said), "{why}");
    let st = s.solve("auto");
    assert_eq!(
        (&st["state"], &st["gpu"]),
        (&json!("done"), &json!(false)),
        "{st}"
    );
}
