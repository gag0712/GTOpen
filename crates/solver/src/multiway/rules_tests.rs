//! The rules a tree is built by (`MwRules`): what they say, and that a save
//! and what is solved on from it keep those of their tree.

use std::{io::Cursor, sync::Arc};

use super::*;
use crate::{
    multiway::{save, MwSolver, MwSpot, MwSpotConfig},
    query::PathStep,
    store::Storage,
    tree::parse_sizes,
};

/// A river with 10 in the pot and the same sizes for all three.
fn river(stacks: [f64; NP], bets: &str, raises: &str, max_raises: u8) -> MwTreeConfig {
    let sizes = |text| parse_sizes(text).unwrap();
    MwTreeConfig {
        stacks,
        max_raises,
        allin_threshold: 0.67,
        ..MwTreeConfig::uniform(10.0, 1.0, &sizes(bets), &sizes(raises))
    }
}

fn built(rules: MwRules, cfg: &MwTreeConfig, street: u8) -> MwTree {
    let board = (1 << (street + 3)) - 1;
    MwTreeBuilder::build_by(rules, cfg, board, street, [1; NP], None).unwrap()
}

/// "check", "bet 10", "raise 22.5".
fn said(a: &Action) -> String {
    let to = |x: f64| (x * 100.0).round() / 100.0;
    match *a {
        Action::Fold => "fold".into(),
        Action::Check => "check".into(),
        Action::Call(_) => "call".into(),
        Action::Bet(x) => format!("bet {}", to(x)),
        Action::Raise(x) => format!("raise {}", to(x)),
    }
}

/// What the player to act can do after `line` on the first street.
fn after(tree: &MwTree, line: &[&str]) -> Vec<String> {
    let can = |node: &MwNode| -> Vec<String> { tree.node_actions(node).iter().map(said).collect() };
    let mut node = &tree.nodes[0];
    for step in line {
        let at = can(node).iter().position(|a| a == step);
        let at = at.unwrap_or_else(|| panic!("no {step:?} in {line:?}: {:?}", can(node)));
        node = &tree.nodes[tree.child(node, at) as usize];
    }
    assert_eq!(node.kind, KIND_ACTION, "{line:?}");
    can(node)
}

/// Every node with what can be done there.
fn text(tree: &MwTree) -> Vec<String> {
    let nodes = tree.nodes.iter();
    nodes
        .map(|n| match n.kind {
            KIND_ACTION => format!("{} of {:?}: {:?}", n.player, n.put, tree.node_actions(n)),
            kind => format!("{kind} of {:?}", n.put),
        })
        .collect()
}

/// The big stack's bet of 19.5 is all that the two others have but for half a
/// chip.
#[test]
fn the_threshold_goes_by_what_can_be_won_or_lost() {
    let cfg = river([100.0, 20.0, 20.0], "195", "40", 1);
    let [now, old] = [MwRules::NOW, MwRules::OLD].map(|rules| built(rules, &cfg, 2));
    assert_eq!(after(&now, &[]), ["check", "bet 20"]);
    assert_eq!(after(&old, &[]), ["check", "bet 19.5"]);

    // a raise goes by it too: to 15 of the 20 the others have
    let cfg = river([100.0, 20.0, 20.0], "50", "40", 1);
    let [now, old] = [MwRules::NOW, MwRules::OLD].map(|rules| built(rules, &cfg, 2));
    let line = ["check", "bet 5", "call"];
    assert_eq!(after(&now, &line), ["fold", "call", "raise 20"]);
    assert_eq!(after(&old, &line), ["fold", "call", "raise 15"]);
    // and the short stacks are where they were: 13 of their 20 is a bet
    let cfg = river([100.0, 20.0, 20.0], "130", "", 1);
    for rules in [MwRules::NOW, MwRules::OLD] {
        assert_eq!(
            after(&built(rules, &cfg, 2), &["check"]),
            ["check", "bet 13"]
        );
    }

    // the one other who has more counts as long as they are in
    let cfg = river([100.0, 20.0, 60.0], "195", "60", 1);
    let now = built(MwRules::NOW, &cfg, 2);
    assert_eq!(after(&now, &[]), ["check", "bet 19.5"]);
    // (when the third folds to 6 on the turn, a bet of 13.2 on the river is most
    // of the 14 that the second has left)
    let cfg = river([100.0, 20.0, 60.0], "60", "", 1);
    let now = built(MwRules::NOW, &cfg, 1);
    let river = |folds: usize| {
        let steps = [1, 1, folds, 51]; // bet, call, fold or call, a card
        let to = |idx, step| now.child(&now.nodes[idx as usize], step);
        &now.nodes[steps.into_iter().fold(0, to) as usize]
    };
    let can = |node| -> Vec<String> { now.node_actions(node).iter().map(said).collect() };
    assert_eq!(can(river(0)), ["check", "bet 14"]);
    assert_eq!(can(river(1)), ["check", "bet 16.8"]);
}

