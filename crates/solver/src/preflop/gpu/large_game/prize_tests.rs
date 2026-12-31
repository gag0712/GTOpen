//! Large-game mode with prizes, side games, different stacks and the trust
//! dial: what it plans for them, and on the card the same bits as the normal
//! plan.
use serde_json::json;

use super::*;
use crate::preflop::{
    equity::EquityTable, estimate_tree, three_way::MODEL, BucketPolicy, PreflopConfig, SeatProfile,
    NUM_BUCKETS,
};

/// Each with every pot of three and more by sample deals, and with those of
/// three by the exact table, as a new game has them.
const CASES: [&str; 16] = [
    "icm",
    "icm, exact",
    "pko",
    "pko, exact",
    "squid",
    "squid, exact",
    "seven",
    "seven, exact",
    "unequal",
    "unequal, exact",
    "icm+unequal",
    "icm+unequal, exact",
    "dial",
    "dial, exact",
    "icm+unequal+dial",
    "icm+unequal+dial, exact",
];

fn table() -> Arc<EquityTable> {
    static TABLE: std::sync::OnceLock<Arc<EquityTable>> = std::sync::OnceLock::new();
    TABLE
        .get_or_init(|| Arc::new(EquityTable::build(300)))
        .clone()
}

fn small(case: &str) -> PreflopSolver {
    game(case, false, &[2.25], &[2.7], 2)
}

fn game(case: &str, limp: bool, opens: &[f64], raises: &[f64], max_raises: u8) -> PreflopSolver {
    let mut cfg: PreflopConfig = serde_json::from_value(json!({
        "positions": ["CO", "BTN", "SB", "BB"], "posts": [0, 0, 0.5, 1], "stack": 30,
        "limp": limp, "open_raises": opens, "raise_mults": raises, "max_raises": max_raises,
        "add_allin": true, "card_removal": !case.starts_with("squid"),
        "realization": "leafnet", "leaf_net": "v4", "leaf_net_3p": "v1",
    }))
    .unwrap();
    let has = |what: &str| case.contains(what);
    if has("unequal") || has("pko") || has("squid") || has("seven") {
        // with so little the small blind leaves side pots between two as well
        let sb = if has("icm+unequal") { 0.75 } else { 18.0 };
        cfg.stacks = Some(vec![30.0, 8.0, sb, 30.0]);
    }
    if has("icm") || has("pko") {
        let mut prizes = json!({"payouts": [50, 30, 20]});
        if has("pko") {
            prizes["bounties"] = json!({"seats": [5, 2, 6, 8], "elsewhere": 0, "paid": 0.5});
        }
        cfg.icm = Some(serde_json::from_value(prizes).unwrap());
        cfg.leaf_net_icm = Some("v1".into());
    } else {
        (cfg.rake_pct, cfg.rake_cap) = (5.0, 2.0);
    }
    if has("squid") {
        let squids = json!({"kind": "squid", "amount": 2, "held": [0, 2, 0, 1]});
        cfg.side_game = Some(serde_json::from_value(squids).unwrap());
    }
    if has("seven") {
        let prize = json!({"kind": "seven_deuce", "amount": 1});
        cfg.side_game = Some(serde_json::from_value(prize).unwrap());
    }
    let mut s = PreflopSolver::new(cfg, table()).unwrap();
    if has("exact") {
        s.set_multiway_equity_model(MODEL).unwrap();
    }
    s.set_leaf_schedule(u32::MAX, Some(0.3));
    if has("dial") {
        let read = |seat: usize| {
            let policy: BucketPolicy = serde_json::from_value(json!({
                "call": vec![0.1 * seat as f32; NUM_CLASSES], "raise": vec![0.3; NUM_CLASSES],
                "jam": vec![0.1; NUM_CLASSES], "raise_size": "max",
            }))
            .unwrap();
            SeatProfile {
                name: format!("seat {seat}"),
                buckets: vec![Some(policy); NUM_BUCKETS],
                vs_raise_bands: None,
                limp_defense: None,
                postflop: None,
                response: None,
            }
        };
        let reads = (0..s.n).map(|q| (q % 2 == 1).then(|| read(q))).collect();
        s.set_table(vec![false; s.n], reads).unwrap();
        // the seat nobody has a read of plays its average from now on
        s.iterate();
        s.set_hero(Some(0)).unwrap();
        s.set_trust(Some(0.6)).unwrap();
        assert_eq!(s.trust_seats(), [1, 3]);
    }
    s
}

/// All of them, for the model of what each step reads and writes (tests.rs).
pub(super) fn fixtures() -> impl Iterator<Item = (&'static str, PreflopSolver)> {
    CASES.into_iter().map(|case| (case, small(case)))
}

