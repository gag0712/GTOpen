//! The betting of a tree is played out for one card of each deal and copied for
//! the others, and all of them share its menus (from the original GTOpen, pull
//! request 644). The fingerprints are those of 9ccd5e3af, which played it out
//! for every card. They go by what a node says, not by where its menu lies.
use std::{mem::size_of, sync::Arc};

use solver::{
    card_mask, combo_from_index, combo_index,
    evaluator::evaluate7,
    multiway::{
        game::MwRiverEval,
        save::{load, save},
        tree::{MwNode, MwRules, MwTree, MwTreeBuilder, KIND_ACTION, KIND_CHANCE, KIND_TERM_FOLD},
        MwSolver, MwSpot, MwSpotConfig, MwTreeConfig,
    },
    parse_sizes,
    tree::{Action, SENTINEL},
    BetSize, PathStep, Storage, NUM_COMBOS,
};

fn fixture(street: u8) -> MwSpotConfig {
    let mut tree = MwTreeConfig::uniform(10.0, 100.0, &[], &[]);
    tree.stacks = [100.0, 12.0, 80.0];
    tree.rake_pct = 0.05;
    tree.rake_cap = 3.0;
    tree.sizing[0][0].bet = vec![BetSize::AllIn];
    tree.sizing[1][1].bet = parse_sizes("40 a").unwrap();
    tree.sizing[2][1].raise = parse_sizes("2.5x a300").unwrap();
    tree.sizing[0][2].bet = parse_sizes("100 e").unwrap();
    tree.sizing[1][2].raise = parse_sizes("60").unwrap();
    tree.sizing[2][2].bet = parse_sizes("33 33.0000001").unwrap();
    tree.add_allin = street == 2;
    MwSpotConfig {
        board: ["2c7sAh", "2c7sAh5d", "2c7sAh5dTc"][street as usize].into(),
        ranges: ["QQ,AKs", "KK", "JJ,QTs"].map(String::from),
        seats: None,
        tree,
    }
}

/// `fixture` as `rules` have it.
fn spot(street: u8, rules: MwRules) -> MwSpot {
    let spot = MwSpot::of_save(&fixture(street), &[rules], None, |_| true);
    spot.unwrap().unwrap()
}

fn same(what: &str, got: u64, expected: u64) {
    assert_eq!(got, expected, "{what}: {got:#018x}");
}

// A stable word-at-a-time digest. Floats by their bits, signed zero included.
fn tree_hash(tree: &MwTree) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let mut add = |word: u64| hash = (hash ^ word).wrapping_mul(0x100000001b3);
    add(tree.root_street as u64);
    for x in tree.data_size {
        add(x);
    }
    for n in &tree.nodes {
        // Who folded last stands here only (`walk` looks at it): without it the
        // fingerprints are the original's own.
        let player = if n.kind == KIND_TERM_FOLD {
            0
        } else {
            n.player
        };
        add(u64::from_le_bytes([
            n.kind,
            player,
            n.street,
            n.num_children,
            n.live,
            0,
            0,
            0,
        ]));
        add(n.children_start as u64);
        add(n.data_offset);
        for x in n.put {
            add(x.to_bits().into());
        }
        if n.kind == KIND_ACTION {
            for a in tree.node_actions(n) {
                let (tag, to) = match *a {
                    Action::Fold => (0, 0.0),
                    Action::Check => (1, 0.0),
                    Action::Call(x) => (2, x),
                    Action::Bet(x) => (3, x),
                    Action::Raise(x) => (4, x),
                };
                add(tag);
                add(to.to_bits());
            }
        }
    }
    for &x in &tree.children {
        add(x.into());
    }
    hash
}

fn payoff_hash(spot: &MwSpot) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for node in &spot.tree.nodes {
        if node.num_children == 0 {
            for p in 0..3 {
                for x in spot.payoff_table(node, p).into_iter().flatten() {
                    hash = (hash ^ x.to_bits()).wrapping_mul(0x100000001b3);
                }
            }
        }
    }
    hash
}

