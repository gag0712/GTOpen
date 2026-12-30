use std::{io::Cursor, sync::Arc};

use super::{
    eval::{compatible_mass, terminal_cfv, terminal_cfv_brute},
    game::{MwSize, MwSpot, MwSpotConfig},
    query,
    solver::{Dealt, MwSolver},
    tree::*,
};
use crate::{
    cfr::Algorithm,
    store::Storage,
    tree::{parse_sizes, Action},
};

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn cfg(
    board: &str,
    ranges: [&str; 3],
    pot: f64,
    stacks: [f64; 3],
    bets: &str,
    raises: &str,
) -> MwSpotConfig {
    let mut t = MwTreeConfig::uniform(
        pot,
        stacks[0],
        &parse_sizes(bets).unwrap(),
        &parse_sizes(raises).unwrap(),
    );
    t.stacks = stacks;
    MwSpotConfig {
        board: board.into(),
        ranges: ranges.map(String::from),
        tree: t,
        seats: None,
    }
}

const R0: &str = "AA,KK,QQ,JJ,TT,99,AK,AQ,KQ,QJ,JT,T9s,98s,87s,A5s";
const R1: &str = "QQ-77,AQ,AJ,KQ,KJs,QJs,JTs,T9s,98s,A4s,A3s";
const R2: &str = "AA-88,AK,AQ,AJs,KQs,KJs,QJs,JTs,65s,54s";

/// Walks the tree collecting (terminal node, dealt cards) pairs, sampling a
/// few cards per chance node.
fn collect_terminals(
    spot: &MwSpot,
    idx: u32,
    dealt: Dealt,
    out: &mut Vec<(u32, Dealt)>,
    budget: &mut usize,
) {
    let n = &spot.tree.nodes[idx as usize];
    match n.kind {
        KIND_ACTION => {
            for a in 0..n.num_children as usize {
                collect_terminals(spot, spot.tree.child(n, a), dealt, out, budget);
            }
        }
        KIND_CHANCE => {
            let mut taken = 0;
            for c in 0..52u8 {
                let ch = spot.tree.children[n.children_start as usize + c as usize];
                if ch == crate::tree::SENTINEL || dealt.contains(c) {
                    continue;
                }
                if c % 7 == 3 && taken < 2 {
                    taken += 1;
                    collect_terminals(spot, ch, dealt.push(c), out, budget);
                }
            }
        }
        _ => {
            if *budget > 0 {
                *budget -= 1;
                out.push((idx, dealt));
            }
        }
    }
}

fn check_terminals(c: MwSpotConfig, seed: u64) {
    let spot = MwSpot::new(c).unwrap();
    let mut terms = Vec::new();
    let mut budget = 400;
    collect_terminals(&spot, 0, Dealt::default(), &mut terms, &mut budget);
    assert!(terms.len() > 10);
    let mut rng = Rng(seed);
    let mut kinds = [0usize; 2];
    for (idx, dealt) in terms {
        let node = &spot.tree.nodes[idx as usize];
        kinds[(node.kind == KIND_TERM_SHOWDOWN) as usize] += 1;
        let mut dm = 0u64;
        for &c in dealt.as_slice() {
            dm |= 1u64 << c;
        }
        let reach: [Vec<f32>; 3] = std::array::from_fn(|o| {
            spot.hands[o]
                .iter()
                .map(|h| if h.mask & dm != 0 { 0.0 } else { rng.f() })
                .collect()
        });
        let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
        for p in 0..3 {
            let mut out = vec![0f32; spot.hands[p].len()];
            terminal_cfv::<f32>(&spot, node, dealt.as_slice(), p, rr, &mut out, None);
            let want = terminal_cfv_brute(&spot, node, dealt.as_slice(), p, rr);
            for (i, h) in spot.hands[p].iter().enumerate() {
                if h.mask & dm != 0 {
                    continue;
                }
                let tol = 1e-3 * (1.0 + want[i].abs());
                assert!(
                    (out[i] as f64 - want[i]).abs() < tol,
                    "node {idx} kind {} live {:b} p {p} hand {i}: got {} want {}",
                    node.kind,
                    node.live,
                    out[i],
                    want[i]
                );
            }
        }
    }
    assert!(
        kinds[0] > 0 && kinds[1] > 0,
        "need fold and showdown terminals: {kinds:?}"
    );
}

/// Hands that turn into one another when suits swap play the same, to the last
/// bit, also below a card that leaves some of the suits alike.
#[test]
fn mirrored_hands_play_the_same() {
    let r = "AA,KK,QQ,JJ,AKs,AKo,KQs,QJs";
    for board in ["AhKhQh2h", "AhKhQh", "7c7dAh"] {
        for storage in [Storage::F32, Storage::Compressed] {
            let c = cfg(board, [r; 3], 20.0, [40.0; 3], "75", "a");
            let (mut s, _) = solve(c, 12, storage, true, Algorithm::Dcfr);
            s.ensure_symmetric();
            let spot = s.spot.clone();
            let mut seen = 0;
            // (every node of the first street, and one below each card)
            let mut at = vec![(0u32, vec![])];
            while let Some((idx, dealt)) = at.pop() {
                let n = &spot.tree.nodes[idx as usize];
                if n.kind == super::tree::KIND_CHANCE {
                    let child =
                        |c: u8| (spot.tree.child(n, c as usize), [&dealt[..], &[c]].concat());
                    let cards = (0..52).map(child).filter(|c| c.0 != crate::tree::SENTINEL);
                    at.extend(cards.filter(|_| dealt.is_empty()));
                } else if n.kind == KIND_ACTION {
                    at.extend(
                        (0..n.num_children as usize)
                            .map(|a| (spot.tree.child(n, a), dealt.clone())),
                    );
                    let p = n.player as usize;
                    let Some(first) = spot.mirrors(p, &dealt) else {
                        continue;
                    };
                    let play = s.average_strategy(idx);
                    for row in play.chunks_exact(first.len()) {
                        for (h, &f) in first.iter().enumerate() {
                            seen += (f as usize != h) as u32;
                            assert_eq!(
                                row[h].to_bits(),
                                row[f as usize].to_bits(),
                                "{board} {dealt:?} {idx}"
                            );
                        }
                    }
                }
            }
            assert!(seen > 0);
        }
    }
    let one = MwSpot::new(cfg("Ks9d4c7h", [R0; 3], 20.0, [40.0; 3], "75", "a")).unwrap();
    assert!(one.mirrors(0, &[]).is_none(), "every suit is on the board");
}

/// The sums a solve uses (f32) against the ones behind the numbers shown
/// (f64): no hand is off by more than a rounding error of the whole pot.
#[test]
fn single_precision_is_a_rounding_error_of_the_pot() {
    // wide ranges, many ties, and a board that plays for nearly everybody
    let wide = "22+,A2s+,K2s+,Q5s+,J7s+,T7s+,96s+,85s+,75s+,64s+,A2o+,K8o+,Q9o+,J9o+,T8o+";
    let mut rng = Rng(29);
    let mut worst = 0f64;
    for (board, stacks) in [
        ("Ks9d4c7h2s", [100.0; 3]),
        ("9h9d8c8s2c", [20.0, 120.0, 60.0]),
        ("AsKdQcJhTs", [40.0; 3]),
    ] {
        let spot = MwSpot::new(cfg(board, [wide, R1, wide], 30.0, stacks, "50 a", "a")).unwrap();
        for node in spot.tree.nodes.iter().filter(|n| n.kind != KIND_ACTION) {
            // most hands take another way: a solve is full of zeros
            let reach: [Vec<f32>; 3] = std::array::from_fn(|o| {
                let mut one = || if rng.f() < 0.6 { 0.0 } else { rng.f().powi(3) };
                spot.hands[o].iter().map(|_| one()).collect()
            });
            let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
            let pot: f64 = node.put.iter().map(|&x| x as f64).sum();
            for p in 0..3 {
                let nh = spot.hands[p].len();
                let (q, r) = others(p);
                let whole = |o: usize| reach[o].iter().map(|&w| w as f64).sum::<f64>();
                let scale = pot * whole(q) * whole(r);
                let [mut a, mut b, mut m, mut n] = [0; 4].map(|_| vec![0f32; nh]);
                terminal_cfv::<f32>(&spot, node, &[], p, rr, &mut a, Some(&mut m));
                terminal_cfv::<f64>(&spot, node, &[], p, rr, &mut b, None);
                compatible_mass(&spot, p, rr, &mut n);
                for i in 0..nh {
                    let off = (a[i] as f64 - b[i] as f64).abs() / scale;
                    let mass = (m[i] as f64 - n[i] as f64).abs() * pot / scale;
                    worst = worst.max(off).max(mass);
                }
            }
        }
    }
    eprintln!("single precision: at most {worst:.1e} of the pot off");
    assert!(worst < 5e-7, "{worst:e}");
}

/// Tournament chips: with stacks of millions, rounding leaves a little of a
/// stack that is all in. Such a spot used to never end (the program ran out of
/// stack and closed); it is the same tree as in units of a million.
#[test]
fn a_spot_in_chips_is_the_same_tree() {
    for (pot, stacks) in [
        (9.5, [16.0, 23.0, 28.0]),
        (10.0, [14.7, 61.0, 35.3]),
        (0.7, [21.1, 17.3, 44.9]),
    ] {
        let shape = |unit: f64| {
            let mut c = cfg("Ks9d4c7h", [R0, R1, R2], pot, stacks, "33 66", "a");
            c.tree.starting_pot *= unit;
            c.tree.stacks = c.tree.stacks.map(|s| s * unit);
            let t = MwSpot::new_with_limit(c, Some(2_000_000)).unwrap().tree;
            let node = |n: &MwNode| (n.kind, n.player, n.street, n.live, n.num_children);
            t.nodes.iter().map(node).collect::<Vec<_>>()
        };
        let millions = shape(1.0);
        assert!(millions.len() > 100);
        for unit in [1e3, 1e6, 1e9] {
            assert!(shape(unit) == millions, "pot {pot} million, unit {unit}");
        }
    }
}

/// The money in is kept as f32, which is a little off for most amounts. An
/// all-in is called one all the same, in big blinds and in chips.
#[test]
fn an_all_in_has_its_name_at_any_amount() {
    for (pot, stack) in [
        (20.0, 97.5),
        (18.0, 96.0),
        (36.4, 44.6),
        (7_875_217.0, 5_867_037.0),
    ] {
        let c = cfg("Ks9d4c7h2s", [R0, R1, R2], pot, [stack; 3], "50 a", "a");
        let s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
        let labels = |n: u32| {
            let views = super::query::action_views(&s, n).into_iter();
            views.map(|a| a.label).collect::<Vec<_>>()
        };
        let first = labels(0);
        assert!(!first[1].starts_with("All-in"), "{first:?}");
        assert!(first[2].starts_with("All-in"), "{first:?}");
        let answer = labels(s.spot.tree.child(&s.spot.tree.nodes[0], 1));
        assert!(answer[2].starts_with("All-in"), "{answer:?}");
    }
}

#[test]
fn river_terminals_match_brute_force() {
    check_terminals(
        cfg(
            "Ks9d4c7h2s",
            [R0, R1, R2],
            30.0,
            [100.0; 3],
            "50 100",
            "100",
        ),
        7,
    );
}

#[test]
fn turn_terminals_match_brute_force_with_ties() {
    // Paired, connected board: many split pots.
    check_terminals(
        cfg("9h9d8c8s", [R0, R1, R2], 30.0, [60.0; 3], "75", "100"),
        11,
    );
}

#[test]
fn side_pot_terminals_match_brute_force() {
    check_terminals(
        cfg(
            "Ks9d4c7h",
            [R0, R1, R2],
            30.0,
            [20.0, 120.0, 60.0],
            "50 a",
            "a",
        ),
        13,
    );
}

#[test]
fn raked_terminals_match_brute_force() {
    let mut c = cfg("Qs8d3c5h2d", [R0, R1, R2], 40.0, [100.0; 3], "33 75", "100");
    c.tree.rake_pct = 0.05;
    c.tree.rake_cap = 3.0;
    check_terminals(c, 17);
}

/// The three players' net results always sum to minus the rake.
#[test]
fn payoffs_are_zero_sum_up_to_rake() {
    let spot = MwSpot::new({
        let mut c = cfg(
            "Ks9d4c7h2s",
            [R0, R1, R2],
            30.0,
            [20.0, 120.0, 60.0],
            "50 a",
            "a",
        );
        c.tree.rake_pct = 0.05;
        c
    })
    .unwrap();
    let mut rng = Rng(3);
    for node in spot
        .tree
        .nodes
        .iter()
        .filter(|n| n.kind == KIND_TERM_SHOWDOWN || n.kind == KIND_TERM_FOLD)
    {
        for _ in 0..8 {
            let ranks: [u32; 3] = std::array::from_fn(|_| (rng.f() * 4.0) as u32);
            let mut sum = 0.0;
            for p in 0..3 {
                let (q, r) = others(p);
                let cat = |o: usize| {
                    if ranks[o] < ranks[p] {
                        0
                    } else if ranks[o] == ranks[p] {
                        1
                    } else {
                        2
                    }
                };
                sum += payoff_table(node, p, 0.05, 0.0)[cat(q)][cat(r)];
            }
            let put: f64 = node.put.iter().map(|&x| x as f64).sum();
            assert!(
                sum <= 1e-4 && sum >= -0.05 * put - 1e-3,
                "sum {sum} put {put} live {:b}",
                node.live
            );
        }
    }
}

