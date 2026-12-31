//! My Hands: a flop three players took, solved with the three-player engine
//! and walked like a two-player one (hands.rs).
//!
//! A job is a three-player one when its `spot` has `ranges`: the spot is then
//! what `/api/mw/spot` takes, `hero` and every step's `who` are 0, 1 or 2 in
//! the order of play after the flop, and a player who folds on the way leaves
//! the other two playing on down that branch of the same solve.
//!
//! A three-player flop is many times a two-player one, so the job brings its
//! bet menus as a ladder, richest first (`spot.sizes`, then `leaner`), each
//! with the hand's real sizes on it. The first one this computer has room
//! for is solved (`choose`), and the result says which (`menu`). What can be
//! told of a menu without building its tree is (`MwSpot::measure`). When none
//! fits, the flop is left out and says so (`left`), as a flop too big for
//! the graphics card is: a check never sits on one flop for hours.
//!
//! A decision has the fields a two-player one has, and `players`, how many
//! were still in; `folds` is how often everybody else folds. WHY goes by what
//! the two others do, not by what they hold, so its splits (`whys`) are what
//! Browse gets for three players (`why_three::of_hand`), and there is no `why`
//! (`{none: "three"}` in a result from before they were kept). An equilibrium
//! of three players is not the only one there is; the loss is measured against
//! the one that was solved.

use solver::multiway::{
    eval::{compatible_mass, showdown_equity},
    query::{action_views, prices, walk, zeros},
    solver::Dealt,
    tree::{KIND_ACTION, NP},
    MwSize, MwSolver, MwSpot, MwSpotConfig,
};

use super::*;
use crate::{
    multiway_api::{self, MwSpotRequest, SizeRow},
    river_sizes::{self, compare_from, Held},
    why_three,
};

/// How much one round on the processor may walk, in strategy entries for each
/// thread the solver runs. A single-raised pot 100 bb deep with wide ranges is
/// 617 million on the leanest menu and took 90 rounds, 2 min 46 s, to 0.3% on
/// the ten threads of an M1 Max (2026-12-25). A flop at the limit takes about
/// ten minutes there and some twenty on slower cores. `SOLVER_THREE_CPU_M`:
/// another limit, millions of entries in all, for tests.
const CPU_ENTRIES_PER_THREAD: f64 = 200e6;
/// How far into that limit a menu richer than the leanest may go: a check has
/// many flops, and more sizes are not worth twice the wait for each.
const RICHER_SHARE: f64 = 0.5;
/// How much longer a round takes when prizes or a side game are played for:
/// then it also counts which of two opponents wins (measured with prizes, 1.27
/// to 1.38 on that Mac).
const PRIZES: f64 = 1.3;
/// Largest tree tried, in nodes (0.7 GB of tree).
const MAX_NODES: usize = 16_000_000;
/// The most a node of the tree takes, and beside it in 16-bit arenas, bytes:
/// itself 40, its scales 16, its place under its parent 4, and a little for the
/// cards that cannot come and the menus, which all the cards of a deal share.
const NODE_BYTES: f64 = 62.0;
/// How many times as long a number of three players takes as one of two, on a
/// graphics card (the original's owner timed an RTX 5090) and without one.
const AS_TWO: [f64; 2] = [10.0, 5.0];
/// Rounds before the first accuracy check of a solve-on: the line behind the
/// user's play starts with no average at all.
const ASIDE_FIRST: u32 = 40;

/// The leaner bet menus of a three-player job, richest first.
pub(super) type Leaner = Vec<Vec<SizeRow>>;

/// One menu's tree and what solving it needs.
struct Sized {
    spot: MwSpot,
    menu: usize,
    /// The engine it was picked for.
    card: bool,
    /// The least it can do with on the card, MB (0: picked for the processor).
    least_mb: f64,
}

fn cpu_limit() -> f64 {
    std::env::var("SOLVER_THREE_CPU_M")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map_or_else(
            || CPU_ENTRIES_PER_THREAD * rayon::current_num_threads() as f64,
            |m| m * 1e6,
        )
}

/// How much a round of this spot has to do, to hold against `cpu_limit`.
fn a_round(spot: &MwSpot) -> f64 {
    let prizes = if spot.icm.is_some() { PRIZES } else { 1.0 };
    prizes * spot.walked_entries()
}

/// The least a spot can do with on the graphics card, MB: in 16-bit numbers, a
/// part at a time (on a Mac the whole of it). 0 in a build without an engine
/// for it.
fn least_on_card(spot: &MwSpot) -> f64 {
    #[cfg(feature = "card")]
    {
        let algo = solver::cfr::Algorithm::Dcfr;
        solver::multiway::gpu::estimate_with_small(spot, algo).2 as f64 / 1e6
    }
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    {
        solver::metal::three::estimate(spot) as f64 / 1e6
    }
    #[cfg(not(any(feature = "card", all(feature = "metal", target_os = "macos"))))]
    {
        let _ = spot;
        0.0
    }
}

