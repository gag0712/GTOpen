//! Postflop solves on an Apple silicon GPU (`solver::metal`), for builds with
//! the `metal` feature: Solve Postflop, SOLVE CLOSER and OTHER BET SIZES,
//! reports, size comparisons and My Hands. The Preflop Lab has
//! metal_preflop.rs; SHARE SOLVES stay on the CPU.
//!
//! Whether a solve goes to the GPU is decided here, by the size of its tree
//! and the memory free at the time; `SOLVER_GPU=0` keeps every solve on the
//! CPU. Whatever the GPU does not cover goes on, or starts, on the CPU.
//!
//! The solves of two players are here too. Those of three (`metal::three`) are
//! run where the CPU's are: `multiway_api`, `three_reports`, `hands_three`.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

use solver::{
    check_plan::{CheckPlan, CopyPace},
    metal::{
        budget, copy_to_come,
        three::{self, MwMetalSolver},
        worthwhile, MetalSolver,
    },
    multiway::{resize::MwResized, MwSolver, MwSpot},
    resize::Resized,
    Solver, Storage,
};

use crate::{
    end_sweep, finish_level, lock_unpoisoned, measure_at_stop, record_last_measurement,
    resize::{Going, Of},
    restart_for_locks, AppState, HistoryPoint, SolveRequest,
};

pub(crate) fn enabled() -> bool {
    std::env::var("SOLVER_GPU").as_deref() != Ok("0")
}

/// Whether the GPU is tried for a solve that nobody watches from the solve
/// bar: it is the faster engine for this tree, and covers it.
fn tries(solver: &Solver) -> bool {
    enabled() && worthwhile(&solver.spot) && MetalSolver::unsupported(solver).is_none()
}

/// GPU memory (MB) a solve of this tree may use, when it would run there: what
/// the CPU's copy, in the same memory, leaves of it.
pub(crate) fn plan_mb(solver: &Solver) -> Option<u64> {
    let room = budget().filter(|_| enabled() && worthwhile(&solver.spot))?;
    let room = room.saturating_sub(copy_to_come(&solver.regrets, &solver.strat));
    (solver.spot.vram_estimate_bytes() <= room).then_some(room / 1_000_000)
}

/// Whether a solve of three players tries the GPU: small trees are the CPU's.
pub(crate) fn tries_three(spot: &MwSpot) -> bool {
    enabled() && three::worthwhile(spot)
}

/// Whether the GPU solves this spot of three players now: it covers it, and has
/// room for it beside the CPU's copy.
pub(crate) fn takes_three(spot: &MwSpot) -> bool {
    let copy = spot.arena_bytes(Storage::Compressed);
    tries_three(spot) && three::fits(spot, copy)
}

/// GPU memory (MB) a solve of three players takes, when the GPU covers it, and
/// what it may use now beside the CPU's copy of `arena_mb`.
pub(crate) fn plan_three_mb(spot: &MwSpot, arena_mb: f64) -> Option<(f64, u64)> {
    if !tries_three(spot) {
        return None;
    }
    let room = budget()?.saturating_sub((arena_mb * 1e6) as u64);
    Some((three::estimate(spot) as f64 / 1e6, room / 1_000_000))
}

/// GPU memory (MB) a solve of three players may use now that its solver is made.
pub(crate) fn room_three_mb(solver: &MwSolver) -> Option<u64> {
    let room = budget()?.saturating_sub(copy_to_come(&solver.regrets, &solver.strat));
    Some(room / 1_000_000)
}

/// Run a solve on the GPU. False when the CPU has to run it, or the rest of
/// it: the solver then holds a finished round to go on from.
pub(crate) fn solve(
    solver: &Arc<Mutex<Solver>>,
    stop: &Arc<AtomicBool>,
    lock_gen: &AtomicU64,
    app: &Arc<AppState>,
    req: &SolveRequest,
    base: u32,
) -> bool {
    // small trees are the CPU's: nothing to tell the user
    if !enabled() || !worthwhile(&lock_unpoisoned(solver).spot) {
        return false;
    }
    match solve_loop(solver, stop, lock_gen, app, req, base) {
        Ok(()) => true,
        Err(why) => {
            let round = lock_unpoisoned(solver).iteration;
            println!("solving on the CPU from round {round}: {why}");
            let mut st = app.status.lock().unwrap();
            st.gpu = false;
            st.gpu_note = format!("Solving on the CPU: {why}");
            st.iteration = round;
            st.history.retain(|h| h.iteration <= round);
            false
        }
    }
}

