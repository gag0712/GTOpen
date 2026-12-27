//! Geometric sizes ("e"): the same share of the pot on every street, all-in at the end.

use solver::{
    multiway::tree::{MwTree, MwTreeBuilder, MwTreeConfig},
    tree::{parse_sizes, Action, BetSize, StreetSizing, TreeConfig, KIND_CHANCE},
    Spot, SpotConfig,
};

fn sizes(bet: &str, raise: &str) -> StreetSizing {
    StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: vec![],
    }
}

fn tree(board: &str, pot: f64, stack: f64, streets: [StreetSizing; 3]) -> Spot {
    Spot::new(SpotConfig {
        board: board.into(),
        range_oop: "AcKc".into(),
        range_ip: "QdQh".into(),
        tree: TreeConfig {
            starting_pot: pot,
            effective_stack: stack,
            oop: streets.clone(),
            ip: streets,
            allin_threshold: 1.0,
            ..Default::default()
        },
    })
    .unwrap()
}

/// The bets and raises (street totals) that are offered at the end of a line of action numbers. Cards are dealt as they come.
fn offered(spot: &Spot, line: &[usize]) -> Vec<f64> {
    let t = &spot.tree;
    let mut at = 0;
    let deal = |mut at: usize| {
        while t.nodes[at].kind == KIND_CHANCE {
            let first = t.nodes[at].children_start as usize;
            at = (first..first + 52)
                .map(|k| t.children[k])
                .find(|&c| c != u32::MAX)
                .unwrap() as usize;
        }
        at
    };
    for &k in line {
        at = deal(at);
        at = t.children[t.nodes[at].children_start as usize + k] as usize;
    }
    let node = &t.nodes[deal(at)];
    let first = node.actions_start as usize;
    amounts(&t.actions[first..first + node.num_children as usize])
}

fn amounts(actions: &[Action]) -> Vec<f64> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Bet(x) | Action::Raise(x) => Some(*x),
            _ => None,
        })
        .collect()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

#[test]
fn the_text_of_a_geometric_size() {
    let one = |s: &str| parse_sizes(s).map(|v| v[0]);
    assert_eq!(one("e"), Ok(BetSize::Geometric(0, None)));
    assert_eq!(one("2E"), Ok(BetSize::Geometric(2, None)));
    assert_eq!(one("3e200"), Ok(BetSize::Geometric(3, Some(200.0))));
    assert_eq!(one("e87.5"), Ok(BetSize::Geometric(0, Some(87.5))));
    assert_eq!(parse_sizes("33 e a").unwrap().len(), 3);
    // "1e2" was read as the number 100 before
    for bad in [
        "4e", "0e", "e0", "e-20", "ee", "2.5e", "enan", "einf", "-1e", "xe",
    ] {
        assert!(parse_sizes(bad).is_err(), "{bad} was taken");
    }
    assert_eq!(one("allin"), Ok(BetSize::AllIn));
}

/// 100 in the pot and 1,300 behind: a bet that is called three times makes the pot 2,700, three times 3 = 27 times what
/// it was. So the pot trebles on every street and each bet is the size of the pot.
#[test]
fn three_equal_shares_put_the_last_chip_in_on_the_river() {
    let every = || sizes("e", "");
    let t = tree("QcJc9c", 100.0, 1300.0, [every(), every(), every()]);
    // out of position bets and is called, on every street
    near(offered(&t, &[])[0], 100.0);
    near(offered(&t, &[1, 1])[0], 300.0);
    assert_eq!(offered(&t, &[1, 1, 1, 1]), [900.0]);
    // a street without a bet: what is left goes in over the streets that are left (pot 100 to 2,700 in two)
    let two = (27f64.sqrt() - 1.0) / 2.0;
    near(offered(&t, &[0, 0])[0], 100.0 * two);
    assert_eq!(offered(&t, &[0, 0, 0, 0]), [1300.0]);
    // the same size on a turn and on a river that the solve starts with
    let t = tree("QcJc9c2d", 100.0, 1300.0, [every(), every(), every()]);
    near(offered(&t, &[])[0], 100.0 * two);
    let t = tree("QcJc9c2d3d", 100.0, 1300.0, [every(), every(), every()]);
    assert_eq!(offered(&t, &[]), [1300.0]);
}

