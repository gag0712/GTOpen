//! The Preflop Lab's part of the check: small games on the card and on the
//! CPU, and how long the card takes for a middle-sized one.

use std::{
    sync::{Arc, OnceLock},
    time::Instant,
};

use super::{super::driver::longest_piece, Checked, Trouble};
use crate::preflop::{
    archetypes,
    equity::EquityTable,
    gpu::{PreflopGpu, LEARN_SAMPLES, LEARN_SEED},
    multiway,
    sample_share::ALL_SAMPLES,
    three_way, PreflopConfig, PreflopSolver,
};

/// How a game goes on the card. The app gives a small one the first way; the
/// others are for games that leave the card little room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    App,
    /// In one piece with the packed tables.
    Packed,
    /// In one piece with as little worked out ahead as it can do with.
    Bare,
    /// A part at a time.
    Parts,
    /// The app's way where its tables could not be packed.
    Unpacked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Models {
    None,
    /// The second and third seat play a player model.
    Played,
    /// The first seat solves against them and trusts them to 60%.
    Trusted,
}

/// One small game solved on the CPU and on the card.
#[derive(Clone, Copy, Debug)]
pub(super) struct Case {
    pub name: &'static str,
    seats: usize,
    /// What it has of its own beside the settings all of them share, as JSON.
    settings: &'static str,
    /// The model that prices pots of three and more.
    many: &'static str,
    models: Models,
    plan: Plan,
}