/// What a three-player flop may be solved on beside the processor.
#[derive(Clone, Copy)]
enum Gpu {
    No,
    /// A graphics card, and how much of it (MB) a solve may use.
    Card(f64),
    /// A Mac's own. It has the processor's memory, so what is free is asked
    /// anew for every tree. That is its only limit: 532 million entries take
    /// 9.7 GB and an M1 Max a third of a second a round, so what fits a Mac is
    /// solved well within what `CPU_ENTRIES_PER_THREAD` allows.
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    Mac,
}

/// The GPU for a three-player flop when the card's budget is `card_mb`. This
/// engine takes a smaller share of the card than the one for two players on
/// Windows, and a menu it then refuses would be tried in place of a leaner one
/// that fits.
fn gpu_for(card_mb: Option<f64>) -> Gpu {
    #[cfg(feature = "card")]
    let card_mb = match solver::gpu::vram_info_mb() {
        Some((_, total)) => {
            let most = solver::multiway::gpu::card_share(total * 1_000_000) as f64 / 1e6;
            card_mb.map(|mb| mb.min(most))
        }
        None => card_mb,
    };
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    if crate::metal::enabled() {
        return Gpu::Mac;
    }
    card_mb.map_or(Gpu::No, Gpu::Card)
}

/// The solver's memory (MB) beside its tree.
fn arena_mb(spot: &MwSpot) -> f64 {
    spot.arena_bytes(Storage::Compressed) as f64 / 1e6
}

/// One menu of a job and how big its tree is, counted without building it: a
/// wide one takes seconds and three quarters of a GB to build.
struct Menu {
    /// Its place on the ladder.
    menu: usize,
    cfg: MwSpotConfig,
    size: MwSize,
}

impl Menu {
    /// How much a round of it has to do, to hold against `cpu_limit`.
    fn a_round(&self) -> f64 {
        let tree = &self.cfg.tree;
        let extra = tree.icm.is_some() || tree.side_gains.is_some();
        self.size.swept as f64 * if extra { PRIZES } else { 1.0 }
    }

    /// The solver's memory (MB) with this many bytes for a number pair.
    fn mb(&self, bytes: f64) -> f64 {
        self.size.entries as f64 * bytes / 1e6
    }

    /// The memory (MB) of the solver in 16-bit numbers and of the tree.
    fn need_mb(&self) -> f64 {
        self.mb(4.0) + self.size.nodes as f64 * NODE_BYTES / 1e6
    }

    /// There is memory for both.
    fn fits(&self, cap_mb: f64) -> bool {
        self.need_mb() <= cap_mb
    }

    /// The GPU may have room for it, by what can be told before it is built.
    fn may_take(&self, gpu: Gpu) -> bool {
        match gpu {
            Gpu::No => false,
            Gpu::Card(_) => true,
            #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
            Gpu::Mac => crate::metal::may_take_three(&self.size),
        }
    }

    fn build(&self) -> Result<MwSpot, JobErr> {
        MwSpot::new_with_limit(self.cfg.clone(), Some(MAX_NODES)).map_err(JobErr::Failed)
    }
}

/// The job's menus whose trees are not too big for any computer, richest first.
fn menus(spot: &MwSpotRequest, leaner: &[Vec<SizeRow>]) -> Result<Vec<Menu>, JobErr> {
    let ladder = std::iter::once(None).chain(leaner.iter().map(Some));
    let mut out = Vec::new();
    for (menu, sizes) in ladder.enumerate() {
        let mut req = spot.clone();
        if let Some(sizes) = sizes {
            req.set_sizes(sizes.clone());
        }
        let cfg = multiway_api::spot_config(&req).map_err(JobErr::Failed)?;
        match MwSpot::measure(&cfg, Some(MAX_NODES)) {
            Ok(size) if size.nodes <= MAX_NODES as u64 => out.push(Menu { menu, cfg, size }),
            Ok(_) => {}
            Err(e) if e.starts_with("tree too large") => {}
            Err(e) => return Err(JobErr::Failed(e)),
        }
    }
    Ok(out)
}