#[test]
fn what_prizes_side_pots_and_the_dial_take_is_planned_for() {
    for (case, s) in fixtures() {
        let lists = Lists::build(&s).unwrap();
        let plan = Plan::build(&s, &lists, 16).unwrap();
        let fixed = plan.fixed_bytes(&s, &lists).unwrap();
        let least = fixed + plan.least_cdf_bytes(&lists);
        let tight = |budget| plan.fit(&s, &lists, budget, None).unwrap();
        assert!(tight(least - 1).is_none(), "{case}");
        assert_eq!(tight(least).unwrap().need_bytes, least, "{case}");
        assert_eq!(plan.prize_bytes(&s) > 0, s.pays_beyond_chips(), "{case}");
        // (four players all in for different amounts)
        assert_eq!(plan.sp_terms_max > 0, s.cfg.unequal_stacks(), "{case}");
        let between_two = lists.side_pots.terms[lists.side_pots.coupled..lists.side_pots.count]
            .iter()
            .any(|&i| s.nodes[i as usize].live.count_ones() == 2);
        assert_eq!(between_two, case.contains("icm+unequal"), "{case}");
        assert_eq!(rnr::bytes(&s) > 0, case.contains("dial"), "{case}");
        let policy = fixed - plan.tree_bytes(&s, &lists).unwrap();
        assert_eq!(policy, policy_bytes(&s).unwrap(), "{case}");
        assert!(policy >= rnr::bytes(&s), "{case}");
        let report = large_plan_report(&s, 4000);
        assert_eq!(report["supported"], true, "{case}");
        let rows = report["rows"].as_array().unwrap();
        assert!(rows.iter().all(|row| row["fit"].is_object()), "{case}");
        // before a build, which is of a new game
        if case.contains("exact") {
            let est = estimate_tree(&s.cfg).unwrap();
            let (before, built) = (large_need_of(&s.cfg, &est), large_tree_need_mb(&s));
            assert!(before >= built, "{case}: {before} MB, built {built} MB");
            assert!(
                before <= built * 1.05 + 25.0,
                "{case}: {before} MB, built {built} MB"
            );
        }
    }
}

#[test]
fn the_size_walk_counts_how_the_prizes_can_fall() {
    let seats = ["UTG", "HJ", "CO", "BTN", "SB", "BB"];
    let icm = |more: serde_json::Value| {
        let mut icm = json!({"payouts": [50, 30, 20], "field_groups": [{"stack": 25, "count": 6}]});
        icm.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({ "icm": icm })
    };
    let stacks = json!([20, 6, 14, 3.5, 20, 9]);
    let antes = json!({"stacks": stacks, "ante": 0.1, "bb_ante": 1});
    // (which payouts refuse)
    let splash = json!({"stacks": stacks, "ante": 0.1, "bb_ante": 1, "splash": 2});
    for (more, unequal) in [
        (icm(json!({})), json!({})),
        (icm(json!({})), antes.clone()),
        (icm(json!({"stack_off": 0})), antes.clone()),
        (icm(json!({"stack_off_3p": 0.1})), antes.clone()),
        (
            icm(json!({"stack_off": 0, "stack_off_3p": 0.1})),
            antes.clone(),
        ),
        (
            icm(json!({"stack_off_3p": 0})),
            json!({"stacks": [20, 6, 14, 1, 0.75, 1.5]}),
        ),
        (
            json!({"side_game": {"kind": "squid", "amount": 2, "held": [0, 1, 0, 2, 0, 0]}}),
            splash.clone(),
        ),
        (
            json!({"side_game": {"kind": "seven_deuce", "amount": 2}}),
            splash.clone(),
        ),
        (json!({}), splash),
    ] {
        let mut cfg = json!({
            "positions": seats, "posts": [0, 0, 0, 0, 0.5, 1], "stack": 20, "limp": true,
            "open_raises": [2.5], "raise_mults": [3], "max_raises": 2, "add_allin": true,
            "realization": "balanced", "call_only_seats": [0, 1],
        });
        for part in [&more, &unequal] {
            cfg.as_object_mut()
                .unwrap()
                .extend(part.as_object().unwrap().clone());
        }
        let cfg: PreflopConfig = serde_json::from_value(cfg).unwrap();
        let est = estimate_tree(&cfg).unwrap();
        let s = PreflopSolver::new(cfg, table()).unwrap();
        assert_eq!(est.nodes as usize, s.nodes.len());
        let built = s.icm.as_ref().map_or(0, |prizes| prizes.outcomes());
        assert_eq!(
            est.gpu.prize_outcomes as usize, built,
            "{more} with {unequal}"
        );
        assert_eq!(built > 0, s.icm.is_some());
        assert_eq!(est.gpu.prize_looks > 0, s.icm.is_some());
    }
}

