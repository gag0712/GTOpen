//! ICM payoffs: chip-EV equivalence under winner-take-all payouts, the
//! ladder value of a folded seat, a heads-up ICM jam/fold oracle, saves and
//! validation.

use std::sync::{Arc, OnceLock};

use super::super::{
    equity::{class_prob, EquityTable, NUM_CLASSES},
    *,
};
use crate::icm::{icm_after_hand, malmuth_harville_groups};

fn table() -> Arc<EquityTable> {
    static T: OnceLock<Arc<EquityTable>> = OnceLock::new();
    T.get_or_init(|| Arc::new(EquityTable::build(200))).clone()
}

fn cfg(json: serde_json::Value) -> PreflopConfig {
    serde_json::from_value(json).unwrap()
}

fn with_icm(mut c: PreflopConfig, payouts: &[f64], field: &[f64]) -> PreflopConfig {
    c.icm = Some(IcmConfig {
        payouts: payouts.to_vec(),
        field: field.to_vec(),
        field_groups: vec![],
        stack_off: 1.0,
        stack_off_3p: None,
        bounties: None,
    });
    c
}

fn weights(n: usize) -> Vec<Vec<f32>> {
    (0..n)
        .map(|p| {
            (0..NUM_CLASSES)
                .map(|h| class_prob(h) * ((h * 7 + p * 17) % 23 + 1) as f32 / 25.0)
                .collect()
        })
        .collect()
}

/// Winner-take-all prizes are linear in chips, so every terminal of an ICM
/// game must pay exactly its chip-EV value: fold-wins, single pots under
/// each continuation model, multiway pots and side pots alike.
#[test]
fn winner_take_all_reproduces_chip_ev() {
    let games = [
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0],
            "stack": 30.0, "stacks": [30.0, 10.0, 30.0],
            "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 3,
            "add_allin": true, "realization": "raw"
        })),
        cfg(serde_json::json!({
            "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0],
            "stack": 30.0, "stacks": [12.0, 30.0, 6.0, 20.0], "ante": 0.1,
            "limp": true, "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 3,
            "add_allin": true, "realization": "static"
        })),
        cfg(serde_json::json!({
            "positions": ["HJ", "CO", "BTN", "SB", "BB"], "posts": [0, 0, 0, 0.5, 1],
            "stack": 20.0, "ante": 0.125, "open_raises": [2.0], "raise_mults": [2.5],
            "max_raises": 2, "add_allin": true, "realization": "balanced"
        })),
    ];
    let blockers = games.clone().map(|mut c| {
        (c.card_removal, c.folded_cards) = (true, true);
        c
    });
    for c in games.into_iter().chain(blockers) {
        let n = c.positions.len();
        let chip = PreflopSolver::new(c.clone(), table()).unwrap();
        let icm = PreflopSolver::new(with_icm(c, &[100.0], &[25.0]), table()).unwrap();
        assert_eq!(chip.nodes.len(), icm.nodes.len());
        let w = weights(n);
        let (mut a, mut b) = ([0f32; NUM_CLASSES], [0f32; NUM_CLASSES]);
        let mut side = 0;
        for node in 0..chip.nodes.len() {
            if chip.nodes[node].kind == KIND_ACTION {
                continue;
            }
            side += usize::from(!chip.nodes[node].side_pots.is_empty());
            for p in 0..n {
                chip.terminal_value(node, p, &w, &mut a);
                icm.terminal_value(node, p, &w, &mut b);
                for h in 0..NUM_CLASSES {
                    assert!(
                        (a[h] - b[h]).abs() <= 2e-4 * a[h].abs().max(1.0),
                        "node {node} seat {p} class {h}: chip {} vs icm {}",
                        a[h],
                        b[h]
                    );
                }
            }
        }
        if n <= 4 {
            assert!(side > 0, "expected side-pot terminals");
        }
        let tables = icm.icm.as_ref().unwrap();
        assert!(
            tables.terms.iter().any(|t| t.stack_off.is_some()),
            "expected flop pots with a stack-off"
        );
    }
}

/// A prize terminal starts from the chips' value and takes out what the seat
/// has put in, so both must give the others' ranges the same weight, to the
/// last digit: a bounty makes much of what they are apart.
#[test]
fn prizes_and_chips_weigh_the_others_alike() {
    let game = cfg(serde_json::json!({
        "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0],
        "stack": 20.0, "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 1,
        "realization": "raw"
    }));
    let chip = PreflopSolver::new(game.clone(), table()).unwrap();
    let icm = PreflopSolver::new(with_icm(game, &[100.0], &[]), table()).unwrap();
    // one hand, and of the others less than counts next to it
    let mut range = vec![3e-8f32; NUM_CLASSES];
    range[0] = 1.0;
    let w = vec![range; 3];
    let (mut a, mut b) = ([0f32; NUM_CLASSES], [0f32; NUM_CLASSES]);
    let mut seen = 0;
    for node in (0..chip.nodes.len()).filter(|&i| chip.nodes[i].kind == KIND_FOLD_WIN) {
        for p in 0..3 {
            chip.terminal_value(node, p, &w, &mut a);
            icm.terminal_value(node, p, &w, &mut b);
            let apart = (a[0] - b[0]).abs();
            assert!(
                apart <= 1e-6 * a[0].abs(),
                "node {node} seat {p}: {} and {}",
                a[0],
                b[0]
            );
            seen += usize::from(a[0] != 0.0);
        }
    }
    assert!(seen > 5, "{seen}");
}

/// With blockers, a heads-up terminal must pay a hand what a count over real
/// cards gives: every opponent combo that shares no card with it, times the
/// prize money of winning or losing the pot against that combo, and of an
/// all-in that is split. A third player at another table keeps the prizes away
/// from chips.
#[test]
fn heads_up_prizes_with_blockers_match_a_count_over_real_cards() {
    let mut c = with_icm(
        cfg(serde_json::json!({
            "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 15.0, "ante": 0.125,
            "open_raises": [2.0], "raise_mults": [2.5], "max_raises": 3, "add_allin": true,
            "limp": true, "realization": "raw", "card_removal": true
        })),
        &[50.0, 30.0, 20.0],
        &[20.0],
    );
    // the plain pot lottery: a pot is won or lost, whatever is behind
    c.icm.as_mut().unwrap().stack_off = 0.0;
    let s = PreflopSolver::new(c, table()).unwrap();
    let tables = s.icm.as_ref().unwrap();
    let combos: Vec<(usize, u8, u8)> = (0..52u8)
        .flat_map(|a| (a + 1..52).map(move |b| (a, b)))
        .map(|(a, b)| {
            let (ra, rb, suited) = (a / 4, b / 4, a % 4 == b % 4);
            (equity::class_index(ra.max(rb), ra.min(rb), suited), a, b)
        })
        .collect();
    let w = weights(2);
    let ties = &equity::TieTable::standard().t;
    let mut out = [0f32; NUM_CLASSES];
    let (mut checked, mut moved, mut all_ins) = (0, 0f64, 0);
    for node in 0..s.nodes.len() {
        let nd = &s.nodes[node];
        if nd.kind == KIND_ACTION {
            continue;
        }
        let term = &tables.terms[tables.index[node] as usize];
        // both all in: a split gives everybody back what they had
        let all_in =
            nd.kind == KIND_POT_SHARE && (0..2).all(|q| s.cfg.left(q, nd.invested[q]) < 1e-9);
        all_ins += usize::from(all_in);
        for p in 0..2 {
            let q = 1 - p;
            let prize = |winner: usize| -> f64 {
                let won = term.outcomes.iter().find(|(w, _)| w[0] as usize == winner);
                won.unwrap().1[p] as f64
            };
            s.terminal_value(node, p, &w, &mut out);
            for h in (0..NUM_CLASSES).step_by(5) {
                let hero = combos.iter().find(|c| c.0 == h).unwrap();
                let (mut want, mut chance) = (0f64, 0f64);
                for o in combos
                    .iter()
                    .filter(|o| ![o.1, o.2].iter().any(|c| *c == hero.1 || *c == hero.2))
                {
                    let reach = w[q][o.0] as f64 / class_prob(o.0) as f64 / 1225.0;
                    let value = if nd.kind == KIND_FOLD_WIN {
                        term.outcomes[0].1[p] as f64
                    } else {
                        let e = s.eq.eq(h, o.0) as f64;
                        let tied = if all_in {
                            ties[h * NUM_CLASSES + o.0] as f64
                        } else {
                            0.0
                        };
                        (e - tied / 2.0) * prize(p) + (1.0 - e - tied / 2.0) * prize(q)
                    };
                    want += reach * value;
                    chance += reach;
                }
                assert!(
                    (out[h] as f64 - want).abs() < 1e-4 * want.abs().max(1.0),
                    "node {node} seat {p} class {h}: {} vs {want}",
                    out[h]
                );
                moved = moved.max((chance / w[q].iter().sum::<f32>() as f64 - 1.0).abs());
                checked += 1;
            }
        }
    }
    assert!(
        checked > 300 && moved > 0.01 && all_ins > 0,
        "{checked} {moved} {all_ins}"
    );
}

