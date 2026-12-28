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
    assert_eq!(line(&s.dir.join("saves/ours.gto")), "GTOSOLVER");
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

/// Two players on a flop with bets on the river alone.
fn quiet_flop() -> Value {
    let (none, river) = (
        json!({"bet": "", "raise": "", "donk": ""}),
        json!({"bet": "75", "raise": "", "donk": ""}),
    );
    json!({
        "board": "Ks8s4d", "range_oop": "QQ-TT,AKs,KQs,A5s,76s", "range_ip": "AA,KJs,99-77,AQs,T9s",
        "starting_pot": 20, "effective_stack": 90,
        "oop": [none, none, river], "ip": [none, none, river],
        "side_gains": [[8.0, -7.0], [-3.0, 5.0]],
    })
}

/// The river call in `d` (a decision with `pot`, `eq` and `evs`) is worth what
/// its cards win of the pot, the call and the side game, less the call: with
/// no betting left nothing else is in it.
fn call_closes(d: &Value, call: f64, side: f64) -> bool {
    let num = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("{d}"));
    assert_eq!(
        (&d["actions"][0]["kind"], &d["actions"][1]["kind"]),
        (&json!("fold"), &json!("call"))
    );
    let gain = num(&d["evs"][1]) - num(&d["evs"][0]);
    let should = num(&d["eq"]) * (num(&d["pot"]) + side + call) - call;
    (gain - should).abs() < 2e-3 * (1.0 + should.abs())
}

/// Each hand of the player to act in a node of a solve, as `call_closes` has it.
fn calls(node: &Value) -> Vec<Value> {
    assert_eq!(node["side_game"], true, "the page has words for it");
    let p = node["player"].as_u64().unwrap() as usize;
    let hands = node["players"][p]["hands"].as_array().unwrap().iter();
    let one = |h: &Value| json!({"pot": node["pot"], "actions": node["actions"], "eq": h["eq"], "evs": h["evs"]});
    let there = |h: &&Value| h["reach"].as_f64().unwrap() > 0.01 && !h["eq"].is_null();
    hands.filter(there).map(one).collect()
}