/// The learned flop values of a new game.
macro_rules! learned {
    ($($more:literal)?) => {
        concat!(r#"{"realization": "leafnet", "leaf_net": "v4""#, $(", ", $more,)? "}")
    };
}

/// Rounds a game is solved for: half of them on a share of the samples, as
/// the app starts, and half on all of them. The nets are asked every so many.
const ROUNDS: u32 = 12;
const REFRESH: u32 = 3;

impl Case {
    const PLAIN: Case = Case {
        name: "three players",
        seats: 3,
        settings: "{}",
        many: three_way::MODEL,
        models: Models::None,
        plan: Plan::App,
    };
    /// A small game with pots that the sample deals price.
    const DEALS: Case = Case {
        name: "three players by sample deals",
        many: multiway::MODEL,
        ..Case::PLAIN
    };
    const PACKED: Case = Case {
        name: "three players by sample deals, short of memory",
        plan: Plan::Packed,
        ..Case::DEALS
    };
    /// (Two, six and eight players have kernels of their own.)
    const SIX: Case = Case {
        name: "six players",
        seats: 6,
        settings: Case::ONE_RAISE,
        ..Case::PLAIN
    };
    /// Both ways a table of equal stacks goes on the card in one piece, and the
    /// table most games are for.
    pub const SELF_CHECK: [Case; 3] = [Case::PLAIN, Case::PACKED, Case::SIX];
    pub const BLOCKERS: Case = Case {
        name: "blockers and folded cards",
        settings: r#"{"card_removal": true, "folded_cards": true}"#,
        ..Case::PLAIN
    };
    pub const PRIZES: Case = Case {
        name: "tournament prizes and bounties",
        settings: r#"{"stacks": [20, 6, 14], "rake_pct": 0, "icm": {
            "payouts": [50, 30, 20], "field_groups": [{"stack": 25, "count": 6}],
            "bounties": {"start": 1, "seats": [4, 1, 2], "elsewhere": 9, "paid": 0.5}}}"#,
        ..Case::PLAIN
    };
    const SIDE_GAME: Case = Case {
        name: "a side game with side pots, rake and learned flop values",
        settings: learned!(
            r#""leaf_net_3p": "v1", "stacks": [20, 6, 14], "no_flop_no_drop": false,
            "side_game": {"kind": "squid", "amount": 2, "held": [0, 1, 0]}"#
        ),
        ..Case::PLAIN
    };
    /// (Blockers and both nets, whose corrections it reads.)
    pub const SEVEN_DEUCE: Case = Case {
        name: "a prize for winning with 7-2",
        settings: learned!(
            r#""leaf_net_3p": "v1", "card_removal": true, "side_game": {"kind": "seven_deuce", "amount": 3}"#
        ),
        ..Case::PLAIN
    };
    pub const TRUST: Case = Case {
        name: "trusting a read",
        models: Models::Trusted,
        ..Case::PLAIN
    };
    pub const NET: Case = Case {
        name: "learned values of two-player flops",
        seats: 2,
        settings: learned!(),
        ..Case::PLAIN
    };
    pub const THREE_WAY_NET: Case = Case {
        name: "learned values of three-player flops",
        settings: learned!(r#""leaf_net_3p": "v1""#),
        ..Case::PLAIN
    };
    pub const PAYOUT_NET: Case = Case {
        name: "learned values of flops for prizes",
        settings: learned!(
            r#""leaf_net_icm": "v1", "rake_pct": 0, "icm": {"payouts": [50, 30, 20], "field": [12, 30]}"#
        ),
        ..Case::PLAIN
    };
    /// Every raise at most once: few spots for many seats.
    const ONE_RAISE: &str =
        r#"{"stack": 6, "open_raises": [2], "max_raises": 1, "add_allin": false, "limp": false}"#;
    /// The kernels go other ways where a decision has more than four actions, and
    /// where many of them lie side by side (`cfg` in preflop/gpu.rs).
    const MANY_SIZES: Case = Case {
        name: "three players, many sizes",
        settings: r#"{"stack": 40, "open_raises": [2, 2.25, 2.5, 2.75, 3, 3.5, 4, 5],
            "raise_mults": [2.25, 2.5, 3, 3.5, 4, 5]}"#,
        ..Case::PLAIN
    };
    pub const ALL: [Case; 27] = [
        Case {
            name: "two players",
            seats: 2,
            ..Case::PLAIN
        },
        Case::PLAIN,
        Case::MANY_SIZES,
        Case::DEALS,
        Case::PACKED,
        Case {
            name: "three players by sample deals, very short of memory",
            plan: Plan::Bare,
            ..Case::DEALS
        },
        Case {
            name: "three players by sample deals, tables not packed",
            plan: Plan::Unpacked,
            ..Case::DEALS
        },
        Case {
            name: "three players, a part of the game at a time",
            settings: learned!(r#""leaf_net_3p": "v1", "card_removal": true"#),
            plan: Plan::Parts,
            ..Case::PLAIN
        },
        Case {
            name: "three players by sample deals, a part of the game at a time",
            plan: Plan::Parts,
            ..Case::DEALS
        },
        Case::SIX,
        Case {
            name: "eight players",
            seats: 8,
            settings: Case::ONE_RAISE,
            ..Case::PLAIN
        },
        Case {
            name: "short stacks (side pots)",
            settings: r#"{"stacks": [20, 3, 14]}"#,
            ..Case::PLAIN
        },
        Case {
            name: "three players as in an old save",
            many: "legacy_product",
            ..Case::PLAIN
        },
        Case {
            name: "player models",
            models: Models::Played,
            ..Case::PLAIN
        },
        Case::BLOCKERS,
        Case::PRIZES,
        Case {
            name: "tournament prizes and bounties, a part of the game at a time",
            plan: Plan::Parts,
            ..Case::PRIZES
        },
        // (the sample deals have a reader for side pots that the exact table does without)
        Case {
            name: "tournament prizes and bounties by sample deals, a part of the game at a time",
            many: multiway::MODEL,
            plan: Plan::Parts,
            ..Case::PRIZES
        },
        Case::SIDE_GAME,
        Case {
            name: "a side game, a part of the game at a time",
            plan: Plan::Parts,
            ..Case::SIDE_GAME
        },
        Case::SEVEN_DEUCE,
        Case {
            name: "a prize for winning with 7-2, a part of the game at a time",
            plan: Plan::Parts,
            ..Case::SEVEN_DEUCE
        },
        Case::TRUST,
        Case {
            name: "trusting a read, a part of the game at a time",
            plan: Plan::Parts,
            ..Case::TRUST
        },
        Case::NET,
        Case::THREE_WAY_NET,
        Case::PAYOUT_NET,
    ];

    fn game(&self) -> Result<PreflopSolver, String> {
        let n = self.seats;
        let blinds = |seat| [1.0, 0.5].get(n - 1 - seat).copied().unwrap_or(0.0);
        let mut settings = serde_json::json!({
            "positions": (1..=n).map(|seat| format!("P{seat}")).collect::<Vec<_>>(),
            "posts": (0..n).map(blinds).collect::<Vec<_>>(),
            "stack": 20, "limp": true, "open_raises": [2.5], "raise_mults": [3], "max_raises": 2,
            "add_allin": true, "rake_pct": 5, "rake_cap": 2, "realization": "balanced",
        });
        let own: serde_json::Map<_, _> =
            serde_json::from_str(self.settings).map_err(|e| e.to_string())?;
        for (key, value) in own {
            settings[key] = value;
        }
        let settings: PreflopConfig =
            serde_json::from_value(settings).map_err(|e| e.to_string())?;
        let mut s = PreflopSolver::new(settings, equities())?;
        s.set_multiway_equity_model(self.many)?;
        // `refresh` asks the nets, and takes what they say as it is
        s.set_leaf_schedule(u32::MAX, Some(1.0));
        if self.models != Models::None {
            // a model starts from a strategy
            (0..5).for_each(|_| s.iterate());
            let known = archetypes();
            let mut models = vec![None; n];
            for (seat, (name, stats)) in [(1, &known[0]), (2, &known[3])] {
                models[seat] = Some(s.generate_profile(seat, stats, name)?.0);
            }
            s.set_table(vec![false; n], models)?;
        }
        if self.models == Models::Trusted {
            s.set_hero(Some(0))?;
            s.set_trust(Some(0.6))?;
        }
        Ok(s)
    }

    fn on_the_card(&self, s: &PreflopSolver) -> Result<PreflopGpu, String> {
        /// MB: more than any of the games takes.
        const ROOM: u64 = 2_000;
        let mut gpu = match self.plan {
            Plan::App => PreflopGpu::new_throughput(s, ROOM)?.0,
            Plan::Packed => PreflopGpu::new_packed(s, ROOM)?,
            Plan::Bare => PreflopGpu::new_bare(s, ROOM)?,
            Plan::Parts => PreflopGpu::new_large_pinned(s, ROOM, Some(4), None)?,
            Plan::Unpacked => PreflopGpu::new_unpacked(s, ROOM)?,
        };
        // (refused where it changes nothing: no pots of three)
        let _ = gpu.learn_on_samples(s, LEARN_SAMPLES, LEARN_SEED);
        Ok(gpu)
    }

    /// Solve it on both and compare. In words, how close they were.
    pub fn run(&self) -> Checked<String> {
        let mut cpu = self.game().map_err(Trouble::Card)?;
        let mut host = self.game().map_err(Trouble::Card)?;
        let mut gpu = self.on_the_card(&host).map_err(Trouble::Card)?;
        let start = Instant::now();
        let mut on_card = || -> Result<_, String> {
            for round in 1..=ROUNDS {
                if round == ROUNDS / 2 + 1 {
                    gpu.learn_on(ALL_SAMPLES)?;
                }
                gpu.iterate(&mut host)?;
                if round % REFRESH == 0 {
                    let at = host.iteration;
                    let two = gpu.refresh_leaf_on_gpu(&mut host, at)?;
                    let three = gpu.refresh_leaf3_on_gpu(&mut host, at)?;
                    if two != host.leaf_terminals().is_some()
                        || three != host.leaf3_terminals().is_some()
                    {
                        return Err("the card did not take the learned flop values".into());
                    }
                }
            }
            let took = start.elapsed().as_secs_f64();
            // twice: the second time is asked for from a recording
            let measured = [gpu.gaps_and_evs()?, gpu.gaps_and_evs()?];
            gpu.sync_to_cpu(&mut host)?;
            Ok((took, measured))
        };
        let (took, measured) = on_card().map_err(Trouble::Card)?;
        // the same strategies, with what the nets say of them on the CPU
        host.refresh_leaf_values();
        host.refresh_leaf3_values();
        let (gaps, evs) = host.gaps_and_evs();
        let mut most = 0f64;
        for (card_gaps, card_evs) in &measured {
            for seat in 0..self.seats {
                for (what, card, cpu) in [
                    ("EV", card_evs[seat], evs[seat]),
                    ("possible gain", card_gaps[seat], gaps[seat]),
                ] {
                    let apart = (card - cpu).abs();
                    most = most.max(apart);
                    if apart.is_nan() || apart >= 0.005 {
                        return Err(Trouble::Wrong(format!(
                            "{}: the card measures seat {}'s {what} in its own solve at {card:.4} \
                             bb, the CPU measures the same solve at {cpu:.4} bb",
                            self.name,
                            seat + 1
                        )));
                    }
                }
            }
        }
        for round in 1..=ROUNDS {
            // on the same share of the samples as the card
            let few = round <= ROUNDS / 2;
            cpu.learn_on(if few { LEARN_SAMPLES } else { ALL_SAMPLES })
                .map_err(Trouble::Card)?;
            cpu.iterate();
            if round % REFRESH == 0 {
                cpu.refresh_leaf_values();
                cpu.refresh_leaf3_values();
            }
        }
        // a seat that plays a model does not get closer
        let learning = host.live_seats();
        let left = |gaps: &[f64]| -> f64 {
            let gaps = gaps.iter().zip(&learning);
            gaps.filter_map(|(gap, &learns)| learns.then_some(gap))
                .sum()
        };
        let (of_cards, of_cpu) = (left(&gaps), left(&cpu.br_gaps()));
        // The games start 1.0 to 5.9 bb away.
        if of_cards.is_nan() || of_cards >= 2.0 * of_cpu + 0.05 {
            return Err(Trouble::Wrong(format!(
                "{}: after {ROUNDS} rounds the card is {of_cards:.3} bb from equilibrium, the CPU \
                 {of_cpu:.3} bb",
                self.name
            )));
        }
        Ok(format!(
            "{of_cards:.4} bb from equilibrium (CPU {of_cpu:.4}) after {ROUNDS} rounds, {:.2} ms \
             each; measured {most:.5} bb apart at most",
            took * 1e3 / ROUNDS as f64
        ))
    }
}