/// The richest menu this computer has room for: on the card when there is one,
/// else, unless `gpu_only`, on the processor within `cpu_entries` a round, the
/// richer ones within `RICHER_SHARE` of it. (On a Mac what the GPU has no room
/// for may still be a tree for the processor.) `cap_mb` bounds the memory
/// either way. Only a tree that may be taken is built.
fn choose(
    spot: &MwSpotRequest,
    leaner: &[Vec<SizeRow>],
    cap_mb: f64,
    gpu: Gpu,
    gpu_only: bool,
    cpu_entries: f64,
) -> Result<Sized, JobErr> {
    // (`built`: its tree, where the GPU was asked about it)
    let on_processor = |menu: &Menu, built: Option<MwSpot>| {
        Ok(Sized {
            spot: built.map_or_else(|| menu.build(), Ok)?,
            menu: menu.menu,
            card: false,
            least_mb: 0.0,
        })
    };
    let mut last = None;
    for menu in menus(spot, leaner)? {
        let (fits, mut built, mut least) = (menu.fits(cap_mb), None, 0.0);
        if fits && menu.may_take(gpu) {
            let spot = menu.build()?;
            least = least_on_card(&spot);
            let takes = match gpu {
                Gpu::No => false,
                Gpu::Card(free) => least > 0.0 && least <= free,
                #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
                Gpu::Mac => crate::metal::takes_three(&spot),
            };
            if takes {
                return Ok(Sized {
                    spot,
                    menu: menu.menu,
                    card: true,
                    least_mb: least,
                });
            }
            built = Some(spot);
        }
        let quick = menu.a_round() <= cpu_entries * RICHER_SHARE;
        if fits && !gpu_only && !matches!(gpu, Gpu::Card(_)) && quick {
            return on_processor(&menu, built);
        }
        last = Some((menu, fits, least, built));
    }
    // nothing fits the card, or is quick enough: the leanest menu may still do
    // for the processor
    let Some((menu, fits, least, built)) = last else {
        return Err(JobErr::Left(
            "This three-player flop is too big to solve, even with the fewest bet sizes.".into(),
        ));
    };
    let entries = menu.a_round();
    if fits && !gpu_only && entries <= cpu_entries {
        return on_processor(&menu, built);
    }
    // (rounded apart, or a flop that just does not fit needs "2.6 GB" of 2.6)
    let needs = |mb: f64| format!("{:.1} GB", (mb / 100.0).ceil() / 10.0);
    let room = |mb: f64| format!("{:.1} GB", (mb / 100.0).floor() / 10.0);
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    if fits && matches!(gpu, Gpu::Mac) {
        let spot = built.map_or_else(|| menu.build(), Ok)?;
        if let Some((need, free)) = crate::metal::plan_three_mb(&spot, menu.mb(4.0)) {
            return Err(JobErr::Left(format!(
                "This three-player flop needs {} of memory on this Mac's GPU even with the fewest bet sizes, and {} are free. The processor would take too long.",
                needs(need),
                room(free as f64)
            )));
        }
    }
    Err(JobErr::Left(match gpu {
        Gpu::Card(card) if fits => format!(
            "This three-player flop needs {} on the graphics card even with the fewest bet sizes, and {} are free.",
            needs(least),
            room(card)
        ),
        _ if !fits => format!(
            "This three-player flop needs {} of memory even with the fewest bet sizes, and {cap} may be used.",
            needs(menu.need_mb()),
            cap = room(cap_mb)
        ),
        _ if gpu_only => "No graphics card is free for this three-player flop.".into(),
        _ => format!(
            "This three-player flop is about {:.0} times what this computer's processor solves in a quarter of an hour, even with the fewest bet sizes. It needs a graphics card.",
            (entries / cpu_entries).max(1.1).ceil()
        ),
    }))
}

/// How long the flop's solve takes, for the quickest-first order and the time
/// that is left, in the unit of a two-player flop's size (its MB on a graphics
/// card). 0 for a flop that cannot be solved here, which is then left out at
/// once. Nothing is built for it, so on a GPU this goes by the richest menu
/// that may have room, and the solve may take a leaner one.
pub(super) fn size_of(
    job: &HandJob,
    spot: &MwSpotRequest,
    cap_mb: f64,
    card_mb: Option<f64>,
) -> f64 {
    let (gpu, most) = (gpu_for(card_mb), cpu_limit());
    let Ok(menus) = menus(spot, &job.leaner) else {
        return 0.0;
    };
    let last = menus.last().map(|m| m.menu);
    let taken = menus.iter().find(|m| {
        let share = if Some(m.menu) == last {
            1.0
        } else {
            RICHER_SHARE
        };
        m.fits(cap_mb) && (m.may_take(gpu) || m.a_round() <= most * share)
    });
    let times = AS_TWO[!matches!(gpu, Gpu::Card(_)) as usize];
    taken.map_or(0.0, |m| m.size.swept as f64 * 8.0 * times / 1e6)
}

/// A three-player flop on its way through the check, as `Flop` in hands.rs.
pub(super) struct Flop3<'a> {
    // before `_room`: the memory is free before the claim on it is
    solver: MwSolver,
    menu: usize,
    card: bool,
    least_mb: f64,
    seconds: f64,
    solved: Option<(u32, f64, &'static str)>,
    _room: Option<pipeline::Claim<'a>>,
}

pub(super) fn set_up<'a>(
    check: &Check<'a>,
    job: &HandJob,
    spot: &MwSpotRequest,
) -> Result<Flop3<'a>, JobErr> {
    let card_mb = check
        .batch
        .map_or_else(batch_card_mb, |(_, card)| card.budget_mb());
    let (gpu, cap) = (gpu_for(card_mb), check.cap_mb);
    if check.gpu_only && matches!(gpu, Gpu::No) {
        let why = card_trouble().unwrap_or_else(|| "none is answering".into());
        return Err(card_verdict(0.0, None, &why));
    }
    let sized = choose(spot, &job.leaner, cap, gpu, check.gpu_only, cpu_limit())?;
    let held = arena_mb(&sized.spot) + 2.0 * sized.spot.tree.bytes() as f64 / 1e6;
    let room = check.batch.map(|(room, _)| room.claim(held, cap));
    Ok(Flop3 {
        solver: MwSolver::new(Arc::new(sized.spot), Storage::Compressed),
        menu: sized.menu,
        card: sized.card,
        least_mb: sized.least_mb,
        seconds: 0.0,
        solved: None,
        _room: room,
    })
}