#[test]
fn tree_continues_heads_up_after_a_fold() {
    let spot = MwSpot::new(cfg(
        "Ks9d4c7h2s",
        [R0, R1, R2],
        30.0,
        [100.0; 3],
        "50",
        "100",
    ))
    .unwrap();
    let root = &spot.tree.nodes[0];
    let acts = spot.tree.node_actions(root);
    assert_eq!(acts[0], Action::Check);
    // Bet, then the next player folds: the third player still acts.
    let bet = spot.tree.child(root, 1);
    let n1 = &spot.tree.nodes[bet as usize];
    assert_eq!(n1.player, 1);
    let fold = spot.tree.child(n1, 0);
    let n2 = &spot.tree.nodes[fold as usize];
    assert_eq!(n2.kind, KIND_ACTION);
    assert_eq!(n2.player, 2);
    assert_eq!(n2.live, 0b101);
}

/// The size worked out from one runout is that of the tree that is built, and
/// what a round walks is what the built spot says of itself.
#[test]
fn measured_sizes_are_those_of_the_built_tree() {
    for (board, stacks, bets, raises) in [
        ("Ks9d4c", [20.0; 3], "50", ""),
        ("Ks9s4c", [20.0; 3], "50", ""),
        ("Ks9s4s", [20.0, 6.0, 12.0], "50", ""),
        ("KsKd4c", [12.0, 30.0, 9.0], "75", "a"),
        ("Ks9s4s7s", [90.0, 40.0, 60.0], "33 75", "60"),
        ("Ks9d4c7h2s", [90.0; 3], "33 75", "60 a"),
    ] {
        let ranges = ["AA,KQ", "QQ,JTs", "99,A5s"];
        let c = cfg(board, ranges, 30.0, stacks, bets, raises);
        let size = MwSpot::measure(&c, None).unwrap();
        let spot = MwSpot::new(c).unwrap();
        let built = MwSize {
            nodes: spot.tree.nodes.len() as u64,
            entries: spot.tree.data_size.iter().sum(),
            swept: size.swept,
        };
        assert_eq!(size, built, "{board} {stacks:?}");
        // (the share of the entries it walks is taken over the river's deals)
        let walked = spot.walked_entries();
        assert!(
            (size.swept as f64 / walked - 1.0).abs() < 0.05,
            "{board}: {} {walked}",
            size.swept
        );
    }
    let deep = cfg("Ks9d4c", [R0, R1, R2], 5.0, [100.0; 3], "33 75", "60");
    assert!(MwSpot::measure(&deep, Some(500)).is_err());
}

fn solve(
    c: MwSpotConfig,
    iters: u32,
    storage: Storage,
    iso: bool,
    algo: Algorithm,
) -> (MwSolver, f64) {
    let spot = Arc::new(MwSpot::new(c).unwrap());
    let mut s = MwSolver::new(spot, storage);
    s.use_isomorphism = iso;
    s.algo = algo;
    for _ in 0..iters {
        s.iterate();
    }
    let pr = s.progress(0.0);
    (s, pr.exploit_pct_pot)
}

#[test]
fn river_solve_converges() {
    let c = cfg(
        "Ks9d4c7h2s",
        [R0, R1, R2],
        30.0,
        [100.0; 3],
        "50 100",
        "100",
    );
    let (_, e10) = solve(c.clone(), 10, Storage::F32, true, Algorithm::Dcfr);
    let (s, e) = solve(c, 300, Storage::F32, true, Algorithm::Dcfr);
    assert!(e < e10, "{e} !< {e10}");
    assert!(e < 0.5, "river exploitability {e}% pot");
    let (evs, _) = s.exploitability();
    let pot = 30.0;
    // EVs are net of the root contribution and sum to zero without rake.
    assert!(evs.iter().sum::<f64>().abs() < 0.02 * pot, "{evs:?}");
}

#[test]
fn isomorphism_matches_full_traversal() {
    let r = "AA,KK,QQ,JJ,AKs,AKo,KQs,QJs";
    // One-suit flop cards plus turn: the three off suits are symmetric. Then
    // boards whose own cards swap: a pair, two pairs, trips.
    for (board, swaps) in [
        ("AhKhQh2h", 6),
        ("9c9dKhQs", 2),
        ("9h9d8c8s", 4),
        ("9h9d9cQs", 6),
    ] {
        let c = cfg(board, [r, r, r], 20.0, [40.0; 3], "75", "a");
        // What each action gained in the first round, against the whole pot.
        // (Later a hand that wins as much either way plays on the last digits,
        // as regret matching is discontinuous at zero, and those depend on the
        // order in which things are added up.) Root street nodes only: deeper
        // nodes also hold (unused) values for hands blocked by the dealt cards.
        let [(x, ex), (y, ey)] =
            [true, false].map(|iso| solve(c.clone(), 1, Storage::F32, iso, Algorithm::Dcfr));
        assert_eq!(x.spot.suit_perms.len(), swaps, "{board}");
        assert!((ex - ey).abs() < 1e-3 * (1.0 + ey), "{board}: {ex} vs {ey}");
        for (i, n) in x.spot.tree.nodes.iter().enumerate() {
            if n.kind != KIND_ACTION || n.street != x.spot.tree.root_street {
                continue;
            }
            let p = n.player as usize;
            let (q, r) = others(p);
            let whole = |o: usize| x.spot.weights[o].iter().sum::<f32>();
            let scale = 20.0 * whole(q) * whole(r);
            let regrets = |s: &MwSolver| {
                let mut v = vec![0f32; n.num_children as usize * s.spot.hands[p].len()];
                unsafe { s.regrets[p].read_f32(i as u32, n.data_offset, v.len(), &mut v) };
                v
            };
            for (u, v) in regrets(&x).into_iter().zip(regrets(&y)) {
                assert!((u - v).abs() < 1e-6 * scale, "{board} node {i}: {u} vs {v}");
            }
        }
        // The branches filled in from their twins are the ones the full
        // traversal walks: its accuracy check reads every one of them.
        let (mut a, _) = solve(c.clone(), 3, Storage::F32, true, Algorithm::Dcfr);
        a.ensure_symmetric();
        let (_, gaps) = a.exploitability();
        a.use_isomorphism = false;
        let (_, all) = a.exploitability();
        for p in 0..3 {
            assert!((gaps[p] - all[p]).abs() < 1e-3, "{board}: {gaps:?} {all:?}");
        }
        // Compressed blocks move to their twins as they are.
        let (mut q, _) = solve(c, 3, Storage::Compressed, true, Algorithm::Dcfr);
        let before = q.exploitability().1;
        q.ensure_symmetric();
        q.use_isomorphism = false;
        let after = q.exploitability().1;
        for p in 0..3 {
            assert!(
                (before[p] - after[p]).abs() < 1e-3,
                "{board}: {before:?} {after:?}"
            );
        }
    }
}

/// Every decision's learned numbers: (node, regrets, strategy sums).
pub(super) fn learned(s: &MwSolver) -> Vec<(usize, Vec<f32>, Vec<f32>)> {
    let nodes = s.spot.tree.nodes.iter().enumerate();
    nodes
        .filter(|(_, n)| n.kind == KIND_ACTION)
        .map(|(i, n)| {
            let p = n.player as usize;
            let len = n.num_children as usize * s.spot.hands[p].len();
            let read = |store: &crate::store::Store| {
                let mut out = vec![0f32; len];
                unsafe { store.read_f32(i as u32, n.data_offset, len, &mut out) };
                out
            };
            (i, read(&s.regrets[p]), read(&s.strat[p]))
        })
        .collect()
}

/// A round that is given up leaves each decision as it was or as the whole
/// round leaves it: none learns from what was left out below it.
#[test]
fn a_round_given_up_teaches_nothing_wrong() {
    use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
    let r = ["AA,KQs,99,JTs", "KK,AKs,77,T9s", "QQ,99,44,AQs"];
    let c = cfg("Ks9d4c7h", r, 30.0, [60.0; 3], "66", "a");
    for storage in [Storage::F32, Storage::Compressed] {
        let five = || solve(c.clone(), 5, storage, true, Algorithm::Dcfr).0;
        let before = learned(&five());
        let (after, questions) = {
            let mut s = five();
            let asked = AtomicUsize::new(0);
            assert!(s.iterate_until(&|| {
                asked.fetch_add(1, Ordering::Relaxed);
                false
            }));
            assert_eq!(s.iteration, 6);
            (learned(&s), asked.into_inner())
        };
        for part in [0, 1, 40, 60, 95] {
            let mut s = five();
            let left = AtomicIsize::new((questions * part / 100) as isize);
            let quit = || left.fetch_sub(1, Ordering::Relaxed) <= 0;
            assert!(!s.iterate_until(&quit), "{storage:?} {part}%");
            assert_eq!(s.iteration, 5, "the round does not count");
            let mut moved = 0;
            for ((now, old), new) in learned(&s).iter().zip(&before).zip(&after) {
                assert!(now == old || now == new, "{storage:?} {part}%: {}", now.0);
                moved += (now != old) as usize;
            }
            assert_eq!(moved > 0, part > 0, "{storage:?} {part}%: {moved}");
            // and the solve goes on from there
            if part == 60 {
                (0..80).for_each(|_| s.iterate());
                let e = s.progress(0.0).exploit_pct_pot;
                assert!(e < 1.0, "{storage:?}: {e}");
            }
        }
    }
}

#[test]
fn a_check_can_be_given_up() {
    let c = cfg("Ks9d4c7h2s", [R0, R1, R2], 30.0, [90.0; 3], "66", "a");
    let (s, e) = solve(c, 10, Storage::F32, true, Algorithm::Dcfr);
    assert!(s.progress_until(0.0, &|| true).is_none());
    let whole = s.progress_until(0.0, &|| false).unwrap();
    assert_eq!(whole.exploit_pct_pot, e);
}

#[test]
fn compressed_and_pcfr_turn_solves_converge() {
    let c = cfg("Ks9d4c7h", [R0, R1, R2], 30.0, [90.0; 3], "66", "a");
    let (_, e) = solve(
        c.clone(),
        120,
        Storage::Compressed,
        true,
        Algorithm::PcfrPlus,
    );
    assert!(e < 1.5, "compressed pcfr+ turn exploitability {e}% pot");
    let (_, e) = solve(c, 120, Storage::F32, true, Algorithm::Dcfr);
    assert!(e < 1.5, "dcfr turn exploitability {e}% pot");
}