#[test]
fn over_a_number_of_streets_and_up_to_a_share_of_the_pot() {
    let two = (27f64.sqrt() - 1.0) / 2.0;
    let t = tree(
        "QcJc9c",
        100.0,
        1300.0,
        [sizes("2e", ""), sizes("1e", ""), sizes("a", "")],
    );
    near(offered(&t, &[])[0], 100.0 * two);
    let on_the_turn = offered(&t, &[1, 1]);
    assert_eq!(on_the_turn.len(), 1);
    near(on_the_turn[0], 1300.0 - 100.0 * two);
    // 2e on the river is the bet of somebody who has another street to come
    let t = tree(
        "QcJc9c2d3d",
        100.0,
        1300.0,
        [sizes("", ""), sizes("", ""), sizes("2e", "")],
    );
    near(offered(&t, &[])[0], 100.0 * two);
    // pot-sized would be 100
    let t = tree(
        "QcJc9c",
        100.0,
        1300.0,
        [sizes("e80", ""), sizes("e80", ""), sizes("e80", "")],
    );
    near(offered(&t, &[])[0], 80.0);
    near(offered(&t, &[1, 1])[0], 0.8 * 260.0);
    let t = tree(
        "QcJc9c",
        100.0,
        1300.0,
        [sizes("e200", ""), sizes("", ""), sizes("", "")],
    );
    near(offered(&t, &[])[0], 100.0);
}

/// A raise is counted after the call, like a percentage: raised and called, the shares that are left are the same again.
#[test]
fn a_raise_takes_the_same_share_after_the_call() {
    let every = || sizes("50", "e");
    let t = tree(
        "QcJc9c",
        100.0,
        1300.0,
        [every(), sizes("e", ""), sizes("e", "")],
    );
    // a bet of 50 and a call make 200, with 1,250 behind: 2,700 is 13.5 times that
    let share = (13.5f64.cbrt() - 1.0) / 2.0;
    let raise = offered(&t, &[1])[0];
    near(raise, 50.0 + 200.0 * share);
    let pot = 100.0 + 2.0 * raise;
    // out of position called, so it checks to the raiser (no size for a bet into him is set)
    near(offered(&t, &[1, 2, 1, 0])[0], share * pot);
    let turn = share * pot;
    near(
        offered(&t, &[1, 2, 1, 0, 1, 1, 0])[0],
        1300.0 - raise - turn,
    );
}

#[test]
fn three_players_count_on_one_caller() {
    let street = || sizes("e", "");
    let config = MwTreeConfig {
        starting_pot: 90.0,
        stacks: [1170.0, 1170.0, 1170.0],
        rake_pct: 0.0,
        rake_cap: 0.0,
        sizing: [
            [street(), street(), street()],
            [street(), street(), street()],
            [street(), street(), street()],
        ],
        allin_threshold: 1.0,
        add_allin: false,
        max_raises: 10,
        icm: None,
        side_gains: None,
    };
    let t = MwTreeBuilder::build(&config, 0b111, 0, [1, 1, 1], None).unwrap();
    let after = |line: &[usize]| {
        let deal = |mut at: u32| {
            while t.nodes[at as usize].kind == KIND_CHANCE {
                let first = t.nodes[at as usize].children_start as usize;
                at = (first..first + 52)
                    .map(|k| t.children[k])
                    .find(|&c| c != u32::MAX)
                    .unwrap();
            }
            at
        };
        let at = line
            .iter()
            .fold(0, |at, &k| t.child(&t.nodes[deal(at) as usize], k));
        offers(&t, deal(at))
    };
    // 90 to 2,430 is 27 times: the pot on every street against one caller
    near(after(&[])[0], 90.0);
    near(after(&[1, 1, 0])[0], 270.0);
    // called twice, the pot is 360 with 1,080 behind: a smaller share is enough on the turn, and the river is all-in
    let turn = 180.0 * (7f64.sqrt() - 1.0);
    near(after(&[1, 1, 1])[0], turn);
    let river = after(&[1, 1, 1, 1, 1, 0]);
    assert_eq!(river.len(), 1);
    near(river[0], 1080.0 - turn);
}

fn offers(t: &MwTree, at: u32) -> Vec<f64> {
    amounts(t.node_actions(&t.nodes[at as usize]))
}