/// How a solve went.
enum Ran {
    Done(u32, f64),
    Stopped,
}

/// Up to `rounds` more rounds on the processor, or until the average gap of
/// the three players is `target` % of the pot; measured from round `first` on.
fn solve_cpu(
    solver: &mut MwSolver,
    rounds: u32,
    target: f64,
    first: u32,
    stop: &AtomicBool,
    seen: &dyn Fn(u32, f64),
) -> Ran {
    let base = solver.iteration;
    let mut plan = solver::check_plan::CheckPlan::postflop(base, target);
    let quit = || stop.load(Ordering::Relaxed);
    loop {
        if !solver.iterate_until(&quit) {
            return Ran::Stopped;
        }
        let ran = solver.iteration - base;
        if ran >= rounds || (ran >= first && plan.due(solver.iteration)) {
            let Some(progress) = solver.progress_until(0.0, &quit) else {
                return Ran::Stopped;
            };
            let pct = progress.exploit_pct_pot;
            plan.measured(solver.iteration, pct);
            seen(ran, pct);
            if pct <= target || ran >= rounds {
                return Ran::Done(ran, pct);
            }
        }
    }
}

/// Up to `rounds` more rounds behind a play that was just made more common
/// (`play_sometimes`): on the GPU if it takes them, else on the processor where
/// that is allowed (`cpu`). None when neither does it.
fn solve_aside(
    solver: &mut MwSolver,
    rounds: u32,
    target: f64,
    stop: &AtomicBool,
    cpu: bool,
) -> Option<Ran> {
    #[cfg(feature = "card")]
    let tried = crate::gpu_there();
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    let tried = crate::metal::tries_three(&solver.spot);
    #[cfg(not(any(feature = "card", all(feature = "metal", target_os = "macos"))))]
    let tried = false;
    if tried {
        match solve_card(solver, rounds, target, ASIDE_FIRST, stop, &|_, _| {}) {
            Ok(ran) => return Some(ran),
            Err(why) => println!("hands: a rare play is not priced on the GPU: {why}"),
        }
    }
    cpu.then(|| solve_cpu(solver, rounds, target, ASIDE_FIRST, stop, &|_, _| {}))
}

/// `solve_cpu` on the graphics card. After an `Err`, which says why the card
/// did not do it, the solver is as it was.
#[cfg(feature = "card")]
fn solve_card(
    solver: &mut MwSolver,
    rounds: u32,
    target: f64,
    first: u32,
    stop: &AtomicBool,
    seen: &dyn Fn(u32, f64),
) -> Result<Ran, String> {
    if !gpu_enabled() {
        return Err("the graphics card is switched off (SOLVER_GPU=0)".into());
    }
    let mut gpu = solver::multiway::gpu::MwGpuSolver::from_solver_with(solver, &three_on_card())?;
    let base = gpu.iteration;
    let mut plan = solver::check_plan::CheckPlan::postflop(base, target);
    let quit = || stop.load(Ordering::Relaxed);
    while !quit() && gpu.iterate_until(&quit)? {
        let ran = gpu.iteration - base;
        if ran >= rounds || (ran >= first && plan.due(gpu.iteration)) {
            let Some(progress) = gpu.progress_until(0.0, Some(&quit))? else {
                break;
            };
            let pct = progress.exploit_pct_pot;
            plan.measured(gpu.iteration, pct);
            seen(ran, pct);
            if pct <= target || ran >= rounds {
                *solver = gpu.to_cpu()?;
                return Ok(Ran::Done(ran, pct));
            }
        }
    }
    Ok(Ran::Stopped)
}

/// The same on a Mac's GPU.
#[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
fn solve_card(
    solver: &mut MwSolver,
    rounds: u32,
    target: f64,
    first: u32,
    stop: &AtomicBool,
    seen: &dyn Fn(u32, f64),
) -> Result<Ran, String> {
    let mut gpu = solver::metal::three::MwMetalSolver::for_solve(solver)?;
    let base = gpu.iteration;
    let mut plan = solver::check_plan::CheckPlan::postflop(base, target);
    let quit = || stop.load(Ordering::Relaxed);
    while gpu.iterate_until(&quit)? {
        let ran = gpu.iteration - base;
        if ran >= rounds || (ran >= first && plan.due(gpu.iteration)) {
            let Some(progress) = gpu.progress_until(0.0, &quit)? else {
                break;
            };
            let pct = progress.exploit_pct_pot;
            plan.measured(gpu.iteration, pct);
            seen(ran, pct);
            if pct <= target || ran >= rounds {
                gpu.sync_to_cpu(solver)?;
                return Ok(Ran::Done(ran, pct));
            }
        }
    }
    Ok(Ran::Stopped)
}

#[cfg(not(any(feature = "card", all(feature = "metal", target_os = "macos"))))]
fn solve_card(
    _solver: &mut MwSolver,
    _rounds: u32,
    _target: f64,
    _first: u32,
    _stop: &AtomicBool,
    _seen: &dyn Fn(u32, f64),
) -> Result<Ran, String> {
    Err("this GTOpen was built without the graphics card engine".into())
}