#[test]
fn save_load_round_trip_and_browse() {
    use super::query::{class_index, class_label, exploit_view, node_view};
    use crate::query::PathStep;
    let act = |index| PathStep::Action { index };
    let c = cfg("Ks9d4c7h", [R0, R1, R2], 30.0, [90.0; 3], "66", "a");
    let (mut s, e) = solve(c, 20, Storage::Compressed, true, Algorithm::Dcfr);
    s.ensure_symmetric();
    let mut bytes = Vec::new();
    super::save::save(&s, Some(e), &mut bytes).unwrap();
    assert_eq!(super::save::peek(&bytes[..]).unwrap().iteration, 20);
    let (t, hdr) = super::save::load(Cursor::new(&bytes[..]), Storage::F32).unwrap();
    assert_eq!(hdr.exploit_pct_pot, Some(e));
    for (i, n) in s.spot.tree.nodes.iter().enumerate() {
        if n.kind == KIND_ACTION {
            let (x, y) = (s.average_strategy(i as u32), t.average_strategy(i as u32));
            for (u, v) in x.iter().zip(&y) {
                assert!((u - v).abs() < 1e-4);
            }
        }
    }
    assert_eq!(class_label(class_index(48, 49)), "AA");
    assert_eq!(class_label(class_index(51, 47)), "AKs");
    assert_eq!(class_label(class_index(50, 47)), "AKo");

    // Range-average EV of a player: per-hand EVs weighted by reach x valid.
    let avg_ev = |v: &super::query::MwNodeView, p: usize| {
        let (mut w, mut x) = (0f64, 0f64);
        for h in &v.players[p].hands {
            if let Some(ev) = h.ev {
                w += h.reach as f64 * h.valid as f64;
                x += h.reach as f64 * h.valid as f64 * ev as f64;
            }
        }
        x / w
    };

    // The root, in the shape the Browse page reads.
    let root = node_view(&t, &[]).unwrap();
    assert_eq!(root.node_type, "action");
    assert_eq!(root.player, Some(0));
    assert_eq!(root.live, [true; 3]);
    assert_eq!(root.history.len(), 1);
    assert!(root.ev_skipped.is_none());
    assert!((root.pot - 30.0).abs() < 1e-6);
    // Without rake the three range EVs add up to the pot.
    let total: f64 = (0..3).map(|p| avg_ev(&root, p)).sum();
    assert!((total - 30.0).abs() < 0.02, "EVs sum to {total}");
    for (p, pl) in root.players.iter().enumerate() {
        for h in &pl.hands {
            assert_eq!(h.strategy.is_some(), p == 0);
            assert!(
                h.eq.is_some_and(|x| (0.0..=1.0).contains(&x)),
                "{} eq {:?}",
                h.combo,
                h.eq
            );
            if let (Some(sg), Some(evs), Some(ev)) = (&h.strategy, &h.evs, h.ev) {
                assert!((sg.iter().sum::<f32>() - 1.0).abs() < 1e-4);
                let mix: f32 = sg.iter().zip(evs).map(|(a, b)| a * b.unwrap()).sum();
                assert!((mix - ev).abs() < 1e-3, "{}: {mix} vs {ev}", h.combo);
            }
        }
    }
    // Three-way equities add up to one pot as well.
    let eq_total: f64 = (0..3)
        .map(|p| {
            let (mut w, mut x) = (0f64, 0f64);
            for h in &root.players[p].hands {
                w += h.reach as f64 * h.valid as f64;
                x += h.reach as f64 * h.valid as f64 * h.eq.unwrap() as f64;
            }
            x / w
        })
        .sum();
    assert!((eq_total - 1.0).abs() < 1e-3, "equities sum to {eq_total}");

    // Best response: no hand loses by it, the bettor's options are scored.
    let ex = exploit_view(&t, &[], 0).unwrap();
    assert_eq!(ex.exploiter, 0);
    assert!(ex.avg_gain.unwrap() >= -1e-4);
    for h in &ex.hands {
        assert!(
            h.gain.is_none_or(|g| g >= -2e-3),
            "{} gain {:?}",
            h.combo,
            h.gain
        );
        assert!((h.br_strategy.as_ref().unwrap().iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
    let ex1 = exploit_view(&t, &[], 1).unwrap();
    assert!(ex1.hands.iter().all(|h| h.br_strategy.is_none()));
    assert!((ex1.avg_cur_ev.unwrap() as f64 - avg_ev(&root, 1)).abs() < 1e-3);
    assert!(exploit_view(&t, &[], 3).is_err());

    // A bet and a fold: the folded player has no equity and no EV.
    let bet = root.actions.iter().position(|a| a.kind == "bet").unwrap();
    let folded = node_view(&t, &[act(bet), act(0)]).unwrap();
    assert_eq!(folded.history[1].actions[0].kind, "fold");
    assert_eq!(folded.live, [true, false, true]);
    assert_eq!(folded.player, Some(2));
    assert!(folded.players[1]
        .hands
        .iter()
        .all(|h| h.eq.is_none() && h.ev.is_none()));
    assert!(folded.players[0]
        .hands
        .iter()
        .any(|h| h.eq.is_some() && h.ev.is_some()));

    // Check, check, check, then a river card.
    let path = [act(0), act(0), act(0)];
    let ch = node_view(&t, &path).unwrap();
    assert_eq!(ch.node_type, "chance");
    assert_eq!(ch.history.last().unwrap().kind, "card");
    let cards = ch.available_cards.unwrap();
    assert_eq!(cards.len(), 48);
    let mut path = path.to_vec();
    path.push(PathStep::Card {
        card: cards[0].clone(),
    });
    let river = node_view(&t, &path).unwrap();
    assert_eq!(river.board.len(), 5);
    assert_eq!(river.player, Some(0));
    assert_eq!(river.history.len(), 5);
    let total: f64 = (0..3).map(|p| avg_ev(&river, p)).sum();
    assert!((total - 30.0).abs() < 0.02, "river EVs sum to {total}");
}

/// What cannot be opened is found out by `check`, with the open spot still
/// there: a tree over the limit, a file that is not that of its tree and an
/// algorithm nobody knows.
#[test]
fn a_look_at_a_save_finds_what_opening_it_would() {
    let c = cfg("Ks9d4c7h2s", [R0, R1, R2], 30.0, [90.0; 3], "66", "a");
    let (mut s, e) = solve(c, 5, Storage::Compressed, true, Algorithm::Dcfr);
    s.ensure_symmetric();
    let [mut full, mut small] = [Vec::new(), Vec::new()];
    super::save::save(&s, Some(e), &mut full).unwrap();
    super::save::save_small(&s, Some(e), &mut small).unwrap();
    let nodes = s.spot.tree.nodes.len();
    let look = |file: &[u8], max| super::save::check(Cursor::new(file), max).map(|_| ());
    let open = |file: &[u8]| super::save::load(Cursor::new(file), Storage::Compressed).map(|_| ());
    for file in [&full, &small] {
        assert_eq!(look(file, Some(nodes)), Ok(()));
        assert_eq!(open(file), Ok(()));
        let err = look(file, Some(nodes / 2)).unwrap_err();
        assert!(err.contains("too large"), "{err}");

        let cut = &file[..file.len() - 1];
        assert!(look(cut, None).is_err() && open(cut).is_err());

        let at = file.windows(6).position(|w| w == b"\"dcfr\"").unwrap();
        let mut unknown = file.clone();
        unknown[at + 1..at + 5].copy_from_slice(b"none");
        assert!(look(&unknown, None).is_err() && open(&unknown).is_err());
    }
    for file in [&mut full, &mut small] {
        file.push(0);
        assert!(look(file, None).is_err() && open(file).is_err());
    }
}

/// Equity by brute force: every opponent hand pair, every runout.
fn equity_brute(spot: &MwSpot, live: u8, dealt: &[u8], p: usize, reach: [&[f32]; NP]) -> Vec<f64> {
    use crate::cards::combo_index;
    let (q, r) = others(p);
    let dead = dealt.iter().fold(spot.board_mask, |m, &c| m | (1u64 << c));
    let free: Vec<u8> = (0..52u8).filter(|&c| dead & (1u64 << c) == 0).collect();
    let need = 5 - spot.board.len() - dealt.len();
    let mut runouts: Vec<Vec<u8>> = Vec::new();
    match need {
        0 => runouts.push(dealt.to_vec()),
        1 => runouts.extend(free.iter().map(|&c| [dealt, &[c]].concat())),
        _ => {
            for (i, &a) in free.iter().enumerate() {
                runouts.extend(free[i + 1..].iter().map(|&b| vec![a, b]));
            }
        }
    }
    spot.hands[p]
        .iter()
        .map(|h| {
            let (mut num, mut den) = (0f64, 0f64);
            for (jq, hq) in spot.hands[q].iter().enumerate() {
                if hq.mask & (h.mask | dead) != 0 || h.mask & dead != 0 {
                    continue;
                }
                for (jr, hr) in spot.hands[r].iter().enumerate() {
                    if hr.mask & (h.mask | hq.mask | dead) != 0 {
                        continue;
                    }
                    let w = reach[q][jq] as f64 * reach[r][jr] as f64;
                    if w == 0.0 {
                        continue;
                    }
                    for d in &runouts {
                        let rm = d.iter().fold(0u64, |m, &c| m | (1u64 << c));
                        if rm & (h.mask | hq.mask | hr.mask) != 0 {
                            continue;
                        }
                        let rank = &spot.river.get(d).rank;
                        let mine = rank[combo_index(h.c1, h.c2)];
                        let mut ties = 1.0;
                        let mut best = true;
                        for (o, ho) in [(q, hq), (r, hr)] {
                            if live & (1 << o) != 0 {
                                let theirs = rank[combo_index(ho.c1, ho.c2)];
                                if theirs > mine {
                                    best = false;
                                } else if theirs == mine {
                                    ties += 1.0;
                                }
                            }
                        }
                        den += w;
                        if best {
                            num += w / ties;
                        }
                    }
                }
            }
            if den > 0.0 {
                num / den
            } else {
                f64::NAN
            }
        })
        .collect()
}

#[test]
fn equity_matches_brute_force() {
    use super::eval::showdown_equity;
    // (board, ranges, cards dealt below the root): two cards to come, one
    // to come (from a flop and from a turn root) and none.
    let small = [
        "AA,KK,AKs,QJs,T9s",
        "QQ,JJ,AQs,KQs,98s,A5s",
        "TT,99,AKo,KJs,JTs",
    ];
    let cases: [(&str, [&str; 3], &[u8]); 6] = [
        ("Ks9d4c", small, &[]),
        ("Ks9d4c", small, &[21]),
        ("Ks9d4c", small, &[51]), // As: present in all three players' ranges
        ("Ks9d4c", small, &[21, 2]),
        ("Ks9d4c7h", [R0, R1, R2], &[]),
        ("Ks9d4c7h", [R0, R1, R2], &[0]),
    ];
    let mut rng = Rng(77);
    for (board, ranges, dealt) in cases {
        let spot = MwSpot::new(cfg(board, ranges, 30.0, [90.0; 3], "66", "a")).unwrap();
        let dm = dealt.iter().fold(0u64, |m, &c| m | (1u64 << c));
        assert_eq!(dm & spot.board_mask, 0);
        let reach: [Vec<f32>; 3] = std::array::from_fn(|o| {
            spot.hands[o]
                .iter()
                .map(|h| if h.mask & dm != 0 { 0.0 } else { rng.f() })
                .collect()
        });
        let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
        for live in [0b111u8, 0b011, 0b101, 0b110, 0b001] {
            for p in 0..3 {
                let mut mass = vec![0f32; spot.hands[p].len()];
                compatible_mass(&spot, p, rr, &mut mass);
                let fast = showdown_equity(&spot, live, dealt, p, rr, &mass);
                if live & (1 << p) == 0 {
                    assert!(fast.iter().all(|x| x.is_nan()));
                    continue;
                }
                let slow = equity_brute(&spot, live, dealt, p, rr);
                for (i, (a, b)) in fast.iter().zip(&slow).enumerate() {
                    if b.is_nan() {
                        assert!(
                            a.is_nan(),
                            "{board} {dealt:?} live {live:b} p{p} hand {i}: expected NaN, got {a}"
                        );
                    } else {
                        assert!(
                            (*a as f64 - b).abs() < 2e-4,
                            "{board} {dealt:?} live {live:b} p{p} hand {i}: {a} vs {b}"
                        );
                    }
                }
            }
        }
    }
}

/// A hand that no pair of the others' hands fits beside has no EV and no
/// equity. The sums over shared cards leave a crumb of weight for some.
#[test]
fn a_hand_nobody_fits_beside_has_no_numbers() {
    let cards = ["As", "Ad", "Ac", "Kh", "Kd", "Qs", "Qh", "Jc"];
    let mut rng = Rng(9);
    let (mut alone, mut others) = (0, 0);
    for _ in 0..200 {
        let ranges: [String; 3] = std::array::from_fn(|_| {
            let mut hand = || {
                let (a, b) = ((rng.f() * 7.99) as usize, (rng.f() * 6.99) as usize);
                let b = b + (b >= a) as usize;
                format!("{}{}:{:.4}", cards[a], cards[b], 0.001 + 0.99 * rng.f())
            };
            (0..6).map(|_| hand()).collect::<Vec<_>>().join(",")
        });
        let ranges = ranges.each_ref().map(String::as_str);
        let c = cfg("9d4c7h2s2d", ranges, 30.0, [90.0; 3], "66", "a");
        let Ok(spot) = MwSpot::new(c) else { continue };
        let s = MwSolver::new(Arc::new(spot), Storage::F32);
        let view = super::query::node_view(&s, &[]).unwrap();
        for p in 0..3 {
            let (q, r) = super::tree::others(p);
            for (h, seen) in s.spot.hands[p].iter().zip(&view.players[p].hands) {
                let beside = |o: usize, mask: u64| {
                    let held = s.spot.hands[o].iter().map(|x| x.mask);
                    held.filter(move |x| x & mask == 0)
                };
                let fits = beside(q, h.mask).any(|x| beside(r, h.mask | x).next().is_some());
                assert_eq!(seen.ev.is_some(), fits, "{} {:?}", seen.combo, seen.ev);
                assert_eq!(seen.eq.is_some(), fits, "{} {:?}", seen.combo, seen.eq);
                assert_eq!(seen.valid > 0.0, fits, "{} {}", seen.combo, seen.valid);
                *(if fits { &mut others } else { &mut alone }) += 1;
            }
        }
    }
    assert!(alone > 100 && others > 1000, "{alone} {others}");
}

// --- Tournament (ICM) payoffs -------------------------------------------

fn icm_cfg(payouts: &[f64], others: &[f64]) -> crate::icm::postflop::PostflopIcm {
    crate::icm::postflop::PostflopIcm {
        payouts: payouts.to_vec(),
        behind: None,
        others: others.to_vec(),
        field_groups: vec![],
        bounties: None,
    }
}

/// P0 jams 6 with aces. Each P1 hand blocks exactly one P2 combo: when
/// P1 folds kings the aces always win, but when P1 folds queens P2 can
/// knock P0 out. Thus even the fold value depends on P1's cards.
#[test]
fn browse_icm_fold_uses_what_the_other_two_do_per_hand() {
    use super::query::{exploit_view, node_view};
    use crate::query::PathStep;
    let act = |index| PathStep::Action { index };
    for pko in [false, true] {
        let mut c = cfg(
            "2c3d7h8sKh",
            ["AsAd", "KsKc,QdQc,AsQs", "KsKd:0.31,QdQh:0.72"],
            12.0,
            [6.0, 10.0, 14.0],
            "a",
            "",
        );
        c.tree.max_raises = 0;
        let mut icm = icm_cfg(&[50.0, 50.0], &[]);
        if pko {
            icm.bounties = Some(crate::icm::bounty::Bounties {
                seats: vec![30.0, 5.0, 5.0],
                elsewhere: 0.0,
                paid: 0.5,
                start: 0.0,
            });
        }
        c.tree.icm = Some(icm);
        let s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
        let v = node_view(&s, &[act(1)]).unwrap();
        let ex = exploit_view(&s, &[act(1)], 1).unwrap();
        assert_eq!(v.put, [10.0, 4.0, 4.0]);
        assert_eq!(v.actions.len(), 2);
        assert_eq!(&v.actions[0].kind, "fold");
        // P1's share of the two tickets and of any bounties, counted
        // directly from the final stacks. Only P0 can bust.
        let worth = |a: f64, b: f64, c: f64, wins: bool| {
            let ticket = 50.0 * (b + a * b / (b + c) + c * b / (a + b));
            let pool = if pko { 40.0 } else { 0.0 };
            let paid = if pko && a == 0.0 { 15.0 } else { 0.0 };
            (ticket + (pool - paid) * b + if wins { paid * 42.0 } else { 0.0 }) / (100.0 + pool)
        };
        let (mut n, mut weight, mut avg, mut best) = (0, 0.0, 0.0, 0.0);
        for (h, br) in v.players[1].hands.iter().zip(&ex.hands) {
            if h.valid == 0.0 {
                assert!(h.ev.is_none() && br.cur_ev.is_none() && br.br_ev.is_none());
                assert!(h.evs.as_ref().unwrap().iter().all(Option::is_none));
                continue;
            }
            n += 1;
            // At iteration zero P2 folds half the time and calls half.
            let kings = crate::cards::rank(h.c1) == 11;
            let fold = 0.5
                * (worth(18.0, 10.0, 14.0, false)
                    + if kings {
                        worth(24.0, 10.0, 8.0, false)
                    } else {
                        worth(0.0, 10.0, 32.0, false)
                    });
            let call = 0.5
                * if kings {
                    worth(0.0, 28.0, 14.0, true) + worth(0.0, 34.0, 8.0, true)
                } else {
                    worth(24.0, 4.0, 14.0, false) + worth(0.0, 4.0, 38.0, false)
                };
            let diff = call - fold;
            for prices in [h.evs.as_ref().unwrap(), br.evs.as_ref().unwrap()] {
                assert_eq!(prices[0].unwrap().to_bits(), 0, "fold {}", h.combo);
                assert!(
                    (prices[1].unwrap() as f64 - diff).abs() < 5e-6,
                    "{} {prices:?} vs {diff}",
                    h.combo
                );
            }
            assert!((h.ev.unwrap() as f64 - 0.5 * diff).abs() < 5e-6);
            assert!((br.cur_ev.unwrap() as f64 - 0.5 * diff).abs() < 5e-6);
            assert!((br.br_ev.unwrap() as f64 - diff.max(0.0)).abs() < 5e-6);
            let w = h.valid as f64 * h.reach as f64;
            weight += w;
            avg += w * 0.5 * diff;
            best += w * diff.max(0.0);
        }
        assert_eq!(n, 2);
        assert!((ex.avg_cur_ev.unwrap() as f64 - avg / weight).abs() < 5e-6);
        assert!((ex.avg_br_ev.unwrap() as f64 - best / weight).abs() < 5e-6);
        assert!((ex.avg_gain.unwrap() as f64 - (best - avg) / weight).abs() < 5e-6);
        // A second fold would end the hand immediately.
        let last = node_view(&s, &[act(1), act(0)]).unwrap();
        assert!(last.players[1].hands.iter().all(|h| h.ev.is_none()));
        for h in &last.players[2].hands {
            assert_eq!(h.evs.as_ref().unwrap()[0], Some(0.0));
        }
    }
}

/// Three players with payouts, two left at the river's jam: the call is worth
/// what it wins of the pot less what its chips cost (`Prices`), and in chips
/// the two numbers are the call and the pot.
#[test]
fn icm_prices_say_what_a_call_has_to_win() {
    use super::query::{node_view, prices};
    use crate::query::PathStep;
    let act = |index| PathStep::Action { index };
    let solved = |icm| {
        let mut c = cfg(
            "2c3d7h8sKh",
            ["AsAd,JsJd", "9s9d", "QhQc,KsQs:0.8"],
            12.0,
            [6.0, 10.0, 14.0],
            "a",
            "",
        );
        c.tree.max_raises = 0;
        c.tree.icm = icm;
        let mut s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
        for _ in 0..12 {
            s.iterate();
        }
        s
    };
    let s = solved(Some(icm_cfg(&[50.0, 30.0], &[20.0])));
    // the first player jams 6, the second folds, the last one answers
    let line = [act(1), act(0)];
    let root = prices(&s, &[]).unwrap().unwrap();
    assert_eq!((root.actions[0], root.faced), (None, None));
    // the second player answers at once: the jam as the first one saw it
    let faced = prices(&s, &line[..1]).unwrap().unwrap().faced;
    assert_eq!(faced, root.actions[1]);
    assert!(faced.is_some());
    let last = prices(&s, &line).unwrap().unwrap();
    assert_eq!((last.actions[0], last.faced), (None, None));
    let [cost, worth] = last.actions[1].unwrap().map(f64::from);
    assert!(cost / worth > 6.0 / 24.0 + 0.01, "{cost} of {worth}");
    let mut some = 0;
    for h in &node_view(&s, &line).unwrap().players[2].hands {
        let (Some(eq), Some(evs)) = (h.eq, &h.evs) else {
            continue;
        };
        let by = eq as f64 * worth - cost;
        let is = evs[1].unwrap() as f64;
        assert!((is - by).abs() < 1e-4, "{}: {is} and {by}", h.combo);
        some += (eq > 0.0 && eq < 1.0) as usize;
    }
    assert!(some > 0, "no hand that wins and loses");

    for icm in [None, Some(icm_cfg(&[100.0], &[20.0]))] {
        let s = solved(icm);
        assert_eq!(prices(&s, &line).unwrap(), None);
        let tree = &s.spot.tree;
        let bet = tree.child(&tree.nodes[0], 1);
        let fold = tree.child(&tree.nodes[bet as usize], 0);
        let call = tree.child(&tree.nodes[fold as usize], 1);
        let [bet, fold, call] = [bet, fold, call].map(|i| &tree.nodes[i as usize]);
        for (got, want) in [
            (s.spot.price(&tree.nodes[0], bet, 0), [6.0, 18.0]),
            (s.spot.price(fold, call, 2), [6.0, 24.0]),
        ] {
            for (x, y) in got.iter().zip(want) {
                assert!((x - y).abs() < 1e-5, "{got:?} and {want:?}");
            }
        }
    }
}

#[test]
fn browse_icm_without_a_fold_averages_the_two_other_winners() {
    use super::query::{exploit_view, node_view};
    // At showdown P1 always wins. The two losing outcomes for each seat
    // differ because the stacks differ. The root actor can only check.
    let c = cfg(
        "2c3d7h8sKh",
        ["AsAd", "KsKc", "QdQh"],
        12.0,
        [6.0, 10.0, 14.0],
        "",
        "",
    );
    let solve = |icm| {
        let mut c = c.clone();
        c.tree.icm = icm;
        MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32)
    };
    let s = solve(Some(icm_cfg(&[50.0, 50.0], &[])));
    let wta = solve(Some(icm_cfg(&[100.0], &[])));
    let chips = solve(None);
    let [view, linear, cash] = [&s, &wta, &chips].map(|s| node_view(s, &[]).unwrap());
    assert_eq!(view.actions.len(), 1);
    for p in 0..3 {
        let (q, r) = others(p);
        let ticket = |winner: usize| {
            let mut x = [6.0, 10.0, 14.0];
            x[winner] += 12.0;
            0.5 * (x[p] + x[q] * x[p] / (x[p] + x[r]) + x[r] * x[p] / (x[p] + x[q]))
        };
        let expected = ticket(1) - (ticket(q) + ticket(r)) / 2.0;
        let ex = exploit_view(&s, &[], p).unwrap();
        for value in [view.players[p].hands[0].ev, ex.avg_br_ev, ex.avg_cur_ev] {
            assert!((value.unwrap() as f64 - expected).abs() < 5e-6);
        }
        let [x, y] = [&linear, &cash].map(|v| v.players[p].hands[0].ev.unwrap());
        assert!((x - y).abs() < 1e-5, "{x} and {y}");
    }
}

/// EXPLOIT reads the best response and the solved play off one walk: the same
/// numbers, to the last digit, as a walk for each.
#[test]
fn one_walk_gives_the_best_response_and_the_solved_play() {
    use super::query::walk;
    use crate::query::{LockMode, PathStep};
    let act = |index| PathStep::Action { index };
    let mut c = cfg(
        "AhKhQh2c",
        ["JJ,AKs", "JJ,AKs,TT", "AA,JJ"],
        30.0,
        [60.0; 3],
        "50 a",
        "a",
    );
    for prizes in [false, true] {
        c.tree.icm = prizes.then(|| icm_cfg(&[50.0, 30.0], &[45.0]));
        let mut s = MwSolver::new(Arc::new(MwSpot::new(c.clone()).unwrap()), Storage::F32);
        let freqs = vec![0.2, 0.5, 0.3];
        s.lock_node(&[act(0)], LockMode::Range { freqs }, "lock".into())
            .unwrap();
        (0..5).for_each(|_| s.iterate());
        s.ensure_symmetric();
        let river = PathStep::Card { card: "7d".into() };
        for path in [
            vec![],
            vec![act(0)],
            vec![act(1), act(0)],
            vec![act(1), act(0), act(1), river],
        ] {
            let (idx, reach, dealt) = walk(&s, &path).unwrap();
            let reach = reach.each_ref().map(|r| &r[..]);
            for p in 0..NP {
                let one: [_; 2] = s.best_and_played(idx, p, reach, dealt).into();
                let each = [true, false].map(|best| s.node_values(idx, p, reach, dealt, best));
                assert!(each[0].iter().any(|&v| v != 0.0), "{path:?} {p}");
                let bits = |rows: [Vec<f32>; 2]| {
                    rows.map(|r| r.into_iter().map(f32::to_bits).collect::<Vec<_>>())
                };
                assert_eq!(bits(one), bits(each), "{path:?} {p}");
            }
        }
    }
}

#[test]
fn browse_winner_take_all_matches_chip_ev_at_the_same_solved_strategy() {
    use super::query::{exploit_view, node_view};
    use crate::query::PathStep;
    let mut c = cfg(
        "2c3d7h8sKh",
        [
            "AsAd,JsJd:0.643,AcJh",
            "KsKc,QdQc,AsQs,JhJc",
            "KsKd:0.31,QdQh:0.72,AcAh,QdJs",
        ],
        12.0,
        [12.0, 14.0, 20.0],
        "50 a",
        "a",
    );
    let read = |s: &MwSolver| {
        let mut values = Vec::new();
        for path in [vec![], vec![PathStep::Action { index: 1 }]] {
            let v = node_view(s, &path).unwrap();
            for (p, player) in v.players.iter().enumerate() {
                let x = exploit_view(s, &path, p).unwrap();
                values.extend([x.avg_br_ev, x.avg_cur_ev, x.avg_gain]);
                for (h, br) in player.hands.iter().zip(x.hands) {
                    values.extend([h.ev, br.br_ev, br.cur_ev]);
                    values.extend(h.evs.iter().flatten().copied());
                    values.extend(br.evs.into_iter().flatten());
                }
            }
        }
        values
    };
    let mut chips = MwSolver::new(Arc::new(MwSpot::new(c.clone()).unwrap()), Storage::F32);
    for _ in 0..13 {
        chips.iterate();
    }
    let cash = read(&chips);
    // Compare the prices of identical plays, including folds that leave
    // two players in. Independent CFR runs can follow different tie breaks.
    c.tree.icm = Some(icm_cfg(&[100.0, 0.0], &[30.0]));
    let mut wta = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
    (wta.regrets, wta.strat) = (chips.regrets, chips.strat);
    let prizes = read(&wta);
    assert_eq!(cash.len(), prizes.len());
    assert!(cash.iter().flatten().any(|&v| v > 1.0));
    for (x, y) in cash.into_iter().zip(prizes) {
        assert!(
            x == y || x.zip(y).is_some_and(|(a, b)| (a - b).abs() < 1e-5),
            "{x:?} vs {y:?}"
        );
    }
}

#[test]
fn browse_side_game_split_after_a_fold_and_one_opponent_left() {
    use super::query::{exploit_view, node_view};
    use crate::query::{LockMode, PathStep};
    // P0 jams. If P1 folds, P2 calls half the time and chops one call
    // in 15. A chop pays no side game, so the fold used to show -2.90.
    let mut c = cfg(
        "2c3d7h8sKh",
        ["AsAd", "QsQh", "AcAh:0.1,KsKd:0.7,JhJd:0.7"],
        12.0,
        [6.0, 10.0, 14.0],
        "a",
        "",
    );
    c.tree.max_raises = 0;
    c.tree.side_gains = Some(vec![
        vec![6.0, -3.0, -3.0],
        vec![-7.0, 10.0, -3.0],
        vec![-3.0, -3.0, 6.0],
    ]);
    let mut s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
    let act = |index| PathStep::Action { index };
    let path = [act(1)];
    for locked in [false, true] {
        if locked {
            s.lock_node(
                &path,
                LockMode::Range {
                    freqs: vec![0.0, 1.0],
                },
                "call".into(),
            )
            .unwrap();
        }
        let v = node_view(&s, &path).unwrap();
        let br = exploit_view(&s, &path, 1).unwrap();
        assert_eq!(v.locked, locked);
        assert_eq!(br.locked, locked);
        for evs in [&v.players[1].hands[0].evs, &br.hands[0].evs] {
            let evs = evs.as_ref().unwrap();
            assert_eq!(evs[0].unwrap().to_bits(), 0);
            assert!((evs[1].unwrap() + 6.0).abs() < 5e-6);
        }
        if locked {
            assert_eq!(br.hands[0].br_strategy, Some(vec![0.0, 1.0]));
            assert_eq!(br.avg_gain, Some(0.0));
        }
    }
    // P1 is no longer a hypothetical winner. Giving up to P2 costs P0
    // three on top of the ten committed, not the average of three and seven.
    s.clear_all_locks();
    let path = [act(1), act(0)];
    let v = node_view(&s, &path).unwrap();
    let ex = exploit_view(&s, &path, 0).unwrap();
    assert!(v.players[1].hands[0].ev.is_none());
    // P0 gets 27 when P2 folds. On a call, a chop pays 15 over
    // giving up, a win 33 and a loss zero.
    let expected = 0.5 * (27.0 + (15.0 + 7.0 * 33.0) / 15.0);
    assert!((ex.avg_cur_ev.unwrap() - expected).abs() < 5e-6);
    assert_eq!(v.players[0].hands[0].ev, ex.avg_cur_ev);

    // After both folds the winner's last opponent was P2, not P1.
    let terminal = [act(1), act(0), act(0)];
    let v = node_view(&s, &terminal).unwrap();
    let ex = exploit_view(&s, &terminal, 0).unwrap();
    for x in [v.players[0].hands[0].ev, ex.avg_cur_ev, ex.avg_br_ev] {
        assert!((x.unwrap() - 27.0).abs() < 5e-6);
    }
}

#[test]
fn browse_side_game_fold_follows_the_locked_mirrored_hand() {
    use super::query::{exploit_view, node_view};
    use crate::query::{LockMode, PathStep};
    let mut c = cfg(
        "2c2d7c7d",
        ["AsAh", "KcQc,KdQd,9cTc,9dTd", "AcAd,JsJh,KcJc,KdJd"],
        12.0,
        [8.0; 3],
        "a",
        "",
    );
    c.tree.side_gains = Some(vec![
        vec![6.0, -3.0, -3.0],
        vec![-3.0, 6.0, -3.0],
        vec![-3.0, -3.0, 6.0],
    ]);
    let mut s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::Compressed);
    let path = |card: &str| {
        let act = |index| PathStep::Action { index };
        [
            act(0),
            act(0),
            act(0),
            PathStep::Card { card: card.into() },
            act(1),
        ]
    };
    s.lock_node(
        &path("9d"),
        LockMode::Range {
            freqs: vec![0.0, 1.0],
        },
        "call".into(),
    )
    .unwrap();
    // With KQ of the river suit P1 wins with a flush. The other KQ loses.
    // The impossible T9 must not acquire even a zero fold EV.
    for (card, flush) in [("9d", "KdQd"), ("9c", "KcQc")] {
        let v = node_view(&s, &path(card)).unwrap();
        let ex = exploit_view(&s, &path(card), 1).unwrap();
        assert!(ex.locked);
        let mut priced = 0;
        for (h, b) in v.players[1].hands.iter().zip(&ex.hands) {
            assert_eq!(h.combo, b.combo);
            assert_eq!(b.br_strategy, Some(vec![0.0, 1.0]));
            for evs in [&h.evs, &b.evs] {
                let x = evs.as_ref().unwrap();
                if h.valid == 0.0 {
                    assert_eq!(x, &[None, None]);
                } else {
                    assert_eq!(x[0], Some(0.0));
                    assert_eq!(x[1].unwrap() > 0.0, h.combo == flush, "{card} {}", h.combo);
                }
            }
            priced += usize::from(h.valid > 0.0);
        }
        assert_eq!(priced, 3);
    }
}

#[test]
fn browse_side_game_three_way_fold_is_zero_and_only_the_chips_are_raked() {
    use super::query::{exploit_view, node_view};
    use crate::query::PathStep;
    for rake in [0.0, 0.05] {
        for side in [false, true] {
            let mut c = cfg(
                "2c3d7h8sKh",
                ["AsAd", "KsKc", "QdQh"],
                12.0,
                [6.0, 10.0, 14.0],
                "a",
                "",
            );
            c.tree.max_raises = 0;
            c.tree.rake_pct = rake;
            c.tree.rake_cap = 2.0;
            if side {
                c.tree.side_gains = Some(vec![
                    vec![4.0, -2.0, -2.0],
                    vec![-2.0, 4.0, -2.0],
                    vec![-2.0, -2.0, 4.0],
                ]);
            }
            let s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
            let path = [PathStep::Action { index: 1 }];
            let v = node_view(&s, &path).unwrap();
            let ex = exploit_view(&s, &path, 1).unwrap();
            // P1's set wins either 24 or 30, less rake and the 6 bb call.
            // The difference between winning and losing the side game is 6.
            let call = 27.0 * (1.0 - rake) - 6.0 + if side { 6.0 } else { 0.0 };
            for evs in [&v.players[1].hands[0].evs, &ex.hands[0].evs] {
                let evs = evs.as_ref().unwrap();
                assert_eq!(evs[0], Some(0.0));
                assert!((evs[1].unwrap() as f64 - call).abs() < 5e-6);
            }
        }
    }
}

#[test]
fn icm_winner_take_all_tables_are_chips() {
    let mut c = cfg(
        "Ks9d4c7h",
        [R0, R1, R2],
        30.0,
        [20.0, 120.0, 60.0],
        "50 a",
        "a",
    );
    c.tree.icm = Some(icm_cfg(&[1.0], &[40.0, 75.0]));
    let spot = MwSpot::new(c).unwrap();
    let mut n = 0;
    for node in spot
        .tree
        .nodes
        .iter()
        .filter(|n| n.kind == KIND_TERM_SHOWDOWN || n.kind == KIND_TERM_FOLD)
    {
        for p in 0..3 {
            let (icm, chips) = (spot.payoff_table(node, p), payoff_table(node, p, 0.0, 0.0));
            for x in 0..3 {
                for y in 0..3 {
                    assert!(
                        (icm[x][y] - chips[x][y]).abs() < 1e-6,
                        "live {:b} p {p}: {icm:?} vs {chips:?}",
                        node.live
                    );
                }
            }
        }
        n += 1;
    }
    assert!(n > 20);
}

/// A player who has folded is priced at once, without walking what the others
/// do next. A winner-take-all tournament pays chips but does walk it.
#[test]
fn a_fold_is_worth_the_same_with_and_without_the_rest_of_the_hand() {
    let c = cfg(
        "AhKhQh2h",
        [R0, R1, R2],
        20.0,
        [40.0, 70.0, 55.0],
        "75",
        "a",
    );
    let (chips, _) = solve(c.clone(), 4, Storage::F32, true, Algorithm::Dcfr);
    let mut c = c;
    c.tree.icm = Some(icm_cfg(&[1.0], &[]));
    let mut walked = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
    let ((evs, gaps), chips) = (chips.exploitability(), chips);
    (walked.regrets, walked.strat) = (chips.regrets, chips.strat);
    let (evs_w, gaps_w) = walked.exploitability();
    for p in 0..3 {
        assert!((evs[p] - evs_w[p]).abs() < 1e-3, "{evs:?} {evs_w:?}");
        assert!((gaps[p] - gaps_w[p]).abs() < 1e-3, "{gaps:?} {gaps_w:?}");
    }
}

/// Every number of two views of the same play, one for chips and one for a
/// tournament with a single prize.
fn same_view(a: &query::MwNodeView, b: &query::MwNodeView) {
    assert!(a.worth.is_none());
    let near = |x: Option<f32>, y: Option<f32>| {
        assert_eq!(x.is_some(), y.is_some());
        let far = (x.unwrap_or(0.0) - y.unwrap_or(0.0)).abs();
        assert!(far < 2e-3, "{:?}: {x:?} {y:?}", a.actions);
    };
    for p in (0..NP).filter(|&p| a.live[p]) {
        assert!((b.worth.unwrap()[p] - a.pot).abs() < 1e-4, "{:?}", b.worth);
        for (x, y) in a.players[p].hands.iter().zip(&b.players[p].hands) {
            near(x.ev, y.ev);
            assert_eq!(x.evs.is_some(), y.evs.is_some());
            let evs = |h: &crate::query::HandView| h.evs.clone().unwrap_or_default();
            evs(x).iter().zip(evs(y)).for_each(|(x, y)| near(*x, y));
        }
    }
}

/// With one prize the prizes are chips, and so is what Browse, the best reply
/// and the reports say. With more of them a fold is still 0.
#[test]
fn evs_are_counted_from_a_fold_with_prizes_too() {
    let act = |index: usize| crate::query::PathStep::Action { index };
    let c = cfg(
        "AhKhQh2h",
        [R0, R1, R2],
        20.0,
        [40.0, 70.0, 55.0],
        "75",
        "a",
    );
    // before a bet, after it, with one of the others out, or in
    let paths: Vec<Vec<_>> = [&[][..], &[0], &[1], &[1, 0], &[1, 1], &[0, 0, 1, 0]]
        .map(|p| p.iter().map(|&a| act(a)).collect())
        .into();
    let (chips, _) = solve(c.clone(), 4, Storage::F32, true, Algorithm::Dcfr);
    let paid = |payouts: &[f64], others: &[f64]| {
        let mut c = c.clone();
        c.tree.icm = Some(icm_cfg(payouts, others));
        c
    };
    let mut one = MwSolver::new(
        Arc::new(MwSpot::new(paid(&[1.0], &[33.0])).unwrap()),
        Storage::F32,
    );
    let shown = |s: &MwSolver| {
        let view = |p: &Vec<_>| query::node_view(s, p).unwrap();
        let views: Vec<_> = paths.iter().map(view).collect();
        let best: Vec<_> = (paths.iter().zip(&views))
            .map(|(p, v)| query::exploit_view(s, p, v.player.unwrap() as usize).unwrap())
            .flat_map(|x| x.hands)
            .collect();
        (views, best, s.report_lines())
    };
    let (views, best, lines) = shown(&chips);
    // (the same play in both)
    (one.regrets, one.strat) = (chips.regrets, chips.strat);
    let (views_one, best_one, lines_one) = shown(&one);
    for (a, b) in views.iter().zip(&views_one) {
        same_view(a, b);
    }
    for (x, y) in best.iter().zip(&best_one) {
        for (x, y) in [(x.cur_ev, y.cur_ev), (x.br_ev, y.br_ev)] {
            assert!(
                (x.unwrap_or(0.0) - y.unwrap_or(0.0)).abs() < 2e-3,
                "{x:?} {y:?}"
            );
        }
    }
    assert_eq!(lines.len(), lines_one.len());
    for (a, b) in lines.values().zip(lines_one.values()) {
        for (x, y) in a.players.iter().zip(&b.players) {
            assert!((x.ev - y.ev).abs() < 2e-3 && x.eqr.is_some() == y.eqr.is_some());
            assert!((x.eqr.unwrap_or(0.0) - y.eqr.unwrap_or(0.0)).abs() < 2e-3);
        }
    }

    let (s, _) = solve(
        paid(&[50.0, 30.0], &[33.0]),
        20,
        Storage::F32,
        true,
        Algorithm::Dcfr,
    );
    let mut folds = 0;
    for path in &paths {
        let view = query::node_view(&s, path).unwrap();
        let who = view.player.unwrap() as usize;
        let Some(fold) = view.actions.iter().position(|a| a.kind == "fold") else {
            continue;
        };
        let best = query::exploit_view(&s, path, who).unwrap();
        let hands = view.players[who]
            .hands
            .iter()
            .filter_map(|h| h.evs.as_ref());
        let best = best.hands.iter().filter_map(|h| h.evs.as_ref());
        for evs in hands.chain(best) {
            assert!(evs[fold].is_none_or(|ev| ev == 0.0), "{path:?} {evs:?}");
            folds += evs[fold].is_some() as usize;
        }
    }
    assert!(folds > 500, "{folds}");
}

/// The accuracy check prices the best response and the average strategy in
/// one walk; read one at a time, and in f64, they are the same.
#[test]
fn accuracy_in_one_walk_is_accuracy_in_two() {
    let c = cfg(
        "Ks9d4c7h",
        [R0, R1, R2],
        30.0,
        [20.0, 120.0, 60.0],
        "50 a",
        "a",
    );
    let (mut s, _) = solve(c, 5, Storage::Compressed, true, Algorithm::Dcfr);
    // a locked decision keeps its strategy in both
    let n = s.spot.tree.nodes[0].num_children as usize * s.spot.hands[0].len();
    let lock = vec![1.0 / s.spot.tree.nodes[0].num_children as f32; n];
    for locked in [false, true] {
        if locked {
            s.locks.insert(0, lock.clone());
        }
        let (evs, gaps) = s.exploitability();
        let w = &s.spot.weights;
        let reach = [&w[0][..], &w[1][..], &w[2][..]];
        for p in 0..3 {
            let [br, ev] = [true, false].map(|best| {
                let v = s.node_values(0, p, reach, Dealt::default(), best);
                let sum: f64 = w[p]
                    .iter()
                    .zip(&v)
                    .map(|(&a, &b)| a as f64 * b as f64)
                    .sum();
                sum / s.spot.root_triple_mass()
            });
            assert!((evs[p] - ev).abs() < 1e-4, "{evs:?} {ev}");
            assert!((gaps[p] - (br - ev)).abs() < 1e-4, "{gaps:?} {}", br - ev);
        }
    }
}

#[test]
fn icm_terminals_match_brute_force() {
    // Final-table payouts, side pots and a short stack that can bust.
    let mut c = cfg(
        "Ks9d4c7h",
        [R0, R1, R2],
        30.0,
        [20.0, 120.0, 60.0],
        "50 a",
        "a",
    );
    c.tree.icm = Some(icm_cfg(&[40.0, 25.0, 15.0, 10.0, 10.0], &[40.0, 75.0]));
    check_terminals(c, 19);
}

#[test]
fn icm_river_terminals_match_exact_three_hand_icm() {
    // Deep, uneven stacks: who wins between the other two decides who busts.
    let mut c = cfg(
        "Ks9d4c7h2s",
        [R0, R1, R2],
        30.0,
        [25.0, 140.0, 60.0],
        "50 a",
        "a",
    );
    c.tree.icm = Some(icm_cfg(&[50.0, 30.0, 20.0], &[]));
    check_terminals(c, 23);
}

/// Who of two opponents is ahead counts under prizes, for the hands p still
/// holds and for those p folded. Hand by hand against the count of all triples,
/// on boards where few hands tie, many do and all do.
#[test]
fn icm_terminals_count_the_opponents_order() {
    let mut rng = Rng(31);
    let (mut folded, mut own, mut worst) = (0, 0, 0f64);
    for board in ["Ks9d4c7h2s", "9h9d8c8s2c", "AsKdQcJhTs"] {
        let mut c = cfg(board, [R0, R1, R2], 30.0, [25.0, 140.0, 60.0], "50", "a");
        c.tree.icm = Some(icm_cfg(&[50.0, 30.0, 20.0], &[15.0]));
        let spot = MwSpot::new(c).unwrap();
        let ends = spot.tree.nodes.iter();
        for node in ends.filter(|n| n.kind == KIND_TERM_SHOWDOWN) {
            let reach: [Vec<f32>; 3] = std::array::from_fn(|o| {
                let mut one = || if rng.f() < 0.4 { 0.0 } else { rng.f() };
                spot.hands[o].iter().map(|_| one()).collect()
            });
            let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
            for p in 0..3 {
                let (q, r) = others(p);
                let want = terminal_cfv_brute(&spot, node, &[], p, rr);
                // (every pair of hands at a bb each: where all hands tie the
                // values themselves are 0)
                let whole = |o: usize| reach[o].iter().map(|&w| w as f64).sum::<f64>();
                let most = want.iter().fold(whole(q) * whole(r), |m, v| m.max(v.abs()));
                let nh = spot.hands[p].len();
                let [mut exact, mut fast] = [0; 2].map(|_| vec![0f32; nh]);
                terminal_cfv::<f64>(&spot, node, &[], p, rr, &mut exact, None);
                terminal_cfv::<f32>(&spot, node, &[], p, rr, &mut fast, None);
                for h in 0..nh {
                    let off = |v: f32, much: f64| (v as f64 - want[h]).abs() <= much * most;
                    assert!(
                        off(exact[h], 5e-7),
                        "{board} live {:b} p {p}: {} vs {}",
                        node.live,
                        exact[h],
                        want[h]
                    );
                    assert!(
                        off(fast[h], 1e-5),
                        "{board} live {:b} p {p}: {} vs {}",
                        node.live,
                        fast[h],
                        want[h]
                    );
                    worst = worst.max((fast[h] as f64 - want[h]).abs() / most);
                }
                if node.live & (1 << p) == 0 {
                    folded += 1;
                    let held = |o: usize, mask: u64| {
                        let mut hands = spot.hands[o].iter().zip(rr[o]);
                        hands.any(|(x, &w)| w > 0.0 && x.mask == mask)
                    };
                    let mine = spot.hands[p].iter().map(|h| h.mask);
                    own += mine.filter(|&m| held(q, m) || held(r, m)).count();
                }
            }
        }
    }
    eprintln!("order of the opponents: f32 at most {worst:.1e} of the largest value off");
    assert!(folded > 5 && own > 100, "{folded} {own}");
}

/// A side game: chips net of rake and what the winner of the main pot wins
/// and costs the others, whatever the order of the hands.
#[test]
fn side_game_terminals_match_brute_force() {
    let gains = vec![
        vec![6.0, -4.0, -2.0],
        vec![-1.0, 1.5, -0.5],
        vec![-5.0, 2.0, 10.0],
    ];
    for (board, stacks, seed) in [
        ("Ks9d4c7h2s", [60.0, 60.0, 60.0], 31),
        ("Ks9d4c7h", [25.0, 140.0, 60.0], 32),
    ] {
        let mut c = cfg(board, [R0, R1, R2], 30.0, stacks, "50 a", "a");
        (c.tree.rake_pct, c.tree.rake_cap) = (0.05, 4.0);
        c.tree.side_gains = Some(gains.clone());
        check_terminals(c.clone(), seed);
        // the values behind the tables: a pot by hand
        let spot = MwSpot::new(c).unwrap();
        let side = spot.icm.as_ref().unwrap();
        let mut cache = crate::multiway::icm::Priced::new();
        let node = spot
            .tree
            .nodes
            .iter()
            .filter(|n| n.kind == KIND_TERM_SHOWDOWN && n.live == 0b111)
            .max_by(|a, b| a.put.iter().sum::<f32>().total_cmp(&b.put.iter().sum()))
            .unwrap();
        let put = node.put.map(f64::from);
        let v = side.values(node, [1, 3, 2], &mut cache);
        // player 1 has them all beaten: everybody's money less the 4 bb rake
        assert!((v[0] - (-put[0] - 1.0)).abs() < 1e-4, "{v:?}");
        assert!(
            (v[2] - (-put[2] - 0.5)).abs() < 1e-4 || stacks[0] != 60.0,
            "{v:?}"
        );
        // the best two split: nobody wins the side game
        let v = side.values(node, [1, 3, 3], &mut cache);
        assert!((v[0] + put[0]).abs() < 1e-4, "{v:?}");
        let all: f64 = v.iter().sum();
        assert!((all + 4.0).abs() < 1e-3, "{v:?}");
        // the short stack takes the main pot, the side pot goes elsewhere
        let v = side.values(node, [3, 1, 2], &mut cache);
        let all: f64 = v.iter().sum::<f64>();
        assert!((all + 4.0).abs() < 1e-3 && v[0] > 6.0, "{v:?}");
    }
}

/// Two players who bust in the same hand: whoever had more chips finishes
/// higher. Also where a third of the pot is no round number, so that what they
/// put in and what they had differ by the last digit of an f32.
#[test]
fn two_who_bust_together_are_placed_by_their_stacks() {
    let prizes = [50.0, 30.0, 20.0];
    let mut seen = 0;
    for pot in [6.0, 7.0, 10.0, 20.0, 100.0, 1000.0] {
        for stacks in [[19.0, 76.0, 63.0], [76.0, 19.0, 63.0], [63.0, 19.0, 76.0]] {
            let mut c = cfg("Ks9d4c7h2s", [R0, R1, R2], pot, stacks, "a", "a");
            c.tree.icm = Some(icm_cfg(&prizes, &[]));
            let spot = MwSpot::new(c).unwrap();
            let mw = spot.icm.as_ref().unwrap();
            let big = (0..3).find(|&i| stacks[i] == 76.0).unwrap();
            let all_in = |n: &&MwNode| {
                let most = |i: usize| n.put[i] as f64 > stacks[i] + pot / 3.0 - 1e-3;
                n.live == 0b111 && (0..3).all(|i| i == big || most(i))
            };
            let ends = spot.tree.nodes.iter().filter(all_in);
            for node in ends.filter(|n| n.kind == KIND_TERM_SHOWDOWN) {
                seen += 1;
                let strength = std::array::from_fn(|i| if i == big { 9 } else { i as i32 });
                let got = mw.values(node, strength, &mut super::icm::Priced::new());
                for p in 0..3 {
                    let place = stacks.iter().filter(|&&s| s > stacks[p]).count();
                    let want = (prizes[place] - mw.start_equity()[p]) * mw.scale();
                    assert!(
                        (got[p] - want).abs() < 1e-3,
                        "pot {pot} stacks {stacks:?} put {:?} p{p}: {} vs {want}",
                        node.put,
                        got[p]
                    );
                }
            }
        }
    }
    assert!(seen >= 18, "{seen}");
}

#[test]
fn icm_river_solve_converges() {
    let mut c = cfg(
        "Ks9d4c7h2s",
        [R0, R1, R2],
        6.0,
        [12.0, 30.0, 20.0],
        "50",
        "a",
    );
    c.tree.add_allin = true;
    c.tree.icm = Some(icm_cfg(&[50.0, 30.0, 20.0], &[15.0]));
    let (_, e10) = solve(c.clone(), 10, Storage::F32, true, Algorithm::Dcfr);
    let (s, e) = solve(c, 300, Storage::F32, true, Algorithm::Dcfr);
    let (evs, _) = s.exploitability();
    eprintln!("3-way ICM river: {e10:.3}% -> {e:.3}% pot, EVs {evs:?}");
    assert!(e < e10 && e < 1.0, "ICM river exploitability {e}% pot");
    // Prize equity is conserved, but the players outside the hand gain when
    // someone busts, so the three EVs sum to at most zero.
    assert!(evs.iter().sum::<f64>() < 1e-3, "{evs:?}");
}

/// Three players, side pots and every order of the hands: each player's price
/// against prizes and bounties counted by hand, with the pots settled here in
/// their own way. At a final table nothing is made or lost.
#[test]
fn bounties_follow_the_side_pots() {
    let (pot, stacks, behind_all) = (30.0, [20.0, 120.0, 60.0], [40.0, 75.0]);
    let payouts = [40.0, 25.0, 15.0, 10.0, 10.0];
    let heads = [9.0, 3.0, 6.0];
    for (others, paid) in [(&behind_all[..], 0.5), (&[][..], 1.0)] {
        let mut c = cfg("Ks9d4c7h", [R0, R1, R2], pot, stacks, "50 a", "a");
        let mut icm = icm_cfg(&payouts, others);
        let elsewhere = 5.0 * others.len() as f64;
        icm.bounties = Some(crate::icm::bounty::Bounties {
            start: 0.0,
            seats: heads.to_vec(),
            elsewhere,
            paid,
        });
        c.tree.icm = Some(icm);
        let spot = MwSpot::new(c).unwrap();
        let mw = spot.icm.as_ref().unwrap();
        let root = stacks.map(|x| x + pot / 3.0);
        let groups: Vec<crate::icm::Group> = others
            .iter()
            .map(|&stack| crate::icm::Group { stack, count: 1 })
            .collect();
        let chips = pot + stacks.iter().sum::<f64>() + others.iter().sum::<f64>();
        let pool = heads.iter().sum::<f64>() + elsewhere;
        let start = crate::icm::malmuth_harville_groups(&root, &groups, &payouts).0;
        let prizes: f64 = payouts.iter().take(3 + others.len()).sum();
        let scale = chips / (prizes + pool);
        assert!((mw.scale() - scale).abs() < 1e-12);
        let mut busts = 0;
        for node in spot
            .tree
            .nodes
            .iter()
            .filter(|n| n.kind == KIND_TERM_SHOWDOWN || n.kind == KIND_TERM_FOLD)
        {
            let mut cache = crate::multiway::icm::Priced::new();
            for order in 0..27 {
                let strength = [order % 3, order / 3 % 3, order / 9];
                // every player against every other: who is ahead takes the
                // chips they matched from everyone behind, level by level
                let put = node.put.map(f64::from);
                let mut left: [f64; 3] = std::array::from_fn(|i| root[i] - put[i]);
                let mut in_play = put;
                let mut taker = [0u32; 3];
                while in_play.iter().any(|&x| x > 1e-4) {
                    let level = in_play
                        .iter()
                        .copied()
                        .filter(|&x| x > 1e-4)
                        .fold(f64::MAX, f64::min);
                    let payers: Vec<usize> = (0..3).filter(|&i| in_play[i] > 1e-4).collect();
                    let can_win: Vec<usize> = payers
                        .iter()
                        .copied()
                        .filter(|i| node.live >> i & 1 == 1)
                        .collect();
                    let best = can_win.iter().map(|&i| strength[i]).max().unwrap();
                    let win: Vec<usize> = can_win
                        .iter()
                        .copied()
                        .filter(|&i| strength[i] == best)
                        .collect();
                    for &i in &payers {
                        in_play[i] -= level;
                        taker[i] = win.iter().map(|w| 1 << w).sum();
                    }
                    for &i in &win {
                        left[i] += level * payers.len() as f64 / win.len() as f64;
                    }
                }
                let fin = left.map(|x| if x < 1e-3 { 0.0 } else { x });
                let mut money = [0f64; 3];
                let mut unpaid = pool;
                for q in (0..3).filter(|&q| fin[q] == 0.0) {
                    busts += 1;
                    unpaid -= paid * heads[q];
                    for (w, m) in money.iter_mut().enumerate() {
                        if taker[q] >> w & 1 == 1 {
                            *m += paid * heads[q] / taker[q].count_ones() as f64;
                        }
                    }
                }
                let eq = crate::icm::icm_after_hand(&root, &fin, &groups, &payouts).0;
                let got = mw.values(node, strength, &mut cache);
                for p in 0..3 {
                    let after = eq[p] + money[p] + unpaid * fin[p] / chips;
                    let before = start[p] + pool * root[p] / chips;
                    let want = (after - before) * scale;
                    assert!(
                        (got[p] - want).abs() < 1e-3,
                        "live {:b} put {put:?} {strength:?} p{p}: {} vs {want}",
                        node.live,
                        got[p]
                    );
                }
                if others.is_empty() {
                    assert!(got.iter().sum::<f64>().abs() < 1e-3, "{got:?}");
                }
            }
        }
        assert!(busts > 50, "{busts}");
        check_terminals(
            {
                let mut c = cfg("Ks9d4c7h2s", [R0, R1, R2], pot, stacks, "50 a", "a");
                c.tree.icm = spot.config.tree.icm.clone();
                c
            },
            29,
        );
    }
}

/// "a300" with three players: against the pot for a bet, against the pot
/// after the call for a raise.
#[test]
fn an_all_in_limit_leaves_out_shoves_over_it() {
    let offered = |pot: f64, limit: &str, line: &[usize]| {
        let c = cfg(
            "Ks7h2d5c9s",
            [R0, R1, R2],
            pot,
            [230.0; 3],
            &format!("50 {limit}"),
            limit,
        );
        let spot = MwSpot::new(c).unwrap();
        let t = &spot.tree;
        let node = line
            .iter()
            .fold(0u32, |at, &a| t.child(&t.nodes[at as usize], a));
        let n = &t.nodes[node as usize];
        let acts = &t.actions[n.actions_start as usize..][..n.num_children as usize];
        acts.iter().map(|a| format!("{a:?}")).collect::<Vec<_>>()
    };
    assert_eq!(offered(40.0, "a300", &[]), ["Check", "Bet(20.0)"]);
    assert_eq!(
        offered(40.0, "a300", &[1]),
        ["Fold", "Call(20.0)", "Raise(230.0)"]
    );
    assert_eq!(offered(40.0, "a250", &[1]), ["Fold", "Call(20.0)"]);
    assert_eq!(
        offered(100.0, "a300", &[]),
        ["Check", "Bet(50.0)", "Bet(230.0)"]
    );
}

/// A small save opens as the solve it was made of, for a board where suits
/// swap and one where they do not, and goes on from there.
#[test]
fn small_saves_come_back_and_go_on() {
    let ranges = [
        "KK,QQ,AQ,JTs,A5s",
        "QQ,JJ,99,AJs,KQs,T9s",
        "99,77,AK,KQs,65s",
    ];
    for (board, rounds) in [("Ks9d4c7h", 40), ("KsKd4c7h", 40), ("Ks9s4s", 5)] {
        // (a flop with one bet a street is enough for its deals)
        let raises = if rounds < 40 { "" } else { "a" };
        let c = cfg(board, ranges, 30.0, [60.0, 90.0, 75.0], "66", raises);
        let (mut s, e) = solve(c, rounds, Storage::Compressed, true, Algorithm::Dcfr);
        let mut small = Vec::new();
        super::save::save_small(&s, Some(e), &mut small).unwrap();
        assert_eq!(
            super::save::check(Cursor::new(&small[..]), None)
                .unwrap()
                .0
                .iteration,
            rounds
        );
        let (mut t, hdr) = super::save::load(Cursor::new(&small[..]), Storage::Compressed).unwrap();
        // (read back from text, which can be off in the last digit)
        assert!((hdr.exploit_pct_pot.unwrap() - e).abs() < 1e-9);
        // the same file again, so a solve does not wear out
        let mut again = Vec::new();
        super::save::save_small(&t, Some(e), &mut again).unwrap();
        assert!(small == again, "{board}: saving again changed the file");

        let pct = |s: &MwSolver| s.exploitability().1.iter().sum::<f64>() / 3.0 / 30.0 * 100.0;
        let (before, after) = (pct(&s), pct(&t));
        assert!(
            (before - after).abs() < 0.02,
            "{board}: {before}% of the pot became {after}%"
        );
        s.ensure_symmetric();
        t.ensure_symmetric();
        let (mut sum, mut n) = (0f64, 0u32);
        for (i, node) in s.spot.tree.nodes.iter().enumerate() {
            if node.kind != KIND_ACTION {
                continue;
            }
            let (x, y) = (s.average_strategy(i as u32), t.average_strategy(i as u32));
            for (x, y) in x.iter().zip(&y) {
                assert!((x - y).abs() < 0.02, "{board}: {x} became {y} at {i}");
                sum += (x - y).abs() as f64;
                n += 1;
            }
        }
        assert!(
            sum / (n as f64) < 1e-3,
            "{board}: off by {}",
            sum / n as f64
        );

        let mut full = Vec::new();
        super::save::save(&s, Some(e), &mut full).unwrap();
        let times = full.len() as f64 / small.len() as f64;
        assert!(times > 12.0, "{board}: only {times:.1} times smaller");

        // twice as good again: the first rounds find the regrets again
        let goal = before / 2.0;
        let to = |s: &mut MwSolver| {
            let start = s.iteration;
            while pct(s) > goal && s.iteration < start + 400 {
                for _ in 0..5 {
                    s.iterate();
                }
            }
            s.iteration - start
        };
        let (whole, small) = (to(&mut s), to(&mut t));
        assert!(
            small <= whole + 30,
            "{board}: from {before}% to {goal}% in {whole} rounds, from the small save in {small}"
        );
    }
}

#[test]
fn a_damaged_small_save_is_refused() {
    let ranges = ["KK,JTs,A5s", "QQ,AJs,T9s", "99,KQs,65s"];
    let c = cfg("Ks9d4c7h", ranges, 30.0, [90.0; 3], "66", "a");
    let (s, _) = solve(c, 5, Storage::Compressed, true, Algorithm::Dcfr);
    let mut file = Vec::new();
    super::save::save_small(&s, None, &mut file).unwrap();
    let head = file.split(|b| *b == b'\n').take(2).map(|l| l.len() + 1);
    let head: usize = head.sum();
    for at in (head..file.len()).step_by(file.len() / 20) {
        let mut bad = file.clone();
        bad[at] ^= 1;
        assert!(
            super::save::check(Cursor::new(&bad[..]), None).is_err(),
            "bit at {at}"
        );
        assert!(super::save::load(Cursor::new(&bad[..]), Storage::Compressed).is_err());
        assert!(
            super::save::check(Cursor::new(&file[..at]), None).is_err(),
            "cut at {at}"
        );
    }
    assert!(super::save::check(Cursor::new(b"not a save, and no line end"), None).is_err());
    // for another tree the play would land on the wrong decisions
    let head = String::from_utf8_lossy(&file[..head]);
    let mut other = head
        .replace("90.0,90.0,90.0", "50.0,90.0,90.0")
        .into_bytes();
    assert_ne!(other, head.as_bytes());
    other.extend_from_slice(&file[head.len()..]);
    let err = super::save::check(Cursor::new(&other[..]), None)
        .err()
        .unwrap();
    assert!(err.contains("does not fit its tree"), "{err}");
}

/// Where the file of `a_small_save_of_the_first_version_opens` is kept.
const FIRST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/small_save_three_v2.bin"
);