/// Flop pots with chips behind carry the risk of the stacks behind: the
/// share of the pot a heads-up flat needs to break even rises with the
/// stack-off rate.
#[test]
fn stack_off_raises_the_price_of_flop_calls() {
    let break_even = |stack: f64, stack_off: f64| -> (f64, f64) {
        let mut c = with_icm(
            cfg(serde_json::json!({
                "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0], "stack": stack,
                "ante": 0.125, "open_raises": [2.0], "raise_mults": [], "max_raises": 1,
                "add_allin": false, "realization": "raw"
            })),
            &[50.0, 30.0, 20.0],
            &[],
        );
        c.icm.as_mut().unwrap().stack_off = stack_off;
        let s = PreflopSolver::new(c, table()).unwrap();
        // CO folds, BTN opens, SB folds, BB calls: a heads-up flop pot.
        let pick = |node: usize, kind: &str| {
            let a = s.nodes[node]
                .actions
                .iter()
                .position(|a| a.kind == kind)
                .unwrap();
            s.child(node, a)
        };
        let t = pick(pick(pick(pick(0, "fold"), "raise"), "fold"), "call");
        assert_eq!(s.nodes[t].live.count_ones(), 2);
        let (bb, nd) = (3, &s.nodes[t]);
        let w = weights(4);
        let (mut chip, mut value) = ([0f32; NUM_CLASSES], [0f32; NUM_CLASSES]);
        s.chip_terminal_value(t, bb, &w, 1.0, &mut chip);
        s.terminal_value(t, bb, &w, &mut value);
        // Value is linear in the chip share b: fit it across classes.
        let prob: f64 = (0..4)
            .filter(|&q| q != bb)
            .map(|q| w[q].iter().sum::<f32>() as f64)
            .product();
        let b: Vec<f64> = chip
            .iter()
            .map(|&v| (v as f64 / prob + nd.invested[bb]) / nd.pot)
            .collect();
        let (lo, hi) = (0..NUM_CLASSES).fold((0, 0), |(lo, hi), h| {
            (
                if b[h] < b[lo] { h } else { lo },
                if b[h] > b[hi] { h } else { hi },
            )
        });
        let slope = (value[hi] - value[lo]) as f64 / (b[hi] - b[lo]);
        let at_zero = value[lo] as f64 / prob - slope / prob * b[lo];
        (-at_zero / (slope / prob), nd.invested[bb] / nd.pot)
    };
    let ((plain, chip), (half, _), (full, _)) = (
        break_even(15.0, 0.0),
        break_even(15.0, 0.5),
        break_even(15.0, 1.0),
    );
    // ICM already charges a premium on the pot itself.
    assert!(
        plain > chip + 0.005 && plain < chip + 0.1,
        "pot lottery break-even {plain} vs chip {chip}"
    );
    assert!(
        half > plain + 0.005 && full > half + 0.005,
        "{plain} {half} {full}"
    );
    let short = break_even(8.0, 1.0).0;
    eprintln!("8bb stacks, stack-off 1: {short:.3}");
    eprintln!("BB flat break-even: chip {chip:.3}, pot lottery {plain:.3}, stack-off 0.5 {half:.3}, 1 {full:.3}");
}

/// A flop three players see goes all-in at its own rate when the game has
/// one, and at the two-player rate in every game from before it.
#[test]
fn three_player_flops_have_their_own_stack_off_rate() {
    let config = |three: Option<f64>| {
        let mut c = with_icm(
            cfg(serde_json::json!({
                "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0], "stack": 15.0,
                "open_raises": [2.0], "raise_mults": [], "max_raises": 1, "limp": true,
                "add_allin": false, "realization": "raw"
            })),
            &[50.0, 30.0, 20.0],
            &[],
        );
        let icm = c.icm.as_mut().unwrap();
        (icm.stack_off, icm.stack_off_3p) = (0.4, three);
        c
    };
    for (three, rate) in [(None, 0.4), (Some(0.1), 0.1), (Some(0.0), 0.0)] {
        let s = PreflopSolver::new(config(three), table()).unwrap();
        let tables = s.icm.as_ref().unwrap();
        let mut seen = [0; 5];
        for (node, nd) in s.nodes.iter().enumerate() {
            if nd.kind != KIND_POT_SHARE {
                continue;
            }
            let players = nd.live.count_ones() as usize;
            let k = if players > 2 { rate } else { 0.4 };
            // (equal stacks: everybody has the same behind)
            let q = nd.live.trailing_zeros() as usize;
            let spr = s.cfg.left(q, nd.invested[q]) / nd.pot;
            let got = tables.terms[tables.index[node] as usize].stack_off.as_ref();
            let weight = got.map_or(0.0, |a| a.weight);
            assert!(
                (weight - k / (k + spr)).abs() < 1e-12,
                "{players} players, {three:?}: {weight}"
            );
            seen[players] += 1;
        }
        assert!(seen[2] > 0 && seen[3] > 0 && seen[4] > 0, "{seen:?}");
    }
    // Somebody all in for less than the two who called: only those two can still
    // go all in, and they do it at the rate of two.
    let s = PreflopSolver::new(short_all_in(), table()).unwrap();
    let called = |nd: &PNode| nd.kind == KIND_POT_SHARE && nd.invested == [8.0; 3];
    let node = s.nodes.iter().position(called).unwrap();
    let tables = s.icm.as_ref().unwrap();
    let got = tables.terms[tables.index[node] as usize].stack_off.as_ref();
    assert!((got.unwrap().weight - 0.4 / (0.4 + 12.0 / 24.0)).abs() < 1e-12);
    let wrong = PreflopSolver::new(config(Some(-0.1)), table())
        .err()
        .unwrap();
    assert!(wrong.contains("stack_off_3p"), "{wrong}");
    // a game without the rate is written as it always was
    let text = serde_json::to_string(&config(None).icm).unwrap();
    assert!(!text.contains("stack_off_3p"), "{text}");
}