/// A tree with nearly only pots of two: every one of the seven who folded sees
/// both ranges there.
#[test]
fn nine_seats_with_a_side_game_are_not_underestimated() {
    let cfg: PreflopConfig = serde_json::from_value(json!({
        "positions": ["UTG", "UTG1", "LJ", "HJ", "CO", "BTN", "SB", "BB", "STR"],
        "posts": [0, 0, 0, 0, 0, 0, 0.5, 1, 2], "stack": 30, "limp": false, "open_raises": [4.5],
        "raise_mults": [2.5], "max_raises": 4, "add_allin": true, "card_removal": false,
        "realization": "raw", "call_only_seats": [0, 1, 2, 3, 4, 5, 6],
        "side_game": {"kind": "squid", "amount": 2, "held": [0, 1, 0, 2, 0, 1, 0, 0, 1]},
    }))
    .unwrap();
    let est = estimate_tree(&cfg).unwrap();
    let mut s = PreflopSolver::new(cfg, table()).unwrap();
    s.set_multiway_equity_model(MODEL).unwrap();
    let (before, built) = (large_need_of(&s.cfg, &est), large_tree_need_mb(&s));
    println!(
        "{} nodes: {before:.1} MB, built {built:.1} MB",
        s.nodes.len()
    );
    assert!(
        built <= before && before <= built * 1.05 + 25.0,
        "{before} MB before the build, {built} MB after"
    );
}

/// These need a card, as `tests::on_the_card`.
mod on_the_card {
    use super::{super::tests::on_the_card::used_bytes, *};

    /// The nets on the average strategies so far: on the card, and with the
    /// trust dial on the host.
    fn refresh(g: &mut PreflopGpu, s: &mut PreflopSolver, iteration: u32) {
        let on_card = s.rnr_active().is_none();
        assert_eq!(g.refresh_leaf_on_gpu(s, iteration).unwrap(), on_card);
        assert_eq!(g.refresh_leaf3_on_gpu(s, iteration).unwrap(), on_card);
        if !on_card {
            g.sync_to_cpu(s).unwrap();
            s.iteration = iteration;
            s.refresh_leaf_values().unwrap();
            s.refresh_leaf3_values().unwrap();
            g.upload_leaf_corr(s).unwrap();
            g.upload_leaf3_corr(s).unwrap();
        }
    }

    /// Each seat's gap and value, and what the trust dial reads.
    fn measured(g: &mut PreflopGpu) -> Vec<f64> {
        let (mut all, evs) = g.gaps_and_evs().unwrap();
        all.extend(evs);
        if let Some(readout) = g.trust_readout() {
            let r = readout.unwrap();
            assert_eq!((r.hero, r.seats), (0, vec![1, 3]));
            all.extend([
                r.hero_ev_vs_read,
                r.hero_ev_vs_mixture,
                r.hero_ev_vs_adapting,
            ]);
        }
        assert!(all.iter().all(|x| x.is_finite()));
        all
    }

    fn on_the_host(s: &PreflopSolver) -> Vec<f64> {
        let (mut all, evs) = s.gaps_and_evs();
        all.extend(evs);
        if s.rnr_active().is_some() {
            let r = s.trust_readout().unwrap();
            all.extend([
                r.hero_ev_vs_read,
                r.hero_ev_vs_mixture,
                r.hero_ev_vs_adapting,
            ]);
        }
        all
    }

    fn bits(g: &PreflopGpu) -> Vec<Vec<u32>> {
        let read = |d: &CudaSlice<f32>| {
            let values = g.stream.clone_dtoh(d).unwrap();
            values.into_iter().map(f32::to_bits).collect()
        };
        vec![
            read(&g.d_regrets),
            read(&g.d_strat),
            read(&g.d_eval_roots),
            read(&g.d_leaf_corr),
            read(g.leaf3.as_ref().unwrap().corrections()),
        ]
    }