/// Over a bet of 10 an all-in of 12 is no full raise.
#[test]
fn a_short_all_in_does_not_give_the_raise_back() {
    let cfg = river([100.0, 12.0, 100.0], "100", "50", 4);
    let [now, old] = [MwRules::NOW, MwRules::OLD].map(|rules| built(rules, &cfg, 2));
    let line = ["bet 10", "raise 12", "call"];
    assert_eq!(after(&now, &line), ["fold", "call"]);
    // (half of a pot of 46 over the 12)
    assert_eq!(after(&old, &line), ["fold", "call", "raise 35"]);

    // who has not acted may raise over it, by 10 at least, and that gives the
    // first player the raise back
    let line = ["bet 10", "raise 12"];
    let raises = |tree: &MwTree| after(tree, &line)[2].clone();
    assert_eq!(raises(&now), "raise 34");
    assert_eq!(raises(&now), raises(&old));
    let line = ["bet 10", "raise 12", "raise 34"];
    assert_eq!(after(&now, &line).len(), 3);
    // a check has acted too, and a bet is more than a raise
    let line = ["check", "bet 12", "call"];
    assert_eq!(after(&now, &line).len(), 3);
    // and an all-in of a full raise gives it back
    let cfg = river([100.0, 20.0, 100.0], "100", "50", 4);
    let line = ["bet 10", "raise 20", "call"];
    assert_eq!(after(&built(MwRules::NOW, &cfg, 2), &line).len(), 3);
}

/// What counts is how much was raised since a player's own last action: after
/// a bet of 4, a raise to 12 and an all-in of 15 the bettor faces 11 more, a
/// full raise, and the raiser 3.
#[test]
fn the_raises_since_the_last_action_add_up() {
    let mut cfg = river([100.0, 100.0, 15.0], "40", "3x", 4);
    cfg.sizing[2][2].raise = parse_sizes("a").unwrap();
    let now = built(MwRules::NOW, &cfg, 2);
    let line = ["bet 4", "raise 12", "raise 15"];
    assert_eq!(after(&now, &line), ["fold", "call", "raise 45"]);
    let line = ["bet 4", "raise 12", "raise 15", "call"];
    assert_eq!(after(&now, &line), ["fold", "call"]);

    // Two all-ins that are a full raise together. The betting is open again,
    // though with three players nobody is left to raise.
    for (stacks, open) in [([16.0, 22.0], true), ([14.0, 18.0], false)] {
        let cfg = river([100.0, stacks[0], stacks[1]], "100", "50", 4);
        let rules = MwTreeBuilder::new(MwRules::NOW, &cfg, 0, [0; NP], None);
        let mut st = St::first(&cfg, 2);
        for to in [
            Action::Bet(10.0),
            Action::Raise(stacks[0]),
            Action::Raise(stacks[1]),
        ] {
            assert!(rules.reopened(&st), "nobody has acted before");
            st = rules.after(&st, to).0;
        }
        assert_eq!((st.to_act, rules.reopened(&st)), (0, open), "{stacks:?}");
        let can = [Action::Fold, Action::Call(stacks[1])];
        assert_eq!(rules.legal_actions(&st, None), can);
    }
}

/// Numbers without order, the same every time.
struct Dice(u64);

impl Dice {
    fn of<T: Copy>(&mut self, list: &[T]) -> T {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        list[(self.0 >> 20) as usize % list.len()]
    }