/// Opens `file` and sees that it plays as it says.
fn opened_small_save(file: &[u8]) -> MwSolver {
    let (s, hdr) = super::save::load(Cursor::new(file), Storage::Compressed).unwrap();
    assert_eq!((s.iteration, s.algo), (30, Algorithm::Dcfr));
    let gap = s.exploitability().1.iter().sum::<f64>() / 3.0 / 30.0 * 100.0;
    let was = hdr.exploit_pct_pot.unwrap();
    assert!((gap - was).abs() < 0.02, "{gap}% of the pot, was {was}%");
    s
}

/// A file written by the first version that says how large each hand's regrets
/// are: the original GTOpen, whose 1.87.0 began with this kind (here 1.133.0).
/// When this fails, people's saves no longer open: give the new kind a magic of
/// its own and keep the old way of reading.
#[test]
fn a_small_save_of_the_first_version_opens() {
    let file = std::fs::read(FIRST).unwrap();
    let s = opened_small_save(&file);
    // and is packed the same way again, behind the two lines
    let mut again = Vec::new();
    super::save::save_small(&s, None, &mut again).unwrap();
    let packed = |f: &[u8]| f.splitn(3, |b| *b == b'\n').nth(2).unwrap().to_vec();
    assert!(packed(&again) == packed(&file));
}