/// Rough equities do: both sides use the same.
fn equities() -> Arc<EquityTable> {
    static TABLE: OnceLock<Arc<EquityTable>> = OnceLock::new();
    TABLE
        .get_or_init(|| Arc::new(EquityTable::build(300)))
        .clone()
}

/// How long a round of a middle-sized game takes, and how long measuring its
/// accuracy. The game is in lab_speed.json, so that an NVIDIA card can be
/// timed on the same (examples/preflop_layouts.rs).
pub(super) fn speed() -> Checked<String> {
    const ROUNDS: u32 = 40;
    let measured = || -> Result<String, String> {
        let game = include_str!("lab_speed.json");
        let game: PreflopConfig = serde_json::from_str(game).map_err(|e| e.to_string())?;
        let mut s = PreflopSolver::new(game, equities())?;
        let (free, _) = crate::gpu::vram_info_mb().ok_or("the card does not answer")?;
        let (mut gpu, plan) = PreflopGpu::new_throughput(&s, free.saturating_sub(1024))?;
        gpu.learn_on_samples(&s, LEARN_SAMPLES, LEARN_SEED)?;
        // (the kernels are loaded, and their launches noted down)
        for _ in 0..2 {
            gpu.iterate(&mut s)?;
            gpu.gaps_and_evs()?;
        }
        longest_piece();
        let start = Instant::now();
        for _ in 0..ROUNDS {
            gpu.iterate(&mut s)?;
        }
        let round = start.elapsed().as_secs_f64() / ROUNDS as f64;
        let start = Instant::now();
        gpu.gaps_and_evs()?;
        Ok(format!(
            "{:.1} ms a round and {:.0} ms to measure the accuracy, {} ({} spots, {})",
            round * 1e3,
            start.elapsed().as_secs_f64() * 1e3,
            super::at_a_stretch(),
            s.nodes.len(),
            plan.mode
        ))
    };
    measured().map_err(Trouble::Card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preflop::estimate_tree;

    #[test]
    fn every_game_of_the_check_builds_and_the_cpu_solves_it() {
        for case in Case::ALL {
            let mut s = case.game().unwrap_or_else(|e| panic!("{}: {e}", case.name));
            assert_eq!(s.live_seats().len(), case.seats);
            s.iterate();
            let (gaps, evs) = s.gaps_and_evs();
            let numbers = gaps.iter().chain(&evs);
            assert!(numbers.clone().all(|x| x.is_finite()), "{}", case.name);
        }
    }

    #[test]
    fn a_game_of_the_check_has_many_actions_and_wide_levels() {
        let s = Case::MANY_SIZES.game().unwrap();
        let tree = estimate_tree(&s.cfg).unwrap().gpu;
        println!("{} spots, {tree:?}", s.nodes.len());
        assert!(tree.most_actions > 4);
        assert!(tree.level_widths.iter().all(|&wide| wide >= 256));
    }
}
