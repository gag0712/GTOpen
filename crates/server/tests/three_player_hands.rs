//! My Hands over HTTP: what a check of three-player flops keeps on the way.

mod mw_server;

use mw_server::Server;
use serde_json::{json, Value};

fn job(id: &str, ranges: [&str; 3], bet: &str) -> Value {
    let sizes = json!({"bet": bet, "raise": ""});
    json!({
        "id": id, "hero": 0, "combo": "7h7c", "leaner": [],
        "steps": [{"kind": "action", "who": 0, "action": "check"}],
        "spot": {
            "board": "Ks9d4c", "ranges": ranges, "seats": ["SB", "BB", "BTN"],
            "starting_pot": 10, "stacks": [20, 20, 20],
            "sizes": [sizes, sizes, sizes], "max_raises": 1, "allin_threshold": 100,
        },
    })
}

/// A flop of three can take the processor a quarter of an hour. One that is
/// solved is on the disk while the next is worked on, so a GTOpen that is
/// closed or killed in the middle of that has not solved it for nothing.
#[test]
fn a_solved_flop_is_kept_while_the_next_is_solved() {
    let s = Server::start("three-hands");
    let wide = "22+,A9s+,KTs+,AJo+";
    let doc = json!({"hands": []});
    s.post(
        "/api/hands/save",
        json!({"name": "s", "doc": doc, "fresh": true}),
    );
    let jobs = [
        job("quick", ["77", "QQ", "AA"], "60"),
        job("slow", [wide, wide, wide], "60"),
    ];
    let run = json!({"name": "s", "jobs": jobs, "max_iterations": 40, "target": 0.001});
    s.post("/api/hands/run", run);
    let first = loop {
        let st = s.get("/api/hands/status");
        assert_eq!((&st["running"], &st["error"]), (&json!(true), &json!("")));
        if st["done"] == 1 {
            break s.post("/api/hands/get", json!({"name": "s"}))["results"].clone();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(first["quick"]["ok"], true, "{first}");
    let file = std::fs::read_to_string(s.dir.join("saves/hands/s.flops.json")).unwrap();
    assert!(file.contains("\"quick\""), "{file}");
    s.post("/api/hands/stop", json!({}));
}