// Goes through every slot in the order of the deals, with the cards that cannot
// come any more. The index right after the branch.
fn walk(tree: &MwTree, idx: u32, mask: u64, hands: [usize; 3], offsets: &mut [u64; 3]) -> u32 {
    let n = &tree.nodes[idx as usize];
    if n.kind == KIND_ACTION {
        let p = n.player as usize;
        assert_eq!(n.data_offset, offsets[p]);
        offsets[p] += n.num_children as u64 * hands[p] as u64;
    } else {
        assert_eq!(n.data_offset, 0);
    }
    let mut next = idx + 1;
    for slot in 0..n.num_children as usize {
        let kid = tree.child(n, slot);
        let mut dealt = mask;
        if n.kind == KIND_CHANCE {
            let bit = 1u64 << slot;
            if mask & bit != 0 {
                assert_eq!(kid, SENTINEL);
                continue;
            }
            dealt |= bit;
        }
        assert_eq!(kid, next);
        let end = &tree.nodes[kid as usize];
        if end.kind == KIND_TERM_FOLD {
            assert_eq!(tree.node_actions(n)[slot], Action::Fold);
            assert_eq!(end.player, n.player);
        }
        next = walk(tree, kid, dealt, hands, offsets);
    }
    next
}

#[test]
fn every_node_menu_offset_and_payoff_matches_the_original() {
    for (street, rules, tree, payoff) in [
        (0, MwRules::NOW, 0x44dc1e5cd3fe34dc, 0x3f2cca8f201c2371),
        (1, MwRules::NOW, 0x7ef3ff5fccf71590, 0x0583476f3a5420a3),
        (1, MwRules::OLD, 0x7ef3ff5fccf71590, 0x0583476f3a5420a3),
        (2, MwRules::NOW, 0x5d788a0134fe9e3c, 0xe593bf054172b51b),
        (2, MwRules::OLD, 0xfe3cf6729a4b40f9, 0xfdcd06c73c3dfd9b),
    ] {
        let spot = spot(street, rules);
        let t = &spot.tree;
        let what = format!("street {street}, {rules:?}");
        same(&format!("tree, {what}"), tree_hash(t), tree);
        same(&format!("payoffs, {what}"), payoff_hash(&spot), payoff);
        let mut offsets = [0; 3];
        let hands = spot.hands.each_ref().map(Vec::len);
        let end = walk(t, 0, spot.board_mask, hands, &mut offsets);
        assert_eq!(end as usize, t.nodes.len());
        assert_eq!(offsets, t.data_size);
        if rules == MwRules::NOW {
            let size = MwSpot::measure(&fixture(street), None).unwrap();
            assert_eq!(size.nodes, t.nodes.len() as u64);
            assert_eq!(size.entries, t.data_size.iter().sum::<u64>());
            let new = MwSpot::new(fixture(street)).unwrap();
            assert_eq!(tree_hash(&new.tree), tree_hash(t));
        }
        if street < 2 {
            let decisions = spot.num_action_nodes();
            assert!(t.actions.len() * 10 < decisions);
            let reserved = t.nodes.capacity() * size_of::<MwNode>()
                + t.children.capacity() * size_of::<u32>()
                + t.actions.capacity() * size_of::<Action>();
            assert_eq!(t.bytes(), reserved as u64);
        }
    }
}

#[test]
fn menu_work_is_independent_of_the_number_of_runouts() {
    // Two cards left in the deck are enough for every line of the betting, and
    // a whole deck has the very same menus.
    let cfg = MwTreeConfig::uniform(30.0, 90.0, &[BetSize::PotPct(50.0)], &[]);
    let build = |mask| MwTreeBuilder::build(&cfg, mask, 0, [3, 7, 11], None).unwrap();
    let tiny = build((1u64 << 50) - 1);
    let full = build(7);
    assert!(full.nodes.len() > 500 * tiny.nodes.len());
    assert_eq!(tiny.actions, full.actions);
    let levels = MwTreeBuilder::measure(&cfg, 7, 0, [1; 3], None).unwrap();
    assert_eq!(
        full.actions.len() as u64,
        levels.iter().map(|l| l.1).sum::<u64>()
    );
}

#[test]
fn budget_checks_include_omitted_copies_but_exclude_trailing_terminals() {
    for street in 0..=2 {
        let cfg = fixture(street).tree;
        let mask = (1 << (street + 3)) - 1;
        let build = |cap| MwTreeBuilder::build(&cfg, mask, street, [1, 2, 3], cap);
        let tree = build(None).unwrap();
        let last = tree
            .nodes
            .iter()
            .rposition(|n| n.kind == KIND_ACTION || n.kind == KIND_CHANCE)
            .unwrap();
        assert!(last + 1 < tree.nodes.len());
        for cap in [0, 1, last / 2, last] {
            let e = build(Some(cap)).unwrap_err();
            assert_eq!(
                e,
                format!(
                    "tree too large: over the budget of {cap} nodes; \
                     reduce sizes, raises or streets"
                )
            );
        }
        assert_eq!(tree_hash(&build(Some(last + 1)).unwrap()), tree_hash(&tree));
    }
}