/// The files from before that have one size for all hands that play alike, and
/// go on opening: what 1.72.0 wrote, what 1.129.0 did, whose first line is that
/// of today, and one that names the rules of its tree as the original does.
#[test]
fn a_small_save_with_one_size_for_a_group_of_hands_opens() {
    let files: [&[u8]; 3] = [
        include_bytes!("../../tests/fixtures/small_save_three_mw5.bin"),
        include_bytes!("../../tests/fixtures/small_save_three_rules.bin"),
        include_bytes!("../../tests/fixtures/small_save_three_v1.bin"),
    ];
    for file in files {
        super::save::check(Cursor::new(file), None).unwrap();
        let mut s = opened_small_save(file);
        // and are saved again in the kind of today
        let mut again = Vec::new();
        super::save::save_small(&s, None, &mut again).unwrap();
        let head = String::from_utf8_lossy(&again[..again.len().min(2000)]);
        assert!(head.starts_with("GTOMWP\n") && head.contains("\"regret_sizes\":true"));
        let (mut t, _) = super::save::load(Cursor::new(&again), Storage::Compressed).unwrap();
        s.ensure_symmetric();
        t.ensure_symmetric();
        for (i, node) in s.spot.tree.nodes.iter().enumerate() {
            if node.kind == KIND_ACTION {
                let (x, y) = (s.average_strategy(i as u32), t.average_strategy(i as u32));
                assert!(x.iter().zip(&y).all(|(x, y)| (x - y).abs() < 1e-6));
            }
        }
    }
}