/// `gpu_solve_inner` of the CUDA build for this engine. A change of the locks
/// builds the GPU's solver anew from the CPU's.
fn solve_loop(
    solver: &Arc<Mutex<Solver>>,
    stop: &Arc<AtomicBool>,
    lock_gen: &AtomicU64,
    app: &Arc<AppState>,
    req: &SolveRequest,
    mut base: u32,
) -> Result<(), String> {
    let _card = crate::card::take(stop, || {});
    let start = Instant::now();
    let mut seen_gen = lock_gen.load(Ordering::Relaxed);
    let (mut gpu, pot) = {
        let mut s = lock_unpoisoned(solver);
        let pot = s.spot.tree.config.starting_pot;
        let mut gpu = MetalSolver::for_solve(&s)?;
        if s.iteration > solver::warm::WARM_CLOCK && s.locks_moved() {
            let pct = gpu.exploitability(&s)? / pot * 100.0;
            if restart_for_locks(&mut s, pct, req.target_exploit_pct) {
                base = s.iteration;
                drop(gpu);
                gpu = MetalSolver::for_solve(&s)?;
            }
        }
        s.accept_locks();
        (gpu, pot)
    };
    let mut epoch = lock_unpoisoned(solver).average_epoch;
    app.status.lock().unwrap().gpu = true;
    println!(
        "solving on the GPU (Metal), {:.1} GB",
        gpu.bytes() as f64 / 1e9
    );

    let mut level_start = Instant::now();
    let mut plan = CheckPlan::postflop(base, req.target_exploit_pct).every(base, req.check_every);
    let mut copies = CopyPace::new();
    loop {
        // locks that changed come before STOP: the accuracy on show for a
        // stopped solve is that of the spot with them
        let now_gen = lock_gen.load(Ordering::Relaxed);
        if now_gen != seen_gen {
            seen_gen = now_gen;
            let mut s = lock_unpoisoned(solver);
            // a new trust level restarted the CPU's copy already
            if s.average_epoch == epoch {
                gpu.sync_to_cpu(&mut s)?;
            }
            if let Some(why) = MetalSolver::unsupported(&s) {
                return Err(why.into());
            }
            if s.locks_moved() {
                let rounds = s.iteration;
                s.restart_after_locks(rounds);
            }
            drop(gpu);
            gpu = MetalSolver::for_solve(&s)?;
            if s.average_epoch != epoch || gpu.iteration < base {
                epoch = s.average_epoch;
                base = gpu.iteration;
                plan.restart(base);
                copies = CopyPace::new();
                level_start = Instant::now();
                let mut st = app.status.lock().unwrap();
                st.history.clear();
                st.shown_pct = None;
                st.ends = None;
            }
        }
        // a warm start has no strategy to show before its first round
        let bare = base == solver::warm::WARM_CLOCK && gpu.iteration == base;
        if stop.load(Ordering::Relaxed) && !bare {
            let mut s = lock_unpoisoned(solver);
            // the number shown for a stopped solve belongs to what it leaves
            let last = if measure_at_stop(app, gpu.iteration) {
                Some((gpu.iteration, gpu.exploitability(&s)?))
            } else {
                None
            };
            gpu.sync_to_cpu(&mut s)?;
            s.ensure_symmetric();
            drop(s);
            end_sweep(app);
            let mut st = app.status.lock().unwrap();
            if let Some((it, e)) = last {
                record_last_measurement(&mut st, it, e, pot, start.elapsed().as_secs_f64());
            }
            st.state = "stopped".to_string();
            return Ok(());
        }
        gpu.iterate()?;
        let it = gpu.iteration;
        let run_it = it.saturating_sub(base);
        if plan.due(it) || run_it >= req.max_iterations {
            let mut s = lock_unpoisoned(solver);
            // locks or a trust level that changed meanwhile come first
            if lock_gen.load(Ordering::Relaxed) != seen_gen || s.average_epoch != epoch {
                continue;
            }
            let e = gpu.exploitability(&s)?;
            let pct = e / pot * 100.0;
            plan.measured(it, pct);
            copies.measured(pct);
            let ends = plan.ends(base.saturating_add(req.max_iterations));
            let finished = pct <= req.target_exploit_pct || run_it >= req.max_iterations;
            if finished {
                gpu.sync_to_cpu(&mut s)?;
                let readout = s.trust_readout().ok();
                let seconds = level_start.elapsed().as_secs_f64();
                if finish_level(&mut s, app, readout, run_it, seconds) {
                    let why = MetalSolver::unsupported(&s);
                    return Err(why.unwrap_or("the next trust level").into());
                }
                s.ensure_symmetric();
            }
            drop(s);
            let mut st = app.status.lock().unwrap();
            st.ends = ends;
            st.iteration = it;
            st.exploit_chips = e;
            st.exploit_pct = pct;
            st.elapsed_secs = start.elapsed().as_secs_f64();
            st.history.push(HistoryPoint {
                iteration: it,
                exploit_pct: pct,
            });
            if finished {
                st.shown_pct = Some(pct);
                st.state = "done".to_string();
                return Ok(());
            }
        } else {
            let mut copied = false;
            if copies.due_to_read() {
                gpu.synchronize()?;
                let mut s = lock_unpoisoned(solver);
                // (as above)
                if lock_gen.load(Ordering::Relaxed) == seen_gen && s.average_epoch == epoch {
                    copies.copied(|| gpu.sync_to_cpu(&mut s))?;
                    copied = true;
                }
            }
            let mut st = app.status.lock().unwrap();
            if copied {
                st.shown_pct = st.history.last().map(|h| h.exploit_pct);
            }
            st.iteration = it;
            st.elapsed_secs = start.elapsed().as_secs_f64();
        }
    }
}

