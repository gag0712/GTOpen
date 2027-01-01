//! Postflop solves on an Apple silicon GPU (`solver::metal`), for builds with
//! the `metal` feature: Solve Postflop, reports, size comparisons and My Hands.
//! SOLVE CLOSER and OTHER BET SIZES have branch_gpu.rs, the Preflop Lab has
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
    metal::{budget, room_to_solve, three, worthwhile, MetalSolver},
    multiway::{MwSize, MwSolver, MwSpot},
    Solver, Storage,
};

use crate::{
    end_sweep, finish_level, is_bare, lock_unpoisoned, measure_at_stop, record_last_measurement,
    report_on_cpu, restart_for_locks, yield_to_browse, AppState, HistoryPoint, SolveRequest,
    TreeInfo,
};

pub(crate) fn enabled() -> bool {
    std::env::var("SOLVER_GPU").as_deref() != Ok("0")
}

/// Whether the GPU is tried for a solve that nobody watches from the solve
/// bar: it is the faster engine for this tree, and covers it.
pub(crate) fn tries(solver: &Solver) -> bool {
    enabled() && worthwhile(&solver.spot) && MetalSolver::unsupported(solver).is_none()
}

/// `info` with what the page says of the GPU before a solve. It stays as it is
/// for a tree that is the CPU's whatever memory is free.
pub(crate) fn plan(solver: &Solver, info: TreeInfo) -> TreeInfo {
    if !enabled() || !worthwhile(&solver.spot) {
        return info;
    }
    plan_in(solver, info, |need| {
        room_to_solve(&solver.regrets, &solver.strat, need)
    })
}

/// `plan` with the `room` for a solve, given how many bytes it needs. What a
/// tree needs is counted before the page calls it too big: the quick estimate
/// in `info` is for every suit, and a flop in one suit needs a quarter of it.
pub(crate) fn plan_in(
    solver: &Solver,
    mut info: TreeInfo,
    room: impl Fn(u64) -> Option<u64>,
) -> TreeInfo {
    let Some(free) = room(0) else {
        return info; // no Apple silicon GPU
    };
    let fits = |info: &TreeInfo| info.vram_mb <= info.gpu_cap_mb as f64;
    info.gpu_cap_mb = free / 1_000_000;
    if !fits(&info) {
        let need = MetalSolver::need(solver);
        info.vram_mb = need as f64 / 1e6;
        info.gpu_cap_mb = room(need).unwrap_or(free) / 1_000_000;
    }
    info.gpu_available = fits(&info);
    if !info.gpu_available {
        info.gpu_min_mb = info.vram_mb;
    }
    info
}

/// Whether a solve of three players tries the GPU: small trees are the CPU's.
pub(crate) fn tries_three(spot: &MwSpot) -> bool {
    enabled() && three::worthwhile(spot)
}

/// Whether the GPU may have room for a spot of three players of this size
/// (`MwSpot::measure`): `takes_three` says it for sure, of a spot that is built.
pub(crate) fn may_take_three(size: &MwSize) -> bool {
    enabled() && three::may_fit(size)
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

/// GPU memory (MB) a solve of three players may use now that its solver is made,
/// or in a moment.
pub(crate) fn room_three_mb(solver: &MwSolver) -> Option<u64> {
    let need = three::estimate(&solver.spot);
    Some(room_to_solve(&solver.regrets, &solver.strat, need)? / 1_000_000)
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
            let mut st = lock_unpoisoned(&app.status);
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
            if restart_for_locks(&mut s, pct, req.target_exploit_pct, stop) {
                base = s.iteration;
                drop(gpu);
                gpu = MetalSolver::for_solve(&s)?;
            }
        } else if !stop.load(Ordering::Relaxed) {
            // (too young for a restart)
            s.accept_locks();
        }
        crate::solve_in_full(&mut s, app);
        (gpu, pot)
    };
    let mut epoch = lock_unpoisoned(solver).average_epoch;
    lock_unpoisoned(&app.status).gpu = true;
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
        let stopping = stop.load(Ordering::Relaxed);
        let now_gen = lock_gen.load(Ordering::Relaxed);
        if now_gen != seen_gen {
            seen_gen = now_gen;
            let mut s = lock_unpoisoned(solver);
            let restarted = s.average_epoch != epoch;
            gpu.sync_to_cpu(&mut s)?;
            if restarted {
                // a new trust level emptied the CPU's copy (the averages that
                // came back are those from before)
                s.restart_averages_again();
            }
            if let Some(why) = MetalSolver::unsupported(&s) {
                return Err(why.into());
            }
            // (a solve that stops here keeps what it has learned: the next
            // SOLVE restarts it, as on the processor)
            if s.locks_moved() && !stopping {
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
                let mut st = lock_unpoisoned(&app.status);
                st.history.clear();
                st.shown_pct = None;
                st.ends = None;
            } else if stopping {
                // an accuracy measured in this very round is without the locks
                let mut st = lock_unpoisoned(&app.status);
                st.history.pop_if(|h| h.iteration == gpu.iteration);
            }
        }
        if stopping && !is_bare(solver, base, gpu.iteration) {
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
            let mut st = lock_unpoisoned(&app.status);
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
                // (whoever has waited since the check began comes first, as on
                // the processor)
                drop(s);
                yield_to_browse();
                s = lock_unpoisoned(solver);
                if lock_gen.load(Ordering::Relaxed) != seen_gen
                    || s.locks_moved()
                    || s.average_epoch != epoch
                {
                    continue;
                }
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
            let mut st = lock_unpoisoned(&app.status);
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
            let mut st = lock_unpoisoned(&app.status);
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
            report_on_cpu(&solver.spot.config.board, &why);
            None
        }
    }
}