/// With equal stacks at a three-handed final table, a folded seat gains a
/// pay jump when the other two get all in, unless they split the pot.
#[test]
fn folded_seat_collects_the_ladder() {
    let c = with_icm(
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 10.0,
            "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "realization": "raw"
        })),
        &[50.0, 30.0, 20.0],
        &[],
    );
    let s = PreflopSolver::new(c, table()).unwrap();
    let fold = s.nodes[0]
        .actions
        .iter()
        .position(|a| a.kind == "fold")
        .unwrap();
    let sb = s.child(0, fold);
    let jam = s.nodes[sb]
        .actions
        .iter()
        .position(|a| a.kind == "jam")
        .unwrap();
    let bb = s.child(sb, jam);
    let call = s.nodes[bb]
        .actions
        .iter()
        .position(|a| a.kind == "call")
        .unwrap();
    let t = s.child(bb, call);
    let w = weights(3);
    let mut out = [0f32; NUM_CLASSES];
    s.terminal_value(t, 0, &w, &mut out);
    let prob: f64 = w[1].iter().sum::<f32>() as f64 * w[2].iter().sum::<f32>() as f64;
    let ties = &equity::TieTable::standard().t;
    let tied: f64 = (0..NUM_CLASSES * NUM_CLASSES)
        .map(|k| (w[1][k / NUM_CLASSES] * w[2][k % NUM_CLASSES] * ties[k]) as f64)
        .sum::<f64>()
        / prob;
    assert!((0.01..0.1).contains(&tied), "{tied}");
    // After the hand: BTN 10 vs the winner's 20, the loser takes 3rd (20).
    // BTN's equity 50/3 + 2/3*30 = 36.67 vs 33.33 before: +3.33 prize units,
    // times 30 chips / 100 prize = +1.0 bb equivalent. After a split all three
    // have what they had.
    for v in out {
        let got = v as f64 / prob;
        assert!((got - (1.0 - tied)).abs() < 1e-4, "{got}, {tied} split");
    }
    let summary = s.icm_summary().unwrap();
    assert!((summary.bb_per_prize - 0.3).abs() < 1e-12);
    assert!(summary
        .seat_equity
        .iter()
        .all(|e| (e - 100.0 / 3.0).abs() < 1e-9));
    assert!(summary.field.is_empty());
}

/// The all-in of the last two seats, after every other one folded.
fn last_two_all_in(s: &PreflopSolver) -> usize {
    let act = |node: usize, kind: &str| {
        let a = s.nodes[node].actions.iter().position(|a| a.kind == kind);
        s.child(node, a.unwrap())
    };
    let jammer = (2..s.n).fold(0, |node, _| act(node, "fold"));
    act(act(jammer, "jam"), "call")
}

/// Three are left and two get the same prize. Aces against aces are split 96
/// times in a hundred, and then nobody is out: the two who are all in risk
/// little, and the one who folded is seldom in the money (issue 345).
#[test]
fn aces_against_aces_on_the_bubble() {
    let class = |label: &str| (0..NUM_CLASSES).position(|h| equity::class_label(h) == label);
    let (aces, other) = (class("AA").unwrap(), class("72o").unwrap());
    let mut held = vec![0f32; NUM_CLASSES];
    held[aces] = class_prob(aces);
    let deck: Vec<f32> = (0..NUM_CLASSES).map(class_prob).collect();
    let ranges = [deck, held.clone(), held];
    for blockers in [false, true] {
        let mut c = with_icm(
            cfg(serde_json::json!({
                "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 10.0,
                "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
                "realization": "raw"
            })),
            &[50.0, 50.0],
            &[],
        );
        c.card_removal = blockers;
        let s = PreflopSolver::new(c, exact_table()).unwrap();
        let end = last_two_all_in(&s);
        let mut out = [0f32; NUM_CLASSES];
        // a win pays 5 bb, a loss costs 10, and seeing one of them out pays 5
        for (p, hand, want) in [(0, other, 0.2173), (1, aces, -0.1087), (2, aces, -0.1087)] {
            let mut chance = [1f64; NUM_CLASSES];
            if blockers {
                s.reach_chances(p, &ranges, &mut chance);
            } else {
                let others = (0..3).filter(|&q| q != p);
                chance.fill(others.map(|q| reach_mass(&ranges[q]) as f64).product());
            }
            s.terminal_value(end, p, &ranges, &mut out);
            let got = out[hand] as f64 / chance[hand];
            assert!(
                (got - want).abs() < 1e-4,
                "blockers {blockers}, seat {p}: {got}"
            );
        }
        // what one loses another gets, whatever they hold
        let ranges = weights(3);
        let sum: f64 = (0..3)
            .map(|p| {
                s.terminal_value(end, p, &ranges, &mut out);
                let worth = ranges[p].iter().zip(&out).map(|(w, v)| (w * v) as f64);
                worth.sum::<f64>()
            })
            .sum();
        assert!(blockers || sum.abs() < 1e-4, "{sum}");
    }
}

/// Bounties of nothing are none: every price and every round of a solve is the
/// same, to the last bit.
#[test]
fn bounties_of_nothing_change_nothing() {
    let plain = with_icm(
        cfg(serde_json::json!({
            "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0],
            "stack": 20.0, "stacks": [20.0, 7.0, 12.0, 15.0], "ante": 0.125,
            "open_raises": [2.0], "raise_mults": [], "max_raises": 2, "add_allin": true,
            "realization": "balanced", "card_removal": true
        })),
        &[40.0, 25.0, 15.0, 10.0],
        &[12.0],
    );
    let nothing = with_bounties(plain.clone(), &[0.0; 4], 0.0, 0.5);
    let [mut a, mut b] = [plain, nothing].map(|c| PreflopSolver::new(c, table()).unwrap());
    let w = weights(4);
    let (mut x, mut y) = ([0f32; NUM_CLASSES], [0f32; NUM_CLASSES]);
    for node in (0..a.nodes.len()).filter(|&i| a.nodes[i].kind != KIND_ACTION) {
        for p in 0..4 {
            a.terminal_value(node, p, &w, &mut x);
            b.terminal_value(node, p, &w, &mut y);
            assert_eq!(x, y, "node {node} seat {p}");
        }
    }
    for _ in 0..5 {
        a.iterate();
        b.iterate();
    }
    assert_eq!(a.arena_snapshot(), b.arena_snapshot());
    assert_eq!(a.gaps_and_evs(), b.gaps_and_evs());
}

/// Where prize money goes by chips a split is worth half a win and half a
/// loss, and no all-in counts it apart. The settings alone say which games
/// those are.
#[test]
fn split_pots_count_apart_unless_prizes_go_by_chips() {
    let none: &[f64] = &[];
    let heads = [9.0, 5.0, 7.0];
    for (seats, payouts, field, bounties, by_chips) in [
        (3, &[100.0][..], none, None, true),
        (3, &[100.0, 0.0, 0.0, 0.0], &[25.0, 8.0], None, true),
        // two are left in the whole tournament; everybody gets the same
        (2, &[60.0, 40.0], none, None, true),
        (3, &[40.0, 40.0, 40.0], none, None, true),
        // bounties of nothing, and those not paid yet
        (3, &[100.0], none, Some(([0.0; 3], 0.5)), true),
        (3, &[100.0], none, Some((heads, 0.0)), true),
        (3, &[100.0], none, Some((heads, 0.5)), false),
        (3, &[100.0], &[25.0, 8.0], Some((heads, 1.0)), false),
        (2, &[60.0, 40.0], &[20.0], None, false),
        (3, &[50.0, 50.0], none, None, false),
        (3, &[50.0, 30.0, 20.0], none, None, false),
        (3, &[50.0, 30.0, 20.0], none, Some(([0.0; 3], 0.5)), false),
        (3, &[40.0, 40.0, 40.0], &[25.0, 8.0], None, false),
    ] {
        let all = ["BTN", "SB", "BB"];
        let (posts, stacks) = ([0.0, 0.5, 1.0], [12.0, 7.0, 10.0]);
        let mut c = with_icm(
            cfg(serde_json::json!({
                "positions": all[3 - seats..], "posts": posts[3 - seats..], "stack": 12.0,
                "stacks": stacks[..seats], "ante": 0.125, "open_raises": [2.0],
                "raise_mults": [], "max_raises": 2, "add_allin": true, "limp": true,
                "realization": "raw"
            })),
            payouts,
            field,
        );
        if let Some((heads, paid)) = bounties {
            c = with_bounties(c, &heads, 0.0, paid);
        }
        let said = format!("{seats} seats, {:?}", c.icm);
        assert_eq!(c.icm.as_ref().unwrap().by_chips(seats), by_chips, "{said}");
        let s = PreflopSolver::new(c, table()).unwrap();
        let tables = s.icm.as_ref().unwrap();
        assert_eq!(tables.has_splits(), !by_chips, "{said}");
        let (mut all_ins, mut others) = (0, 0);
        for (node, nd) in s.nodes.iter().enumerate() {
            if nd.kind == KIND_ACTION {
                continue;
            }
            let left = (0..seats).filter(|&q| nd.live & (1 << q) != 0);
            let left = left.map(|q| s.cfg.left(q, nd.invested[q]));
            let two = nd.kind == KIND_POT_SHARE && nd.live.count_ones() == 2;
            // (who covers the other keeps chips and has nobody to play for them)
            let all_in = two && left.fold(f64::MAX, f64::min) < 1e-9;
            let apart = tables.terms[tables.index[node] as usize].split.is_some();
            assert_eq!(apart, all_in && !by_chips, "node {node}, {said}");
            *(if all_in { &mut all_ins } else { &mut others }) += 1;
        }
        assert!(all_ins > 0 && others > 0, "{said}");
        // nothing of it goes to a card where it is nothing
        let flat = tables.flat(&s).unwrap();
        let counted = if by_chips { 0 } else { all_ins };
        assert_eq!(flat.split_terms.len(), counted, "{said}");
        assert_eq!(flat.split.is_empty(), by_chips, "{said}");
    }
}