/// A full save of a river in tournament chips, 7.9 million in the pot, as
/// 1.72.4 wrote it. A rounding error could be raised over an all-in then
/// (`MwRules::growing_limit`), so the file is for a larger tree than the spot has
/// today. Read into that one it was other play, and nothing said so.
#[test]
fn a_full_save_in_chips_opens_on_the_tree_it_was_solved_on() {
    let file = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/full_save_three_chips.bin"
    ))
    .unwrap();
    let (_, spot) = super::save::check(Cursor::new(&file[..]), None).unwrap();
    assert_eq!(spot.tree.rules, MwRules::OLD.with_fixed_limit());
    let now = MwSpot::new(spot.config.clone()).unwrap();
    assert_eq!((spot.tree.nodes.len(), now.tree.nodes.len()), (348, 157));

    let (s, hdr) = super::save::load(Cursor::new(&file[..]), Storage::Compressed).unwrap();
    let pot = s.spot.config.tree.starting_pot;
    let was = hdr.exploit_pct_pot.unwrap();
    let is_it = |s: &MwSolver| {
        assert_eq!(s.spot.tree.nodes.len(), 348);
        let gap = s.exploitability().1.iter().sum::<f64>() / 3.0 / pot * 100.0;
        assert!((gap - was).abs() < 0.02, "{gap}% of the pot, was {was}%");
    };
    is_it(&s);
    let mut small = Vec::new();
    super::save::save_small(&s, None, &mut small).unwrap();
    is_it(
        &super::save::load(Cursor::new(&small[..]), Storage::Compressed)
            .unwrap()
            .0,
    );

    // what comes after a decision is that tree's too
    let check = [crate::query::PathStep::Action { index: 0 }];
    let after = s.branch_at(&check).unwrap().spot(None, None).unwrap();
    let root = &s.spot.tree.nodes[0];
    let next = s.spot.tree.child(root, 1) - s.spot.tree.child(root, 0);
    assert_eq!(after.tree.nodes.len(), next as usize);
}

