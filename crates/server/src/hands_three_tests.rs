//! Three-player jobs of My Hands on small trees: a few hands a range, one bet
//! size a street, short stacks, and from the turn on where the flop is not the
//! point (a job always starts on the flop; the walk does not mind).

use super::*;

const SIZES: &str = r#"[{"bet":"50","raise":""},{"bet":"50","raise":""},{"bet":"a","raise":""}]"#;

fn job_with(steps: serde_json::Value, hero: usize, combo: &str, ranges: [&str; 3]) -> HandJob {
    job_on("Ks7d2c", steps, hero, combo, ranges)
}

fn job_on(
    board: &str,
    steps: serde_json::Value,
    hero: usize,
    combo: &str,
    ranges: [&str; 3],
) -> HandJob {
    let sizes: serde_json::Value = serde_json::from_str(SIZES).unwrap();
    serde_json::from_value(serde_json::json!({
        "id": "3", "hero": hero, "combo": combo, "steps": steps,
        "spot": {
            "board": board, "ranges": ranges, "starting_pot": 9.0,
            "stacks": [10.0, 12.0, 10.0], "sizes": sizes, "max_raises": 1,
            "seats": ["SB", "BB", "BTN"],
        },
        "leaner": [[{"bet":"50","raise":""},{"bet":"50","raise":""},{"bet":"","raise":""}]],
    }))
    .unwrap()
}

const RANGES: [&str; 3] = ["KK,A7s,QJs", "22,KJs,87s", "AA,KQs,JTs"];

fn spot_of(job: &HandJob) -> &MwSpotRequest {
    match &job.spot {
        JobSpot::Three(spot) => spot,
        JobSpot::Two(_) => panic!("a two-player job"),
    }
}

/// The job solved on the processor, and the menu it was solved with.
fn solved(job: &HandJob, rounds: u32, target: f64) -> (MwSolver, u32, f64) {
    let sized = choose(spot_of(job), &job.leaner, 8000.0, Gpu::No, false, 1e9)
        .unwrap_or_else(|e| panic!("{}", said(e)));
    let mut solver = MwSolver::new(Arc::new(sized.spot), Storage::Compressed);
    let stop = AtomicBool::new(false);
    let Ran::Done(ran, pct) = solve_cpu(&mut solver, rounds, target, 0, &stop, &|_, _| {}) else {
        panic!("stopped");
    };
    solver.ensure_symmetric();
    (solver, ran, pct)
}

fn check_one(job: &HandJob) -> Result<(), String> {
    super::super::check_job(job)
}

fn said(e: JobErr) -> String {
    match e {
        JobErr::Left(e) => format!("left: {e}"),
        JobErr::Failed(e) => format!("failed: {e}"),
        JobErr::NoCard(e) => format!("no card: {e}"),
        JobErr::Stopped => "stopped".into(),
    }
}

/// WHY of a decision: the user's action against every other one with solved
/// play behind it, for their two cards alone, each split's parts adding up to
/// the difference of the two values shown.
fn why_adds_up(d: &serde_json::Value, combo: &str) {
    let num = |v: &serde_json::Value| v.as_f64().unwrap_or_else(|| panic!("{v} in {d}"));
    let chosen = d["chosen"].as_u64().unwrap() as usize;
    let solved = |a: usize| d["actions"][a]["kind"] == "fold" || num(&d["freqs"][a]) >= 0.05;
    let others = 0..d["actions"].as_array().unwrap().len();
    let others: Vec<usize> = others.filter(|&a| a != chosen && solved(a)).collect();
    assert!(d["why"].is_null());
    let whys = d["whys"].as_array().unwrap();
    assert_eq!(whys.len(), others.len(), "{d}");
    for (w, other) in whys.iter().zip(others) {
        let [base, target] = [chosen.min(other), chosen.max(other)];
        assert_eq!((&w["base"], &w["target"]), (&base.into(), &target.into()));
        let [hand] = &w["hands"].as_array().unwrap()[..] else {
            panic!("one hand: {w}");
        };
        assert_eq!(hand["combo"], combo);
        let parts = hand["groups"].as_array().unwrap();
        assert_eq!(parts.len(), w["groups"].as_array().unwrap().len());
        let sum = |k: &str| parts.iter().map(|g| num(&g[k])).sum::<f64>();
        assert!((sum("often") - 1.0).abs() < 1e-4, "{w}");
        let gap = num(&d["evs"][target]) - num(&d["evs"][base]);
        assert!((sum("gain") - gap).abs() < 2e-3, "{gap}: {w}");
    }
}