fn brute_icm(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    fn rec(
        st: &[f64],
        pay: &[f64],
        left: &mut Vec<usize>,
        prob: f64,
        place: usize,
        out: &mut [f64],
    ) {
        let rest: f64 = left.iter().map(|&i| st[i]).sum();
        for k in 0..left.len() {
            let i = left[k];
            let p = prob * st[i] / rest;
            out[i] += p * pay.get(place).copied().unwrap_or(0.0);
            left.remove(k);
            rec(st, pay, left, p, place + 1, out);
            left.insert(k, i);
        }
    }
    let mut out = vec![0.0; stacks.len()];
    let alive: Vec<usize> = (0..stacks.len()).filter(|&i| stacks[i] > 0.0).collect();
    let mut sub = vec![0.0; alive.len()];
    let st: Vec<f64> = alive.iter().map(|&i| stacks[i]).collect();
    rec(
        &st,
        payouts,
        &mut (0..alive.len()).collect(),
        1.0,
        0,
        &mut sub,
    );
    for (k, &i) in alive.iter().enumerate() {
        out[i] = sub[k];
    }
    // One bust per hand in this game: it takes the next place down.
    for i in 0..stacks.len() {
        if stacks[i] <= 0.0 {
            out[i] = payouts.get(alive.len()).copied().unwrap_or(0.0);
        }
    }
    out
}

/// Heads-up jam/fold at 10bb with a 20bb player at another table and
/// 50/30/20 payouts: CFR must match an independent fictitious-play oracle
/// on the same equity table and ICM prizes, split pots counted apart, and
/// call tighter than chip EV.
#[test]
fn icm_push_fold_matches_oracle() {
    let eq = table();
    let payouts = [50.0, 30.0, 20.0];
    let base = cfg(serde_json::json!({
        "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 10.0,
        "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
        "allin_threshold": 0.85, "realization": "raw"
    }));
    let mut s = PreflopSolver::new(with_icm(base.clone(), &payouts, &[20.0]), eq.clone()).unwrap();
    let mut chip = PreflopSolver::new(base, eq.clone()).unwrap();
    for _ in 0..3000 {
        s.iterate();
        chip.iterate();
    }

    let scale = 40.0 / 100.0;
    let start = brute_icm(&[10.0, 10.0, 20.0], &payouts);
    let u = |st: [f64; 3]| -> [f64; 2] {
        let v = brute_icm(&st, &payouts);
        [(v[0] - start[0]) * scale, (v[1] - start[1]) * scale]
    };
    let sb_fold = u([9.5, 10.5, 20.0]);
    let bb_fold = u([11.0, 9.0, 20.0]);
    let sb_wins = u([20.0, 0.0, 20.0]);
    let bb_wins = u([0.0, 20.0, 20.0]);
    // (a split leaves both with their 10 bb: nothing)
    let ties = &equity::TieTable::standard().t;
    let win_tie_lose = |h: usize, dist: &[f32]| -> (f64, f64, f64) {
        let e = eq.eq_vs_dist(h, dist) as f64;
        let row = &ties[h * NUM_CLASSES..(h + 1) * NUM_CLASSES];
        let tied: f64 = row.iter().zip(dist).map(|(t, d)| (t * d) as f64).sum();
        (e - tied / 2.0, tied, 1.0 - e - tied / 2.0)
    };

    let prob: Vec<f64> = (0..NUM_CLASSES).map(|h| class_prob(h) as f64).collect();
    let total: f64 = prob.iter().sum();
    let mut jam_mix = vec![1f64; NUM_CLASSES];
    let mut call_mix = vec![0f64; NUM_CLASSES];
    let (mut jam_margin, mut call_margin) = (vec![0f64; NUM_CLASSES], vec![0f64; NUM_CLASSES]);
    let normalized = |mix: &[f64]| -> Vec<f32> {
        let mut d: Vec<f32> = (0..NUM_CLASSES)
            .map(|j| (prob[j] * mix[j]) as f32)
            .collect();
        let t: f32 = d.iter().sum();
        if t > 0.0 {
            d.iter_mut().for_each(|x| *x /= t);
        }
        d
    };
    for t in 1..=4000u32 {
        let dist = normalized(&jam_mix);
        let mut call_br = vec![0f64; NUM_CLASSES];
        for h in 0..NUM_CLASSES {
            let (win, _, lose) = win_tie_lose(h, &dist);
            call_margin[h] = win * bb_wins[1] + lose * sb_wins[1] - bb_fold[1];
            call_br[h] = f64::from(call_margin[h] > 0.0);
        }
        let p_call = (0..NUM_CLASSES).map(|j| prob[j] * call_mix[j]).sum::<f64>() / total;
        let cdist = normalized(&call_mix);
        let mut jam_br = vec![0f64; NUM_CLASSES];
        for h in 0..NUM_CLASSES {
            let (win, _, lose) = win_tie_lose(h, &cdist);
            let ev = (1.0 - p_call) * bb_fold[0] + p_call * (win * sb_wins[0] + lose * bb_wins[0]);
            jam_margin[h] = ev - sb_fold[0];
            jam_br[h] = f64::from(jam_margin[h] > 0.0);
        }
        let w = 1.0 / t as f64;
        for h in 0..NUM_CLASSES {
            call_mix[h] += w * (call_br[h] - call_mix[h]);
            jam_mix[h] += w * (jam_br[h] - jam_mix[h]);
        }
    }

    let jam_a = s.nodes[0]
        .actions
        .iter()
        .position(|a| a.kind == "jam")
        .unwrap();
    let bb = s.child(0, jam_a);
    let call_a = s.nodes[bb]
        .actions
        .iter()
        .position(|a| a.kind == "call")
        .unwrap();
    let (sb_avg, bb_avg) = (s.average_strategy(0), s.average_strategy(bb));
    let mut checked = 0;
    for h in 0..NUM_CLASSES {
        if jam_margin[h].abs() > 0.10 {
            let f = sb_avg[jam_a * NUM_CLASSES + h];
            let want = jam_mix[h] > 0.5;
            assert!(
                if want { f > 0.85 } else { f < 0.15 },
                "SB {}: oracle jam={want} margin={:.3}, CFR {f:.3}",
                equity::class_label(h),
                jam_margin[h]
            );
            checked += 1;
        }
        if call_margin[h].abs() > 0.10 {
            let f = bb_avg[call_a * NUM_CLASSES + h];
            let want = call_mix[h] > 0.5;
            assert!(
                if want { f > 0.85 } else { f < 0.15 },
                "BB {}: oracle call={want} margin={:.3}, CFR {f:.3}",
                equity::class_label(h),
                call_margin[h]
            );
            checked += 1;
        }
    }
    assert!(checked > 200, "only {checked} clear decisions");

    let combos = |s: &PreflopSolver, node: usize, a: usize| -> f64 {
        let avg = s.average_strategy(node);
        (0..NUM_CLASSES)
            .map(|h| avg[a * NUM_CLASSES + h] as f64 * prob[h])
            .sum::<f64>()
            / total
    };
    let chip_bb = chip.child(0, jam_a);
    let (icm_call, chip_call) = (combos(&s, bb, call_a), combos(&chip, chip_bb, call_a));
    assert!(
        icm_call < chip_call - 0.05,
        "ICM calls {icm_call:.3} vs chip EV {chip_call:.3}"
    );
}