/// The spot that is open goes for a save only once the file is known to be
/// whole, a full one too.
#[test]
fn a_full_save_that_is_cut_is_refused_at_the_first_look() {
    let ranges = ["KK,JTs,A5s", "QQ,AJs,T9s", "99,KQs,65s"];
    let c = cfg("Ks9d4c7h2s", ranges, 30.0, [90.0; 3], "66", "a");
    let (s, _) = solve(c, 5, Storage::Compressed, true, Algorithm::Dcfr);
    let mut file = Vec::new();
    super::save::save(&s, None, &mut file).unwrap();
    let look = |f: &[u8]| super::save::check(Cursor::new(f), None);
    assert!(look(&file).is_ok());
    for cut in [file.len() - 4, file.len() / 2] {
        let err = look(&file[..cut]).err().unwrap();
        assert!(err.contains("cut short"), "{err}");
    }
    file.extend([0; 4]);
    assert!(look(&file).is_err());
}

/// A file that does not fit is looked at with the tree of old saves as well,
/// and in some spots that one never ends (it closed the program).
#[test]
fn a_save_that_fits_no_tree_is_refused() {
    let stacks = [16.0, 23.0, 28.0].map(|s| s * 1e6);
    let c = cfg("Ks9d4c7h", [R0, R1, R2], 9.5e6, stacks, "33 66", "a");
    let rules = [MwRules::OLD, MwRules::OLD.with_fixed_limit()];
    let none = MwSpot::of_save(&c, &rules, None, |_| false).unwrap();
    assert!(none.is_none());
}

#[test]
#[ignore = "writes the file of a_small_save_of_the_first_version_opens"]
fn write_the_first_small_save() {
    let ranges = ["KK,JTs,A5s", "QQ,AJs,T9s", "99,KQs,65s"];
    let c = cfg("KsKd4c7h", ranges, 30.0, [60.0, 90.0, 75.0], "66", "");
    let (s, e) = solve(c, 30, Storage::Compressed, true, Algorithm::Dcfr);
    let mut file = Vec::new();
    super::save::save_small(&s, Some(e), &mut file).unwrap();
    println!("{e}% of the pot, {} bytes", file.len());
    std::fs::write(FIRST, file).unwrap();
}