/// A branch is built from where the solve's own tree is: before a deal, after
/// one, and after a fold.
#[test]
fn resizing_builds_the_same_branch() {
    let s = MwSolver::new(Arc::new(spot(1, MwRules::NOW)), Storage::F32);
    let act = |index| PathStep::Action { index };
    let ten = PathStep::Card { card: "Tc".into() };
    for (what, path, own, sized) in [
        (
            "before a deal",
            vec![act(0)],
            0x9d9f8ceae790fe1b,
            0x595903c8d454fd7b,
        ),
        (
            "after a deal",
            vec![act(0), act(0), act(0), ten],
            0x37bf9e11d3afdff2,
            0x0c47aa64f652df98,
        ),
        (
            "after a fold",
            vec![act(0), act(1), act(0)],
            0xe89fe5dc627717d5,
            0xe85e6b98db39017c,
        ),
    ] {
        let branch = s.branch_at(&path).unwrap();
        let hash = |sizes| tree_hash(&branch.spot(sizes, None).unwrap().tree);
        same(what, hash(None), own);
        let sizes = [BetSize::PotPct(25.0), BetSize::AllIn];
        same(&format!("{what}, sizes"), hash(Some(&sizes)), sized);
    }
}

fn check_ranks(spot: &MwSpot, board: &[u8], eval: &MwRiverEval) {
    let mut cards = board.to_vec();
    let mask = board.iter().fold(0u64, |m, &c| m | card_mask(c));
    let mut rank = vec![0; NUM_COMBOS];
    for (i, r) in rank.iter_mut().enumerate() {
        let (a, b) = combo_from_index(i);
        if mask & (card_mask(a) | card_mask(b)) == 0 {
            cards.extend([a, b]);
            *r = evaluate7(&cards);
            cards.truncate(board.len());
        }
    }
    assert_eq!(eval.rank, rank);
    assert_eq!(eval.rank_pair.len(), 52 * 52);
    for a in 0..52u8 {
        for b in 0..52u8 {
            let value = if a == b { 0 } else { rank[combo_index(a, b)] };
            assert_eq!(eval.rank_pair[a as usize * 52 + b as usize], value);
        }
    }
    for (p, hands) in spot.hands.iter().enumerate() {
        let mut sorted: Vec<_> = hands
            .iter()
            .enumerate()
            .filter(|(_, h)| mask & h.mask == 0)
            .map(|(i, h)| (rank[combo_index(h.c1, h.c2)], i as u16))
            .collect();
        sorted.sort_unstable();
        assert_eq!(eval.sorted[p], sorted);
    }
}

#[test]
fn exact_ranks_for_partial_boards_and_every_river() {
    let spot = spot(1, MwRules::NOW);
    for n in 3..=4 {
        let board = &spot.board[..n];
        check_ranks(&spot, board, &MwRiverEval::new(board, &spot.hands));
    }
    for c in 0..52u8 {
        if spot.board_mask & card_mask(c) == 0 {
            let mut board = spot.board.clone();
            board.push(c);
            check_ranks(&spot, &board, spot.river.get(&[c]));
        } else {
            assert!(spot.river.entries[c as usize].is_none());
        }
    }
}

#[test]
fn gtomw_round_trip_preserves_every_arena_entry() {
    let mut s = MwSolver::new(Arc::new(spot(1, MwRules::OLD)), Storage::F32);
    s.iterate();
    s.ensure_symmetric();
    let mut bytes = Vec::new();
    save(&s, None, &mut bytes).unwrap();
    let (loaded, _) = load(std::io::Cursor::new(&bytes), Storage::F32).unwrap();
    assert_eq!(tree_hash(&loaded.spot.tree), tree_hash(&s.spot.tree));
    let mut again = Vec::new();
    save(&loaded, None, &mut again).unwrap();
    assert_eq!(bytes, again);
}

/// Stacks of millions, where what rounding leaves of one is more than the fixed
/// limit of old saves.
#[test]
fn the_fixed_chip_limit_changes_the_same_large_stack_decisions() {
    let mut cfg = MwTreeConfig::uniform(
        20e6,
        10e6,
        &parse_sizes("50").unwrap(),
        &parse_sizes("a").unwrap(),
    );
    cfg.stacks = [10e6, 30e6, 35e6];
    for (rules, expected) in [
        (MwRules::NOW, 0x5a5669e1ec1ddd55),
        (MwRules::NOW.with_fixed_limit(), 0x169bb73f4c1e10d9),
    ] {
        let t = MwTreeBuilder::build_by(rules, &cfg, 15, 1, [3, 7, 11], Some(200_000)).unwrap();
        same(&format!("{rules:?}"), tree_hash(&t), expected);
    }
}