#[test]
fn final_table_game_solves() {
    let mut c = with_icm(
        cfg(serde_json::json!({
            "positions": ["HJ", "CO", "BTN", "SB", "BB"], "posts": [0, 0, 0, 0.5, 1],
            "stack": 25.0, "stacks": [25.0, 12.0, 40.0, 8.0, 18.0], "ante": 0.125,
            "open_raises": [2.0], "raise_mults": [2.5], "max_raises": 2, "add_allin": true,
            "realization": "balanced"
        })),
        &[40.0, 25.0, 16.0, 11.0, 8.0],
        &[],
    );
    for blockers in [false, true] {
        (c.card_removal, c.folded_cards) = (blockers, blockers);
        let mut s = PreflopSolver::new(c.clone(), table()).unwrap();
        let mut first = None;
        for i in 0..60 {
            s.iterate();
            if i == 5 {
                first = Some(s.br_gaps().iter().sum::<f64>());
            }
        }
        let gaps = s.br_gaps();
        assert!(
            gaps.iter().all(|g| g.is_finite() && *g >= -1e-6),
            "{gaps:?}"
        );
        assert!(
            gaps.iter().sum::<f64>() < first.unwrap(),
            "{gaps:?} vs {first:?}"
        );
        assert!(s.evs().iter().all(|v| v.is_finite()));
    }
}

#[test]
fn icm_saves_use_v6_and_round_trip() {
    let c = with_icm(
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 15.0,
            "open_raises": [2.0], "raise_mults": [], "max_raises": 2, "add_allin": true,
            "realization": "raw", "card_removal": true
        })),
        &[50.0, 30.0, 20.0],
        &[12.0],
    );
    let mut s = PreflopSolver::new(c.clone(), table()).unwrap();
    for _ in 0..3 {
        s.iterate();
    }
    let path = std::env::temp_dir().join(format!("gtopen-icm-save-{}.gtop", std::process::id()));
    let path = path.to_str().unwrap();
    s.save_game(path).unwrap();
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..12], super::super::save::MAGIC_ICM);
    let loaded = PreflopSolver::load_game(path, table()).unwrap();
    assert_eq!(loaded.cfg.icm, c.icm);
    assert!(loaded.icm.is_some());
    assert_eq!(loaded.arena_snapshot(), s.arena_snapshot());
    // A v6 file whose header lost its payouts must not load as chip EV.
    let end = 12 + bytes[12..].iter().position(|&b| b == b'\n').unwrap();
    let mut header: serde_json::Value = serde_json::from_slice(&bytes[12..end]).unwrap();
    header["config"].as_object_mut().unwrap().remove("icm");
    let mut out = bytes[..12].to_vec();
    out.extend(serde_json::to_vec(&header).unwrap());
    out.extend_from_slice(&bytes[end..]);
    std::fs::write(path, out).unwrap();
    assert!(PreflopSolver::load_game(path, table())
        .err()
        .unwrap()
        .contains("v6"));
    std::fs::remove_file(path).unwrap();
}

/// Three players, two of them with chips left behind the all-in of the first, and
/// a rate of its own for flops three players see.
fn short_all_in() -> PreflopConfig {
    let mut c = with_icm(
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 20.0,
            "stacks": [8.0, 20.0, 20.0], "open_raises": [2.0], "raise_mults": [], "max_raises": 1,
            "limp": false, "add_allin": true, "realization": "raw"
        })),
        &[50.0, 30.0, 20.0],
        &[],
    );
    let icm = c.icm.as_mut().unwrap();
    (icm.stack_off, icm.stack_off_3p) = (0.4, Some(0.1));
    c
}

/// Without bounties split pots of all-ins have not always counted apart, and
/// where a short stack is all in the two others played on at the rate of three.
/// A game saved before that opens with all it held, but how accurate it was then
/// says nothing about the prices of today. Where they are the same it still does.
#[test]
fn a_save_from_before_the_prices_changed_keeps_no_accuracy() {
    let base = cfg(serde_json::json!({
        "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 10.0,
        "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
        "realization": "raw"
    }));
    let bubble = with_icm(base.clone(), &[50.0, 50.0], &[]);
    let path = std::env::temp_dir().join(format!("gtopen-split-save-{}.gtop", std::process::id()));
    let path = path.to_str().unwrap();
    let splits = &br#","split_pots":true"#[..];
    let short = &br#","short_all_ins":true"#[..];
    let bounties = with_bounties(bubble.clone(), &[5.0; 3], 0.0, 0.5);
    let rates = |two: f64, three: Option<f64>| {
        let mut c = short_all_in();
        let icm = c.icm.as_mut().unwrap();
        (icm.stack_off, icm.stack_off_3p) = (two, three);
        c
    };
    let equal = PreflopConfig {
        stacks: None,
        ..short_all_in()
    };
    for (c, mark, marked, old_counts) in [
        (bubble, splits, true, false),
        // (bounties always counted them)
        (bounties, splits, true, true),
        (with_icm(base.clone(), &[100.0], &[]), splits, false, true),
        (base, splits, false, true),
        (rates(0.4, Some(0.1)), short, true, false),
        (rates(0.4, None), short, false, true),
        (rates(0.1, Some(0.1)), short, false, true),
        (equal, short, false, true),
    ] {
        let mut s = PreflopSolver::new(c, table()).unwrap();
        (0..5).for_each(|_| s.iterate());
        let found = super::super::save::Measured {
            iteration: 5,
            gaps: vec![0.25, 0.1, 0.05],
            gap_total: 0.4,
            evs: vec![-0.1, 0.0, 0.1],
            target_gap: None,
            stop_reason: "stopped".into(),
            trust: None,
        };
        s.save_measured(path, Some(found.clone())).unwrap();
        let (_, kept) = PreflopSolver::load_measured(path, table()).unwrap();
        assert_eq!(kept.as_ref(), Some(&found));
        let mut bytes = std::fs::read(path).unwrap();
        let at = bytes.windows(mark.len()).position(|w| w == mark);
        assert_eq!(at.is_some(), marked);
        if let Some(at) = at {
            bytes.drain(at..at + mark.len());
            std::fs::write(path, bytes).unwrap();
        }
        let (old, kept) = PreflopSolver::load_measured(path, table()).unwrap();
        assert_eq!(kept, old_counts.then_some(found));
        assert_eq!(old.arena_snapshot(), s.arena_snapshot());
        assert_eq!((old.iteration, &old.cfg.icm), (5, &s.cfg.icm));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn icm_config_is_validated() {
    let base = cfg(serde_json::json!({
        "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 10.0,
        "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true
    }));
    let err = |c: PreflopConfig| PreflopSolver::new(c, table()).err().unwrap();
    let mut raked = with_icm(base.clone(), &[1.0], &[]);
    raked.rake_pct = 5.0;
    assert!(err(raked).contains("rake"));
    assert!(err(with_icm(base.clone(), &[], &[])).contains("payout"));
    let distinct: Vec<f64> = (1..=60_000).map(|k| k as f64).collect();
    assert!(err(with_icm(base.clone(), &[1.0; 9_000], &distinct)).contains("too large"));
    assert!(err(with_icm(base.clone(), &[1.0], &[0.0])).contains("field"));
    assert!(err(with_icm(base.clone(), &[-1.0], &[])).contains("negative"));
    let mut huge_count = with_icm(base.clone(), &[50.0, 30.0], &[]);
    huge_count.icm.as_mut().unwrap().field_groups = vec![FieldGroup {
        stack: 10.0,
        count: usize::MAX,
    }];
    assert!(err(huge_count).contains("too many"));
    assert!(err(with_icm(base.clone(), &[1e308, 1e308], &[])).contains("finite"));
    assert!(err(with_icm(base.clone(), &[1.0], &[1e308, 1e308])).contains("finite"));
    let huge_total = with_bounties(with_icm(base, &[1e308], &[]), &[1e308, 0.0], 0.0, 0.5);
    assert!(err(huge_total).contains("finite"));
    let bad: Result<PreflopConfig, _> = serde_json::from_value(serde_json::json!({
        "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 10.0,
        "open_raises": [], "raise_mults": [], "icm": {"payouts": [1.0], "feild": [3.0]}
    }));
    assert!(bad.is_err());
}

/// `c` with a bounty on every seat, `elsewhere` on the other tables' players.
fn with_bounties(mut c: PreflopConfig, seats: &[f64], elsewhere: f64, paid: f64) -> PreflopConfig {
    c.icm.as_mut().unwrap().bounties = Some(Bounties {
        start: 0.0,
        seats: seats.to_vec(),
        elsewhere,
        paid,
    });
    c
}

/// The exact two-player table, which the shipped split-pot table belongs to.
fn exact_table() -> Arc<EquityTable> {
    static T: std::sync::OnceLock<Arc<EquityTable>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
        let path = format!("{root}{}", equity::EXACT_PATH);
        Arc::new(EquityTable::load_or_build_exact(&path))
    })
    .clone()
}