/// What to say of a card that got three players wrong and two right, or three
/// players in small numbers only.
fn only_for_two() -> Option<&'static str> {
    #[cfg(feature = "card")]
    {
        use solver::device::{refused, refused_three, small_three_refused};
        if refused().is_some() {
            return None;
        }
        if refused_three().is_some() {
            return Some("is not used for three players");
        }
        if small_three_refused().is_some() {
            return Some("could not take this three-player flop");
        }
    }
    None
}

pub(super) fn solve<'a>(check: &Check<'a>, mut flop: Flop3<'a>) -> Result<Flop3<'a>, JobErr> {
    let t0 = std::time::Instant::now();
    let (rounds, target) = (check.max_iterations, check.target);
    let on_card = flop
        .card
        .then(|| solve_card(&mut flop.solver, rounds, target, 0, check.stop, check.seen));
    let (ran, engine) = match on_card {
        Some(Ok(ran)) => (ran, "gpu"),
        Some(Err(why)) if check.gpu_only => {
            return Err(match only_for_two() {
                // (the hands of two go on)
                Some(what) => JobErr::Left(format!("The graphics card {what}: {why}.")),
                None => card_verdict(flop.least_mb, card_mb(), &why),
            });
        }
        Some(Err(why)) if a_round(&flop.solver.spot) > cpu_limit() => {
            return Err(JobErr::Left(format!(
                "The graphics card could not take this three-player flop ({why}), and it is too big for the processor."
            )));
        }
        _ => {
            let ran = solve_cpu(&mut flop.solver, rounds, target, 0, check.stop, check.seen);
            (ran, "cpu")
        }
    };
    let Ran::Done(iterations, pct) = ran else {
        return Err(JobErr::Stopped);
    };
    flop.solved = Some((iterations, pct, engine));
    flop.seconds = t0.elapsed().as_secs_f64();
    Ok(flop)
}

/// One node on the hand's way: who acts, what they can do and how often their
/// range does it, and what each player holds there.
struct At {
    node: u32,
    reach: [Vec<f32>; NP],
    dealt: Dealt,
    actions: Vec<solver::query::ActionView>,
    sigma: Vec<f32>,
    freqs: Vec<f64>,
}

impl At {
    fn reaches(&self) -> [&[f32]; NP] {
        std::array::from_fn(|k| &self.reach[k][..])
    }
}

/// The user's decision and the numbers around it.
struct Mine<'a> {
    solver: &'a MwSolver,
    at: &'a At,
    /// The user's seat and the place of their cards in its range.
    who: usize,
    hand: usize,
}

impl Mine<'_> {
    fn mass(&self) -> f32 {
        self.mass_with(self.at.reaches())
    }

    fn mass_with(&self, reach: [&[f32]; NP]) -> f32 {
        let spot = &*self.solver.spot;
        let mut mass = vec![0f32; spot.hands[self.who].len()];
        compatible_mass(spot, self.who, reach, &mut mass);
        mass[self.hand]
    }

    /// The share of the pot the user's cards win against everything the
    /// others still in hold, with no more betting (a tie shares it).
    fn equity(&self) -> Option<f32> {
        let spot = &*self.solver.spot;
        let mut mass = vec![0f32; spot.hands[self.who].len()];
        compatible_mass(spot, self.who, self.at.reaches(), &mut mass);
        let live = spot.tree.nodes[self.at.node as usize].live;
        let dealt = self.at.dealt.as_slice();
        let eq = showdown_equity(spot, live, dealt, self.who, self.at.reaches(), &mass);
        Some(eq[self.hand]).filter(|x| !x.is_nan())
    }

    /// What each action is worth to the user's cards, in chips from here on,
    /// when they play their best reply afterwards against the others' solved
    /// play (as `exploit_view`, which refuses the first street of a big tree).
    fn values(&self) -> Vec<Option<f32>> {
        let (spot, mass) = (&*self.solver.spot, self.mass());
        let node = &spot.tree.nodes[self.at.node as usize];
        let values: Vec<Vec<f32>> = (0..self.at.actions.len())
            .map(|a| {
                let child = spot.tree.child(node, a);
                let (reach, dealt) = (self.at.reaches(), self.at.dealt);
                let cfv = self.solver.node_values(child, self.who, reach, dealt, true);
                vec![cfv[self.hand]]
            })
            .collect();
        let zero = zeros(spot, node, self.who, &[mass], &values)[0];
        let ev = |v: &Vec<f32>| (mass > 0.0).then(|| (v[0] as f64 / mass as f64 - zero) as f32);
        values.iter().map(ev).collect()
    }

    /// How often everybody else folds to each bet or raise, against someone
    /// holding the user's cards; `None` where nobody was trained on the reply
    /// (`folds_of` in hands.rs).
    fn folds(&self, chosen: usize) -> Vec<Option<f64>> {
        let tree = &self.solver.spot.tree;
        let node = &tree.nodes[self.at.node as usize];
        let all = self.mass() as f64;
        self.at
            .actions
            .iter()
            .enumerate()
            .map(|(a, action)| {
                let loud = matches!(action.kind.as_str(), "bet" | "raise");
                if !loud || (a != chosen && self.at.freqs[a] < PLAYED as f64) || all <= 0.0 {
                    return None;
                }
                let mut reach = self.at.reach.clone();
                let mut idx = tree.child(node, a);
                // each of the others in turn, on the branch where they fold
                loop {
                    let next = &tree.nodes[idx as usize];
                    if next.kind != KIND_ACTION || next.player as usize == self.who {
                        break;
                    }
                    let views = action_views(self.solver, idx);
                    let fold = views.iter().position(|v| v.kind == "fold")?;
                    let (k, sigma) = (next.player as usize, self.solver.average_strategy(idx));
                    let nh = reach[k].len();
                    for (r, s) in reach[k].iter_mut().zip(&sigma[fold * nh..]) {
                        *r *= s;
                    }
                    idx = tree.child(next, fold);
                }
                let folded = self.mass_with(std::array::from_fn(|k| &reach[k][..]));
                // the last fold ends the hand: anything else is no fold of all
                let ended = tree.nodes[idx as usize].live.count_ones() == 1;
                ended.then(|| (folded as f64 / all).clamp(0.0, 1.0))
            })
            .collect()
    }

    /// WHY: the user's action at the end of `path` against every other choice
    /// there, for their cards alone, read while the flop's solve is still
    /// here. A choice the range hardly makes has no solved line to read and is
    /// left out (`whys_of` in hands.rs). `None`: STOP arrived.
    fn whys(
        &self,
        path: &[PathStep],
        chosen: usize,
        stop: &AtomicBool,
    ) -> Result<Option<Vec<serde_json::Value>>, String> {
        let (s, at) = (self.solver, self.at);
        let kinds = why_three::kinds(s, path)?;
        let mut out = Vec::new();
        for [base, target] in why_three::against_others(&at.actions, &at.freqs, chosen) {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let plan = s.reasons_plan(path, Some(base), Some(target))?;
            let plan = plan.for_hand(self.hand);
            let mut acc = s.reasons_acc(&plan);
            s.reasons_step(&plan, 0..plan.len(), &mut acc);
            let view = s.reasons_finish(&plan, acc, &kinds)?;
            out.extend(why_three::of_hand(&view, 0));
        }
        Ok(Some(out))
    }
}