    fn game(&mut self, same_stacks: bool) -> MwTreeConfig {
        let mut stacks = [0.0; NP].map(|_| self.of(&[2.0, 7.0, 12.0, 21.0, 34.0, 55.0, 90.0]));
        if same_stacks {
            stacks = [stacks[0]; NP];
        }
        let bets = ["40", "100", "195", "50 a", "33 80"];
        let raises = ["", "50", "a", "2.2x", "40 110"];
        let mut cfg = river(stacks, "", "", self.of(&[1, 2, 3, 4]));
        for seat in &mut cfg.sizing {
            for street in seat {
                street.bet = parse_sizes(self.of(&bets)).unwrap();
                street.raise = parse_sizes(self.of(&raises)).unwrap();
            }
        }
        cfg.allin_threshold = self.of(&[0.5, 0.67, 0.85, 1.0]);
        cfg.add_allin = self.of(&[false, false, true]);
        cfg
    }
}

/// The money and the raises of a street, kept apart from the builder's.
#[derive(Clone)]
struct Table {
    left: [f64; NP],
    bet: [f64; NP],
    folded: [bool; NP],
    raises: Vec<f64>,
    /// How many of `raises` each player had seen at their last action.
    seen: [Option<usize>; NP],
}

/// Follows every line of the first street and sees that no bet of most of what
/// is at stake is left short of all-in, and that a raise is there just when
/// the rules of poker allow one.
fn keeps_the_rules(cfg: &MwTreeConfig, tree: &MwTree, idx: u32, table: &Table) -> [usize; 2] {
    let node = &tree.nodes[idx as usize];
    if node.kind != KIND_ACTION {
        return [0, 0];
    }
    let me = node.player as usize;
    let in_play = |p: usize| p != me && !table.folded[p];
    let most = |p: usize| table.bet[p] + table.left[p];
    let others = (0..NP)
        .filter(|&p| in_play(p))
        .map(most)
        .fold(0.0, f64::max);
    let stake = most(me).min(others);
    let high = table.bet.iter().copied().fold(0.0, f64::max);
    let actions = tree.node_actions(node);
    let mut met = [0, 0];

    // since the last action of the player, against the largest of the street
    let since: Option<f64> = table.seen[me].map(|n| table.raises[n..].iter().sum());
    let full = table.raises.iter().copied().fold(0.0, f64::max);
    let short = since.is_some_and(|since| since < full - 1e-6);
    let times = table.raises.len().saturating_sub(1);
    let chips = stake > high + 1e-6 && (0..NP).any(|p| in_play(p) && table.left[p] > 1e-6);
    let sizes = &cfg.sizing[me][tree.root_street as usize].raise;
    let may = chips && times < cfg.max_raises as usize && (!sizes.is_empty() || cfg.add_allin);
    if high > 0.0 {
        let raise = actions.iter().any(|a| matches!(a, Action::Raise(_)));
        assert_eq!(raise, may && !short, "{cfg:?}\n{table:?}");
        met[0] = (may && short) as usize;
    }
    for (i, a) in actions.iter().enumerate() {
        let mut t = table.clone();
        let mut puts = |to: f64| {
            t.left[me] -= to - t.bet[me];
            t.bet[me] = to;
        };
        match *a {
            Action::Fold => t.folded[me] = true,
            Action::Check => {}
            Action::Call(to) => puts(to),
            Action::Bet(to) | Action::Raise(to) => {
                let all_in = to > stake - 1e-6;
                assert!(to <= stake + 1e-6, "{cfg:?}\n{table:?}");
                assert!(
                    all_in || to < cfg.allin_threshold * stake,
                    "{to} of {stake}: {cfg:?}\n{table:?}"
                );
                met[1] += (all_in && most(me) > stake + 1e-6) as usize;
                puts(to);
                t.raises.push(to - high);
            }
        }
        t.seen[me] = Some(t.raises.len());
        let more = keeps_the_rules(cfg, tree, tree.child(node, i), &t);
        met = [met[0] + more[0], met[1] + more[1]];
    }
    met
}

impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Table { left, bet, .. } = self;
        write!(f, "left {left:?}, bets {bet:?}, raises {:?}", self.raises)
    }
}

