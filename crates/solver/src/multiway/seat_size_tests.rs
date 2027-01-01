//! A bet and a raise menu per seat, and what a shared menu always built.

use std::{io::Cursor, sync::Arc};

use super::{
    query::node_view,
    save::{check, load, peek, save, save_small},
    tree::{MwRules, MwTree, KIND_ACTION},
    MwSolver, MwSpot, MwSpotConfig, MwTreeConfig, NP,
};
use crate::{
    query::{LockMode, PathStep},
    store::Storage,
    tree::{parse_sizes, Action, StreetSizing},
};

/// The first lines of a save an older GTOpen wrote (a river with one menu).
const OLD_SAVE: &str = concat!(
    "GTOMW1\n",
    r#"{"config":{"board":"Ks9d4c7h2s","ranges":["AA,KQ,QJ,T8s","QQ,99,AK,JTs","KK,TT,AQ,65s"],"#,
    r#""tree":{"starting_pot":30.0,"stacks":[60.0,60.0,60.0],"rake_pct":0.0,"rake_cap":0.0,"#,
    r#""sizing":[[{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]},"#,
    r#"{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]},"#,
    r#"{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]}],"#,
    r#"[{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]},"#,
    r#"{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]},"#,
    r#"{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]}],"#,
    r#"[{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]},"#,
    r#"{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]},"#,
    r#"{"bet":[{"PotPct":50.0},{"PotPct":100.0}],"raise":["AllIn"],"donk":[]}]],"#,
    r#""allin_threshold":0.85,"add_allin":false,"max_raises":2}},"#,
    r#""iteration":12,"algo":"dcfr","exploit_pct_pot":1.5}"#,
    "\n",
);

/// The same menu on every street.
fn menu(bet: &str, raise: &str) -> [StreetSizing; 3] {
    std::array::from_fn(|_| StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: Vec::new(),
    })
}

fn config(board: &str, sizing: [[StreetSizing; 3]; NP]) -> MwSpotConfig {
    let mut tree = MwTreeConfig::uniform(30.0, 60.0, &[], &[]);
    tree.sizing = sizing;
    MwSpotConfig {
        board: board.into(),
        ranges: ["AA,KQ,QJ,T8s", "QQ,99,AK,JTs", "KK,TT,AQ,65s"].map(String::from),
        tree,
        seats: None,
    }
}

fn apart() -> [[StreetSizing; 3]; NP] {
    [menu("50", ""), menu("20 100", "3x"), menu("", "60 a")]
}

fn solver(cfg: MwSpotConfig, storage: Storage, rounds: u32) -> MwSolver {
    let mut s = MwSolver::new(Arc::new(MwSpot::new(cfg).unwrap()), storage);
    (0..rounds).for_each(|_| s.iterate());
    s
}

fn bytes(s: &mut MwSolver) -> Vec<u8> {
    s.ensure_symmetric();
    let mut out = Vec::new();
    save(s, Some(1.5), &mut out).unwrap();
    out
}

/// Where the numbers start: after the magic line and the header line.
fn body(save: &[u8]) -> usize {
    let mut ends = save.iter().enumerate().filter(|&(_, &c)| c == b'\n');
    ends.nth(1).unwrap().0 + 1
}

fn same_play(a: &MwSolver, b: &MwSolver) {
    for (i, n) in a.spot.tree.nodes.iter().enumerate() {
        if n.kind == KIND_ACTION {
            let (x, y) = (a.average_strategy(i as u32), b.average_strategy(i as u32));
            assert!(x.iter().zip(&y).all(|(u, v)| (u - v).abs() < 1e-4));
        }
    }
}

fn text(tree: &MwTree) -> String {
    serde_json::to_string(tree).unwrap()
}

#[test]
fn an_older_save_loads_into_the_tree_it_was_written_for() {
    let shared = std::array::from_fn(|_| menu("50 100", "a"));
    let mut s = solver(config("Ks9d4c7h2s", shared), Storage::F32, 12);
    let new = bytes(&mut s);
    // a shared menu is still written byte for byte as it was, and then the rules
    let rules = serde_json::to_string(&MwRules::NOW).unwrap();
    let rules = format!(",\"rules\":{rules}}}\n");
    let head = String::from_utf8_lossy(&new[..body(&new)]);
    assert_eq!(head.replace(&rules, "}\n"), OLD_SAVE);
    assert_ne!(head, OLD_SAVE);
    let old = [OLD_SAVE.as_bytes(), &new[body(&new)..]].concat();
    let (t, hdr) = load(Cursor::new(&old[..]), Storage::F32).unwrap();
    assert!(hdr.config.tree.shared_sizing().is_some());
    assert_eq!(t.iteration, 12);
    // (by the old rules, which have the same tree for the same stacks)
    let mut tree = t.spot.tree.clone();
    assert_eq!(tree.rules, MwRules::OLD);
    tree.rules = MwRules::NOW;
    assert_eq!(text(&tree), text(&s.spot.tree));
    same_play(&s, &t);
}

#[test]
fn a_shared_menu_is_three_equal_ones() {
    let bets = parse_sizes("33 75").unwrap();
    let raises = parse_sizes("60 a").unwrap();
    let mut shared = config("Ks9d4c7h", Default::default());
    shared.tree = MwTreeConfig::uniform(30.0, 60.0, &bets, &raises);
    let equal = config("Ks9d4c7h", std::array::from_fn(|_| menu("33 75", "60 a")));
    let [a, b] = [shared, equal].map(|c| solver(c, Storage::F32, 6));
    assert_eq!(text(&a.spot.tree), text(&b.spot.tree));
    same_play(&a, &b);
    assert!(a.spot.config.tree.shared_sizing().is_some());
    // one size on one street of one player sets them apart
    let mut t = b.spot.config.tree.clone();
    t.sizing[2][1].raise.pop();
    assert!(t.shared_sizing().is_none());
}

