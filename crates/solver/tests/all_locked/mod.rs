//! Solves in which every decision is locked at what a few rounds learned, for
//! the processor (convergence.rs), a card (gpu.rs) and a Mac's GPU (metal.rs).
//! Nobody can do better there, and what rounding makes of that is no number
//! under zero: with one the server says "stopped".

use std::sync::Arc;

use solver::{
    tree::{parse_sizes, StreetSizing, TreeConfig},
    LockMode, PathStep, Solver, Spot, SpotConfig,
};

fn lock_all(s: &mut Solver, path: &mut Vec<PathStep>) {
    let Ok(view) = s.node_view(path) else { return };
    if view.player.is_none() {
        return;
    }
    s.lock_node(path, LockMode::Freeze, "as it is".into())
        .unwrap();
    for index in 0..view.actions.len() {
        path.push(PathStep::Action { index });
        lock_all(s, path);
        path.pop();
    }
}

/// `measure` says for each solve what can be gained in it, in chips.
pub fn leave_nothing_to_gain(measure: impl Fn(&Solver) -> f64) {
    let ranges = [
        ("AA,QQ,87s,AKo", "KK,JJ,T9s,AQs"),
        ("AA:0.3,77,KQs", "KK:0.7,JJ,A5s"),
        ("TT,99,88,AJs", "QQ,JJ,KQs,98s"),
    ];
    for board in ["Ks7d2c9h3s", "QcJc9c3d2d", "8h8c3h5d6s"] {
        for (oop, ip) in ranges {
            for rake_pct in [0.0, 0.05] {
                let sizing = || StreetSizing {
                    bet: parse_sizes("33 100").unwrap(),
                    raise: parse_sizes("60").unwrap(),
                    donk: vec![],
                };
                let config = SpotConfig {
                    board: board.into(),
                    range_oop: oop.into(),
                    range_ip: ip.into(),
                    tree: TreeConfig {
                        starting_pot: 7.0,
                        effective_stack: 31.0,
                        rake_pct,
                        oop: std::array::from_fn(|_| sizing()),
                        ip: std::array::from_fn(|_| sizing()),
                        ..Default::default()
                    },
                };
                let mut s = Solver::new(Arc::new(Spot::new(config).unwrap()));
                for _ in 0..7 {
                    s.iterate();
                }
                assert!(measure(&s) > 0.001);
                lock_all(&mut s, &mut Vec::new());
                let left = measure(&s);
                assert!((0.0..1e-4).contains(&left), "{board} {oop} {ip}: {left}");
            }
        }
    }
}