/// The river with the two players who are left in it, for SIZES
/// (river_sizes.rs): who they are, the spot from the decision on, and what each
/// of them holds there. `None` before the river and while all three are in.
///
/// The player who folded took two cards along that nobody else can have. A
/// solve of two players has no place for that, so each hand counts here by how
/// much of the folded range is left beside it: exact for one player's hand on
/// its own, and next to it for two of them together.
fn two_left(spot: &MwSpot, at: &At, board: &[u8]) -> Option<([usize; 2], SpotConfig, [Held; 2])> {
    let (node, cfg) = (&spot.tree.nodes[at.node as usize], &spot.tree.config);
    let (two, gone): (Vec<usize>, Vec<usize>) = (0..NP).partition(|k| node.live & (1 << k) != 0);
    let (&[first, second], &[gone], 2) = (&two[..], &gone[..], node.street) else {
        return None;
    };
    let two = [first, second];
    let left = |k: usize| cfg.stacks[k] - (node.put[k] as f64 - spot.tree.root_put());
    let river = |k: usize| std::array::from_fn(|_| cfg.sizing[k][2].clone());
    let icm = cfg.icm.clone().map(|mut icm| {
        icm.behind = Some(two.map(left).to_vec());
        icm.others.push(left(gone));
        if let Some(bounties) = &mut icm.bounties {
            bounties.elsewhere += bounties.seats[gone];
            bounties.seats = two.map(|k| bounties.seats[k]).to_vec();
        }
        icm
    });
    let gains = cfg.side_gains.as_ref();
    let tree = TreeConfig {
        starting_pot: node.put.iter().map(|&x| x as f64).sum(),
        effective_stack: left(first).min(left(second)),
        rake_pct: cfg.rake_pct,
        rake_cap: cfg.rake_cap,
        oop: river(first),
        ip: river(second),
        allin_threshold: 1.0,
        add_allin: false,
        // the menu's own bound keeps a tree of three players small
        max_raises: default_max_raises(),
        single_action_rows: None,
        carry_aggressor_through_checks: None,
        icm,
        side_gains: gains.map(|g| two.map(|w| two.map(|p| g[w][p]).to_vec()).to_vec()),
        seven_deuce: None,
        add_lines: Vec::new(),
        remove_lines: Vec::new(),
    };
    let folded: Vec<(u64, f64)> = spot.hands[gone]
        .iter()
        .zip(&at.reach[gone])
        .filter(|(_, r)| **r > 0.0)
        .map(|(h, r)| (h.mask, *r as f64))
        .collect();
    let held = two.map(|k| -> Held {
        let hands = spot.hands[k].iter().zip(&at.reach[k]);
        hands
            .map(|(h, r)| {
                let beside = folded.iter().filter(|f| f.0 & h.mask == 0);
                let beside: f64 = beside.map(|f| f.1).sum();
                (h.c1, h.c2, (*r as f64 * beside) as f32)
            })
            .collect()
    });
    let here = SpotConfig {
        board: board
            .iter()
            .map(|&c| solver::cards::card_to_string(c))
            .collect(),
        // (they are read off `held`)
        range_oop: String::new(),
        range_ip: String::new(),
        tree,
    };
    Some((two, here, held))
}