/// Heads-up all-ins with bounties, against prizes worked out by hand: a win
/// pays the other player's bounty (half of it now, half on the winner's own
/// head), a loss leaves nothing, and a split pot pays nobody. With and
/// without blockers.
#[test]
fn a_bounty_is_won_with_the_pot_and_never_in_a_split() {
    let (payouts, bounties, field) = ([50.0, 30.0, 20.0], [12.0, 7.0], 20.0);
    let (stack, elsewhere) = (10.0, 9.0);
    for blockers in [false, true] {
        let mut c = with_bounties(
            with_icm(
                cfg(serde_json::json!({
                    "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": stack,
                    "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
                    "realization": "raw"
                })),
                &payouts,
                &[field],
            ),
            &bounties,
            elsewhere,
            0.5,
        );
        c.card_removal = blockers;
        let s = PreflopSolver::new(c, exact_table()).unwrap();
        // bb per unit of money: 40 bb of chips, 100 of prizes and 28 of bounties
        let (chips, pool) = (2.0 * stack + field, 28.0);
        let scale = chips / (100.0 + pool);
        assert!((s.icm_summary().unwrap().bb_per_prize - scale).abs() < 1e-12);
        let start = brute_icm(&[stack, stack, field], &payouts);
        let worth = |stacks: [f64; 2], left: f64, cash: [f64; 2], p: usize| -> f64 {
            let prize = brute_icm(&[stacks[0], stacks[1], field], &payouts)[p] - start[p];
            (prize + cash[p] + left * stacks[p] / chips - pool * stack / chips) * scale
        };
        let jam = s.nodes[0]
            .actions
            .iter()
            .position(|a| a.kind == "jam")
            .unwrap();
        let bb = s.child(0, jam);
        let call = s.nodes[bb]
            .actions
            .iter()
            .position(|a| a.kind == "call")
            .unwrap();
        let t = s.child(bb, call);
        let w = weights(2);
        let ties = &equity::TieTable::standard().t;
        let deal = super::super::removal::weights();
        let mut out = [0f32; NUM_CLASSES];
        for p in 0..2 {
            let q = 1 - p;
            let mut won = [0.0; 2];
            won[p] = 2.0 * stack;
            let mut lost = [0.0; 2];
            lost[q] = 2.0 * stack;
            let (mut cash, mut paid) = ([0.0; 2], [0.0; 2]);
            cash[p] = bounties[q] / 2.0;
            paid[q] = bounties[p] / 2.0;
            let win = worth(won, pool - bounties[q] / 2.0, cash, p);
            let lose = worth(lost, pool - bounties[p] / 2.0, paid, p);
            let split = worth([stack, stack], pool, [0.0; 2], p);
            assert!(split.abs() < 1e-9 && win > 0.0 && lose < 0.0);
            s.terminal_value(t, p, &w, &mut out);
            for (h, &got) in out.iter().enumerate() {
                let mut want = 0f64;
                for (j, &reach) in w[q].iter().enumerate() {
                    let k = h * NUM_CLASSES + j;
                    let tied = ties[k] as f64;
                    let wins = s.eq.eq(h, j) as f64 - tied / 2.0;
                    let value = wins * win + tied * split + (1.0 - wins - tied) * lose;
                    let deals = if blockers { deal[k] as f64 } else { 1.0 };
                    want += reach as f64 * deals * value;
                }
                assert!(
                    (got as f64 - want).abs() < 2e-5 * want.abs().max(1.0),
                    "blockers {blockers} seat {p} {}: {got} vs {want}",
                    equity::class_label(h)
                );
            }
        }
    }
}

/// Three all-in for different amounts: the short stack's bounty goes with the
/// main pot and the middle one's with the side pot, whoever wins them, and
/// at a final table no money appears or disappears in any hand.
#[test]
fn bounties_follow_the_pot_with_the_last_chips() {
    let bounties = [40.0, 20.0, 8.0, 4.0];
    let stacks = [30.0, 12.0, 6.0, 20.0];
    let payouts = [40.0, 25.0, 15.0, 10.0];
    let c = with_bounties(
        with_icm(
            cfg(serde_json::json!({
                "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0],
                "stack": 30.0, "stacks": stacks, "open_raises": [], "raise_mults": [],
                "max_raises": 1, "add_allin": true, "realization": "raw"
            })),
            &payouts,
            &[],
        ),
        &bounties,
        0.0,
        0.5,
    );
    let s = PreflopSolver::new(c, exact_table()).unwrap();
    let tables = s.icm.as_ref().unwrap();
    let (chips, pool) = (68.0, 72.0);
    let start_prize = malmuth_harville_groups(&stacks, &[], &payouts).0;
    let (mut three_way, mut splits) = (0, 0);
    let w = weights(4);
    let mut out = [0f32; NUM_CLASSES];
    for (node, nd) in s.nodes.iter().enumerate() {
        if nd.kind == KIND_ACTION {
            continue;
        }
        let term = &tables.terms[tables.index[node] as usize];
        // CO, BTN and SB all in, BB folded
        if nd.live == 0b0111 {
            three_way += 1;
            assert_eq!(term.pots.len(), 2);
            for (won, value) in &term.outcomes {
                let (main, side) = (won[0] as usize, won[1] as usize);
                let mut fin: Vec<f64> = (0..4).map(|i| stacks[i] - nd.invested[i]).collect();
                fin[main] += term.pots[0].0;
                fin[side] += term.pots[1].0;
                let mut cash = [0.0; 4];
                let mut left = pool;
                if main != 2 {
                    cash[main] += bounties[2] / 2.0;
                    left -= bounties[2] / 2.0;
                }
                if main != 1 && side != 1 {
                    cash[side] += bounties[1] / 2.0;
                    left -= bounties[1] / 2.0;
                }
                let prize = icm_after_hand(&stacks, &fin, &[], &payouts).0;
                for i in 0..4 {
                    let money = prize[i] - start_prize[i] + cash[i] + left * fin[i] / chips
                        - pool * stacks[i] / chips;
                    let want = money * chips / (90.0 + pool);
                    assert!((value[i] as f64 - want).abs() < 1e-5, "{won:?} seat {i}");
                }
            }
        }
        for (won, value) in &term.outcomes {
            let sum: f32 = value.iter().sum();
            assert!(sum.abs() < 1e-4, "{won:?}: {sum}");
        }
        // range against range: what every seat gets adds up to nothing
        if nd.live.count_ones() <= 2 {
            splits += usize::from(term.split.is_some());
            let mut sum = 0f64;
            for p in 0..4 {
                s.terminal_value(node, p, &w, &mut out);
                sum += (0..NUM_CLASSES)
                    .map(|h| (w[p][h] * out[h]) as f64)
                    .sum::<f64>();
            }
            assert!(sum.abs() < 1e-4, "node {node}: {sum}");
        }
    }
    assert!(three_way > 0 && splits >= 6, "{three_way} {splits}");
}