/// The job with other facts of its spot.
fn with(mut job: HandJob, facts: serde_json::Value) -> HandJob {
    if let JobSpot::Three(spot) = &mut job.spot {
        let mut v = serde_json::to_value(&**spot).unwrap();
        for (name, fact) in facts.as_object().unwrap() {
            v[name] = fact.clone();
        }
        **spot = serde_json::from_value(v).unwrap();
    }
    job
}

/// The hand on a tree nobody has solved: everything is played as often there.
fn walked(job: &HandJob) -> Walked {
    let spot = MwSpot::new(multiway_api::spot_config(spot_of(job)).unwrap()).unwrap();
    let mut solver = MwSolver::new(Arc::new(spot), Storage::Compressed);
    let (stop, nowhere) = (AtomicBool::new(false), |_: &mut MwSolver, _, _| None);
    let out = walk_three(&mut solver, job, (0, 0.0), &stop, &nowhere);
    out.unwrap().unwrap()
}

fn act(who: usize, action: &str) -> serde_json::Value {
    serde_json::json!({"kind": "action", "who": who, "action": action})
}
fn bet(who: usize, to: f64) -> serde_json::Value {
    serde_json::json!({"kind": "action", "who": who, "action": "bet", "to": to})
}
fn raise(who: usize, to: f64) -> serde_json::Value {
    serde_json::json!({"kind": "action", "who": who, "action": "raise", "to": to})
}
fn card(c: &str) -> serde_json::Value {
    serde_json::json!({"kind": "card", "card": c})
}

/// The small blind has 40 behind and the others 10. Its bet of 7 is most of
/// what it can win: all-in in the tree, which then has no river, unless the
/// job says that the hand went on (`threeTree` in hand_check.js).
#[test]
fn a_hand_goes_on_after_a_bet_of_most_of_the_others_stacks() {
    let steps = serde_json::json!([
        bet(0, 7.0),
        act(1, "fold"),
        act(2, "call"),
        card("9s"),
        act(0, "check"),
        act(2, "check"),
    ]);
    let job = job_on("Ks7d2c5h", steps, 2, "AsAh", RANGES);
    for (from, decisions) in [(67.0, 1), (100.0, 2)] {
        let facts = serde_json::json!({
            "stacks": [40.0, 10.0, 10.0], "allin_threshold": from,
            "sizes": [{"bet": "", "raise": ""}, {"bet": "78", "raise": ""}, {"bet": "50", "raise": ""}],
        });
        let out = walked(&with(job.clone(), facts));
        assert_eq!(out.decisions.len(), decisions, "{:?}", out.decisions);
        assert!(out.cut.is_null(), "{}", out.cut);
    }
}

/// A file can hold a raise that poker does not allow: the small blind bets 9,
/// the big blind is all-in for 12, and after a call the small blind raises. The
/// check of the hand ends there, and what was decided before it counts.
#[test]
fn a_raise_after_a_short_all_in_ends_the_check_of_a_hand() {
    let hand = |all_in: f64, last: serde_json::Value| {
        let steps = serde_json::json!([
            bet(0, 9.0),
            raise(1, all_in),
            act(2, "call"),
            last,
            act(2, "fold"),
        ]);
        let none = serde_json::json!({"bet": "", "raise": ""});
        let facts = serde_json::json!({
            "stacks": [90.0, all_in, 90.0], "max_raises": 3,
            "sizes": [none, none, {"bet": "100", "raise": "60"}],
        });
        let out = walked(&with(job_on("Ks7d2c5h9s", steps, 2, "AsAh", RANGES), facts));
        let did = out.decisions.iter().map(|d| {
            let kind = &d["actions"][d["chosen"].as_u64().unwrap() as usize]["kind"];
            kind.as_str().unwrap().to_string()
        });
        (did.collect::<Vec<_>>().join(" "), out.cut)
    };
    let no_room = "a bet or raise the tree has no room for";
    assert_eq!(
        hand(12.0, raise(0, 40.0)),
        (
            "call".into(),
            serde_json::json!({"street": 2, "who": "tree", "why": no_room})
        )
    );
    // a call is in the tree, and so is a raise over an all-in of a full raise
    let whole = serde_json::Value::Null;
    assert_eq!(hand(12.0, act(0, "call")), ("call".into(), whole.clone()));
    assert_eq!(hand(18.0, raise(0, 60.0)), ("call fold".into(), whole));
}

