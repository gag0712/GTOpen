//! Saves of three-player solves over HTTP, against servers of their own (the
//! spot is one per program).

mod mw_server;

use mw_server::Server;
use serde_json::{json, Value};
use solver::{multiway::save, store::Storage};

fn spot(board: &str, sizes: Value) -> Value {
    json!({
        "board": board,
        "ranges": ["AA,KK,AK,QJ,T8s", "QQ-99,AK,KQ,JTs", "KK,TT-77,AQ,65s"],
        "starting_pot": 30, "stacks": [60, 60, 60], "sizes": sizes,
    })
}

fn river() -> Value {
    let none = json!({"bet": "", "raise": ""});
    spot(
        "Ks9d4c7h2s",
        json!([none, none, {"bet": "75", "raise": "a"}]),
    )
}

fn names(s: &Server) -> Vec<String> {
    let list = s.get("saves");
    let name = |save: &Value| save["name"].as_str().unwrap().to_string();
    let mut names: Vec<String> = list.as_array().unwrap().iter().map(name).collect();
    names.sort();
    names
}

#[test]
fn saves_keep_their_names_and_only_what_is_finished() {
    let s = Server::start_with("mw-saves", &[]);
    s.post("spot", river());
    let st = s.solve("cpu");
    assert_eq!(st["state"], "done", "{st}");
    // a SOLVE that cannot be changes nothing (seen in the first save)
    let wrong = json!({"algorithm": "cfr+", "engine": "none"});
    assert_eq!(s.refused("solve", wrong).0, 400);
    // names of another alphabet are names too: neither takes the other's place
    for name in ["\u{ac00}\u{b098}\u{b2e4}", "\u{b77c}\u{b9c8}\u{bc14}"] {
        s.post("save", json!({"name": name}));
    }
    assert_eq!(
        names(&s),
        ["\u{ac00}\u{b098}\u{b2e4}", "\u{b77c}\u{b9c8}\u{bc14}"]
    );
    let file = s.dir.join("saves/3way/\u{ac00}\u{b098}\u{b2e4}.gtomw");
    let head = save::peek(std::fs::File::open(file).unwrap()).unwrap();
    assert_eq!(head.algo.as_deref(), Some("dcfr"));
    let back = s.post("load", json!({"name": "\u{ac00}\u{b098}\u{b2e4}"}));
    assert_eq!(
        (&back["iteration"], &back["exploit_pct"]),
        (&st["iteration"], &st["exploit_pct"])
    );

    // a solve that runs is not saved: what is saved then would be out of date
    s.post(
        "solve",
        json!({"max_iterations": 100000000, "target_exploit_pct": 0}),
    );
    let (code, why) = s.refused("save", json!({"name": "half"}));
    assert!(
        code == 409 && why.contains("A solve is running"),
        "{code} {why}"
    );
    s.post("stop", Value::Null);
    let st = s.get("status");
    s.post("save", json!({"name": "stopped"}));
    let back = s.post("load", json!({"name": "stopped"}));
    assert_eq!(
        (&back["iteration"], &back["exploit_pct"]),
        (&st["iteration"], &st["exploit_pct"])
    );
    assert_eq!(names(&s).len(), 3);

    // one that cannot be put in its place leaves nothing behind
    let saves = s.dir.join("saves/3way");
    std::fs::create_dir_all(saves.join("taken.gtomw/by a folder")).unwrap();
    assert_eq!(s.refused("save", json!({"name": "taken"})).0, 400);
    let left = std::fs::read_dir(&saves).unwrap().flatten();
    let left = left.filter(|e| e.path().extension().is_some_and(|x| x == "tmp"));
    assert_eq!(left.count(), 0);
}