fn look(solver: &MwSolver, path: &[PathStep]) -> Result<Option<(usize, At)>, String> {
    let (idx, reach, dealt) = walk(solver, path)?;
    let node = &solver.spot.tree.nodes[idx as usize];
    if node.kind != KIND_ACTION {
        return Ok(None);
    }
    let who = node.player as usize;
    let sigma = solver.average_strategy(idx);
    let nh = reach[who].len();
    let total: f64 = reach[who].iter().map(|&r| r as f64).sum();
    let freqs = sigma
        .chunks_exact(nh)
        .map(|does| {
            let sum: f64 = does
                .iter()
                .zip(&reach[who])
                .map(|(&s, &r)| s as f64 * r as f64)
                .sum();
            if total > 1e-12 {
                sum / total
            } else {
                0.0
            }
        })
        .collect();
    let at = At {
        node: idx,
        actions: action_views(solver, idx),
        reach,
        dealt,
        sigma,
        freqs,
    };
    Ok(Some((who, at)))
}

/// `walk_hand` of hands.rs for three players. `Ok(None)`: STOP arrived.
/// `aside`: how the solve goes on, some rounds to some accuracy, to price a play
/// of the user's own that it hardly makes (`solve_aside`).
fn walk_three(
    solver: &mut MwSolver,
    job: &HandJob,
    solved: (u32, f64),
    stop: &AtomicBool,
    aside: &dyn Fn(&mut MwSolver, u32, f64) -> Option<Ran>,
) -> Result<Option<Walked>, String> {
    let cards = solver::cards::parse_cards(&job.combo).map_err(|e| format!("your cards: {e}"))?;
    let &[c1, c2] = &cards[..] else {
        return Err("your cards must be two cards".into());
    };
    let hand = solver.spot.hands[job.hero]
        .iter()
        .position(|h| same_combo((h.c1, h.c2), (c1, c2)));
    let mut path: Vec<PathStep> = Vec::new();
    let mut out = Walked {
        decisions: Vec::new(),
        cut: serde_json::Value::Null,
        aside_rounds: 0,
    };
    // what each player had put in when the street began
    let mut before = [solver.spot.tree.root_put() as f32; NP];
    let mut board = solver.spot.board.clone();
    for step in &job.steps {
        let (who, action, to) = match step {
            Step::Card { card } => {
                path.push(PathStep::Card { card: card.clone() });
                // the tree ended before the hand did (an all-in)
                let Ok((idx, _, dealt)) = walk(solver, &path) else {
                    break;
                };
                before = solver.spot.tree.nodes[idx as usize].put;
                board.truncate(solver.spot.board.len());
                board.extend(dealt.as_slice());
                continue;
            }
            Step::Action { who, action, to } => (*who, action.as_str(), *to),
        };
        let Ok(Some((actor, mut at))) = look(solver, &path) else {
            break; // only cards are left in the tree, or nothing is
        };
        let node = solver.spot.tree.nodes[at.node as usize].clone();
        let tree_cut =
            |why: String| serde_json::json!({"street": node.street, "who": "tree", "why": why});
        if actor != who {
            out.cut = tree_cut("the action does not fit the tree here".into());
            break;
        }
        // a call is said as the total in front of the player, like a bet
        let mine = (node.put[who] - before[who]) as f64;
        for a in at.actions.iter_mut().filter(|a| a.kind == "call") {
            a.amount += mine;
        }
        let chosen = match pick_action(&at.actions, action, to) {
            Ok(i) => i,
            Err(why) => {
                out.cut = tree_cut(why);
                break;
            }
        };
        let players = node.live.count_ones();
        let label = at.actions[chosen].label.clone();
        if who != job.hero {
            if at.freqs[chosen] < PLAYED as f64 {
                let eq = hand.and_then(|hand| {
                    let me = Mine {
                        solver,
                        at: &at,
                        who: job.hero,
                        hand,
                    };
                    me.equity()
                });
                // what the user's chips mean in prize money there, if it is
                // their turn next
                path.push(PathStep::Action { index: chosen });
                let next = walk(solver, &path)?.0 as usize;
                let next = &solver.spot.tree.nodes[next];
                let theirs = next.kind == KIND_ACTION && next.player as usize == job.hero;
                let prices = if theirs { prices(solver, &path)? } else { None };
                out.cut = serde_json::json!({
                    "street": node.street, "who": "other", "players": players,
                    "seat": who, "pos": solver.spot.config.seats.as_ref().map(|s| &s[who]),
                    "action": label, "freq": at.freqs[chosen], "eq": eq, "prices": prices,
                });
                break;
            }
            path.push(PathStep::Action { index: chosen });
            continue;
        }
        let hand = hand.ok_or("your cards are not in your range")?;
        let nh = at.reach[who].len();
        let own: Vec<f32> = (0..at.actions.len())
            .map(|a| at.sigma[a * nh + hand])
            .collect();
        let weight = solver.spot.weights[who][hand];
        let held = if weight > 0.0 {
            (at.reach[who][hand] / weight) as f64
        } else {
            0.0
        };
        // a fold ends the hand: what it is worth needs no solve behind it
        let rare = at.freqs[chosen] < PLAYED as f64 && at.actions[chosen].kind != "fold";
        let eq = Mine {
            solver,
            at: &at,
            who,
            hand,
        }
        .equity();
        if rare {
            solver.play_sometimes(&path, chosen)?;
            let target = (solved.1 * 0.5).clamp(ASIDE_TARGET.0, ASIDE_TARGET.1);
            let rounds = (solved.0 * 2).clamp(ASIDE_ROUNDS.0, ASIDE_ROUNDS.1);
            match aside(solver, rounds, target) {
                Some(Ran::Done(ran, _)) => out.aside_rounds += ran,
                Some(Ran::Stopped) => return Ok(None),
                None => {
                    out.cut = serde_json::json!({
                        "street": node.street, "who": "you", "players": players,
                        "action": label, "freq": at.freqs[chosen],
                    });
                    break;
                }
            }
        }
        let me = Mine {
            solver,
            at: &at,
            who,
            hand,
        };
        let evs = me.values();
        let folds = me.folds(chosen);
        let Some(whys) = me.whys(&path, chosen, stop)? else {
            return Ok(None);
        };
        // the river alone, once per bet size, when two are left to play it
        let can_bet = at.actions.iter().any(|a| a.kind == "check");
        let river = two_left(&solver.spot, &at, &board).filter(|_| can_bet);
        let sizes = match river {
            Some((two, here, held)) => {
                let (me, bet) = ((who == two[1]) as usize, (action == "bet").then_some(to));
                compare_from(here, &held, me, (c1, c2), bet, stop)
            }
            None => Ok(Some(serde_json::Value::Null)),
        };
        let Some(sizes) = river_sizes::kept(sizes) else {
            return Ok(None);
        };
        out.decisions.push(serde_json::json!({
            "street": node.street,
            "board": board.iter().map(|&c| solver::cards::card_to_string(c)).collect::<Vec<_>>(),
            "pot": node.put.iter().map(|&x| x as f64).sum::<f64>(),
            "players": players,
            "actions": at.actions,
            "freqs": at.freqs,
            "mine": own,
            "held": held,
            "chosen": chosen,
            "evs": evs,
            "loss": loss_of(&evs, &at.freqs, &at.actions, chosen),
            "aside": rare,
            "why": null,
            "whys": whys,
            "opp": null,
            "eq": eq,
            "folds": folds,
            "sizes": sizes,
            "prices": prices(solver, &path)?,
            "path": path,
        }));
        path.push(PathStep::Action { index: chosen });
    }
    Ok(Some(out))
}