/// Whatever solves a flop of a game with a side game counts it: Browse, OTHER
/// BET SIZES and SOLVE CLOSER, WHY, Practice, a report and My Hands' check.
#[test]
fn wherever_a_flop_is_solved() {
    let s = Server::start("side-everywhere");
    let card = |c: &str| json!({"type": "card", "card": c});
    s.post("/api/spot", quiet_flop());
    let run = json!({"max_iterations": 60, "target_exploit_pct": 0.0});
    s.post("/api/solve", run);
    done(&s, "/api/status");
    // checked to the river, where the button bets 15 into 20: the big blind to call
    let river = [act(0), act(0), card("2c"), act(0), act(0), card("7h")];
    let checked = [&river[..], &[act(0)]].concat();
    let facing = [&checked[..], &[act(1)]].concat();
    let side = 8.0 + 3.0;
    let node = s.post("/api/node", json!({"path": facing}));
    assert_eq!(node["pot"], 35.0);
    // what a pot is worth to each of them
    assert_eq!(node["worth"], json!([35.0 + side, 35.0 + 5.0 + 7.0]));
    let all = calls(&node);
    assert!(all.len() > 10 && all.iter().all(|d| call_closes(d, 15.0, side)));
    assert!(!all.iter().all(|d| call_closes(d, 15.0, 0.0)));

    // another size, and the same one closer
    let from = json!({"path": checked, "menus": ["50"]});
    for (ask, bet) in [
        (from, 10.0),
        (json!({"path": checked, "closer": true}), 15.0),
    ] {
        s.post("/api/resize", ask);
        let st = loop {
            let st = s.get("/api/resize");
            if st["running"] == false {
                break st;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(st["error"], "", "{st}");
        let show = json!({"id": st["id"], "row": 0, "path": facing});
        let node = s.post("/api/resize/node", show);
        assert_eq!(node["pot"], 20.0 + bet);
        assert!(calls(&node).iter().all(|d| call_closes(d, bet, side)));
    }

    // WHY: the reasons for the button's river bet are the whole of what it gains
    let ask = |path: &[Value], node: &Value, other: usize| {
        let hands = node["players"][other]["hands"].as_array().unwrap();
        s.post(
            "/api/why",
            json!({"path": path, "base": 0, "target": 1, "groups": vec![0; hands.len()]}),
        )
    };
    let node = s.post("/api/node", json!({"path": checked}));
    let why = ask(&checked, &node, 0);
    let own = node["players"][1]["hands"].as_array().unwrap();
    let mut told = 0;
    for hand in why["hands"].as_array().unwrap() {
        let Some(gain) = hand["gain"].as_f64() else {
            continue;
        };
        let parts = hand["parts"].as_array().unwrap().iter();
        let sum: f64 = parts.map(|x| x.as_f64().unwrap()).sum();
        let same = |h: &&Value| h["c1"] == hand["c1"] && h["c2"] == hand["c2"];
        let evs = &own.iter().find(same).unwrap()["evs"];
        let gap = evs[1].as_f64().unwrap() - evs[0].as_f64().unwrap();
        assert!(
            (sum - gain).abs() < 1e-3 && (gain - gap).abs() < 1e-3,
            "{hand} {evs}"
        );
        told += 1;
    }
    assert!(told > 10 && why["aside"] == false);
    // the big blind hardly ever bets here: that line is solved on a copy
    let node = s.post("/api/node", json!({"path": river}));
    let why = ask(&river, &node, 1);
    assert_eq!(
        (&why["aside"], &why["target_solved"]),
        (&json!(true), &json!(true))
    );

    // Practice: the user's hand in the same spot
    let deal = s.post("/api/practice/deal", json!({"path": facing}));
    assert!(call_closes(&deal["decision"], 15.0, side), "{deal}");

    // a report's flop is the same solve
    let report = json!({
        "name": "one", "spot": quiet_flop(), "boards": ["Ks8s4d"], "max_iterations": 60, "target": 1e-6,
    });
    s.post("/api/reports/run", report);
    while s.get("/api/reports/status")["running"] == true {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(s.get("/api/reports")[0]["summary"]["side_game"], true);
    let lines = s.post("/api/reports/lines", json!({"name": "one", "line": ""}));
    let ev = lines["rows"][0]["s"]["players"][0]["ev"].as_f64().unwrap();
    let node = s.post("/api/node", json!({"path": []}));
    let (mut sum, mut all) = (0.0, 0.0);
    for h in node["players"][0]["hands"].as_array().unwrap() {
        let of = |key: &str| h[key].as_f64().unwrap();
        sum += of("reach") * of("valid") * of("ev");
        all += of("reach") * of("valid");
    }
    assert!((sum / all - ev).abs() < 2e-3, "{} {ev}", sum / all);

    // My Hands: ace-king in the big blind, checked to the river, where they
    // check again and call the button's bet
    let step = |who: usize, action: &str| json!({"kind": "action", "who": who, "action": action});
    let bet = |who: usize| json!({"kind": "action", "who": who, "action": "bet", "to": 15});
    let street = |players: usize| (0..players).map(|p| step(p, "check")).collect::<Vec<_>>();
    let deal = |c: &str| vec![json!({"kind": "card", "card": c})];
    let to_the_river = |players: usize| {
        let all = street(players);
        [all.clone(), deal("2c"), all, deal("7h")].concat()
    };
    let two = [
        to_the_river(2),
        vec![step(0, "check"), bet(1), step(0, "call")],
    ]
    .concat();
    // three on the flop: the small blind folds to the button's bet and the big
    // blind, with king-queen, has the button alone against them
    let menu = |bet: &str| json!({"bet": bet, "raise": ""});
    let spot3 = json!({
        "board": "Ks8s4d", "ranges": ["QQ-TT,AKs,A5s", "KQs,99,76s", "AA,KJs,T9s"],
        "seats": ["SB", "BB", "BTN"], "starting_pot": 30, "stacks": [60, 60, 60],
        "sizes": [menu(""), menu(""), menu("50")],
        "side_gains": [[9.0, -3.0, -5.0], [-6.0, 6.0, -2.0], [-4.0, -1.0, 8.0]],
    });
    let river3 = vec![
        step(0, "check"),
        step(1, "check"),
        bet(2),
        step(0, "fold"),
        step(1, "call"),
    ];
    let three = [to_the_river(3), river3].concat();
    let jobs = json!([
        {"id": "two", "hero": 0, "combo": "AhKh", "steps": two, "spot": quiet_flop()},
        {"id": "three", "hero": 1, "combo": "KhQh", "steps": three, "spot": spot3},
    ]);
    let doc = json!({"name": "s", "doc": {"hands": []}, "fresh": true});
    s.post("/api/hands/save", doc);
    let run = json!({"name": "s", "jobs": jobs, "max_iterations": 30, "target": 0.001});
    s.post("/api/hands/run", run);
    while s.get("/api/hands/status")["running"] == true {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let found = s.post("/api/hands/get", json!({"name": "s"}))["results"].clone();
    for (id, side) in [("two", side), ("three", 6.0 + 1.0)] {
        let decisions = found[id]["decisions"].as_array();
        let last = decisions
            .and_then(|d| d.last())
            .unwrap_or_else(|| panic!("{found}"));
        assert!(
            last["street"] == 2 && call_closes(last, 15.0, side),
            "{id}: {last}"
        );
        assert!(!call_closes(last, 15.0, 0.0), "{id}: {last}");
    }
}

/// A report is refused before it starts, as a spot is: its flops would fail
/// one by one.
#[test]
fn a_report_with_a_wrong_table_does_not_start() {
    let s = Server::start("side-report");
    let menu = json!({"bet": "", "raise": ""});
    let three = json!({
        "board": "Ks8s4d", "ranges": ["AA", "QQ", "JJ"], "starting_pot": 30, "stacks": [60, 60, 60],
        "sizes": [menu, menu, menu], "side_gains": [[2.0, -1.0, -1.0], [-1.0, 2.0, -1.0], [-1.0, -1.0, 2.0]],
    });
    for (key, spot) in [("spot", quiet_flop()), ("three", three)] {
        let prizes = json!({"payouts": [50.0, 30.0, 20.0]});
        for (field, value, says) in [
            ("side_gains", json!([[1.0], [2.0]]), "side_gains needs"),
            ("icm", prizes, "tournament payouts"),
        ] {
            let mut spot = spot.clone();
            spot[field] = value;
            for path in ["/api/reports/run", "/api/reports/queue"] {
                let ask = json!({"name": "no", key: spot, "boards": ["Ks8s4d"]});
                let (code, why) = s.refused(path, ask);
                assert!(code == 400 && why.contains(says), "{path}: {why}");
            }
        }
    }
    assert_eq!(s.get("/api/reports"), json!([]));
}

/// Practice deals from the Lab's game with what a pot is worth to each seat,
/// so its sums can count it.
#[test]
fn practice_before_the_flop() {
    let s = Server::start("side-practice");
    let deal = |game: Value| {
        s.post("/api/preflop/spot", lab(game));
        s.post("/api/preflop/solve", json!({"iterations": 40}));
        done(&s, "/api/preflop/status");
        s.post("/api/practice/preflop", json!({"spot": "any"}))
    };
    let prize = json!({"kind": "seat_prize", "amount": 4.0, "seat": 1});
    // each of the three is in the small blind as often as the others, so the
    // prize is a third of it to each until it is won
    let gains = deal(prize)["side_gains"].clone();
    let third = 4.0 / 3.0;
    let should = [[0.0; 3], [-third, 4.0 - third, -third], [0.0; 3]];
    for (row, should) in gains.as_array().unwrap().iter().zip(should) {
        let row = row.as_array().unwrap().iter().zip(should);
        assert!(
            row.map(|(x, y)| x.as_f64().unwrap() - y)
                .all(|x| x.abs() < 1e-9),
            "{gains}"
        );
    }
    assert!(deal(Value::Null)["side_gains"].is_null());
}