/// A save as older versions wrote it is looked at too before the solve that is
/// open goes for it: one that was cut off takes nobody's work along.
#[test]
fn an_older_save_that_was_cut_off_leaves_the_open_solve_alone() {
    let s = Server::start_with("mw-cut-off", &[]);
    s.post("spot", river());
    let st = s.solve("cpu");
    s.post("save", json!({"name": "small"}));
    let file = |name: &str| s.dir.join("saves/3way").join(name);
    let small = std::fs::File::open(file("small.gtomw")).unwrap();
    let (open, _) = save::load(small, Storage::Compressed).unwrap();
    let mut full = Vec::new();
    save::save(&open, None, &mut full).unwrap();
    for left in [full.len() - 1, full.len() / 2] {
        std::fs::write(file("cut.gtomw"), &full[..left]).unwrap();
        let (code, why) = s.refused("load", json!({"name": "cut"}));
        let now = s.get("status");
        assert_eq!(
            (code, &now["state"], &now["iteration"]),
            (400, &json!("done"), &st["iteration"]),
            "{why}"
        );
        s.post("node", json!({"path": []}));
    }
    std::fs::write(file("full.gtomw"), &full).unwrap();
    let back = s.post("load", json!({"name": "full"}));
    assert_eq!(back["iteration"], st["iteration"]);
}

fn labels(node: &Value) -> Vec<String> {
    let actions = node["actions"].as_array().unwrap().iter();
    let label = |a: &Value| a["label"].as_str().unwrap().to_string();
    actions.map(label).collect()
}