#[test]
fn every_line_keeps_the_rules_of_poker() {
    let mut dice = Dice(0x9E3779B97F4A7C15);
    let mut met = [0, 0];
    for _ in 0..400 {
        let cfg = dice.game(false);
        let tree = built(MwRules::NOW, &cfg, 2);
        let table = Table {
            left: cfg.stacks,
            bet: [0.0; NP],
            folded: [false; NP],
            raises: Vec::new(),
            seen: [None; NP],
        };
        let more = keeps_the_rules(&cfg, &tree, 0, &table);
        met = [met[0] + more[0], met[1] + more[1]];
    }
    // (enough of both to say something)
    assert!(met.iter().all(|&n| n > 100), "{met:?}");
}

/// Where all have the same stacks nothing has changed, so an older GTOpen may
/// read a save of it (`save::older_builds`).
#[test]
fn same_stacks_have_the_tree_they_had() {
    let mut dice = Dice(0xD1B54A32D192ED03);
    let mut other = 0;
    for i in 0..200 {
        let cfg = dice.game(i % 2 == 0);
        let street = if i % 8 < 2 { 1 } else { 2 };
        let [now, old] = [MwRules::NOW, MwRules::OLD].map(|rules| built(rules, &cfg, street));
        let same = text(&now) == text(&old);
        assert!(same || i % 2 == 1, "{cfg:?}");
        other += !same as u32;
    }
    assert!(other > 30, "{other}");
}

// ----- saves -----

fn spot(cfg: MwTreeConfig) -> MwSpotConfig {
    MwSpotConfig {
        board: "Ks9d4c7h2s".into(),
        ranges: ["KK,JTs,A5s", "QQ,AJs,T9s", "99,KQs,65s"].map(String::from),
        tree: cfg,
        seats: None,
    }
}

fn written(s: &MwSolver, small: bool) -> Vec<u8> {
    let mut file = Vec::new();
    match small {
        true => save::save_small(s, None, &mut file),
        false => save::save(s, None, &mut file),
    }
    .unwrap();
    file
}

fn opened(file: &[u8]) -> (MwSolver, save::MwSaveHeader) {
    save::check(Cursor::new(file), None).unwrap();
    save::load(Cursor::new(file), Storage::F32).unwrap()
}

fn magic(file: &[u8]) -> &str {
    std::str::from_utf8(&file[..6]).unwrap()
}

/// Two rivers as 1.118.1 saved them, one of each kind, after 200 rounds. In
/// the first both rules have changed the tree. In the second the big stack's
/// bet is 19.5 where today's is 20, with as many decisions and numbers: only
/// the header can tell, and one that names no rules is from then.
#[test]
fn a_save_from_before_opens_on_the_tree_it_was_solved_on() {
    let cases = [
        (
            &include_bytes!("../../tests/fixtures/small_save_three_own_stack.bin")[..],
            true,
            ["check", "bet 10", "bet 30"].as_slice(),
            112,
            [0.45310598809947766, -1.1937030636460466, 0.7405970212061521],
            [0.85025364, 0.7580503],
        ),
        (
            &include_bytes!("../../tests/fixtures/full_save_three_own_stack.bin")[..],
            false,
            ["check", "bet 19.5"].as_slice(),
            25,
            [0.49098870693108976, -1.2781485460649076, 0.7871597739253176],
            [0.57853854, 0.9792122],
        ),
    ];
    for (file, small, root, nodes, evs, play) in cases {
        let (s, hdr) = opened(file);
        assert!(hdr.rules.is_none());
        assert_eq!(s.spot.tree.rules, MwRules::OLD);
        assert_eq!(after(&s.spot.tree, &[]), root);
        assert_eq!(s.spot.tree.nodes.len(), nodes);
        let now = MwSpot::new(s.spot.config.clone()).unwrap();
        assert_ne!(text(&now.tree), text(&s.spot.tree));
        assert_eq!(now.tree.nodes.len() == nodes, !small);

        // how far from the best it was, what it was worth and the first hands'
        // play, to what a small save rounds
        let near = if small { 2e-3 } else { 1e-6 };
        let p = s.progress(0.0);
        let was = hdr.exploit_pct_pot.unwrap();
        assert!((p.exploit_pct_pot - was).abs() < near, "{p:?}, was {was}");
        for (a, b) in p.evs.iter().zip(evs) {
            assert!((a - b).abs() < near, "{p:?}, was {evs:?}");
        }
        for (a, b) in s.average_strategy(0).iter().zip(play) {
            assert!((a - b).abs() < near as f32, "{a}, was {b}");
        }

        // saved again it says what it is, and in full an older GTOpen may still
        // read it
        for small in [true, false] {
            let again = written(&s, small);
            assert_eq!(magic(&again), if small { "GTOMWP" } else { "GTOMW1" });
            let (t, hdr) = opened(&again);
            assert_eq!(hdr.rules, Some(MwRules::OLD));
            assert_eq!(text(&t.spot.tree), text(&s.spot.tree));
        }

        // and what is solved on from a decision is that tree's, not today's
        let bet = [PathStep::Action { index: 1 }];
        let from = s.branch_at(&bet).unwrap().spot(None, None).unwrap().tree;
        assert_eq!(from.rules, MwRules::OLD);
        let at = s.spot.tree.child(&s.spot.tree.nodes[0], 1) as usize;
        assert_eq!(
            text(&from)[..],
            text(&s.spot.tree)[at..][..from.nodes.len()]
        );
    }
}