/// What a bounty does to the price of a call: a player who covers the all-in
/// needs clearly less equity, because a win busts the other one. One who is
/// covered wins no bounty and only gains what chips are worth in the others'
/// bounties. Both games still solve.
#[test]
fn a_bounty_lowers_the_price_of_a_call_that_can_win_it() {
    let price = |stacks: [f64; 2], bounty: f64| {
        let c = with_bounties(
            with_icm(
                cfg(serde_json::json!({
                    "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 20.0, "stacks": stacks,
                    "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
                    "realization": "raw", "card_removal": true
                })),
                &[50.0, 30.0, 20.0],
                &[20.0],
            ),
            &[bounty; 2],
            bounty,
            0.5,
        );
        let mut s = PreflopSolver::new(c, exact_table()).unwrap();
        let act = |s: &PreflopSolver, node: usize, kind: &str| {
            let a = s.nodes[node].actions.iter().position(|a| a.kind == kind);
            s.child(node, a.unwrap())
        };
        let jam = act(&s, 0, "jam");
        let (fold, call) = (act(&s, jam, "fold"), act(&s, jam, "call"));
        let tables = s.icm.as_ref().unwrap();
        let term = |node: usize| &tables.terms[tables.index[node] as usize];
        let end = |winner: usize| {
            let won = |o: &&(Vec<u8>, Vec<f32>)| o.0[0] as usize == winner;
            term(call).outcomes.iter().find(won).unwrap().1[1]
        };
        let (fold, win, lose) = (term(fold).outcomes[0].1[1], end(1), end(0));
        for _ in 0..400 {
            s.iterate();
        }
        let gaps = s.br_gaps();
        assert!(gaps.iter().sum::<f64>() < 0.05, "{gaps:?}");
        (fold - lose) / (win - lose)
    };
    let covering = [0.0, 30.0].map(|b| price([10.0, 20.0], b));
    let covered = [0.0, 30.0].map(|b| price([20.0, 10.0], b));
    eprintln!(
        "equity needed without and with bounties: covering {covering:.3?}, covered {covered:.3?}"
    );
    let (drop, less) = (covering[0] - covering[1], covered[0] - covered[1]);
    assert!(drop > 0.05 && less > 0.0 && less < drop - 0.02);
}

#[test]
fn bounty_settings_are_checked_and_saved() {
    let base = with_icm(
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 10.0,
            "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "realization": "raw"
        })),
        &[50.0, 30.0, 20.0],
        &[],
    );
    let err = |c: PreflopConfig| PreflopSolver::new(c, table()).err().unwrap();
    assert!(err(with_bounties(base.clone(), &[1.0; 2], 0.0, 0.5)).contains("3 players"));
    assert!(err(with_bounties(base.clone(), &[-1.0; 3], 0.0, 0.5)).contains("negative"));
    assert!(err(with_bounties(base.clone(), &[1.0; 3], 0.0, 1.5)).contains("between 0 and 1"));
    let c = with_bounties(base, &[10.0, 5.0, 5.0], 0.0, 1.0);
    let mut s = PreflopSolver::new(c.clone(), table()).unwrap();
    s.iterate();
    // 30 bb of chips over 120 of prizes and bounties
    assert_eq!(s.icm_summary().unwrap().knockout_bb, vec![2.5, 1.25, 1.25]);
    let path = std::env::temp_dir().join(format!("gtopen-bounty-save-{}.gtop", std::process::id()));
    let path = path.to_str().unwrap();
    s.save_game(path).unwrap();
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..12], super::super::save::MAGIC_BOUNTIES);
    let loaded = PreflopSolver::load_game(path, table()).unwrap();
    assert_eq!(loaded.cfg.icm, c.icm);
    assert_eq!(loaded.arena_snapshot(), s.arena_snapshot());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn icm_pair_odds_sparse_side_matches_direct() {
    let c = with_icm(
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 15.0,
            "open_raises": [2.0], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "realization": "raw"
        })),
        &[50.0, 30.0, 20.0],
        &[],
    );
    let s = PreflopSolver::new(c, table()).unwrap();
    let tables = s.icm.as_ref().unwrap();
    // Verify exact 0.5 diagonal and anti-symmetry on tables.bal.
    for h in 0..NUM_CLASSES {
        assert_eq!(tables.bal[h * NUM_CLASSES + h], 0.5);
        for j in 0..NUM_CLASSES {
            let sum = tables.bal[j * NUM_CLASSES + h] + tables.bal[h * NUM_CLASSES + j];
            assert!(
                (sum - 1.0).abs() <= 1e-6,
                "bal[{j},{h}] + bal[{h},{j}] = {sum}"
            );
        }
    }
    let direct = |a: &[f32], b: &[f32]| -> f64 {
        let mut total = 0f32;
        for (j, &db) in b.iter().enumerate() {
            if db == 0.0 {
                continue;
            }
            total += db * super::dot(&tables.bal[j * NUM_CLASSES..(j + 1) * NUM_CLASSES], a);
        }
        total as f64
    };
    let normalize = |mut v: Vec<f32>| -> Vec<f32> {
        let sum: f32 = v.iter().sum();
        if sum > 0.0 {
            for x in &mut v {
                *x /= sum;
            }
        }
        v
    };
    let dense_a = normalize(
        (0..NUM_CLASSES)
            .map(|h| ((h * 7 + 1) % 19 + 1) as f32)
            .collect(),
    );
    let dense_b = normalize(
        (0..NUM_CLASSES)
            .map(|h| ((h * 11 + 3) % 17 + 1) as f32)
            .collect(),
    );
    let sparse_a = normalize(
        (0..NUM_CLASSES)
            .map(|h| if h % 37 == 0 { (h + 1) as f32 } else { 0.0 })
            .collect(),
    );
    let sparse_b = normalize(
        (0..NUM_CLASSES)
            .map(|h| if h % 29 == 3 { (h + 2) as f32 } else { 0.0 })
            .collect(),
    );
    let single = |h: usize| {
        let mut v = vec![0f32; NUM_CLASSES];
        v[h] = 1.0;
        v
    };
    let s0 = single(0);
    let s168 = single(168);
    let zeros = vec![0f32; NUM_CLASSES];
    let cases = [
        (&sparse_a, &dense_b),
        (&dense_a, &sparse_b),
        (&sparse_a, &sparse_b),
        (&dense_a, &dense_b),
        (&s0, &s0),
        (&s0, &s168),
        (&s168, &dense_b),
        (&zeros, &dense_b),
        (&dense_a, &zeros),
    ];
    for (i, (a, b)) in cases.iter().enumerate() {
        let got = PreflopSolver::icm_pair_odds(tables, a, b);
        let want = direct(a, b);
        assert!(
            (got - want).abs() <= 2e-6,
            "case {i}: got {got} vs direct {want}"
        );
    }
}