/// Every bet and raise in the tree is one of the sizes of the player who
/// makes it, and every size a player has is used.
#[test]
fn each_seat_has_only_its_own_sizes() {
    let spot = MwSpot::new(config("Ks9d4c7h", apart())).unwrap();
    let tree = &spot.tree;
    let mut seen: [Vec<String>; NP] = Default::default();
    let mut stack = vec![(0u32, [10.0f64; NP])]; // what each had put in as the street began
    while let Some((i, start)) = stack.pop() {
        let n = &tree.nodes[i as usize];
        let put = n.put.map(|x| x as f64);
        for a in 0..n.num_children as usize {
            let next = tree.child(n, a);
            if next != crate::tree::SENTINEL {
                stack.push((next, if n.kind == KIND_ACTION { start } else { put }));
            }
        }
        if n.kind != KIND_ACTION {
            continue;
        }
        let me = n.player as usize;
        let bets: Vec<f64> = (0..NP).map(|p| put[p] - start[p]).collect();
        let hi = (0..NP)
            .filter(|p| n.live & (1 << p) != 0)
            .map(|p| bets[p])
            .fold(0.0, f64::max);
        let all_in = 70.0 - start[me];
        let pot: f64 = put.iter().sum();
        let near = |x: f64, y: f64| (x - y).abs() < 1e-3;
        for a in tree.node_actions(n) {
            let name = match *a {
                // a size over 85% of the stack is an all-in
                Action::Bet(to) if near(to, all_in) => "bet all-in".to_string(),
                Action::Bet(to) => format!("bet {:.0}%", to / pot * 100.0),
                Action::Raise(to) if near(to, all_in) => "raise all-in".to_string(),
                Action::Raise(to) if near(to, hi * 3.0) => "raise 3x".to_string(),
                Action::Raise(to) => {
                    let share = (to - hi) / (pot + hi - bets[me]);
                    format!("raise {:.0}%", share * 100.0)
                }
                _ => continue,
            };
            if !seen[me].contains(&name) {
                seen[me].push(name);
            }
        }
    }
    seen.iter_mut().for_each(|s| s.sort());
    let [first, second, third] = &seen;
    // (the first player's half pot is all that is left after a big turn pot)
    let without_all_in = |s: &[String]| -> Vec<String> {
        let own = s.iter().filter(|x| !x.ends_with("all-in"));
        own.cloned().collect()
    };
    assert_eq!(without_all_in(first), ["bet 50%"]);
    assert!(!first.contains(&"raise all-in".into()), "{first:?}");
    let own = without_all_in(second);
    assert_eq!(own, ["bet 100%", "bet 20%", "raise 3x"]);
    assert_eq!(without_all_in(third), ["raise 60%"]);
    assert!(!third.contains(&"bet all-in".into()), "{third:?}");
    assert!(third.contains(&"raise all-in".into()), "{third:?}");
}

#[test]
fn menus_per_seat_solve_and_survive_a_save_with_locks() {
    for storage in [Storage::F32, Storage::Compressed] {
        let mut s = solver(config("Ks9d4c7h2s", apart()), storage, 250);
        let gap = s.progress(0.0).exploit_pct_pot;
        assert!(gap < 0.5, "{gap}");
        let file = bytes(&mut s);
        assert!(file.starts_with(b"GTOMWF\n"), "older programs refuse it");
        assert!(peek(&file[..]).unwrap().locks.is_empty());
        let (t, _) = load(Cursor::new(&file[..]), storage).unwrap();
        assert_eq!(t.spot.config.tree.sizing[1][2].bet.len(), 2);
        assert_eq!(text(&t.spot.tree), text(&s.spot.tree));
        same_play(&s, &t);

        // and with a lock on the second player's own sizes
        let at = [PathStep::Action { index: 0 }];
        let freqs = vec![0.2, 0.3, 0.5];
        s.record_lock_edit(|s| {
            s.lock_node(&at, LockMode::Range { freqs }, "at".into())?;
            Ok(((), "Lock".into()))
        })
        .unwrap();
        s.restart_after_locks();
        (0..30).for_each(|_| s.iterate());
        let file = bytes(&mut s);
        assert!(file.starts_with(b"GTOMWF\n"));
        let (t, _) = load(Cursor::new(&file[..]), storage).unwrap();
        assert_eq!(t.locks, s.locks);
        let v = node_view(&t, &at).unwrap();
        assert!(v.locked);
        assert_eq!(v.actions.len(), 3);
        same_play(&s, &t);

        // a small save keeps both
        let mut small = Vec::new();
        save_small(&s, Some(1.5), &mut small).unwrap();
        assert!(small.starts_with(b"GTOMWP\n"), "older programs refuse it");
        check(Cursor::new(&small[..]), None).unwrap();
        let (t, _) = load(Cursor::new(&small[..]), storage).unwrap();
        assert_eq!(text(&t.spot.tree), text(&s.spot.tree));
        assert_eq!(t.locks, s.locks);
        let gap = |s: &mut MwSolver| s.progress(0.0).exploit_pct_pot;
        let (mut s, mut t) = (s, t);
        assert!((gap(&mut s) - gap(&mut t)).abs() < 0.02);
    }
}
