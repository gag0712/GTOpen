//! SOLVE CLOSER and OTHER BET SIZES in Browse (`resize.rs`) on a graphics card
//! or a Mac's GPU. What is too small to gain by that, and what neither of them
//! covers, is the processor's.

use std::{
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

#[cfg(not(feature = "card"))]
use solver::metal::{three::MwMetalSolver as Three, MetalSolver as Two};
use solver::{check_plan::CheckPlan, multiway::resize::MwResized, resize::Resized};
#[cfg(feature = "card")]
use solver::{gpu::GpuSolver as Two, multiway::gpu::MwGpuSolver as Three};

use crate::resize::{Going, Of};

/// The engine of two players or of three. `Cpu` is the solve it takes over.
trait Engine: Sized {
    type Cpu;
    /// Whether it covers this solve and is the faster one for it.
    fn tries(cpu: &Self::Cpu) -> bool;
    fn start(cpu: &Self::Cpu) -> Result<Self, String>;
    fn round(&self) -> u32;
    /// One round; false when `going` ended it on the way.
    fn step(&mut self, going: Going) -> Result<bool, String>;
    /// How far the play is from the best, in chips.
    fn gap(&mut self, cpu: &Self::Cpu) -> Result<f64, String>;
    fn give(&mut self, cpu: &mut Self::Cpu) -> Result<(), String>;
}

/// The solve of a decision and what comes after it: to `target` % of `pot`,
/// `rounds` at the most, `watch` told of each accuracy. `Some(false)` when
/// `going` said to end, and `stop` says that at once. None when the processor
/// has to solve it; the solver is as it was then.
pub(crate) fn solve(
    sub: &mut Of<Resized, MwResized>,
    pot: f64,
    target: f64,
    rounds: u32,
    stop: &Arc<AtomicBool>,
    going: Going,
    watch: &dyn Fn(f64, Option<Instant>) -> bool,
) -> Option<bool> {
    let done = match sub {
        Of::Two(s) if Two::tries(s) => run::<Two>(s, pot, target, rounds, stop, going, watch),
        Of::Three(s) if Three::tries(s) => run::<Three>(s, pot, target, rounds, stop, going, watch),
        _ => return None,
    };
    if let Err(why) = &done {
        println!("solving from a decision on the CPU: {why}");
    }
    done.ok()
}

/// `solve` with the engine `E`.
fn run<E: Engine>(
    cpu: &mut E::Cpu,
    pot: f64,
    target: f64,
    rounds: u32,
    stop: &Arc<AtomicBool>,
    going: Going,
    watch: &dyn Fn(f64, Option<Instant>) -> bool,
) -> Result<bool, String> {
    // (goes after the engine: a solve that starts meanwhile waits for the memory)
    let _card = crate::card::take(stop, || {});
    if !going() {
        return Ok(false);
    }
    let mut gpu = E::start(cpu)?;
    let base = gpu.round();
    let mut plan = CheckPlan::postflop(base, target);
    while gpu.step(going)? {
        let it = gpu.round();
        let last = it - base >= rounds;
        if last || plan.due(it) {
            let pct = gpu.gap(cpu)? / pot * 100.0;
            plan.measured(it, pct);
            watch(pct, plan.ends(base.saturating_add(rounds)));
            if last || pct <= target {
                gpu.give(cpu)?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// A graphics card, NVIDIA's or AMD's.
#[cfg(feature = "card")]
mod card {
    use super::*;
    use crate::{gpu_budget, gpu_there};
    use solver::{
        device,
        multiway::gpu::{MwGpuOptions, SmallNumbers},
    };

    /// The least strategy entries (a hand and an action, over all decisions)
    /// that go to the card. From half a million on it is ahead: an RX 9070 XT
    /// beside a Ryzen 7 9800X3D needs 0.2 s for 1.4 million with two players
    /// where that takes 0.6 (`how_long_a_decision_takes`).
    const WORTHWHILE: u64 = 1_000_000;

    fn worthwhile(entries: &[u64]) -> bool {
        entries.iter().sum::<u64>() >= WORTHWHILE && gpu_there()
    }

    impl Engine for Two {
        type Cpu = Resized;
        fn tries(cpu: &Resized) -> bool {
            worthwhile(&cpu.solver.spot.tree.data_size)
        }
        fn start(cpu: &Resized) -> Result<Self, String> {
            match device::refused() {
                Some(why) => Err(why),
                None => Two::new_auto(&cpu.solver, gpu_budget().0 * 1_000_000),
            }
        }
        fn round(&self) -> u32 {
            self.iteration
        }
        fn step(&mut self, going: Going) -> Result<bool, String> {
            if !going() {
                return Ok(false);
            }
            self.iterate()?;
            if self.iteration.is_multiple_of(5) {
                // few rounds wait on the card, so it is soon free for others
                self.synchronize()?;
            }
            Ok(true)
        }
        fn gap(&mut self, cpu: &Resized) -> Result<f64, String> {
            self.exploitability(&cpu.solver)
        }
        fn give(&mut self, cpu: &mut Resized) -> Result<(), String> {
            self.sync_to_cpu(&mut cpu.solver)?;
            cpu.solver.accept_locks();
            Ok(())
        }
    }

    impl Engine for Three {
        type Cpu = MwResized;
        fn tries(cpu: &MwResized) -> bool {
            // (with three players the card knows no locks)
            cpu.solver.locks.is_empty() && worthwhile(&cpu.solver.spot.tree.data_size)
        }
        fn start(cpu: &MwResized) -> Result<Self, String> {
            if let Some(why) = device::refused_three() {
                return Err(why);
            }
            // what does not fit otherwise is solved in smaller numbers
            let options = MwGpuOptions {
                small: SmallNumbers::ToFit,
                ..Default::default()
            };
            Three::from_solver_with(&cpu.solver, &options)
        }
        fn round(&self) -> u32 {
            self.iteration
        }
        fn step(&mut self, going: Going) -> Result<bool, String> {
            Ok(going() && self.iterate_until(&|| !going())?)
        }
        fn gap(&mut self, cpu: &MwResized) -> Result<f64, String> {
            Ok(cpu.gap_of(self.exploitability()?.1))
        }
        fn give(&mut self, cpu: &mut MwResized) -> Result<(), String> {
            cpu.solver = self.to_cpu()?;
            Ok(())
        }
    }
}

/// A Mac's GPU.
#[cfg(not(feature = "card"))]
mod mac {
    use super::*;
    use crate::metal::{tries, tries_three};

    impl Engine for Two {
        type Cpu = Resized;
        fn tries(cpu: &Resized) -> bool {
            tries(&cpu.solver)
        }
        fn start(cpu: &Resized) -> Result<Self, String> {
            Two::for_solve(&cpu.solver)
        }
        fn round(&self) -> u32 {
            self.iteration
        }
        fn step(&mut self, going: Going) -> Result<bool, String> {
            Ok(going() && self.iterate().map(|_| true)?)
        }
        fn gap(&mut self, cpu: &Resized) -> Result<f64, String> {
            self.exploitability(&cpu.solver)
        }
        fn give(&mut self, cpu: &mut Resized) -> Result<(), String> {
            self.sync_to_cpu(&mut cpu.solver)?;
            cpu.solver.accept_locks();
            Ok(())
        }
    }

    impl Engine for Three {
        type Cpu = MwResized;
        fn tries(cpu: &MwResized) -> bool {
            tries_three(&cpu.solver.spot)
        }
        fn start(cpu: &MwResized) -> Result<Self, String> {
            Three::for_solve(&cpu.solver)
        }
        fn round(&self) -> u32 {
            self.iteration
        }
        fn step(&mut self, going: Going) -> Result<bool, String> {
            self.iterate_until(&|| !going())
        }
        fn gap(&mut self, cpu: &MwResized) -> Result<f64, String> {
            Ok(cpu.gap_of(self.exploitability()?.1))
        }
        fn give(&mut self, cpu: &mut MwResized) -> Result<(), String> {
            self.sync_to_cpu(&mut cpu.solver)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        card_lock_tests::{build, end, start},
        lock_unpoisoned, AppState,
    };
    use solver::{
        multiway::{MwSolver, MwSpot, MwSpotConfig, MwTreeConfig, NP},
        tree::{parse_sizes, BetSize, StreetSizing, TreeConfig},
        PathStep, Solver, Spot, SpotConfig, Storage,
    };

    fn act(index: usize) -> PathStep {
        PathStep::Action { index }
    }

    /// `solve` to 0.1%, and the accuracies it told.
    fn solved(
        sub: &mut Of<Resized, MwResized>,
        pot: f64,
        wanted: bool,
    ) -> (Option<bool>, Vec<f64>) {
        let told = std::cell::RefCell::new(Vec::new());
        let watch = |pct: f64, _| {
            told.borrow_mut().push(pct);
            true
        };
        let stop = Arc::new(AtomicBool::new(!wanted));
        let done = solve(sub, pot, 0.1, 1000, &stop, &|| wanted, &watch);
        (done, told.take())
    }

    /// From a flop decision of two players: it gets there as the processor
    /// does, and leaves the solver alone when it is told to end.
    #[tokio::test]
    async fn a_decision_of_two_players_is_solved_on() {
        let state = Arc::new(AppState::default());
        let solver = build(&state, "KsQs2d").await;
        start(&state, 1.0, 2000).await;
        end(&state).await;
        // the first player checks, the second bets
        let branch = lock_unpoisoned(&solver).branch_at(&[act(0), act(1)]);
        let branch = Arc::new(branch.unwrap());
        let make = || Of::Two(branch.solver(branch.spot(None, None).unwrap(), Storage::Compressed));

        let mut gpu = make();
        let (done, told) = solved(&mut gpu, branch.pot, true);
        assert_eq!(done, Some(true));
        let Of::Two(gpu) = gpu else { unreachable!() };
        let (shown, real) = (*told.last().unwrap(), gpu.gap() / branch.pot * 100.0);
        assert!(told.len() > 1 && shown <= 0.1, "{told:?}");
        assert!((real - shown).abs() < 0.02, "{shown} shown, really {real}");
        assert!(gpu.solver.iteration > 20 && gpu.solver.iteration <= 1000);

        let mut told = make();
        assert_eq!(solved(&mut told, branch.pot, false).0, Some(false));
        let Of::Two(told) = told else { unreachable!() };
        assert_eq!(told.solver.iteration, 0);

        // a river decision is the processor's
        let river = build(&state, "KsQs2d7h4c").await;
        start(&state, 0.5, 2000).await;
        end(&state).await;
        let branch = Arc::new(lock_unpoisoned(&river).branch_at(&[act(0)]).unwrap());
        let small = branch.solver(branch.spot(None, None).unwrap(), Storage::Compressed);
        let mut small = Of::Two(small);
        assert_eq!(solved(&mut small, branch.pot, true).0, None);
    }

    /// What a solve to 0.15% takes on the GPU, the first time and again, and on
    /// the processor, for trees of every size: where `WORTHWHILE` belongs.
    ///
    ///     cargo test --release -p server --features rocm --bin gto-server -- --ignored --nocapture how_long
    #[test]
    #[ignore = "a measurement, for a machine with nothing else to do"]
    fn how_long_a_decision_takes() {
        const NARROW: &str = "TT-66,AKs,AQs,AJs,KQs,QJs,JTs,T9s,98s,AKo,KQo";
        const WIDE: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,A7o+,K9o+,QTo+,JTo";
        let mut spots = Vec::new();
        for board in ["Ks9d4c7h2s", "Ks9d4c7h", "Ks9d4c"] {
            for range in [NARROW, WIDE] {
                for (bets, raises) in [("50", ""), ("33, 75", "60"), ("33, 75, 150", "60, a")] {
                    let [bets, raises] = [bets, raises].map(|t| parse_sizes(t).unwrap());
                    let street = StreetSizing {
                        bet: bets.clone(),
                        raise: raises.clone(),
                        donk: Vec::new(),
                    };
                    let two = SpotConfig {
                        board: board.into(),
                        range_oop: range.into(),
                        range_ip: range.into(),
                        tree: TreeConfig {
                            starting_pot: 10.0,
                            effective_stack: 60.0,
                            oop: std::array::from_fn(|_| street.clone()),
                            ip: std::array::from_fn(|_| street.clone()),
                            ..Default::default()
                        },
                    };
                    if let Ok(spot) = Spot::new_with_limit(two, Some(2_000_000)) {
                        let mut solver = Solver::new(Arc::new(spot));
                        solver.iterate();
                        let branch = Arc::new(solver.branch_at(&[]).unwrap());
                        spots.push(Of::Two(branch));
                    }
                    let three = MwSpotConfig {
                        board: board.into(),
                        ranges: [(); NP].map(|_| range.into()),
                        tree: MwTreeConfig::uniform(15.0, 60.0, &bets, &raises),
                        seats: None,
                    };
                    if let Ok(spot) = MwSpot::new_with_limit(three, Some(300_000)) {
                        let mut solver = MwSolver::new(Arc::new(spot), Storage::Compressed);
                        solver.iterate();
                        let branch = Arc::new(solver.branch_at(&[]).unwrap());
                        spots.push(Of::Three(branch));
                    }
                }
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut lines = Vec::new();
        for branch in &spots {
            let make = || match branch {
                Of::Two(b) => Of::Two(b.solver(b.spot(None, None).unwrap(), Storage::Compressed)),
                Of::Three(b) => {
                    Of::Three(b.solver(b.spot(None, None).unwrap(), Storage::Compressed))
                }
            };
            let entries = match make() {
                Of::Two(s) => s.solver.spot.tree.data_size.iter().sum::<u64>(),
                Of::Three(s) => s.solver.spot.tree.data_size.iter().sum(),
            };
            if !(50_000..80_000_000).contains(&entries) {
                continue;
            }
            let on_gpu = || {
                let (mut sub, began) = (make(), Instant::now());
                let pot = pot_of(&sub);
                match &mut sub {
                    Of::Two(s) => run::<Two>(s, pot, 0.15, 1000, &stop, &|| true, &|_, _| true),
                    Of::Three(s) => run::<Three>(s, pot, 0.15, 1000, &stop, &|| true, &|_, _| true),
                }
                .unwrap();
                (began.elapsed().as_secs_f64(), rounds_of(&sub))
            };
            let ((first, _), (again, rounds)) = (on_gpu(), on_gpu());
            let (mut sub, began) = (make(), Instant::now());
            let pot = pot_of(&sub);
            crate::resize::on_cpu(&mut sub, pot, 0.15, &|| true, &|_, _| true);
            let cpu = began.elapsed().as_secs_f64();
            let players = if matches!(sub, Of::Two(_)) { 2 } else { 3 };
            let line = format!(
                "{players} players, {:7.2} million entries: {first:7.3} s, {again:7.3} s ({rounds} rounds) on the GPU, \
                 {cpu:7.3} s ({} rounds) on the processor",
                entries as f64 / 1e6,
                rounds_of(&sub)
            );
            println!("{line}");
            lines.push((players, entries, line));
        }
        lines.sort();
        println!("---");
        lines.iter().for_each(|(_, _, line)| println!("{line}"));
    }

    fn pot_of(sub: &Of<Resized, MwResized>) -> f64 {
        match sub {
            Of::Two(s) => s.solver.spot.tree.config.starting_pot,
            Of::Three(s) => s.solver.spot.tree.config.starting_pot,
        }
    }

    fn rounds_of(sub: &Of<Resized, MwResized>) -> u32 {
        match sub {
            Of::Two(s) => s.solver.iteration,
            Of::Three(s) => s.solver.iteration,
        }
    }

    /// The same with three players, with one folded too.
    #[test]
    fn a_decision_of_three_players_is_solved_on() {
        const TURN: (&str, &str) = ("Ks9d4c7h", "33, 75");
        const FLOP: (&str, &str) = ("Ks9d4c", "66");
        let loaded = |(board, bets): (&str, &str)| {
            let ranges = [
                "AA,KK,QQ,JJ,99,AKs,KQs,QJs,JTs,T9s,98s,A5s",
                "QQ,JJ,TT,99,88,77,AQs,KJs,QJs,JTs,98s,A4s",
                "AA,QQ,TT,99,88,AKs,AQs,KQs,KJs,JTs,65s",
            ];
            let [bets, raises] = [bets, "a"].map(|t| parse_sizes(t).unwrap());
            let spot = MwSpot::new(MwSpotConfig {
                board: board.into(),
                ranges: ranges.map(String::from),
                tree: MwTreeConfig::uniform(30.0, 90.0, &bets, &raises),
                seats: None,
            });
            let mut solver = MwSolver::new(Arc::new(spot.unwrap()), Storage::Compressed);
            for _ in 0..30 {
                solver.iterate();
            }
            solver
        };
        let bet = [BetSize::PotPct(120.0)];
        // after a check, with other sizes too, and where the third has folded to a bet
        for (spot, path, sizes) in [
            (TURN, vec![act(0)], None),
            (TURN, vec![act(0)], Some(&bet[..])),
            (FLOP, vec![act(0), act(1), act(0)], None),
        ] {
            let branch = Arc::new(loaded(spot).branch_at(&path).unwrap());
            let make = || branch.solver(branch.spot(sizes, None).unwrap(), Storage::Compressed);
            let entries = make().solver.spot.tree.data_size.iter().sum::<u64>();
            assert!(entries > 1_000_000, "too small for a card: {entries}");

            let mut gpu = Of::Three(make());
            let (done, told) = solved(&mut gpu, branch.pot, true);
            assert_eq!(done, Some(true), "{spot:?} {sizes:?}");
            let Of::Three(gpu) = gpu else { unreachable!() };
            let (shown, real) = (*told.last().unwrap(), gpu.gap() / branch.pot * 100.0);
            assert!(told.len() > 1 && shown <= 0.1, "{told:?}");
            assert!((real - shown).abs() < 0.02, "{shown} shown, really {real}");

            if spot == TURN {
                let mut cpu = make();
                while cpu.solver.iteration < gpu.solver.iteration {
                    cpu.solver.iterate();
                }
                let [one, other] = [&gpu, &cpu].map(|s| s.worth().unwrap().ev);
                for p in 0..NP {
                    let off = (one[p] - other[p]).abs() / branch.pot;
                    assert!(off < 0.002, "player {p}: {one:?} and {other:?}");
                }
            }
            let mut told = Of::Three(make());
            assert_eq!(solved(&mut told, branch.pot, false).0, Some(false));
            let Of::Three(told) = told else {
                unreachable!()
            };
            assert_eq!(told.solver.iteration, 0);
        }
    }
}