/// A save of 1.118.1 with stacks of 100, 12 and 40, where the rules for all-ins
/// were others: it is what it was when it is opened, solved on from a decision,
/// saved again and compared with the same spot of today.
#[test]
fn a_save_from_before_the_all_in_rules_changed_is_what_it_was() {
    let s = Server::start_with("mw-old-rules", &[]);
    let saves = s.dir.join("saves/3way");
    std::fs::create_dir_all(&saves).unwrap();
    let old = include_bytes!("../../solver/tests/fixtures/small_save_three_own_stack.bin");
    std::fs::write(saves.join("old.gtomw"), old).unwrap();
    // the start; two checks and a bet of 10; and a bet of 10, an all-in for 12
    // and a call: what the first player can do there
    let lines = [&[][..], &[0, 0, 1], &[1, 2, 1]].map(|line| {
        let act = |index: &usize| json!({"type": "action", "index": index});
        Value::Array(line.iter().map(act).collect())
    });
    let picture = || {
        lines.clone().map(|path| {
            let mut view = s.post("node", json!({ "path": path }));
            // which solve it is of: another one after each LOAD
            view.as_object_mut().unwrap().remove("solve").unwrap();
            view
        })
    };
    let can = |views: &[Value; 3]| views.each_ref().map(labels);

    let st = s.post("load", json!({"name": "old"}));
    assert_eq!(
        (&st["iteration"], &st["tree"]["nodes"]),
        (&json!(200), &json!(112))
    );
    let was = picture();
    let had = can(&was);
    assert_eq!(had[0], ["Check", "Bet 10 (100%)", "Bet 30 (300%)"]);
    assert_eq!(had[1], ["Fold", "Call", "Raise 28"]);
    assert_eq!(had[2], ["Fold", "Call", "Raise 39.60"]);

    // closer from the bet: the raise is the one of its tree
    s.post("/api/resize", json!({"path": lines[1], "closer": true}));
    let done = loop {
        let st = s.get("/api/resize");
        if st["running"] == false {
            break st;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(done["error"], "", "{done}");
    let show = json!({"id": done["id"], "row": 0, "path": lines[1]});
    assert_eq!(labels(&s.post("/api/resize/node", show)), had[1]);

    // saved again, kept, and the same spot built today
    s.post("save", json!({"name": "again"}));
    let kept = s.post("/api/kept", json!({}));
    let request = s.get("status")["spot_request"].clone();
    s.post("spot", request);
    let has = can(&picture());
    assert_eq!(has[0], ["Check", "Bet 10 (100%)", "Bet 40 (400%)"]);
    assert_eq!(has[1], ["Fold", "Call", "Raise 40"]);
    assert_eq!(has[2], ["Fold", "Call"]);
    s.solve("cpu");
    let at = s.post("/api/kept/node", json!({"path": []}));
    assert_eq!(
        (&at["id"], &at["differences"]),
        (&kept["id"], &json!(["all-in rules new, was old"]))
    );
    assert_eq!(at["view"]["actions"], was[0]["actions"]);
    // (the 30 is not the 40 that puts everybody all-in)
    assert_eq!(at["same"], json!([0, 1, null]));

    s.post("save", json!({"name": "new"}));
    for (name, differs) in [("again", false), ("old", false), ("new", true)] {
        s.post("load", json!({ "name": name }));
        let now = s.post("/api/kept/node", json!({"path": []}));
        let none = json!([]);
        let says = if differs { &at["differences"] } else { &none };
        assert_eq!(&now["differences"], says, "{name}");
        assert_eq!(picture() == was, !differs, "{name}");
    }
    let magic = |name: &str| std::fs::read(saves.join(name)).unwrap()[..6].to_vec();
    for name in ["again", "new"] {
        assert_eq!(magic(&format!("{name}.gtomw")), b"GTOMWP");
    }
}

/// A turn whose rounds take a while.
fn slow() -> Value {
    let wide = "22+,A2s+,K7s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,A9o+,KTo+,QJo";
    let row = json!({"bet": "66", "raise": "60"});
    let mut slow = spot("Ks9d4c7h", json!([row, row, row]));
    slow["ranges"] = json!([wide, wide, wide]);
    slow["stacks"] = json!([100, 100, 100]);
    slow
}

/// STOP can come before a solve that goes on has finished a round. The answer
/// is the one from before then, and so is its accuracy. Where a part of the
/// round was played, both have what that part changed.
#[test]
fn a_solve_stopped_in_its_first_round_keeps_the_accuracy_it_had() {
    let s = Server::start_with("mw-first-round", &[]);
    s.post("spot", slow());
    let go_on = |rounds: u32| {
        s.post(
            "solve",
            json!({"max_iterations": rounds, "target_exploit_pct": 0}),
        );
    };
    go_on(10);
    while s.get("status")["state"] == "running" {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let had = s.get("status");
    assert_eq!(had["iteration"], 10, "{had}");
    go_on(100);
    s.post("stop", Value::Null);
    let st = s.get("status");
    s.post("save", json!({"name": "cut"}));
    if st["iteration"] == 10 {
        // (it was cut short, as it nearly always is)
        let checks = st["history"].as_array().unwrap();
        assert_eq!((checks.len(), &checks[0]["iteration"]), (1, &json!(10)));
        assert_eq!(st["exploit_pct"], checks[0]["exploit_pct"]);
        if checks.last() != had["history"].as_array().unwrap().last() {
            let file = s.dir.join("saves/3way/cut.gtomw");
            let file = std::fs::File::open(file).unwrap();
            let (left, _) = save::load(file, Storage::Compressed).unwrap();
            let shown = st["exploit_pct"].as_f64().unwrap();
            let real = left.progress(0.0).exploit_pct_pot;
            assert!((shown - real).abs() < 0.1, "{shown} shown, really {real}");
        }
    }
    let back = s.post("load", json!({"name": "cut"}));
    assert_eq!(
        (&back["iteration"], &back["exploit_pct"]),
        (&st["iteration"], &st["exploit_pct"])
    );
}

/// A solve that goes on may be given any number of rounds: its target ends it.
#[test]
fn a_solve_that_goes_on_takes_any_number_of_rounds() {
    let s = Server::start_with("mw-any-rounds", &[]);
    s.post("spot", river());
    for (rounds, target) in [(10, 0.0), (u32::MAX, 0.5)] {
        s.post(
            "solve",
            json!({"max_iterations": rounds, "target_exploit_pct": target}),
        );
        while s.get("status")["state"] == "running" {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    let st = s.get("status");
    assert!(st["exploit_pct"].as_f64().unwrap() <= 0.5, "{st}");
    assert!(st["iteration"].as_u64().unwrap() > 10, "{st}");
}

#[test]
fn a_new_spot_has_nothing_of_the_solve_that_was_stopped() {
    let s = Server::start_with("mw-stop", &[]);
    s.post("spot", slow());
    s.post(
        "solve",
        json!({"max_iterations": 100000000, "target_exploit_pct": 0}),
    );
    while s.get("status")["iteration"] == 0 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // STOP waits for the last round and measures it; the next spot is asked
    // for before that has ended
    std::thread::scope(|scope| {
        let stopping = scope.spawn(|| s.post("stop", Value::Null));
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.post("spot", river());
        let fresh = |st: Value| {
            assert_eq!(
                (&st["state"], &st["iteration"], &st["exploit_pct"]),
                (&json!("ready"), &json!(0), &json!(0.0))
            );
        };
        fresh(s.get("status"));
        stopping.join().unwrap();
        fresh(s.get("status"));
    });
    assert_eq!(s.solve("cpu")["state"], "done");
}

#[test]
fn a_save_too_big_for_the_memory_leaves_the_open_spot_alone() {
    let roomy = Server::start_with("mw-big-save", &[]);
    let row = json!({"bet": "33 75", "raise": "60"});
    roomy.post("spot", spot("Ks9d4c7h", json!([row, row, row])));
    roomy.post("save", json!({"name": "big"}));
    // the same folder, a computer with less memory
    let small = Server::start_with("mw-big-save", &[("SOLVER_MEM_MB", "1")]);
    let open = small.post("spot", river());
    let (code, why) = small.refused("load", json!({"name": "big"}));
    assert!(
        code == 400 && why.starts_with("this save needs"),
        "{code} {why}"
    );
    let st = small.get("status");
    assert_eq!((&st["state"], &st["tree"]), (&json!("ready"), &open));
}

/// A river spot for two, three or four players, small enough to open at once.
fn small(players: usize) -> Value {
    if players == 3 {
        return river();
    }
    if players == 4 {
        let row = json!({"bet": "75", "raise": "a"});
        return json!({
            "board": "Ks9d4c7h2s", "ranges": ["AA,KQs", "KK,AKs", "QQ,AKo", "JJ,QJs"],
            "starting_pot": 30, "stacks": [40, 60, 60, 80], "sizes": [row, row, row],
        });
    }
    let row = json!({"bet": "75", "raise": "a", "donk": ""});
    json!({
        "board": "Ks9d4c7h2s", "range_oop": "AA,KK,AK,QJ", "range_ip": "QQ-99,AK,KQ",
        "starting_pot": 30, "effective_stack": 60, "oop": [row, row, row], "ip": [row, row, row],
    })
}

/// A spot whose save takes a while to open.
fn large(players: usize) -> Value {
    let wide = "22+,A2s+,K7s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,A9o+,KTo+,QJo";
    if players == 3 {
        let row = json!({"bet": "66", "raise": "60"});
        let mut large = spot("Ks9d4c7h", json!([row, row, row]));
        large["ranges"] = json!([wide, wide, wide]);
        large["stacks"] = json!([100, 100, 100]);
        return large;
    }
    let row = json!({"bet": "33 75", "raise": "60", "donk": ""});
    json!({
        "board": "Ks9d4c", "range_oop": wide, "range_ip": wide,
        "starting_pot": 30, "effective_stack": 100, "oop": [row, row, row], "ip": [row, row, row],
    })
}

/// A save that takes its time to open, and another spot asked for meanwhile:
/// one comes after the other, so the spot asked for last is what is open, and
/// its solve is the only one. A save that came late used to take the place of
/// a solve that had begun, which went on behind it and heard no STOP.
#[test]
fn a_spot_asked_for_while_a_save_opens_comes_after_it() {
    let s = Server::start_with("mw-late", &[]);
    let at = |players: usize, call: &str| match players {
        2 => format!("/api/{call}"),
        3 => format!("/api/mw/{call}"),
        _ => format!("/api/mw4/{call}"),
    };
    let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    for late in [2, 3] {
        s.post(&at(late, "spot"), large(late));
        let one = json!({"max_iterations": 1, "target_exploit_pct": 0});
        s.post(&at(late, "solve"), one);
        while s.get(&at(late, "status"))["state"] == "running" {
            pause(5);
        }
        s.post(&at(late, "save"), json!({"name": "late"}));
        for quick in [2, 3, 4] {
            let what = format!("a save for {late} players, then a spot for {quick}");
            let asked_meanwhile = (0..5).any(|_| {
                std::thread::scope(|scope| {
                    s.post(&at(quick, "spot"), small(quick));
                    let (server, load) = (&s, at(late, "load"));
                    let loading = scope.spawn(move || server.post(&load, json!({"name": "late"})));
                    // the open spot goes before the save is read
                    while !s.get(&at(quick, "status"))["tree"].is_null() && !loading.is_finished() {
                        pause(1);
                    }
                    let meanwhile = !loading.is_finished();
                    s.post(&at(quick, "spot"), small(quick));
                    loading.join().unwrap();
                    meanwhile
                })
            });
            assert!(asked_meanwhile, "the save was always open before: {what}");
            let only_the_spot = || {
                for other in [2, 3, 4].into_iter().filter(|n| *n != quick) {
                    let st = s.get(&at(other, "status"));
                    assert!(st["tree"].is_null() && st["state"] != "running", "{what}");
                }
                s.get(&at(quick, "status"))
            };
            let opened = only_the_spot();
            assert_eq!(
                (&opened["state"], &opened["iteration"]),
                (&json!("ready"), &json!(0)),
                "{what}"
            );
            assert_eq!(opened["spot_request"]["board"], small(quick)["board"]);
            // its solve ends with STOP, and nothing writes to it after that
            let endless = json!({"max_iterations": 100000000, "target_exploit_pct": 0});
            s.post(&at(quick, "solve"), endless);
            while s.get(&at(quick, "status"))["iteration"] == 0 {
                pause(5);
            }
            s.post(&at(quick, "stop"), Value::Null);
            let stopped = only_the_spot();
            assert_ne!(stopped["state"], "running", "{what}");
            pause(100);
            assert_eq!(only_the_spot(), stopped, "{what}");
        }
    }
}

/// SOLVE once more: until something newer is measured the status keeps the
/// accuracy of the answer that is there, which is what Browse reads.
#[test]
fn a_solve_that_goes_on_starts_with_the_accuracy_of_its_answer() {
    let s = Server::start("mw-goes-on");
    s.post("spot", river());
    let first = s.solve("cpu");
    assert!(first["exploit_pct"].as_f64().unwrap() > 0.0, "{first}");
    assert_eq!(first["shown_pct"], first["exploit_pct"]);
    // nothing is measured in these: what the status says at their start
    let begin = || {
        let many = 1_000_000;
        s.post(
            "solve",
            json!({"max_iterations": many, "target_exploit_pct": 0, "check_every": many, "engine": "cpu"}),
        );
        let st = s.get("status");
        s.post("stop", Value::Null);
        while s.get("status")["state"] == "running" {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        (st["state"].clone(), st["shown_pct"].clone())
    };
    assert_eq!(begin(), (json!("running"), first["exploit_pct"].clone()));
    // with a lock it is another game
    s.post(
        "lock",
        json!({"path": [], "mode": {"kind": "range", "freqs": [100, 0]}}),
    );
    assert_eq!(begin(), (json!("running"), Value::Null));
}