/// `report_solve_inner` on the GPU: (rounds, accuracy in % of the pot or -1
/// when stopped, engine). None when the CPU has to solve it; the solver is as
/// it was then.
pub(crate) fn report_solve(
    solver: &mut Solver,
    max_iterations: u32,
    target: f64,
    stop: &AtomicBool,
    seen: &dyn Fn(u32, f64),
) -> Option<(u32, f64, &'static str)> {
    if !tries(solver) {
        return None;
    }
    let mut run = || -> Result<(u32, f64), String> {
        let mut gpu = MetalSolver::for_solve(solver)?;
        let pot = solver.spot.tree.config.starting_pot;
        let base = gpu.iteration;
        let pct = loop {
            if stop.load(Ordering::Relaxed) {
                break -1.0;
            }
            gpu.iterate()?;
            let it = gpu.iteration - base;
            if it.is_multiple_of(20) || it >= max_iterations {
                let pct = gpu.exploitability(solver)? / pot * 100.0;
                seen(it, pct);
                if pct <= target || it >= max_iterations {
                    break pct;
                }
            }
        };
        gpu.sync_to_cpu(solver)?;
        solver.accept_locks();
        Ok((gpu.iteration, pct))
    };
    match run() {
        Ok((rounds, pct)) => Some((rounds, pct, "gpu")),
        Err(why) => {
            println!(
                "report: no GPU solve of {} ({why}); solving on CPU",
                solver.spot.config.board
            );
            None
        }
    }
}

/// The engine of two players or of three, as `branch_solve` uses it. `Cpu` is
/// the solve it takes over.
trait Engine: Sized {
    type Cpu;
    fn tries(cpu: &Self::Cpu) -> bool;
    fn start(cpu: &Self::Cpu) -> Result<Self, String>;
    fn round(&self) -> u32;
    /// One round; false when `going` ended it on the way.
    fn step(&mut self, going: Going) -> Result<bool, String>;
    /// How far the play is from the best, in chips.
    fn gap(&mut self, cpu: &Self::Cpu) -> Result<f64, String>;
    fn give(&mut self, cpu: &mut Self::Cpu) -> Result<(), String>;
}

impl Engine for MetalSolver {
    type Cpu = Resized;
    fn tries(cpu: &Resized) -> bool {
        tries(&cpu.solver)
    }
    fn start(cpu: &Resized) -> Result<Self, String> {
        MetalSolver::for_solve(&cpu.solver)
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

impl Engine for MwMetalSolver {
    type Cpu = MwResized;
    fn tries(cpu: &MwResized) -> bool {
        tries_three(&cpu.solver.spot)
    }
    fn start(cpu: &MwResized) -> Result<Self, String> {
        MwMetalSolver::for_solve(&cpu.solver)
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

/// The solve of a decision and what comes after it (`resize.rs`) on the GPU: to
/// `target` % of `pot`, `rounds` at the most, `watch` told of each accuracy.
/// `Some(false)` when `going` said to end. None when the CPU has to solve it;
/// the solver is as it was then.
pub(crate) fn branch_solve(
    sub: &mut Of<Resized, MwResized>,
    pot: f64,
    target: f64,
    rounds: u32,
    going: Going,
    watch: &dyn Fn(f64, Option<Instant>) -> bool,
) -> Option<bool> {
    match sub {
        Of::Two(s) => solve_on::<MetalSolver>(s, pot, target, rounds, going, watch),
        Of::Three(s) => solve_on::<MwMetalSolver>(s, pot, target, rounds, going, watch),
    }
}

/// `branch_solve` with the engine `E`.
fn solve_on<E: Engine>(
    cpu: &mut E::Cpu,
    pot: f64,
    target: f64,
    rounds: u32,
    going: Going,
    watch: &dyn Fn(f64, Option<Instant>) -> bool,
) -> Option<bool> {
    if !E::tries(cpu) {
        return None;
    }
    let mut run = || -> Result<bool, String> {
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
    };
    let done = run();
    if let Err(why) = &done {
        println!("solving from a decision on the CPU: {why}");
    }
    done.ok()
}