/// A new save names its rules. An older GTOpen knows no name for them: where
/// it would build another tree, the first line of a full one keeps it from
/// reading on. (It knows no small one of today.)
#[test]
fn a_new_save_opens_on_its_own_tree() {
    let covers = river([100.0, 12.0, 40.0], "100 300", "60", 3);
    let same = river([40.0; NP], "100 300", "60", 3);
    for (cfg, magics) in [(covers, ["GTOMWP", "GTOMWF"]), (same, ["GTOMWP", "GTOMW1"])] {
        let mut s = MwSolver::new(Arc::new(MwSpot::new(spot(cfg)).unwrap()), Storage::F32);
        for _ in 0..50 {
            s.iterate();
        }
        s.ensure_symmetric();
        for (small, first) in [true, false].into_iter().zip(magics) {
            let file = written(&s, small);
            assert_eq!(magic(&file), first);
            let (t, hdr) = opened(&file);
            assert_eq!(hdr.rules, Some(MwRules::NOW));
            assert_eq!(t.spot.tree.rules, MwRules::NOW);
            assert_eq!(text(&t.spot.tree), text(&s.spot.tree));
            let near = if small { 0.02 } else { 0.0 };
            for (i, n) in s.spot.tree.nodes.iter().enumerate() {
                if n.kind == KIND_ACTION {
                    let [a, b] = [&s, &t].map(|s| s.average_strategy(i as u32));
                    let mut pairs = a.iter().zip(&b);
                    assert!(pairs.all(|(a, b)| (a - b).abs() <= near), "{a:?} {b:?}");
                }
            }

            // a rule this GTOpen does not know: it cannot tell what the tree is
            let head = String::from_utf8_lossy(&file[..file.len().min(4000)]).into_owned();
            let other = head.replacen("\"rules\":{", "\"rules\":{\"half_raise_reopens\":true,", 1);
            assert_ne!(head, other);
            let err = save::peek(other.as_bytes()).err().unwrap();
            assert!(err.contains("half_raise_reopens"), "{err}");
        }
    }
}

/// A save as the original GTOpen writes it: what it says of the rules of its
/// tree is in the config, and it has no line of its own for a full one.
fn as_the_original(file: &[u8], says: &[(&str, Option<bool>)]) -> Vec<u8> {
    let first = match magic(file) {
        "GTOMWP" => "GTOMWP",
        _ => "GTOMW1",
    };
    let mut lines = file.splitn(3, |&b| b == b'\n').skip(1);
    let (header, numbers) = (lines.next().unwrap(), lines.next().unwrap());
    let mut header: serde_json::Value = serde_json::from_slice(header).unwrap();
    header.as_object_mut().unwrap().remove("rules").unwrap();
    for (switch, on) in says {
        if let Some(on) = *on {
            header["config"]["tree"][switch] = on.into();
        }
    }
    [format!("{first}\n{header}\n").as_bytes(), numbers].concat()
}