    /// In one piece and in parts, on a rotating share of the samples first and
    /// on all of them then, as the app solves. `PREFLOP_CASE` picks one.
    #[test]
    fn prizes_side_pots_and_reads_match_the_normal_plan_bit_for_bit() {
        let only = std::env::var("PREFLOP_CASE").ok();
        for case in CASES {
            if only.as_ref().is_some_and(|only| only != case) {
                continue;
            }
            let [mut a, mut b] = [small(case), small(case)];
            let mut normal = PreflopGpu::new(&a, 4000).expect("test requires a card");
            assert!(normal.sp_ncoupled > 0 || !a.cfg.unequal_stacks());
            if a.cfg.icm.is_some() {
                assert!(normal.icm.as_ref().unwrap().split_count > 0, "{case}");
                assert!(a.leaf_payout_net().is_some(), "{case}");
            }
            let pinned = Some(normal.layout());
            let mut large = PreflopGpu::new_large_pinned(&b, 4000, Some(16), pinned).unwrap();
            assert_eq!(large.layout(), normal.layout(), "{case}");
            assert_eq!(large.rnr.is_some(), case.contains("dial"), "{case}");
            assert!(large.large_game().unwrap().chunks > 4, "{case}");
            for g in [&mut normal, &mut large] {
                g.learn_on_samples(&a, LEARN_SAMPLES, LEARN_SEED).unwrap();
            }
            let (mut i, mut j) = (a.iteration, b.iteration);
            for round in 1..=4 {
                let at = format!("{case}, round {round}");
                if round == 3 {
                    normal.set_rotating(false).unwrap();
                    large.set_rotating(false).unwrap();
                }
                assert!(normal.try_iterate_counter(&mut i, None).unwrap());
                assert!(large.try_iterate_counter(&mut j, None).unwrap());
                if round % 2 == 0 {
                    refresh(&mut normal, &mut a, i);
                    refresh(&mut large, &mut b, j);
                }
                let (want, got) = (measured(&mut normal), measured(&mut large));
                assert_eq!(format!("{got:?}"), format!("{want:?}"), "{at}");
                for (k, (want, got)) in bits(&normal).into_iter().zip(bits(&large)).enumerate() {
                    assert_eq!(want.len(), got.len());
                    let apart = want.iter().zip(&got).position(|(x, y)| x != y);
                    assert_eq!(apart, None, "{at}: buffer {k}");
                    let nothing = want.iter().all(|&x| f32::from_bits(x) == 0.0);
                    // the nets come after round 2, and the dial reads the roots
                    // where they are worked out
                    let unused = (k >= 3 && round < 2) || (k == 2 && a.rnr_active().is_some());
                    assert_eq!(nothing, unused, "{at}: buffer {k}");
                }
            }
            // and the processor prices that state as the card does
            large.sync_to_cpu(&mut b).unwrap();
            b.iteration = j;
            // (with the dial the last refresh was the processor's own)
            let on_card = b.rnr_active().is_none();
            assert_eq!(large.leaf_settle_on_gpu(&mut b, j).unwrap(), on_card);
            let (host, card) = (on_the_host(&b), measured(&mut large));
            let most = (host.iter().zip(&card))
                .map(|(x, y)| (x - y).abs())
                .fold(0.0, f64::max);
            println!("{case}: the processor is {most:.6} bb away at most");
            assert!(most < 5e-3, "{case}: host {host:?}, card {card:?}");
        }
    }

    /// What it holds on the card is what it planned, within the slack.
    #[test]
    fn prizes_side_pots_and_reads_are_counted_in_what_the_mode_plans() {
        for (case, s) in fixtures() {
            let ctx = CudaContext::new(0).expect("test requires a card");
            let before = used_bytes(&ctx);
            let g = PreflopGpu::new_large(&s, 4000).unwrap();
            let used = (used_bytes(&ctx) - before) as f64 / 1e6;
            let planned = g.large_game().unwrap().need_mb;
            println!("{case}: {used:.1} MB of {planned:.1} MB");
            assert!(
                used <= planned && used >= planned - 72.0,
                "{case}: allocated {used} MB, planned {planned} MB"
            );
        }
    }

    #[test]
    fn a_tight_tournament_with_reads_goes_in_parts() {
        let opens = [2.0, 2.25, 2.5, 3.0, 4.0];
        let s = game("icm+unequal+dial, exact", true, &opens, &[2.0, 2.5, 3.0], 4);
        let (whole, parts) = (minimum_need_mb(&s), large_need_mb(&s));
        println!(
            "{} nodes: in one piece {whole:.0} MB, in parts {parts:.0} MB",
            s.nodes.len()
        );
        assert!(
            parts + 4.0 < whole,
            "the fixture must leave a gap between the two modes"
        );
        let budget = parts.ceil() as u64;
        assert!(PreflopGpu::new(&s, budget).is_err());
        let (mut g, choice) = PreflopGpu::new_throughput(&s, budget).unwrap();
        assert_eq!(choice.mode, "large_game");
        assert!(choice.static_cdf);
        assert!(g.large_game().unwrap().need_mb <= budget as f64);
        let mut iteration = s.iteration;
        assert!(g.try_iterate_counter(&mut iteration, None).unwrap());
        assert_eq!(measured(&mut g).len(), 2 * s.n + 3);
    }
}