#[test]
fn icm_double_ko_respects_starting_stack_order() {
    // Pot not divisible by 3: f32 rounding on MwNode.put must not leave the
    // shorter busted stack alive while the deeper busted stack rounds <= 0.
    {
        let mut c = cfg(
            "Ks9d4c7h2s",
            [R0, R1, R2],
            10.0,
            [50.0, 100.0, 100.0],
            "a",
            "a",
        );
        c.tree.add_allin = true;
        c.tree.icm = Some(icm_cfg(&[50.0, 30.0, 20.0], &[80.0]));
        let spot = MwSpot::new(c).unwrap();
        let mw = spot.icm.as_ref().unwrap();
        let node = spot
            .tree
            .nodes
            .iter()
            .find(|n| {
                n.kind == KIND_TERM_SHOWDOWN
                    && n.live == 0b111
                    && n.put[0] > 50.0
                    && n.put[1] > 100.0
                    && n.put[2] > 100.0
            })
            .expect("3-way all-in showdown node");
        let share = 10.0 / 3.0;
        let root = [50.0 + share, 100.0 + share, 100.0 + share];
        let groups = [crate::icm::Group {
            stack: 80.0,
            count: 1,
        }];
        let payouts = [50.0, 30.0, 20.0];
        let start = mw.start_equity();
        let scale = mw.scale();
        let mut cache = crate::multiway::icm::Priced::new();

        // P2 wins: P1 (103.33) takes 3rd (20.0), P0 (53.33) bubbles in 4th (0.0).
        let got = mw.values(node, [0, 1, 2], &mut cache);
        let eq = crate::icm::icm_after_hand(&root, &[0.0, 0.0, 260.0], &groups, &payouts).0;
        assert_eq!(eq[0], 0.0);
        assert_eq!(eq[1], 20.0);
        for p in 0..3 {
            let want = (eq[p] - start[p]) * scale;
            assert!(
                (got[p] - want).abs() < 1e-4,
                "P2 wins double-KO p{p}: got {} want {want}",
                got[p]
            );
        }

        // P1 wins: P2 (103.33) takes 3rd (20.0), P0 (53.33) bubbles in 4th (0.0).
        let got = mw.values(node, [0, 2, 1], &mut cache);
        let eq = crate::icm::icm_after_hand(&root, &[0.0, 260.0, 0.0], &groups, &payouts).0;
        for p in 0..3 {
            let want = (eq[p] - start[p]) * scale;
            assert!(
                (got[p] - want).abs() < 1e-4,
                "P1 wins double-KO p{p}: got {} want {want}",
                got[p]
            );
        }
    }

    // Pot = 20 (not divisible by 3), 3 left, all ITM: P0 knocks out P1 (20) and P2 (10).
    {
        let mut c = cfg(
            "Ks9d4c7h2s",
            [R0, R1, R2],
            20.0,
            [50.0, 20.0, 10.0],
            "a",
            "a",
        );
        c.tree.add_allin = true;
        c.tree.icm = Some(icm_cfg(&[50.0, 30.0, 20.0], &[]));
        let spot = MwSpot::new(c).unwrap();
        let mw = spot.icm.as_ref().unwrap();
        let node = spot
            .tree
            .nodes
            .iter()
            .find(|n| {
                n.kind == KIND_TERM_SHOWDOWN
                    && n.live == 0b111
                    && n.put[0] > 20.0
                    && n.put[1] > 20.0
                    && n.put[2] > 10.0
            })
            .expect("3-way double-KO showdown node");
        let share = 20.0 / 3.0;
        let root = [50.0 + share, 20.0 + share, 10.0 + share];
        let payouts = [50.0, 30.0, 20.0];
        let start = mw.start_equity();
        let scale = mw.scale();
        let mut cache = crate::multiway::icm::Priced::new();

        let got = mw.values(node, [2, 1, 0], &mut cache);
        let eq = crate::icm::icm_after_hand(&root, &[100.0, 0.0, 0.0], &[], &payouts).0;
        assert_eq!(eq, [50.0, 30.0, 20.0]);
        for p in 0..3 {
            let want = (eq[p] - start[p]) * scale;
            assert!(
                (got[p] - want).abs() < 1e-4,
                "3-left double-KO p{p}: got {} want {want}",
                got[p]
            );
        }
    }
}

#[test]
fn uncalled_micro_layer_never_grants_self_bounty() {
    let payouts = [50.0, 30.0, 20.0];
    let bounties = crate::icm::bounty::Bounties {
        start: 0.0,
        seats: vec![10.0, 10.0, 10.0],
        elsewhere: 0.0,
        paid: 1.0,
    };
    let pool = bounties.pool();
    let share = 10.0 / 3.0;

    // P0 jams 20.0, P1 jams 20.00005, P2 folds. P0 wins the contested 20.0 pot
    // and P1 gets its 0.00005 uncalled excess back (alive, no self-bounty).
    {
        let stacks = [20.0, 20.00005, 50.0];
        let mut c = cfg("Ks9d4c7h2s", [R0, R1, R2], 10.0, stacks, "a", "a");
        c.tree.add_allin = true;
        let mut icm = icm_cfg(&payouts, &[]);
        icm.bounties = Some(bounties.clone());
        c.tree.icm = Some(icm);
        let spot = MwSpot::new(c).unwrap();
        let mw = spot.icm.as_ref().unwrap();
        let node = spot
            .tree
            .nodes
            .iter()
            .find(|n| {
                n.kind == KIND_TERM_SHOWDOWN
                    && n.live == 0b011
                    && n.put[0] > 20.0
                    && n.put[1] > n.put[0]
            })
            .expect("uncalled micro-layer showdown node");
        let root = stacks.map(|s| s + share);
        let chips = 10.0 + stacks.iter().sum::<f64>();
        let after = [50.0, 0.00005, 50.0];
        let eq = crate::icm::icm_after_hand(&root, &after, &[], &payouts).0;
        let start = mw.start_equity();
        let scale = mw.scale();
        let mut cache = crate::multiway::icm::Priced::new();
        let got = mw.values(node, [2, 1, 0], &mut cache);
        for p in 0..3 {
            let want = (eq[p] + pool * after[p] / chips - start[p]) * scale;
            assert!(
                (got[p] - want).abs() < 1e-3,
                "micro-layer alive p{p}: got {} want {want}",
                got[p]
            );
        }
    }

    // Excess smaller than f32 rounding tolerance (1e-5): P1 busts and P0 takes
    // P1's bounty — P1 still never collects its own bounty.
    {
        let stacks = [20.0, 20.00001, 50.0];
        let mut c = cfg("Ks9d4c7h2s", [R0, R1, R2], 10.0, stacks, "a", "a");
        c.tree.add_allin = true;
        let mut icm = icm_cfg(&payouts, &[]);
        icm.bounties = Some(bounties);
        c.tree.icm = Some(icm);
        let spot = MwSpot::new(c).unwrap();
        let mw = spot.icm.as_ref().unwrap();
        let node = spot
            .tree
            .nodes
            .iter()
            .find(|n| {
                n.kind == KIND_TERM_SHOWDOWN
                    && n.live == 0b011
                    && n.put[0] > 20.0
                    && n.put[1] > n.put[0]
            })
            .expect("dust micro-layer showdown node");
        let root = stacks.map(|s| s + share);
        let chips = 10.0 + stacks.iter().sum::<f64>();
        let after = [50.0, 0.0, 50.0];
        let eq = crate::icm::icm_after_hand(&root, &after, &[], &payouts).0;
        let cash = [10.0, 0.0, 0.0];
        let left = pool - 10.0;
        let start = mw.start_equity();
        let scale = mw.scale();
        let mut cache = crate::multiway::icm::Priced::new();
        let got = mw.values(node, [2, 1, 0], &mut cache);
        for p in 0..3 {
            let want = (eq[p] + cash[p] + left * after[p] / chips - start[p]) * scale;
            assert!(
                (got[p] - want).abs() < 1e-3,
                "dust-layer busted p{p}: got {} want {want}",
                got[p]
            );
        }
    }
}

#[test]
fn blocked_turn_combos_have_zero_valid_and_no_eq_or_ev() {
    use super::query::{exploit_view, node_view};
    use crate::{cards::card_from_str, query::PathStep};

    let c = cfg(
        "Ks9d4c",
        ["AA,KK,QQ", "AA,JJ,TT", "AA,99,88"],
        30.0,
        [60.0; 3],
        "50",
        "",
    );
    let (mut s, _) = solve(c, 5, Storage::F32, true, Algorithm::Dcfr);
    s.ensure_symmetric();
    let act = |index| PathStep::Action { index };
    let path = [
        act(0),
        act(0),
        act(0),
        PathStep::Card {
            card: "As".to_string(),
        },
    ];
    let as_card = card_from_str("As").unwrap();

    let view = node_view(&s, &path).unwrap();
    for (p, pl) in view.players.iter().enumerate() {
        let mut saw_blocked = 0;
        let mut saw_live = 0;
        for h in &pl.hands {
            if h.c1 == as_card || h.c2 == as_card {
                saw_blocked += 1;
                assert_eq!(h.valid, 0.0, "p{p} {}: blocked combo valid != 0", h.combo);
                assert!(
                    h.eq.is_none(),
                    "p{p} {}: blocked combo eq {:?}",
                    h.combo,
                    h.eq
                );
                assert!(
                    h.ev.is_none(),
                    "p{p} {}: blocked combo ev {:?}",
                    h.combo,
                    h.ev
                );
            } else {
                saw_live += 1;
                assert!(h.valid > 0.0, "p{p} {}: live combo valid == 0", h.combo);
                assert!(h.eq.is_some(), "p{p} {}: live combo missing eq", h.combo);
                assert!(h.ev.is_some(), "p{p} {}: live combo missing ev", h.combo);
            }
        }
        assert!(
            saw_blocked > 0 && saw_live > 0,
            "p{p}: {saw_blocked}/{saw_live}"
        );
    }

    let ex = exploit_view(&s, &path, 0).unwrap();
    for h in &ex.hands {
        if h.c1 == as_card || h.c2 == as_card {
            assert_eq!(
                h.valid, 0.0,
                "exploit {}: blocked combo valid != 0",
                h.combo
            );
            assert!(
                h.br_ev.is_none(),
                "exploit {}: br_ev {:?}",
                h.combo,
                h.br_ev
            );
            assert!(
                h.cur_ev.is_none(),
                "exploit {}: cur_ev {:?}",
                h.combo,
                h.cur_ev
            );
            assert!(h.gain.is_none(), "exploit {}: gain {:?}", h.combo, h.gain);
        } else {
            assert!(h.valid > 0.0);
            assert!(h.br_ev.is_some() && h.cur_ev.is_some());
        }
    }
}

#[test]
fn zero_compatible_mass_does_not_blow_up_ev() {
    use super::query::{exploit_view, node_view};
    use crate::cards::{card_from_str, card_mask};

    // For P0's AsAh, every P1 and P2 combo avoiding As and Ah shares Ac, so the
    // true compatible mass is 0 while inclusion-exclusion with 0.3/0.7 weights
    // can leave ~1e-15 float dust.
    let c = cfg(
        "2c3d4h5s6c",
        [
            "AsAh:1.0,KsKh:1.0",
            "AsKd:0.3,AhQd:0.3,AcJd:0.3,AcTd:0.3,Ac9d:0.3",
            "AsKc:0.7,AhQc:0.7,Ac8d:0.7,Ac7d:0.7,Ac6d:0.7",
        ],
        30.0,
        [60.0; 3],
        "50",
        "",
    );
    let (s, _) = solve(c, 5, Storage::F32, false, Algorithm::Dcfr);
    let aa_mask = card_mask(card_from_str("As").unwrap()) | card_mask(card_from_str("Ah").unwrap());

    let view = node_view(&s, &[]).unwrap();
    let aa = view.players[0]
        .hands
        .iter()
        .find(|h| (card_mask(h.c1) | card_mask(h.c2)) == aa_mask)
        .expect("AsAh in P0 range");
    assert!(aa.eq.is_none(), "zero-mass AsAh got eq {:?}", aa.eq);
    assert!(aa.ev.is_none(), "zero-mass AsAh got ev {:?}", aa.ev);

    let kk = view.players[0]
        .hands
        .iter()
        .find(|h| (card_mask(h.c1) | card_mask(h.c2)) != aa_mask)
        .expect("KsKh in P0 range");
    assert!(kk.valid > 0.0 && kk.eq.is_some());
    assert!(
        kk.ev
            .is_some_and(|e| e.is_finite() && (-1.0..=31.0).contains(&e)),
        "KsKh ev {:?}",
        kk.ev
    );

    let ex = exploit_view(&s, &[], 0).unwrap();
    let aa_ex = ex
        .hands
        .iter()
        .find(|h| (card_mask(h.c1) | card_mask(h.c2)) == aa_mask)
        .unwrap();
    assert!(aa_ex.br_ev.is_none() && aa_ex.cur_ev.is_none() && aa_ex.gain.is_none());
}

/// A line the others hardly ever play keeps its EVs and equities: they do not
/// depend on how small the chance to get there is.
#[test]
fn a_rarely_played_line_keeps_its_numbers() {
    use super::query::{exploit_view, node_view};

    let view = |weight: &str| {
        let others = [format!("QQ:{weight},AKs:{weight}"), format!("JJ:{weight}")];
        let ranges = ["AA,KK,TT", &others[0], &others[1]];
        let c = cfg("9d4c7h2s2d", ranges, 30.0, [60.0; 3], "50", "");
        let s = MwSolver::new(Arc::new(MwSpot::new(c).unwrap()), Storage::F32);
        let gains = exploit_view(&s, &[], 0).unwrap().hands;
        (node_view(&s, &[]).unwrap(), gains)
    };
    let (often, often_ex) = view("1");
    let (rare, rare_ex) = view("0.0000001");
    for (a, b) in often.players[0].hands.iter().zip(&rare.players[0].hands) {
        assert!(b.valid > 0.0 && b.valid < 1e-9, "{} {}", b.combo, b.valid);
        for (what, a, b) in [("ev", a.ev, b.ev), ("eq", a.eq, b.eq)] {
            let near = a.zip(b).is_some_and(|(a, b)| (a - b).abs() < 1e-3);
            assert!(near, "{what} {a:?} vs {b:?}");
        }
    }
    for (a, b) in often_ex.iter().zip(&rare_ex) {
        let near = a.br_ev.zip(b.br_ev);
        assert!(near.is_some_and(|(a, b)| (a - b).abs() < 1e-3), "{near:?}");
    }
}

#[test]
fn all_in_label_on_non_multiple_of_three_pots() {
    use super::query::node_view;

    for pot in [10.0, 20.0, 50.0, 100.0] {
        let spot = Arc::new(
            MwSpot::new(cfg(
                "Ks9d4c7h2s",
                ["AA,KK", "QQ,JJ", "TT,99"],
                pot,
                [100.0; 3],
                "a",
                "a",
            ))
            .unwrap(),
        );
        let s = MwSolver::new(spot, Storage::F32);
        let view = node_view(&s, &[]).unwrap();
        let jam = view
            .actions
            .iter()
            .find(|a| a.kind == "bet")
            .expect("root all-in bet");
        assert!(
            jam.label.starts_with("All-in"),
            "pot {pot}: expected All-in label, got {:?}",
            jam.label
        );
    }
}
