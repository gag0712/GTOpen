//! Node locks of a three-player spot over HTTP, against a server of its own:
//! the spot is one per program, and other tests build two-player spots, which
//! drop it. It runs in a folder of its own, so its saves touch nobody's.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};

use serde_json::{json, Value};

struct Server {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Server {
    fn start() -> Server {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .unwrap()
            .port();
        let dir = std::env::temp_dir().join(format!("gtopen-mw-locks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_gto-server"))
            .current_dir(&dir)
            .env("PORT", port.to_string())
            .env("SOLVER_GPU", "0")
            .env_remove("GTOPEN_HOST")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let server = Server { child, port, dir };
        for _ in 0..600 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return server;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the server did not start");
    }

    fn call(&self, method: &str, path: &str, body: &Value) -> (u16, String) {
        // No body where there is nothing to say, and all of it in one piece:
        // a call that reads no body may close before a late one arrives, and
        // the connection is then reset with the reply still on its way.
        let body = match body {
            Value::Null => String::new(),
            body => body.to_string(),
        };
        let request = format!(
            "{method} /api/mw/{path} HTTP/1.0\r\nHost: localhost\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply)
            .unwrap_or_else(|e| panic!("{path} {body}: {e}, after {reply:?}"));
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        let code = head.split(' ').nth(1).unwrap().parse().unwrap();
        (code, body.to_string())
    }

    fn post(&self, path: &str, body: Value) -> Value {
        let (code, reply) = self.call("POST", path, &body);
        assert_eq!(code, 200, "{path} {body}: {reply}");
        serde_json::from_str(&reply).unwrap()
    }

    fn refused(&self, path: &str, body: Value) -> (u16, String) {
        let (code, reply) = self.call("POST", path, &body);
        assert_ne!(code, 200, "{path} {body}: {reply}");
        (code, reply)
    }

    fn get(&self, path: &str) -> Value {
        let (code, reply) = self.call("GET", path, &Value::Null);
        assert_eq!(code, 200, "{path}: {reply}");
        serde_json::from_str(&reply).unwrap()
    }

    /// Solve and wait for the end.
    fn solve(&self, engine: &str) -> Value {
        let req = json!({"max_iterations": 300, "target_exploit_pct": 0.5, "engine": engine});
        self.post("solve", req);
        loop {
            let st = self.get("status");
            if st["state"] != "running" {
                return st;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// How often the player to act takes each action with every hand.
fn strategy(node: &Value) -> Vec<Vec<f64>> {
    let p = node["player"].as_u64().unwrap() as usize;
    let hands = node["players"][p]["hands"].as_array().unwrap();
    let row = |h: &Value| serde_json::from_value(h["strategy"].clone()).unwrap();
    hands.iter().map(row).collect()
}

#[test]
fn three_player_locks_over_http() {
    let s = Server::start();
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

    // SB checks, BB bets, BTN folds: SB always folds, his check stays as it is
    let at = json!([0, 1, 0].map(|i| json!({"type": "action", "index": i})));
    let out = s.post(
        "lock",
        json!({"path": at, "mode": {"kind": "range", "freqs": [100, 0, 0]}, "lock_path_own": true}),
    );
    assert_eq!(out["frozen"], 1);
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
    s.post("save", json!({"name": "stopped"}));
    let saved = s.post("load", json!({"name": "stopped"}));
    for key in ["iteration", "exploit_pct"] {
        assert_eq!(saved[key], st[key], "{key} of {st}");
    }
    let pct = |st: &Value| st["exploit_pct"].as_f64().unwrap();
    assert!(pct(&st) > 1.5 * pct(&free), "{st}, free {free}");
}
