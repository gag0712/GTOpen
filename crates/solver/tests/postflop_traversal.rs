//! Three-player showdowns against every pair of hands counted one by one.

use solver::{
    icm::postflop::PostflopIcm,
    multiway::{
        eval::{compatible_mass, terminal_cfv, terminal_cfv_brute},
        tree::KIND_TERM_SHOWDOWN,
        MwSpot, MwSpotConfig, MwTreeConfig, NP,
    },
};

#[test]
fn three_way_showdowns_reset_pair_sums_when_ranges_shrink_and_grow() {
    // All evaluations on one thread reuse the same scratch arrays. Exercise
    // chip EV (`load`/`add`) and tournament ICM (`weigh`/`pair_up`/`only`, both
    // 3-way showdown and 2-live-1-folded `Order`), on mixed and split pots.
    let icm = PostflopIcm {
        payouts: vec![50., 30., 20.],
        behind: None,
        others: vec![50.],
        field_groups: vec![],
        bounties: None,
    };
    for use_icm in [false, true] {
        for board in ["Ks7h2dQc3h", "TsJsQsKsAs"] {
            let mut tree = MwTreeConfig::uniform(30., 60., &[solver::BetSize::PotPct(50.)], &[]);
            if use_icm {
                tree.icm = Some(icm.clone());
            }
            let spot = MwSpot::new(MwSpotConfig {
                board: board.into(),
                ranges: std::array::from_fn(|_| "22+,AKs,87s".into()),
                tree,
                seats: None,
            })
            .unwrap();
            let show3 = spot
                .tree
                .nodes
                .iter()
                .find(|n| n.kind == KIND_TERM_SHOWDOWN && n.live.count_ones() == 3)
                .unwrap();
            let show2 = spot
                .tree
                .nodes
                .iter()
                .find(|n| n.kind == KIND_TERM_SHOWDOWN && n.live.count_ones() == 2)
                .unwrap();
            let tol = if use_icm { 1e-4 } else { 0.0 };
            for stride in [1, 5, 19, 0, 3, 1] {
                // Powers of two make chip-EV sums exact, including the split pot.
                let weights: [Vec<f32>; NP] = std::array::from_fn(|p| {
                    (0..spot.hands[p].len())
                        .map(|i| {
                            if stride == 0 || !(i + p).is_multiple_of(stride) {
                                0.0
                            } else {
                                [0.25, 0.5, 1.0][(i + p) % 3]
                            }
                        })
                        .collect()
                });
                let reach = weights.each_ref().map(Vec::as_slice);
                for show in [show3, show2] {
                    for p in 0..NP {
                        let expected = terminal_cfv_brute(&spot, show, &[], p, reach);
                        let mut mass = vec![f32::NAN; expected.len()];
                        compatible_mass(&spot, p, reach, &mut mass);
                        for evaluate in [terminal_cfv::<f32>, terminal_cfv::<f64>] {
                            let mut out = vec![f32::NAN; expected.len()];
                            let mut pairs = out.clone();
                            evaluate(&spot, show, &[], p, reach, &mut out, Some(&mut pairs));
                            assert_eq!(
                                pairs, mass,
                                "icm={use_icm} live={} {board} stride {stride}, player {p}",
                                show.live
                            );
                            for (i, &v) in out.iter().enumerate() {
                                let err = (v as f64 - expected[i]).abs();
                                assert!(
                                    err <= tol * mass[i].max(1.0) as f64,
                                    "icm={use_icm} live={} {board} stride {stride}, player {p}, hand {i}: got {v}, want {} (err {err})",
                                    show.live,
                                    expected[i]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