#[test]
fn needs_odds_bitmask_matches_full_evaluation() {
    let equal = with_icm(
        cfg(serde_json::json!({
            "positions": ["HJ", "CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.0, 0.5, 1.0],
            "stack": 20.0, "ante": 0.125, "open_raises": [2.0], "raise_mults": [2.5],
            "max_raises": 2, "add_allin": true, "limp": true, "realization": "balanced"
        })),
        &[40.0, 25.0, 15.0, 10.0, 10.0],
        &[],
    );
    let equal_bounty = with_bounties(equal.clone(), &[10.0; 5], 0.0, 0.5);
    let unequal = with_bounties(
        with_icm(
            cfg(serde_json::json!({
                "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0],
                "stack": 25.0, "stacks": [25.0, 8.0, 14.0, 20.0], "ante": 0.125,
                "open_raises": [2.5], "raise_mults": [3.0], "max_raises": 2,
                "add_allin": true, "limp": true, "realization": "raw"
            })),
            &[40.0, 25.0, 15.0, 10.0, 10.0],
            &[12.0],
        ),
        &[15.0, 5.0, 8.0, 12.0],
        10.0,
        0.5,
    );
    for (idx, c) in [equal, equal_bounty, unequal].into_iter().enumerate() {
        let n = c.positions.len();
        let mut s = PreflopSolver::new(c, table()).unwrap();
        let w = weights(n);
        let saved_masks: Vec<u16> = s
            .icm
            .as_ref()
            .unwrap()
            .terms
            .iter()
            .map(|t| t.needs_odds)
            .collect();
        let mut skipped_multi = 0usize;
        for (node, nd) in s.nodes.iter().enumerate() {
            if nd.kind != KIND_POT_SHARE {
                continue;
            }
            let ti = s.icm.as_ref().unwrap().index[node] as usize;
            let mask = saved_masks[ti];
            for p in 0..n {
                let others = nd.live & !(1 << p);
                if others.count_ones() >= 2 && (mask & (1u16 << p)) == 0 {
                    skipped_multi += 1;
                }
            }
        }
        if idx < 2 {
            assert!(
                skipped_multi > 0,
                "case {idx}: expected invariant multi-opponent seats with needs_odds == 0"
            );
        }
        let mut fast = vec![[0f32; NUM_CLASSES]; s.nodes.len() * n];
        for (node, nd) in s.nodes.iter().enumerate() {
            if nd.kind == KIND_ACTION {
                continue;
            }
            for p in 0..n {
                s.terminal_value(node, p, &w, &mut fast[node * n + p]);
            }
        }
        for t in &mut std::sync::Arc::get_mut(s.icm.as_mut().unwrap())
            .unwrap()
            .terms
        {
            t.needs_odds = u16::MAX;
        }
        let mut full = [0f32; NUM_CLASSES];
        for (node, nd) in s.nodes.iter().enumerate() {
            if nd.kind == KIND_ACTION {
                continue;
            }
            for p in 0..n {
                s.terminal_value(node, p, &w, &mut full);
                let got = &fast[node * n + p];
                for h in 0..NUM_CLASSES {
                    assert!(
                        (got[h] - full[h]).abs() <= 1e-5 * (1.0 + full[h].abs()),
                        "case {idx} node {node} seat {p} class {h}: fast {} vs full {}",
                        got[h],
                        full[h]
                    );
                }
            }
        }
    }
}

/// Non-linear ICM without bounties must price two-player all-in split pots
/// identically to an attached all-zero `Bounties` struct, match exact
/// concavity values on a satellite bubble (including folded seats), and skip
/// split tables when payouts are winner-take-all.
#[test]
fn freezeout_icm_split_correction_and_zero_bounty_equivalence() {
    let bubble_base = with_icm(
        cfg(serde_json::json!({
            "positions": ["BTN", "SB", "BB"], "posts": [0.0, 0.5, 1.0], "stack": 10.0,
            "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "realization": "raw"
        })),
        &[50.0, 50.0],
        &[],
    );
    let side_pot_base = with_icm(
        cfg(serde_json::json!({
            "positions": ["CO", "BTN", "SB", "BB"], "posts": [0.0, 0.0, 0.5, 1.0],
            "stack": 30.0, "stacks": [30.0, 12.0, 6.0, 20.0],
            "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "realization": "raw"
        })),
        &[40.0, 25.0, 15.0, 10.0],
        &[],
    );

    // 1. Zero-bounty equivalence across freezeout ICM games, with and without blockers.
    for base in [&bubble_base, &side_pot_base] {
        let n = base.positions.len();
        let w = weights(n);
        for blockers in [false, true] {
            let mut none_cfg = base.clone();
            none_cfg.card_removal = blockers;
            let zero_cfg = with_bounties(none_cfg.clone(), &vec![0.0; n], 0.0, 0.0);

            let mut s_none = PreflopSolver::new(none_cfg, exact_table()).unwrap();
            let mut s_zero = PreflopSolver::new(zero_cfg, exact_table()).unwrap();
            let t_none = s_none.icm.as_ref().unwrap();
            let t_zero = s_zero.icm.as_ref().unwrap();
            assert!(
                t_none.has_splits(),
                "freezeout ICM must enable split corrections"
            );
            assert!(t_zero.has_splits());
            assert_eq!(t_none.terms.len(), t_zero.terms.len());
            for (a, b) in t_none.terms.iter().zip(&t_zero.terms) {
                assert_eq!(a.split, b.split);
            }

            let (mut out_none, mut out_zero) = ([0f32; NUM_CLASSES], [0f32; NUM_CLASSES]);
            for node in (0..s_none.nodes.len()).filter(|&i| s_none.nodes[i].kind != KIND_ACTION) {
                for p in 0..n {
                    s_none.terminal_value(node, p, &w, &mut out_none);
                    s_zero.terminal_value(node, p, &w, &mut out_zero);
                    assert_eq!(
                        out_none, out_zero,
                        "blockers {blockers} node {node} seat {p}"
                    );
                }
            }
            for _ in 0..30 {
                s_none.iterate();
                s_zero.iterate();
            }
            assert_eq!(s_none.arena_snapshot(), s_zero.arena_snapshot());
        }
    }

    // 2. Exact satellite bubble check for AA vs AA (BTN folds, SB jams, BB calls).
    // Stacks [10, 10, 10], payouts [50, 50]: start equity = 100/3, scale = 0.3 bb/prize.
    // Win = +5 bb, Lose = -10 bb, Split = 0 bb, Folded BTN = +5 bb on bust / 0 bb on split.
    let s = PreflopSolver::new(bubble_base.clone(), exact_table()).unwrap();
    let pick = |node: usize, kind: &str| {
        let a = s.nodes[node]
            .actions
            .iter()
            .position(|a| a.kind == kind)
            .unwrap();
        s.child(node, a)
    };
    let allin_node = pick(pick(pick(0, "fold"), "jam"), "call");
    let aa = equity::class_index(12, 12, false);
    let mut pure_aa = vec![vec![0f32; NUM_CLASSES]; 3];
    for r in &mut pure_aa {
        r[aa] = 1.0;
    }
    let p_tie = equity::TieTable::standard().t[aa * NUM_CLASSES + aa] as f64;
    let mut out = [0f32; NUM_CLASSES];
    let mut seat_vals = [0f64; 3];
    for (p, slot) in seat_vals.iter_mut().enumerate() {
        s.terminal_value(allin_node, p, &pure_aa, &mut out);
        *slot = out[aa] as f64;
    }
    let want_live = -2.5 * (1.0 - p_tie);
    let want_btn = 5.0 * (1.0 - p_tie);
    assert!(
        (seat_vals[0] - want_btn).abs() < 1e-4,
        "BTN folded EV {} vs {want_btn}",
        seat_vals[0]
    );
    assert!(
        (seat_vals[1] - want_live).abs() < 1e-4 && (seat_vals[2] - want_live).abs() < 1e-4,
        "SB/BB AA vs AA EV {:?} vs {want_live}",
        &seat_vals[1..]
    );
    assert!(
        seat_vals.iter().sum::<f64>().abs() < 1e-4,
        "table EV sum must be zero: {seat_vals:?}"
    );

    // 3. Affine payouts without bounties (winner-take-all, ITM floor + 1st bonus,
    //    and 2-player payouts) are linear in chips: split tables stay off and still
    //    match an attached all-zero Bounties struct.
    for payouts in [vec![100.0], vec![70.0, 30.0, 30.0], vec![50.0, 50.0, 50.0]] {
        let mut affine_cfg = bubble_base.clone();
        affine_cfg.icm.as_mut().unwrap().payouts = payouts;
        let zero_cfg = with_bounties(affine_cfg.clone(), &[0.0; 3], 0.0, 0.0);
        let s_aff = PreflopSolver::new(affine_cfg, exact_table()).unwrap();
        let s_zero = PreflopSolver::new(zero_cfg, exact_table()).unwrap();
        assert!(!s_aff.icm.as_ref().unwrap().has_splits());
        assert!(!s_zero.icm.as_ref().unwrap().has_splits());
    }
    let hu_cfg = with_icm(
        cfg(serde_json::json!({
            "positions": ["SB", "BB"], "posts": [0.5, 1.0], "stack": 10.0,
            "open_raises": [], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "realization": "raw"
        })),
        &[65.0, 35.0],
        &[],
    );
    let s_hu = PreflopSolver::new(hu_cfg, exact_table()).unwrap();
    assert!(!s_hu.icm.as_ref().unwrap().has_splits());
}