/// A whole job through the check's own steps: the button bets, the big blind
/// folds, the user calls with top set and the hand goes on with two players;
/// folding the set on the turn costs chips. The button holds nothing it would
/// not bet, so the hand is walked to its end.
#[test]
fn a_three_player_hand_is_solved_and_walked() {
    let steps = serde_json::json!([
        act(0, "check"),
        act(1, "check"),
        bet(2, 4.5),
        act(0, "call"),
        act(1, "fold"),
        card("5h"),
        act(0, "check"),
        bet(2, 5.5),
        act(0, "fold"),
    ]);
    let job = job_with(steps, 0, "KhKd", ["KK:0.1,A7s,QTs", "88,JTs", "AA,AKs,KQs"]);
    check_one(&job).unwrap();
    let stop = AtomicBool::new(false);
    let share = share::ShareState::default();
    let out = run_job(&stop, &job, 80, 1.0, 8000.0, false, &share)
        .unwrap_or_else(|e| panic!("{}", said(e)));
    assert_eq!(out["ok"], true);
    assert_eq!(out["players"], 3);
    assert_eq!(out["menu"], 0);
    // (with NVIDIA's or AMD's part built in it goes by the computer)
    if !cfg!(feature = "card") {
        let metal = cfg!(all(feature = "metal", target_os = "macos"));
        assert_eq!(out["engine"], if metal { "gpu" } else { "cpu" });
    }
    let decisions = out["decisions"].as_array().unwrap();
    assert!(!decisions.is_empty(), "{out}");
    for d in decisions {
        let na = d["actions"].as_array().unwrap().len();
        for list in ["freqs", "evs", "mine", "folds"] {
            assert_eq!(d[list].as_array().unwrap().len(), na, "{list}: {d}");
        }
        let sum: f64 = d["freqs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .sum();
        assert!((sum - 1.0).abs() < 1e-3, "{d}");
        assert!(d["loss"].as_f64().unwrap() >= 0.0);
        assert!((0.0..=1.0).contains(&d["eq"].as_f64().unwrap()), "{d}");
        why_adds_up(d, "KhKd");
    }
    // the first one is before anybody did anything, with all three in
    assert_eq!(decisions[0]["players"], 3);
    assert_eq!(decisions[0]["street"], 0);
    assert_eq!(decisions[0]["path"].as_array().unwrap().len(), 0);
    assert_eq!(decisions[1]["players"], 3);
    // facing the bet: the call is the total in front of the user
    let call = decisions[1]["actions"][1].clone();
    assert_eq!(call["kind"], "call");
    assert!((call["amount"].as_f64().unwrap() - 4.5).abs() < 1e-6);
    assert!(out["cut"].is_null(), "{out}");
    assert_eq!(decisions.len(), 4);
    let last = &decisions[3];
    assert_eq!(
        (last["street"].as_u64(), last["players"].as_u64()),
        (Some(1), Some(2))
    );
    assert_eq!(last["board"].as_array().unwrap().len(), 4);
    assert!(last["loss"].as_f64().unwrap() > 5.0, "{last}");
    // the flop's call: the big blind may still fold or stay behind it. The
    // turn's: nobody is left to act, so it goes one way
    let ways = |d: &serde_json::Value| d["whys"][0]["groups"].clone();
    let way = |folds: &[u8], stays: &[u8]| serde_json::json!({"folds": folds, "stays": stays});
    assert_eq!(
        ways(&decisions[1]),
        serde_json::json!([way(&[1], &[2]), way(&[], &[1, 2])])
    );
    assert_eq!(ways(last), serde_json::json!([way(&[], &[2])]));
}

/// The numbers of a decision are those Browse shows for it: the best-reply
/// values of `exploit_view` and the equity of `node_view`.
#[test]
fn a_decision_reads_as_browse_does() {
    let job = job_on(
        "Ks7d2c5h",
        serde_json::json!([act(0, "check")]),
        0,
        "KhKd",
        RANGES,
    );
    let (solver, _, _) = solved(&job, 40, 5.0);
    let bet = action_views(&solver, 0)
        .iter()
        .position(|a| a.kind == "bet")
        .unwrap();
    let paths = [
        vec![],
        vec![
            PathStep::Action { index: bet },
            PathStep::Action { index: 1 },
        ],
    ];
    for path in paths {
        let (who, at) = look(&solver, &path).unwrap().unwrap();
        let hand = 0;
        let me = Mine {
            solver: &solver,
            at: &at,
            who,
            hand,
        };
        let browse = solver::multiway::query::exploit_view(&solver, &path, who).unwrap();
        let view = solver::multiway::query::node_view(&solver, &path).unwrap();
        let want = browse.hands[hand].evs.clone().unwrap();
        for (a, b) in me.values().iter().zip(&want) {
            assert!((a.unwrap() - b.unwrap()).abs() < 1e-4, "{a:?} vs {b:?}");
        }
        let (a, b) = (
            me.equity().unwrap(),
            view.players[who].hands[hand].eq.unwrap(),
        );
        assert!((a - b).abs() < 1e-6);
    }
}

/// Where a play the solve hardly makes may be priced on the processor too.
fn solve_on(solver: &mut MwSolver, rounds: u32, target: f64) -> Option<Ran> {
    solve_aside(solver, rounds, target, &AtomicBool::new(false), true)
}

/// Everybody folding to a bet: the product of the folds for a range of one
/// hand each, whatever the solve plays.
#[test]
fn folds_are_those_of_everybody_else() {
    let job = job_on(
        "Ks7d2c5h",
        serde_json::json!([bet(0, 4.5)]),
        0,
        "AsAh",
        ["AsAh", "QhJh", "9c8c"],
    );
    let (solver, _, _) = solved(&job, 60, 1.0);
    let (_, at) = look(&solver, &[]).unwrap().unwrap();
    let a = at.actions.iter().position(|a| a.kind == "bet").unwrap();
    let me = Mine {
        solver: &solver,
        at: &at,
        who: 0,
        hand: 0,
    };
    let tree = &solver.spot.tree;
    let first = tree.child(&tree.nodes[0], a);
    // fold is the first action wherever a bet is faced
    let second = tree.child(&tree.nodes[first as usize], 0);
    let both = solver.average_strategy(first)[0] * solver.average_strategy(second)[0];
    let folds = me.folds(a);
    assert!(
        (folds[a].unwrap() - both as f64).abs() < 1e-5,
        "{folds:?} vs {both}"
    );
    let check = at.actions.iter().position(|a| a.kind == "check").unwrap();
    assert_eq!(folds[check], None);
}

/// A play of the user's own that the range does not make: priced by solving
/// on where that may be done, else the check of the hand ends there and says
/// whose play it was. A fold needs no solve behind it.
#[test]
fn a_play_of_the_users_own_that_is_not_solved() {
    // the button has the nuts alone: it never gives up a bet
    let ranges = ["KK,77", "QJs,JTs", "KK,22"];
    let faces = |mine: &str| {
        serde_json::json!([
            act(0, "check"),
            act(1, "check"),
            bet(2, 4.5),
            act(0, "call"),
            act(1, mine)
        ])
    };
    // the big blind calls the bet with queen high
    let job = job_on("Ks7d2c5h", faces("call"), 1, "QhJh", ranges);
    let (mut solver, ran, pct) = solved(&job, 150, 0.3);
    let stop = AtomicBool::new(false);
    let nowhere = |_: &mut MwSolver, _, _| None;
    let out = walk_three(&mut solver, &job, (ran, pct), &stop, &nowhere)
        .unwrap()
        .unwrap();
    if out.cut["who"] == "you" {
        assert_eq!(out.cut["players"], 3);
        assert!(out.cut["freq"].as_f64().unwrap() < PLAYED as f64);
        assert_eq!(out.aside_rounds, 0);
        let (mut solver, ran, pct) = solved(&job, 150, 0.3);
        let out = walk_three(&mut solver, &job, (ran, pct), &stop, &solve_on)
            .unwrap()
            .unwrap();
        let last = out.decisions.last().unwrap();
        assert_eq!(last["aside"], true, "{last}");
        assert!(last["loss"].as_f64().unwrap() > 0.5, "{last}");
        assert!(out.aside_rounds >= ASIDE_FIRST);
        // (WHY reads the line that was solved on for it)
        why_adds_up(last, "QhJh");
        assert_eq!(last["whys"].as_array().unwrap().len(), 1);
    } else {
        panic!("queen high called a bet and a call: {}", out.cut);
    }
    // and folding it is as the solve, with nothing solved on
    let job = job_on("Ks7d2c5h", faces("fold"), 1, "QhJh", ranges);
    let (mut solver, ran, pct) = solved(&job, 150, 0.3);
    let out = walk_three(&mut solver, &job, (ran, pct), &stop, &solve_on)
        .unwrap()
        .unwrap();
    let last = out.decisions.last().unwrap();
    assert_eq!(
        (last["aside"].as_bool(), out.aside_rounds),
        (Some(false), 0)
    );
    assert!(last["loss"].as_f64().unwrap() < 0.05, "{last}");
}

/// The play on the way to a priced one is held, the play itself is taken half
/// the time, and what was learned behind it is forgotten.
#[test]
fn a_play_is_tried_half_the_time() {
    let job = job_on(
        "Ks7d2c5h",
        serde_json::json!([act(0, "check")]),
        0,
        "KhKd",
        RANGES,
    );
    let (mut solver, _, _) = solved(&job, 20, 50.0);
    let path = [PathStep::Action { index: 0 }];
    let (way, line) = (solver.average_strategy(0), 0usize);
    let idx = walk(&solver, &path).unwrap().0;
    let was = solver.average_strategy(idx);
    solver.play_sometimes(&path, line).unwrap();
    let now = solver.average_strategy(idx);
    let nh = solver.spot.hands[1].len();
    for (i, (a, b)) in was.iter().zip(&now).enumerate() {
        let want = 0.5 * a + if i / nh == line { 0.5 } else { 0.0 };
        assert!((b - want).abs() < 1e-6);
    }
    solver.iterate();
    assert_eq!(solver.average_strategy(0), way);
    assert_eq!(solver.average_strategy(idx), now);
    assert!(solver.play_sometimes(&path, 9).is_err());
}

/// Another player's play that their range does not make ends the check of the
/// hand, with the user's equity against both ranges before it.
#[test]
fn a_cut_by_another_player_says_who_and_keeps_the_equity() {
    let steps = serde_json::json!([bet(0, 4.5), act(1, "fold"), act(2, "fold")]);
    // the big blind is top set alone: it never folds
    let job = job_on("Ks7d2c5h", steps, 0, "AhKh", ["AKs,QJs", "KK", "JTs,99"]);
    let (mut solver, ran, pct) = solved(&job, 150, 0.5);
    let stop = AtomicBool::new(false);
    let out = walk_three(&mut solver, &job, (ran, pct), &stop, &solve_on)
        .unwrap()
        .unwrap();
    assert_eq!(out.cut["who"], "other", "{}", out.cut);
    assert_eq!(
        (out.cut["seat"].as_u64(), out.cut["players"].as_u64()),
        (Some(1), Some(3))
    );
    assert!(
        (0.0..0.5).contains(&out.cut["eq"].as_f64().unwrap()),
        "{}",
        out.cut
    );
}

/// With payouts a decision keeps what its chips mean in prize money: here a
/// call on the river, worth the cards' equity of the pot's worth less what the
/// call costs. The bet that ended a check keeps it where the user is next.
#[test]
fn a_three_player_tournament_hand_keeps_what_its_chips_are_worth() {
    let icm = serde_json::json!({"icm": {"payouts": [50.0, 30.0, 20.0], "others": [25.0]}});
    let river = |steps, facts: &serde_json::Value| {
        let job = job_on("Ks7d2c5h9s", steps, 2, "KhQh", RANGES);
        walked(&with(job, facts.clone()))
    };
    let steps = serde_json::json!([bet(0, 10.0), act(1, "fold"), act(2, "call")]);
    let out = river(steps.clone(), &icm);
    let [d] = &out.decisions[..] else {
        panic!("{:?}", out.decisions)
    };
    let num = |v: &serde_json::Value| v.as_f64().unwrap_or_else(|| panic!("{v} in {d}"));
    let prices = &d["prices"];
    assert!(prices["actions"][0].is_null(), "{d}");
    let [cost, worth] = [0, 1].map(|i| num(&prices["actions"][1][i]));
    assert!(cost / worth > 10.0 / 29.0 + 0.01, "{cost} of {worth}: {d}");
    let is = num(&d["evs"][1]);
    let by = num(&d["eq"]) * worth - cost;
    assert!((is - by).abs() < 2e-3, "{is} vs {by}: {d}");
    // the last action was the other player's fold, not the bet
    assert!(prices.get("faced").is_none(), "{d}");
    let cash = river(steps, &serde_json::json!({}));
    assert!(cash.decisions[0]["prices"].is_null());

    let steps = serde_json::json!([act(0, "check"), bet(1, 10.0), act(2, "fold")]);
    // the big blind holds nothing that beats anybody, and never bets
    let ranges = ["KK", "4c3c", "AA,KQs"];
    let job = with(job_on("Ks7d2c5h9s", steps, 2, "AsAh", ranges), icm);
    let (mut solver, ran, pct) = solved(&job, 150, 0.5);
    let stop = AtomicBool::new(false);
    let out = walk_three(&mut solver, &job, (ran, pct), &stop, &solve_on)
        .unwrap()
        .unwrap();
    assert_eq!(out.cut["who"], "other", "{}", out.cut);
    let prices = &out.cut["prices"];
    assert!(
        prices["actions"][1].is_array() && prices["faced"].is_array(),
        "{prices}"
    );
}

/// Once a player has folded, a river bet is compared with other sizes as in a
/// hand of two players. The check and the user's own size are worth there what
/// the solve of all three says they are: with rake, with payouts and bounties,
/// and with a side game.
#[test]
fn a_river_of_two_is_compared_with_other_sizes() {
    let steps = |last: serde_json::Value| {
        let turn = [
            act(0, "check"),
            act(1, "check"),
            bet(2, 4.5),
            act(0, "call"),
            act(1, "fold"),
            card("9s"),
        ];
        // the first to act bets, or checks and the other one bets
        let river = [act(0, "check"), last.clone()];
        let river = &river[(last["who"] == 0) as usize..];
        serde_json::json!([&turn[..], river].concat())
    };
    let row = |bet: &str, raise: &str| serde_json::json!({"bet": bet, "raise": raise});
    let deep = serde_json::json!({
        "stacks": [26.5, 40.0, 30.0], "max_raises": 2, "allin_threshold": 100.0,
        "sizes": [row("50", ""), row("50", ""), row("75", "a")],
    });
    let ranges = [
        "AA,KK:0.5,77,A7s,KQs,QJs,JTs,98s,AKo:0.3",
        "KK:0.5,JJ-88,KJs-KTs,QTs,98s,KQo:0.5",
        "AA,77,22,AKs,KQs-KTs,A9s,JTs,87s,QTs",
    ];
    let bounties =
        serde_json::json!({"start": 1.0, "seats": [1.0, 3.0, 1.5], "elsewhere": 4.0, "paid": 0.5});
    let rake = serde_json::json!({"rake_pct": 5.0, "rake_cap": 2.0});
    let paid =
        serde_json::json!({"payouts": [50.0, 30.0, 20.0], "others": [25.0], "bounties": bounties});
    let side = serde_json::json!([[6.0, -2.0, -3.0], [-1.0, 4.0, -2.0], [-3.0, -1.0, 5.0]]);
    for (hero, facts) in [
        (2, rake.clone()),
        (2, serde_json::json!({ "icm": paid })),
        (2, serde_json::json!({ "side_gains": side })),
        (0, rake),
    ] {
        let job = job_on("Ks7d2c5h", steps(bet(hero, 13.5)), hero, "KhQh", ranges);
        let job = with(with(job, deep.clone()), facts);
        let (mut solver, ran, pct) = solved(&job, 300, 0.2);
        let stop = AtomicBool::new(false);
        let out = walk_three(&mut solver, &job, (ran, pct), &stop, &solve_on);
        let out = out.unwrap().unwrap();
        assert!(out.cut.is_null(), "{}", out.cut);
        let (river, before) = out.decisions.split_last().unwrap();
        assert!(before.iter().all(|d| d["sizes"].is_null()), "{before:?}");
        let sizes = &river["sizes"];
        let num = |v: &serde_json::Value| v.as_f64().unwrap_or_else(|| panic!("{v}: {river}"));
        assert_eq!((num(&sizes["pot"]), num(&sizes["stack"])), (18.0, 22.0));
        let mine = &sizes["rows"][num(&sizes["you"]) as usize - 1];
        assert_eq!(num(&mine["to"]), 13.5);
        // who acts first is asked again what a check is worth with every size
        // there; behind a check it is the same decision
        if hero == 2 {
            let near = |a: &serde_json::Value, b: &serde_json::Value| {
                assert!((num(a) - num(b)).abs() < 0.03 * 18.0, "{a} vs {b}: {river}");
            };
            near(&sizes["check"], &river["evs"][0]);
            near(&mine["ev"], &river["evs"][1]);
        }
    }
}

/// The richest menu there is room for, and a plain sentence when there is
/// room for none.
#[test]
fn the_menu_goes_by_what_the_computer_can_do() {
    let job = job_with(serde_json::json!([act(0, "check")]), 0, "KhKd", RANGES);
    let spot = spot_of(&job);
    let pick =
        |cap: f64, gpu_only: bool, cpu: f64| choose(spot, &job.leaner, cap, Gpu::No, gpu_only, cpu);
    let full = pick(8000.0, false, 1e12).unwrap_or_else(|e| panic!("{}", said(e)));
    assert_eq!((full.menu, full.card), (0, false));
    let entries = full.spot.walked_entries();
    let lean = pick(8000.0, false, entries * 0.9).unwrap_or_else(|e| panic!("{}", said(e)));
    assert_eq!(lean.menu, 1);
    assert!(lean.spot.walked_entries() < entries);
    let no = |r: Result<Sized, JobErr>| r.err().map(said).unwrap();
    let e = no(pick(8000.0, false, 1.0));
    assert!(
        e.starts_with("left: ") && e.contains("needs a graphics card"),
        "{e}"
    );
    let e = no(pick(0.0, false, 1e12));
    assert!(e.starts_with("left: ") && e.contains("of memory"), "{e}");
    // one that just does not fit: the two numbers say so
    let leanest = menus(spot, &job.leaner).map_err(said).unwrap().pop();
    let e = no(pick(leanest.unwrap().need_mb() - 1.0, false, 1e12));
    let gb = e
        .split(" GB")
        .filter_map(|s| s.rsplit(' ').next()?.parse::<f64>().ok());
    let gb: Vec<_> = gb.collect();
    assert!(gb.len() == 2 && gb[0] > gb[1], "{e}");
    let e = no(pick(8000.0, true, 1e12));
    assert!(
        e.starts_with("left: ") && e.contains("graphics card"),
        "{e}"
    );
}

/// The quickest-first order takes a flop of three for as big as a flop of two
/// that takes as long, one too big for this computer for nothing, and says so
/// without building a tree.
#[test]
fn a_flop_is_sized_by_how_long_it_takes() {
    let job = job_with(serde_json::json!([act(0, "check")]), 0, "KhKd", RANGES);
    let size = |cap: f64, card: Option<f64>| size_of(&job, spot_of(&job), cap, card);
    let spot = MwSpot::new(multiway_api::spot_config(spot_of(&job)).unwrap()).unwrap();
    let mb = spot.walked_entries() * 8.0 / 1e6;
    assert!((size(8000.0, None) / mb - 5.0).abs() < 0.01);
    assert_eq!(size(0.0, None), 0.0);
    #[cfg(not(all(feature = "metal", target_os = "macos")))]
    assert!((size(8000.0, Some(8000.0)) / mb - 10.0).abs() < 0.01);
    // what `choose` goes by is what the built tree says
    let menus = menus(spot_of(&job), &job.leaner).map_err(said).unwrap();
    assert_eq!(menus.len(), 1 + job.leaner.len());
    for menu in &menus {
        let spot = menu.build().map_err(said).unwrap();
        assert!((menu.a_round() / a_round(&spot) - 1.0).abs() < 0.01);
        let held = arena_mb(&spot) + spot.tree.bytes() as f64 / 1e6;
        assert!(menu.fits(1.1 * held) && !menu.fits(held - 0.01), "{held}");
    }
}

/// A round with prizes takes longer, so less of it is within the limit.
#[test]
fn prizes_count_in_what_a_round_may_take() {
    let mut job = job_with(serde_json::json!([act(0, "check")]), 0, "KhKd", RANGES);
    let menu = |job: &HandJob, cpu: f64| {
        choose(spot_of(job), &job.leaner, 8000.0, Gpu::No, false, cpu)
            .map(|s| s.menu)
            .map_err(said)
    };
    let full = MwSpot::new(multiway_api::spot_config(spot_of(&job)).unwrap()).unwrap();
    // enough for the full menu, but not by the extra a round with prizes takes
    let limit = 1.1 * full.walked_entries() / RICHER_SHARE;
    assert_eq!(menu(&job, limit), Ok(0));
    if let JobSpot::Three(spot) = &mut job.spot {
        let mut v = serde_json::to_value(&**spot).unwrap();
        v["icm"] = serde_json::json!({ "payouts": [50.0, 30.0, 20.0], "others": [20.0] });
        **spot = serde_json::from_value(v).unwrap();
    }
    assert_eq!(menu(&job, limit), Ok(1));
    assert_eq!(menu(&job, PRIZES * limit), Ok(0));
}

/// Suit twins are not counted twice in the size of a round.
#[test]
fn a_round_is_sized_without_suit_twins() {
    let mut job = job_with(serde_json::json!([act(0, "check")]), 0, "KhKd", RANGES);
    let size = |job: &HandJob| {
        let spot = MwSpot::new(multiway_api::spot_config(spot_of(job)).unwrap()).unwrap();
        let all: u64 = spot.tree.data_size.iter().sum();
        (spot.walked_entries(), all as f64, spot.suit_perms.len())
    };
    let (walked, all, perms) = size(&job);
    assert_eq!(perms, 1); // three suits on the flop: no two are alike
    assert!((walked - all).abs() < 1.0);
    if let JobSpot::Three(spot) = &mut job.spot {
        let v = serde_json::to_value(&**spot).unwrap();
        let mut v = v;
        v["board"] = "Ks7s2s".into();
        **spot = serde_json::from_value(v).unwrap();
    }
    let (walked, all, perms) = size(&job);
    assert_eq!(perms, 6);
    assert!(walked < 0.5 * all, "{walked} of {all}");
}

#[test]
fn a_bad_three_player_job_is_refused_in_words() {
    let good = job_with(serde_json::json!([act(2, "check")]), 2, "AhAd", RANGES);
    check_one(&good).unwrap();
    let mut far = good.clone();
    far.hero = 3;
    assert!(check_one(&far).unwrap_err().contains("hero must be 0 to 2"));
    let far = job_with(serde_json::json!([act(3, "check")]), 2, "AhAd", RANGES);
    assert!(check_one(&far).unwrap_err().contains("0 to 2"));
    let none = job_with(serde_json::json!([]), 0, "KhKd", ["KK", "", "AA"]);
    assert!(check_one(&none).unwrap_err().contains("range 2"));
    // a two-player job still takes two seats and no more
    let two = serde_json::json!({
        "id": "2", "hero": 2, "combo": "KhKd", "steps": [],
        "spot": {"board": "Ks7d2c", "range_oop": "KK", "range_ip": "AA", "starting_pot": 6.0,
                 "effective_stack": 20.0, "oop": [], "ip": []},
    });
    let two: HandJob = serde_json::from_value(two).unwrap();
    assert!(matches!(two.spot, JobSpot::Two(_)));
    assert!(check_one(&two).unwrap_err().contains("hero must be 0 to 1"));
}