/// A save of the original GTOpen says in the config which rules its tree has,
/// from its 1.74.2 on (small ones came with its 1.87.0), and is taken at its
/// word: where both trees are of one size nothing else could tell.
#[test]
fn the_original_says_which_tree_its_save_has() {
    let cases = [
        (river([100.0, 20.0, 20.0], "195", "", 1), true),
        (river([100.0, 12.0, 40.0], "100 300", "60", 3), false),
        (river([40.0; NP], "100 300", "60", 3), true),
    ];
    for ((cfg, one_size), small) in cases.iter().flat_map(|case| [(case, false), (case, true)]) {
        let spot = MwSpot::new(spot(cfg.clone())).unwrap();
        let s = MwSolver::new(Arc::new(spot), Storage::F32);
        let file = written(&s, small);
        let theirs = |old| as_the_original(&file, &[("old_unequal_stacks", old)]);
        let (t, hdr) = opened(&theirs(Some(false)));
        assert!(hdr.rules.is_none());
        assert_eq!(t.spot.tree.rules, MwRules::NOW);
        assert_eq!(text(&t.spot.tree), text(&s.spot.tree));
        assert_eq!(magic(&written(&t, small)), magic(&file));

        let old = MwSpot::of_save(&s.spot.config, &[MwRules::OLD], None, |_| true);
        let old = old.unwrap().unwrap().tree;
        let size = |tree: &MwTree| tree.data_size.iter().sum::<u64>();
        assert_eq!(size(&old) == size(&s.spot.tree), *one_size);
        for says in [Some(true), None] {
            let file = theirs(says);
            match one_size {
                true => assert_eq!(text(&opened(&file).0.spot.tree), text(&old)),
                false => assert!(save::check(Cursor::new(&file), None).is_err()),
            }
        }
    }
}

/// From its 1.83.1 on it also says whether "no chips left" grows with the
/// amounts. In this river in tournament chips the fixed limit leaves a raise
/// over an all-in, of what a rounding error left. A save that does not say goes
/// by the tree it fits.
#[test]
fn the_original_says_how_few_chips_are_none() {
    let chips = &include_bytes!("../../tests/fixtures/full_save_three_chips.bin")[..];
    let config = save::peek(chips).unwrap().config;
    let [fixed, growing] = [MwRules::NOW.with_fixed_limit(), MwRules::NOW].map(|rules| {
        let spot = MwSpot::of_save(&config, &[rules], None, |_| true);
        let s = MwSolver::new(Arc::new(spot.unwrap().unwrap()), Storage::F32);
        let files = [false, true].map(|small| written(&s, small));
        (rules, s.spot.tree.nodes.len(), files)
    });
    assert!(fixed.1 > growing.1);
    for (which, (rules, nodes, files)) in [(true, &fixed), (false, &growing)] {
        for file in files {
            let theirs = |limit| {
                let old = [
                    ("old_unequal_stacks", Some(false)),
                    ("old_chip_limit", limit),
                ];
                as_the_original(file, &old)
            };
            for says in [Some(which), None] {
                let tree = &opened(&theirs(says)).0.spot.tree;
                assert_eq!((tree.rules, tree.nodes.len()), (*rules, *nodes), "{says:?}");
            }
            let wrong = theirs(Some(!which));
            assert!(save::check(Cursor::new(&wrong), None).is_err());
        }
    }
}

/// Solving on from after a short all-in: who had bet before it still may not
/// raise.
#[test]
fn a_branch_knows_who_has_acted_before_it() {
    let cfg = river([100.0, 12.0, 100.0], "100", "50", 4);
    let mut s = MwSolver::new(Arc::new(MwSpot::new(spot(cfg)).unwrap()), Storage::F32);
    s.iterate();
    s.ensure_symmetric();
    let path = [1, 2].map(|index| PathStep::Action { index }); // bet 10, raise 12
    let from = s.branch_at(&path).unwrap().spot(None, None).unwrap().tree;
    assert_eq!(after(&from, &[]), ["fold", "call", "raise 34"]);
    assert_eq!(after(&from, &["call"]), ["fold", "call"]);
    assert_eq!(after(&from, &["raise 34"]).len(), 3);
}
