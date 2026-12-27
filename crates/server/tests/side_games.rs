//! Side games over HTTP: from the Preflop Lab to a flop and its answer, in
//! saves (the original GTOpen's too) and in KEEP TO COMPARE, and refused where
//! a tournament pays prizes.

mod mw_server;

use mw_server::Server;
use serde_json::{json, Value};

const MADE_BY_THE_ORIGINAL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../solver/tests/fixtures/original_side_game_"
);

fn act(index: usize) -> Value {
    json!({"type": "action", "index": index})
}

/// The first line of a save: what kind of file it says it is.
fn line(file: &std::path::Path) -> String {
    let bytes = std::fs::read(file).unwrap();
    let end = bytes.iter().position(|&b| b == b'\n').unwrap();
    String::from_utf8(bytes[..end].to_vec()).unwrap()
}

/// Wait for the end of a solve.
fn done(s: &Server, status: &str) -> Value {
    loop {
        let st = s.get(status);
        if st["state"] != "running" {
            return st;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// What the original wrote opens with its side game, goes on, and is saved so
/// that the side game stays with it.
#[test]
fn saves_of_the_original_open_and_go_on() {
    let s = Server::start("side-saves");
    let put = |from: &str, to: &str| {
        let to = s.dir.join("saves").join(to);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(format!("{MADE_BY_THE_ORIGINAL}{from}.bin"), to).unwrap();
    };
    put("two", "theirs.gto");
    put("three", "3way/theirs.gtomw");
    put("lab", "preflop/theirs.gtop");

    // two players
    s.post("/api/load", json!({"name": "theirs"}));
    let st = s.get("/api/status");
    let gains = json!([[4.0, -4.0], [-1.0, 2.5]]);
    assert_eq!(st["spot_request"]["side_gains"], gains, "{st}");
    assert_eq!(st["iteration"], 40);
    s.post(
        "/api/solve",
        json!({"max_iterations": 40, "target_exploit_pct": 0}),
    );
    assert_eq!(done(&s, "/api/status")["iteration"], 80);
    s.post("/api/save", json!({"name": "ours"}));
    assert_eq!(line(&s.dir.join("saves/ours.gto")), "GTOSOLVES");
    s.post("/api/load", json!({"name": "ours"}));
    let st = s.get("/api/status");
    assert_eq!(st["spot_request"]["side_gains"], gains);
    assert_eq!(st["iteration"], 80);

    // three players
    s.post("load", json!({"name": "theirs"}));
    let gains = json!([[6.0, -4.0, -2.0], [-1.0, 1.0, 0.0], [-5.0, -5.0, 10.0]]);
    let st = s.get("status");
    assert_eq!(st["spot_request"]["side_gains"], gains, "{st}");
    s.post("save", json!({"name": "ours"}));
    assert_eq!(line(&s.dir.join("saves/3way/ours.gtomw")), "GTOMWS");
    s.post("load", json!({"name": "ours"}));
    assert_eq!(s.get("status")["spot_request"]["side_gains"], gains);

    // the Lab, with what its game is priced by
    let cache = s.dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    for file in ["leaf_net_v1.bin", "realization_fit.json"] {
        let shipped = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cache/");
        std::fs::copy(format!("{shipped}{file}"), cache.join(file)).unwrap();
    }
    let lab = s.post("/api/preflop/load", json!({"name": "theirs"}));
    let game = lab["config"]["side_game"].clone();
    assert!(game["kind"].is_string(), "{lab}");
    s.post("/api/preflop/save", json!({"name": "ours"}));
    assert_eq!(line(&s.dir.join("saves/preflop/ours.gtop")), "GTOPREFLOPF");
    let lab = s.post("/api/preflop/load", json!({"name": "ours"}));
    assert_eq!(lab["config"]["side_game"], game);
}

fn lab(side_game: Value) -> Value {
    json!({
        "positions": ["BTN", "SB", "BB"], "stack": 20.0, "posts": [0.0, 0.5, 1.0],
        "limp": false, "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 2,
        "add_allin": false, "rake_pct": 5.0, "rake_cap": 1.0, "realization": "balanced",
        "side_game": side_game,
    })
}

/// The side game goes with a flop of the Lab, and what is shown of the solve
/// adds up with it.
#[test]
fn from_the_lab_to_the_river() {
    let s = Server::start("side-flop");
    let stand_up = json!({"kind": "stand_up", "amount": 3.0, "standing": [true, true, true]});
    // (nine to win for a seat that stands, half of it lost by each other one)
    let gains = json!([[3.0, -1.5, -1.5], [-1.5, 3.0, -1.5], [-1.5, -1.5, 3.0]]);
    let said = s.post("/api/preflop/estimate", lab(stand_up.clone()));
    assert_eq!(said["side_gains"], gains);
    s.post("/api/preflop/spot", lab(stand_up));
    s.post("/api/preflop/solve", json!({"iterations": 60}));
    done(&s, "/api/preflop/status");
    // the button opens, the small blind folds, the big blind calls
    let flop = s.post("/api/preflop/export", json!({"path": [1, 0, 1]}));
    let pair = json!([[3.0, -1.5], [-1.5, 3.0]]);
    assert_eq!(flop["side_gains"], pair, "{flop}");

    let spot = |side_gains: Value| {
        let none = json!({"bet": "", "raise": "", "donk": ""});
        let river = json!({"bet": "75", "raise": "", "donk": ""});
        json!({
            "board": "Ks8s4d2c7h", "range_oop": flop["range_oop"], "range_ip": flop["range_ip"],
            "starting_pot": flop["pot_bb"], "effective_stack": flop["eff_stack_bb"],
            "rake_pct": 5.0, "rake_cap": 1.0,
            "oop": [none, none, river], "ip": [none, none, river],
            "positions": [flop["oop_pos"], flop["ip_pos"]], "side_gains": side_gains,
        })
    };
    let solve = |side_gains: Value| {
        s.post("/api/spot", spot(side_gains));
        s.post(
            "/api/solve",
            json!({"max_iterations": 400, "target_exploit_pct": 0.1}),
        );
        done(&s, "/api/status")
    };
    solve(Value::Null);
    let without = s.post("/api/node", json!({"path": [act(0), act(1)]}));
    let kept = s.post("/api/kept", json!({}));
    assert!(kept.is_object());
    let st = solve(pair.clone());
    assert_eq!(st["spot_request"]["side_gains"], pair);
    // the kept solve is told apart by it
    let at = s.post("/api/kept/node", json!({"path": []}));
    assert_eq!(at["differences"], json!(["with a side game, was without"]));

    // Facing the bet, giving up is worth nothing, and winning is worth more
    // than the pot: more is called.
    let with = s.post("/api/node", json!({"path": [act(0), act(1)]}));
    let folds = |node: &Value| {
        assert_eq!(node["actions"][0]["label"], "Fold");
        let caller = node["player"].as_u64().unwrap() as usize;
        let hands = node["players"][caller]["hands"].as_array().unwrap();
        let (mut all, mut folded) = (0.0, 0.0);
        for hand in hands {
            let of = |key: &str| hand[key].as_f64().unwrap();
            all += of("reach") * of("valid");
            folded += of("reach") * of("valid") * hand["strategy"][0].as_f64().unwrap();
            let ev = hand["evs"][0].as_f64();
            assert!(ev.is_none_or(|ev| ev.abs() < 1e-4), "{hand}");
        }
        folded / all
    };
    let (with, without) = (folds(&with), folds(&without));
    println!("{with:.3} folded with the side game, {without:.3} without");
    assert!(with < without - 0.05);
}

/// A spot has a side game or prizes, never both, and the amounts have to fit
/// the players. A refusal leaves the open spot alone.
#[test]
fn refused_with_prizes_and_with_a_wrong_table() {
    let s = Server::start("side-refused");
    let none = json!({"bet": "", "raise": "", "donk": ""});
    let river = json!({"bet": "75", "raise": "", "donk": ""});
    let two = json!({
        "board": "Ks8s4d2c7h", "range_oop": "QQ,JJ", "range_ip": "AA,KQs", "starting_pot": 20,
        "effective_stack": 90, "oop": [none, none, river], "ip": [none, none, river],
    });
    let (check, bet) = (
        json!({"bet": "", "raise": ""}),
        json!({"bet": "75", "raise": ""}),
    );
    let three = json!({
        "board": "Ks9d4c7h2s", "ranges": ["AA,QJ", "QQ,KQ", "KK,TT"], "starting_pot": 30,
        "stacks": [60, 60, 60], "sizes": [check, check, bet],
    });
    s.post("/api/spot", two.clone());
    s.post("spot", three.clone());
    let table = |n: usize| {
        let row = |w: usize| (0..n).map(|p| if p == w { 5.0 } else { -2.0 }).collect();
        (0..n).map(row).collect::<Vec<Vec<f64>>>()
    };
    for (path, spot, players) in [("/api/spot", &two, 2), ("spot", &three, 3)] {
        let with = |changes: Value| {
            let mut spot = spot.clone();
            for (key, value) in changes.as_object().unwrap() {
                spot[key] = value.clone();
            }
            spot
        };
        s.post(path, with(json!({"side_gains": table(players)})));
        let prizes = json!({"payouts": [50.0, 30.0, 20.0]});
        let both = with(json!({"side_gains": table(players), "icm": prizes}));
        let (code, why) = s.refused(path, both);
        assert!(code == 400 && why.contains("tournament payouts"), "{why}");
        for wrong in [json!(table(5 - players)), json!([]), json!([[1.0], [2.0]])] {
            let (code, why) = s.refused(path, with(json!({"side_gains": wrong})));
            assert!(code == 400 && why.contains("side_gains needs"), "{why}");
        }
    }
    let both = {
        let mut game = lab(json!({"kind": "seat_prize", "amount": 4.0, "seat": 1}));
        game["rake_pct"] = json!(0.0);
        game["icm"] = json!({"payouts": [50.0, 30.0, 20.0]});
        game
    };
    for path in ["/api/preflop/estimate", "/api/preflop/spot"] {
        let (code, why) = s.refused(path, both.clone());
        assert!(code == 400 && why.contains("tournament payouts"), "{why}");
    }
}