pub(super) fn read(check: &Check, job: &HandJob, flop: Flop3) -> Result<serde_json::Value, JobErr> {
    let Flop3 {
        mut solver,
        menu,
        seconds,
        solved,
        _room,
        ..
    } = flop;
    let (iterations, pct, engine) = solved.expect("solved before it is read");
    let t0 = std::time::Instant::now();
    solver.ensure_symmetric();
    // the processor only where it may, and for a tree that is no work for hours
    let cpu = !check.gpu_only && a_round(&solver.spot) <= cpu_limit();
    let aside = |solver: &mut MwSolver, rounds: u32, target: f64| {
        let mut solve = || solve_aside(solver, rounds, target, check.stop, cpu);
        // another hand's flop may be on the card: this one takes its turn
        match check.batch {
            Some((_, card)) => card.alone(solve),
            None => solve(),
        }
    };
    let walked = walk_three(&mut solver, job, (iterations, pct), check.stop, &aside)
        .map_err(JobErr::Failed)?
        .ok_or(JobErr::Stopped)?;
    Ok(serde_json::json!({
        "ok": true,
        "players": NP,
        "menu": menu,
        "rules": solver.spot.tree.rules,
        "iterations": iterations,
        "exploit_pct": pct,
        "engine": engine,
        "seconds": seconds + t0.elapsed().as_secs_f64(),
        "aside_rounds": walked.aside_rounds,
        "decisions": walked.decisions,
        "cut": walked.cut,
    }))
}

pub(super) fn check_job(job: &HandJob, spot: &MwSpotRequest) -> Result<(), String> {
    if job.lab.is_some() {
        return Err("only a two-player flop names a Preflop Lab export".into());
    }
    if job.leaner.len() > 8 {
        return Err("too many bet menus".into());
    }
    let cfg = multiway_api::spot_config(spot)?;
    for sizes in &job.leaner {
        let mut lean = spot.clone();
        lean.set_sizes(sizes.clone());
        multiway_api::spot_config(&lean)?;
    }
    for (i, text) in cfg.ranges.iter().enumerate() {
        let r = Range::parse(text).map_err(|e| format!("range {}: {e}", i + 1))?;
        if r.weights.iter().all(|w| *w <= 0.0) {
            return Err(format!("range {} is empty", i + 1));
        }
    }
    let board = solver::cards::parse_cards(&cfg.board)?;
    if board.len() != 3 {
        return Err("the spot starts on the flop: three board cards".into());
    }
    super::check_cards(job, &board)
}

#[cfg(test)]
#[path = "hands_three_tests.rs"]
mod tests;
