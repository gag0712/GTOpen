//! Browse's "other bet sizes" box and "closer from here" above it: solve on
//! from the decision on screen (`solver::resize`) and show the answer on the
//! same page. With other sizes for the player to act that is one solve per
//! menu asked for, closer is one solve with the sizes the solve has.
//!
//! It works for the loaded spot whether two players are in it or three
//! (`solver::multiway::resize`): `Of` holds the parts of the one or the other.
//!
//! The session's solver is only read, before the first solve: its strategies,
//! locks and saves never change, however the work ends. Only the newest
//! request is worked on. It ends early, and its answers go, when the user
//! stops it, a solve starts, a lock changes or the spot is replaced.
//!
//! The solves run on the graphics card or a Mac's GPU where that is faster
//! (`branch_gpu`), else on the processor.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use solver::{
    check_plan::CheckPlan,
    multiway::{
        query::MwNodeView,
        resize::{MwBranch, MwResized},
        MwSolver, MwSpot,
    },
    query::PathStep,
    resize::{Branch, Resized},
    store::Storage,
    tree::{parse_sizes, BetSize},
    warm::WARM_CLOCK,
    NodeView, Solver, Spot,
};

use crate::{
    bad_request, lock_unpoisoned, multiway4_api, multiway_api,
    why::{leftover_hands, name_of, never_solved},
    ApiError, AppState,
};

/// Accuracy of a solve with other sizes, % of the pot at the decision (as
/// size sweeps).
const TARGET: f64 = 0.15;
/// Accuracy of a closer solve, or half of what the loaded play is off when
/// that is less. Measured at eight decisions of a flop and a turn: at 0.05%
/// the range's shares are within 2 points of where they settle, at 0.15%
/// within 6 in half the rounds.
const CLOSER: f64 = 0.05;
/// An action that less of the range takes than this has leftovers behind it,
/// not a range. Measured on a flop solved to 0.27% and to 0.06% and a turn to
/// 0.28% and to 0.02%: of the actions under 1% three in 32 were still taken
/// about as often in the closer solve, of those from 2 to 5% 22 in 26.
const LEFTOVERS: f32 = 0.01;
const ROUNDS: u32 = 1000;
/// Menus in one request.
const MENUS: usize = 8;
/// The most work (hands times actions, over all decisions) of one menu that
/// is started without being asked for: about a second on eight cores.
const BY_ITSELF: u64 = 12_000_000;
/// The same with three players, where a round costs more: 35 ns of one core
/// per hand and action on an M1 Max, and 0.15% takes 120 to 240 rounds.
const BY_ITSELF_THREE: u64 = 1_000_000;
/// A size starts from the last one's answer when it is at most this many
/// times larger or smaller (`sweep.rs` has the measurements).
const NEAR: f64 = 2.0;

/// A thing of a spot with two players, or the same thing of one with three.
#[derive(Clone, Serialize)]
#[serde(untagged)]
pub(crate) enum Of<A, B> {
    Two(A),
    Three(B),
}

/// What is written alike for both.
macro_rules! both {
    ($of:expr, $x:ident => $then:expr) => {
        match $of {
            Of::Two($x) => $then,
            Of::Three($x) => $then,
        }
    };
}

/// The session's solver.
pub(crate) type Loaded = Of<Arc<Mutex<Solver>>, Arc<Mutex<MwSolver>>>;
/// A decision read out of it.
type Decision = Of<Arc<Branch>, Arc<MwBranch>>;
/// The decision with what comes after it, unsolved.
type Tree = Of<(Arc<Branch>, Spot), (Arc<MwBranch>, MwSpot)>;
/// The same solved again.
type Again = Of<Resized, MwResized>;

/// What a decision is worth to the player to act, and how far the play from
/// there on is from the best (chips).
#[derive(Clone, Copy)]
struct Worth {
    ev: f64,
    gap: f64,
}

/// What is not there for a spot of four players.
pub(crate) const NOT_FOUR: &str = "this works with two and three players only for now";

/// The solve that is loaded, and the count of its lock changes.
pub(crate) fn open(app: &AppState) -> Result<(Loaded, Arc<AtomicU64>), ApiError> {
    // One spot is open at a time. The app's own comes first: tests run beside
    // others, and all of those share the ones of three and four players.
    let none = match crate::session_solver(app) {
        Ok((solver, lock_gen)) => return Ok((Of::Two(solver), lock_gen)),
        Err(none) => none,
    };
    if multiway4_api::is_open() {
        return Err(bad_request(NOT_FOUR));
    }
    let (solver, lock_gen) = multiway_api::session_with_locks().map_err(|_| none)?;
    Ok((Of::Three(solver), lock_gen))
}

/// True while the loaded spot itself is being solved. Never call this with the
/// session locked.
pub(crate) fn solving(app: &AppState) -> bool {
    let running = lock_unpoisoned(&app.status).busy();
    // (the same order as in `open`)
    running
        || (lock_unpoisoned(&app.session).is_none()
            && (multiway_api::running() || multiway4_api::running()))
}

#[derive(Default)]
pub(crate) struct ResizeState {
    /// Id of the newest request, 0 when its answers are gone.
    newest: AtomicU64,
    ids: AtomicU64,
    job: Mutex<Job>,
    /// Counts the times the page asked how close the loaded play is: only
    /// the last one is worked on.
    asked: AtomicU64,
}

impl ResizeState {
    /// End the work and drop the answers (the spot is going, or a solve
    /// starts and wants the machine).
    pub(crate) fn forget(&self) {
        self.newest.store(0, Ordering::SeqCst);
        let gone = std::mem::take(&mut *lock_unpoisoned(&self.job));
        gone.stop.store(true, Ordering::Relaxed);
    }

    /// True while a decision is being solved.
    pub(crate) fn running(&self) -> bool {
        lock_unpoisoned(&self.job).status.running
    }

    /// The same for one the user asked for. What the page solves by itself
    /// takes a moment, and the pool's solve need not end for it.
    pub(crate) fn wanted(&self) -> bool {
        let job = lock_unpoisoned(&self.job);
        job.status.running && job.wanted
    }

    fn is_newest(&self, id: u64) -> bool {
        self.newest.load(Ordering::SeqCst) == id
    }

    /// Change the job if it is still the newest.
    fn update(&self, id: u64, change: impl FnOnce(&mut Job)) -> bool {
        let mut job = lock_unpoisoned(&self.job);
        let mine = self.is_newest(id) && job.status.id == id;
        if mine {
            change(&mut job);
        }
        mine
    }
}

#[derive(Default)]
struct Job {
    status: ResizeStatus,
    /// The user asked for it (`by_itself`).
    wanted: bool,
    kept: Vec<Option<Arc<Again>>>,
    from: Option<From>,
    /// Set when the work has to end: until it has, a solve that starts on the
    /// graphics card waits for it (`card::take`).
    stop: Arc<AtomicBool>,
}

/// The state of the session's solve a job was read from.
#[derive(Clone)]
struct From {
    solver: Of<Weak<Mutex<Solver>>, Weak<Mutex<MwSolver>>>,
    lock_gen: Arc<AtomicU64>,
    locks: u64,
    path: Vec<PathStep>,
}

impl From {
    /// The session still holds that very solve. Never call this with the job
    /// locked: a solve that starts locks the session first and the job second.
    fn holds(&self, app: &AppState) -> bool {
        let same = match (&self.solver, open(app)) {
            (Of::Two(mine), Ok((Of::Two(now), _))) => mine.as_ptr() == Arc::as_ptr(&now),
            (Of::Three(mine), Ok((Of::Three(now), _))) => mine.as_ptr() == Arc::as_ptr(&now),
            _ => false,
        };
        same && self.lock_gen.load(Ordering::Relaxed) == self.locks && !solving(app)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ResizeStatus {
    /// Names this request; 0 = nothing asked for yet, or its answers are gone.
    id: u64,
    running: bool,
    /// Solved with the loaded solve's own sizes: one menu, "".
    closer: bool,
    /// The menus asked for, solved in this order; `rows` has the finished ones.
    menus: Vec<String>,
    /// How the running solve is doing (% of the pot), once measured.
    exploit_pct: Option<f64>,
    /// About how long it still takes (`CheckPlan::ends`; filled in when the
    /// status is read). None while nobody can say or more menus are to come.
    left_secs: Option<f64>,
    #[serde(skip)]
    ends: Option<Instant>,
    target_pct: f64,
    player: u8,
    pot: f64,
    /// EV of the player to act in the loaded solve, and how far that play is
    /// from the best at this decision (chips).
    ev: f64,
    gap: f64,
    /// Said where the hands that get here cannot be relied on.
    hands: String,
    rows: Vec<Row>,
    /// Index of the row with the highest EV.
    best: Option<usize>,
    error: String,
    seconds: f64,
}

#[derive(Clone, Debug, Serialize)]
struct Row {
    menu: String,
    /// The bets or raises it stands for ("Bet 4.5 (75%)"), and how often the
    /// range makes each.
    actions: Vec<String>,
    freqs: Vec<f64>,
    /// EV of the player to act, and the solve's own gap (chips).
    ev: f64,
    gap: f64,
    /// Level with the best: closer than the two solves can tell.
    tie: bool,
    /// Still held, so it can be shown.
    kept: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResizeRequest {
    path: Vec<PathStep>,
    /// One solve each: "75", or "33 75" for both sizes in one menu.
    #[serde(default)]
    menus: Vec<String>,
    /// Instead of `menus`: the solve's own sizes, closer.
    #[serde(default)]
    closer: bool,
    /// Asked for by the page itself, not by a click: only what takes a moment
    /// is started, and nothing beside other work.
    #[serde(default)]
    by_itself: bool,
}

pub(crate) fn conflict(msg: &str) -> ApiError {
    (StatusCode::CONFLICT, msg.to_string())
}

const RUNNING: &str = "A solve is running. Solve on from here when it is done.";
const GONE: &str = "this is gone: the solve has changed since";
const REPLACED: &str = "a newer request replaced this one";

/// MB of memory a branch may take now, beside everything that is loaded.
pub(crate) fn room_mb(session_mb: f64) -> f64 {
    let cap = crate::mem_cap_mb();
    if crate::mem_cap_is_manual() {
        (cap - session_mb).max(0.0)
    } else {
        cap
    }
}

/// What the locks of a solve take: those of a model on every decision of a
/// player are about half as much as the solve itself.
fn bytes_of(locks: &HashMap<u32, Vec<f32>>) -> u64 {
    locks.values().map(|sigma| sigma.len() as u64 * 4).sum()
}

/// Build one menu's tree if it fits in memory; it comes with the MB its solve
/// will take.
fn build(branch: &Decision, sizes: Option<&[BetSize]>, room: f64) -> Result<(Tree, f64), String> {
    let too_big = || {
        format!(
            "This needs more memory than is free now ({room:.0} MB). Try it on a later street, or with fewer sizes in Setup."
        )
    };
    let nodes = Some(((room * 1e6 / crate::TREE_BYTES_PER_NODE) as usize).max(1000));
    let tree = match branch {
        Of::Two(b) => b.spot(sizes, nodes).map(|s| Of::Two((b.clone(), s))),
        Of::Three(b) => b.spot(sizes, nodes).map(|s| Of::Three((b.clone(), s))),
    };
    let tree = tree.map_err(|e| {
        if e.contains("max_nodes") || e.contains("over the budget") {
            too_big()
        } else {
            e
        }
    })?;
    let bytes = match &tree {
        Of::Two((_, s)) => s.arena_bytes_for(crate::storage_from_env()) + s.tree_bytes(),
        Of::Three((_, s)) => s.arena_bytes(Storage::Compressed) + s.tree.bytes(),
    };
    let mb = (bytes + both!(branch, b => b.lock_bytes())) as f64 / 1e6;
    if mb > room {
        return Err(too_big());
    }
    Ok((tree, mb))
}

fn solver_of(tree: Tree) -> Again {
    match tree {
        Of::Two((b, s)) => Of::Two(b.solver(s, crate::storage_from_env())),
        Of::Three((b, s)) => Of::Three(b.solver(s, Storage::Compressed)),
    }
}

pub(crate) async fn start(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ResizeRequest>,
) -> Result<Json<ResizeStatus>, ApiError> {
    let (solver, lock_gen) = open(&state)?;
    if solving(&state) {
        return Err(conflict(RUNNING));
    }
    let mut menus = Vec::new();
    if req.closer {
        if !req.menus.is_empty() {
            return Err(bad_request("closer keeps the sizes of the solve"));
        }
        menus.push((String::new(), None));
    } else if req.menus.is_empty() || req.menus.len() > MENUS {
        return Err(bad_request(format!("give 1 to {MENUS} sizes to compare")));
    }
    for text in &req.menus {
        let sizes = parse_sizes(text).map_err(bad_request)?;
        if sizes.is_empty() || sizes.len() > 5 {
            return Err(bad_request("one menu takes 1 to 5 sizes"));
        }
        menus.push((text.trim().to_string(), Some(sizes)));
    }
    if req.by_itself && busy(&state) {
        return Ok(Json(ResizeStatus::default()));
    }
    let id = state.resize.ids.fetch_add(1, Ordering::SeqCst) + 1;
    // an older request ends here, and its answers make room. What the page asks
    // by itself may come to nothing: until it starts, finished answers stay
    if !req.by_itself || state.resize.running() {
        state.resize.forget();
    }
    state.resize.newest.store(id, Ordering::SeqCst);
    let app = state.clone();
    tokio::task::spawn_blocking(move || begin(&app, id, &solver, lock_gen, req, menus))
        .await
        .map_err(|e| bad_request(e.to_string()))?
        .map(Json)
}

/// Whether other work runs that nothing should be started beside unasked.
fn busy(app: &AppState) -> bool {
    lock_unpoisoned(&app.report).running
        || app.why.running()
        || crate::why_three::running()
        || app.hands.running()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LoadedRequest {
    path: Vec<PathStep>,
}

/// How close the loaded solve plays a decision, asked for by the page itself:
/// a status with nothing solved, empty (`pot` 0) beside other work and where
/// it would take long.
pub(crate) async fn loaded(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoadedRequest>,
) -> Result<Json<ResizeStatus>, ApiError> {
    let (solver, lock_gen) = open(&state)?;
    if solving(&state) {
        return Err(conflict(RUNNING));
    }
    if busy(&state) {
        return Ok(Json(ResizeStatus::default()));
    }
    let me = state.resize.asked.fetch_add(1, Ordering::SeqCst) + 1;
    tokio::task::spawn_blocking(move || {
        let read = read(&solver, lock_gen, req.path, true)?;
        if matches!(&read.branch, Of::Three(b) if !b.quick) {
            return Ok(Json(ResizeStatus::default()));
        }
        let last = || state.resize.asked.load(Ordering::SeqCst) == me && read.from.holds(&state);
        let before = measure(&read.branch, &solver, &last)?;
        Ok(Json(read.status(&before)))
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
}

/// A decision read out of the session's solve.
struct Read {
    branch: Decision,
    from: From,
    /// MB the solve itself takes up, and the branch with its copy of the locks.
    held: f64,
    /// `ResizeStatus::hands`.
    hands: String,
}

impl Read {
    /// The decision as the solve plays it, with nothing solved yet.
    fn status(&self, before: &Worth) -> ResizeStatus {
        ResizeStatus {
            player: both!(&self.branch, b => b.player),
            pot: both!(&self.branch, b => b.pot),
            ev: before.ev,
            gap: before.gap,
            hands: self.hands.clone(),
            ..Default::default()
        }
    }
}

/// Read the decision at `path` out of the session's solve. A line that is
/// hardly ever played is refused unless `rare` ones are wanted.
fn read(
    solver: &Loaded,
    lock_gen: Arc<AtomicU64>,
    path: Vec<PathStep>,
    rare: bool,
) -> Result<Read, ApiError> {
    let locks = lock_gen.load(Ordering::Relaxed);
    let unsolved = || bad_request("Solve this spot first.");
    let (branch, held, hands, solver) = match solver {
        Of::Two(solver) => {
            let mut s = lock_unpoisoned(solver);
            if s.iteration == 0 {
                return Err(unsolved());
            }
            if s.rnr_active().is_some() {
                return Err(bad_request(
                    "\"Trust the read\" is on. Turn it off to solve on from here.",
                ));
            }
            s.ensure_symmetric();
            if !rare && let Some(step) = s.rare_step(&path).map_err(bad_request)? {
                let who = name_of(&s, step.player);
                return Err(bad_request(never_solved(&who, &step)));
            }
            let step = s.step_under(&path, LEFTOVERS, false).map_err(bad_request)?;
            (
                Of::Two(Arc::new(s.branch_at(&path).map_err(bad_request)?)),
                s.arena_bytes() + s.spot.tree_bytes() + bytes_of(&s.locks),
                step.map(|x| leftover_hands(&name_of(&s, x.player), &x)),
                Of::Two(Arc::downgrade(solver)),
            )
        }
        Of::Three(solver) => {
            let mut s = multiway_api::handler_lock(solver);
            if s.iteration == 0 {
                return Err(unsolved());
            }
            s.ensure_symmetric();
            let who = |player: u8| s.spot.seat_name(player as usize);
            if !rare && let Some(step) = s.rare_step(&path).map_err(bad_request)? {
                return Err(bad_request(never_solved(&who(step.player), &step)));
            }
            let step = s.step_under(&path, LEFTOVERS, false).map_err(bad_request)?;
            (
                Of::Three(Arc::new(s.branch_at(&path).map_err(bad_request)?)),
                s.arena_bytes() + s.spot.tree.bytes() + bytes_of(&s.locks),
                step.map(|x| leftover_hands(&who(x.player), &x)),
                Of::Three(Arc::downgrade(solver)),
            )
        }
    };
    let held = held + both!(&branch, b => b.lock_bytes());
    Ok(Read {
        branch,
        held: held as f64 / 1e6,
        hands: hands.unwrap_or_default(),
        from: From {
            solver,
            lock_gen,
            locks,
            path,
        },
    })
}

/// How the solve plays the decision, for as long as it is `wanted`. On a wide
/// flop that is about as much work as Browse's own request for the decision,
/// so it is done in parts, a player at a time or less, with the solver
/// unlocked in between.
fn measure(
    branch: &Decision,
    solver: &Loaded,
    wanted: &dyn Fn() -> bool,
) -> Result<Worth, ApiError> {
    let turn = || {
        // a std mutex is not fair: step aside so a waiting Browse request gets it
        std::thread::sleep(Duration::from_millis(2));
        wanted().then_some(()).ok_or(REPLACED.to_string())
    };
    let worth = match (branch, solver) {
        (Of::Two(b), Of::Two(s)) => {
            let part = |p, best| turn().and_then(|()| b.value(&lock_unpoisoned(s), p, best));
            b.worth(part).map(|w| Worth {
                ev: w.ev[b.player as usize],
                gap: w.gap,
            })
        }
        (Of::Three(b), Of::Three(s)) => {
            let part = |p| {
                multiway_api::yield_to_waiters();
                turn().and_then(|()| b.value(&lock_unpoisoned(s), p))
            };
            b.worth(part).map(|w| Worth {
                ev: w.ev[b.player as usize],
                gap: w.gap,
            })
        }
        _ => Err(REPLACED.into()),
    };
    worth.map_err(|e| {
        if e == REPLACED {
            conflict(&e)
        } else {
            bad_request(e)
        }
    })
}

/// A name and the sizes it stands for; none: the solve's own.
type Menu = (String, Option<Vec<BetSize>>);

/// Read the decision out of the session's solve and start the work.
fn begin(
    app: &Arc<AppState>,
    id: u64,
    solver: &Loaded,
    lock_gen: Arc<AtomicU64>,
    req: ResizeRequest,
    menus: Vec<Menu>,
) -> Result<ResizeStatus, ApiError> {
    let read = read(solver, lock_gen, req.path, req.closer)?;
    // a lock that a size leaves behind, and a size that is no bet here, are
    // said before anything starts: the sizes after it would not be solved
    for sizes in menus.iter().filter_map(|m| m.1.as_deref()) {
        both!(&read.branch, b => b.takes(sizes)).map_err(bad_request)?;
    }
    // the first menu's tree says at once whether this can be done
    let room = room_mb(read.held);
    let (tree, _) = build(&read.branch, menus[0].1.as_deref(), room).map_err(bad_request)?;
    let (work, little) = match &tree {
        Of::Two((_, s)) => (s.tree.data_size.iter().sum::<u64>(), BY_ITSELF),
        Of::Three((_, s)) => (s.tree.data_size.iter().sum(), BY_ITSELF_THREE),
    };
    drop(tree);
    if req.by_itself && work > little {
        app.resize
            .newest
            .compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst)
            .ok();
        return Ok(ResizeStatus::default());
    }
    let wanted = || app.resize.is_newest(id) && read.from.holds(app);
    let before = measure(&read.branch, solver, &wanted)?;
    let pot = both!(&read.branch, b => b.pot);
    let target = if req.closer {
        (before.gap / pot * 100.0 / 2.0).clamp(0.01, CLOSER)
    } else {
        TARGET
    };
    let status = ResizeStatus {
        id,
        running: true,
        closer: req.closer,
        menus: menus.iter().map(|m| m.0.clone()).collect(),
        target_pct: target,
        ..read.status(&before)
    };
    let Read {
        branch, from, held, ..
    } = read;
    let stop = Arc::new(AtomicBool::new(false));
    let wanted = !req.by_itself;
    {
        let mut job = lock_unpoisoned(&app.resize.job);
        if !app.resize.is_newest(id) {
            return Err(conflict(REPLACED));
        }
        *job = Job {
            status: status.clone(),
            wanted,
            kept: Vec::new(),
            from: Some(from.clone()),
            stop: stop.clone(),
        };
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let begun = Begun {
            id,
            from,
            target,
            stop,
        };
        let work = std::panic::AssertUnwindSafe(|| {
            if wanted {
                crate::share::make_way(&app);
            }
            run(&app, &begun, &branch, &menus, held)
        });
        let end = std::panic::catch_unwind(work)
            .unwrap_or_else(|p| Err(format!("this went wrong: {}", crate::panic_msg(p.as_ref()))));
        app.resize.update(id, |job| {
            job.status.running = false;
            job.status.exploit_pct = None;
            job.status.ends = None;
            if let Err(e) = end {
                job.status.error = e;
            }
        });
    });
    Ok(status)
}

/// A job that runs.
struct Begun {
    id: u64,
    from: From,
    target: f64,
    /// `Job::stop`.
    stop: Arc<AtomicBool>,
}

/// Solve the menus one after the other. `Ok` also when it was told to end.
fn run(
    app: &AppState,
    begun: &Begun,
    branch: &Decision,
    menus: &[Menu],
    held: f64,
) -> Result<(), String> {
    let id = begun.id;
    let began = Instant::now();
    let pot = both!(branch, b => b.pot);
    let mut last: Option<(f64, Arc<Again>)> = None;
    let mut kept_mb = 0.0;
    for (menu, sizes) in menus {
        let manual = if crate::mem_cap_is_manual() {
            kept_mb
        } else {
            0.0
        };
        let (tree, mb) = build(branch, sizes.as_deref(), room_mb(held + manual))?;
        let mut sub = solver_of(tree);
        // two sizes that come to the same bet (both all-in) are one row
        let actions: Vec<String> = bets(&sub)?.0;
        let mut known = false;
        let mine = app.resize.update(id, |job| {
            job.status.exploit_pct = None;
            job.status.ends = None;
            known = job.status.rows.iter().any(|r| r.actions == actions);
        });
        if !mine {
            return Ok(());
        }
        if known {
            continue;
        }
        let size = match sizes.as_deref() {
            Some([BetSize::PotPct(x)]) => Some(*x),
            _ => None,
        };
        let near = last
            .as_ref()
            .filter(|l| size.is_some_and(|x| (x / l.0).max(l.0 / x) <= NEAR));
        if let (Of::Two(sub), Some(Of::Two(near))) = (&mut sub, near.map(|l| &*l.1)) {
            // a head start only: without it (or with three players, or with
            // locks) the solve starts from nothing
            let _ = sub
                .solver
                .warm_start(&near.solver.warm_source(), WARM_CLOCK);
        }
        let watch = |pct: f64, ends: Option<Instant>| {
            app.resize.update(id, |job| {
                job.status.exploit_pct = Some(pct);
                job.status.ends = ends;
                job.status.seconds = began.elapsed().as_secs_f64();
            })
        };
        let going = || app.resize.is_newest(id) && begun.from.holds(app);
        if !solve(&mut sub, pot, begun.target, &begun.stop, &going, &watch) {
            if app.resize.is_newest(id) {
                app.resize.forget(); // a lock changed or a solve started
            }
            return Ok(());
        }
        both!(&mut sub, s => s.solver.ensure_symmetric());
        let worth = worth_of(&sub, both!(branch, b => b.player))?;
        let (actions, freqs) = bets(&sub)?;
        let sub = Arc::new(sub);
        // held to be shown, as long as that leaves plenty; one can be solved
        // again by itself at a click
        let keep = menus.len() == 1 || kept_mb + mb <= room_mb(held) / 4.0;
        if keep {
            kept_mb += mb;
        }
        last = size.map(|x| (x, sub.clone()));
        let row = Row {
            menu: menu.clone(),
            actions,
            freqs,
            ev: worth.ev,
            gap: worth.gap,
            tie: false,
            kept: keep,
        };
        let mine = app.resize.update(id, |job| {
            job.status.rows.push(row);
            job.kept.push(keep.then_some(sub));
            job.status.seconds = began.elapsed().as_secs_f64();
            rank(&mut job.status);
        });
        if !mine {
            return Ok(());
        }
    }
    Ok(())
}

/// What the decision is worth as `sub` plays it, to `player` who acts there.
fn worth_of(sub: &Again, player: u8) -> Result<Worth, String> {
    let player = player as usize;
    both!(sub, s => s.worth().map(|w| Worth { ev: w.ev[player], gap: w.gap }))
}

/// The bets and raises at the decision and how often the range makes each.
fn bets(sub: &Again) -> Result<(Vec<String>, Vec<f64>), String> {
    let (actions, freqs) = both!(sub, s => s.plays())?;
    Ok(actions
        .into_iter()
        .zip(freqs)
        .filter(|(a, _)| a.kind == "bet" || a.kind == "raise")
        .map(|(a, f)| (a.label, f))
        .unzip())
}

/// Mark the best row and those too close to it to tell apart.
fn rank(status: &mut ResizeStatus) {
    let rows = &mut status.rows;
    let best = (0..rows.len()).max_by(|&a, &b| rows[a].ev.total_cmp(&rows[b].ev));
    status.best = best;
    let Some(b) = best else { return };
    let (ev, gap) = (rows[b].ev, rows[b].gap);
    for (i, r) in rows.iter_mut().enumerate() {
        r.tie = i != b && ev - r.ev <= gap + r.gap;
    }
}

/// Whether a solve is still wanted.
pub(crate) type Going<'a> = &'a (dyn Fn() -> bool + Sync);

/// Solve to `target` % of `pot`; false when `going` said to end.
fn solve(
    sub: &mut Again,
    pot: f64,
    target: f64,
    stop: &Arc<AtomicBool>,
    going: Going,
    watch: &dyn Fn(f64, Option<Instant>) -> bool,
) -> bool {
    #[cfg(any(feature = "card", all(feature = "metal", target_os = "macos")))]
    if let Some(done) = crate::branch_gpu::solve(sub, pot, target, ROUNDS, stop, going, watch) {
        return done;
    }
    #[cfg(not(any(feature = "card", all(feature = "metal", target_os = "macos"))))]
    let _ = stop;
    on_cpu(sub, pot, target, going, watch)
}

/// `solve` on the processor.
pub(crate) fn on_cpu(
    sub: &mut Again,
    pot: f64,
    target: f64,
    going: Going,
    watch: &dyn Fn(f64, Option<Instant>) -> bool,
) -> bool {
    let base = both!(sub, s => s.solver.iteration);
    let mut plan = CheckPlan::postflop(base, target);
    loop {
        if !going() {
            return false;
        }
        both!(sub, s => s.solver.iterate());
        let it = both!(sub, s => s.solver.iteration);
        if plan.due(it) || it - base >= ROUNDS {
            let pct = both!(sub, s => s.gap()) / pot * 100.0;
            plan.measured(it, pct);
            watch(pct, plan.ends(base.saturating_add(ROUNDS)));
            if pct <= target || it - base >= ROUNDS {
                return true;
            }
        }
    }
}

/// How the newest request is doing, with the menus solved so far.
pub(crate) async fn status(State(state): State<Arc<AppState>>) -> Json<ResizeStatus> {
    let mut st = lock_unpoisoned(&state.resize.job).status.clone();
    // (what is known is the end of one menu's solve)
    if st.running && st.rows.len() + 1 >= st.menus.len() {
        st.left_secs = crate::seconds_to(st.ends, "running");
    }
    Json(st)
}

/// End the work; the menus that are done stay.
pub(crate) async fn stop(State(state): State<Arc<AppState>>) -> Json<ResizeStatus> {
    state.resize.asked.fetch_add(1, Ordering::SeqCst);
    let mut job = lock_unpoisoned(&state.resize.job);
    if job.status.running {
        // the worker is not the newest any more; what it finished keeps its
        // place under a new id
        let id = state.resize.ids.fetch_add(1, Ordering::SeqCst) + 1;
        state.resize.newest.store(id, Ordering::SeqCst);
        job.stop.store(true, Ordering::Relaxed);
        job.status.id = id;
        job.status.running = false;
        job.status.exploit_pct = None;
        job.status.ends = None;
    } else {
        // a newer one may still be being read out of the solve
        state.resize.newest.store(0, Ordering::SeqCst);
    }
    Json(job.status.clone())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShowRequest {
    id: u64,
    row: usize,
    /// From the root of the whole tree: the decision's own path, then steps
    /// in the tree with the other sizes.
    path: Vec<PathStep>,
}

/// A node of one of the solved menus, in the shape of `/api/node` or, with
/// three players, of `/api/mw/node`.
pub(crate) async fn node(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ShowRequest>,
) -> Result<Json<Of<NodeView, MwNodeView>>, ApiError> {
    let (sub, from) = {
        let job = lock_unpoisoned(&state.resize.job);
        let asked = job.status.id == req.id && req.id != 0;
        let sub = job.kept.get(req.row).cloned().flatten().filter(|_| asked);
        (sub, job.from.clone())
    };
    let (Some(sub), Some(from)) = (sub, from.filter(|f| f.holds(&state))) else {
        return Err(conflict(GONE));
    };
    let from = from.path;
    let text = |p: &[PathStep]| serde_json::to_string(p).unwrap_or_default();
    if req.path.len() < from.len() || text(&req.path[..from.len()]) != text(&from) {
        return Err(bad_request(
            "that is not after the decision these sizes are for",
        ));
    }
    let view = tokio::task::spawn_blocking(move || {
        let path = &req.path[from.len()..];
        match &*sub {
            Of::Two(s) => s.view(path).map(Of::Two),
            Of::Three(s) => s.view(path).map(Of::Three),
        }
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
    .map_err(bad_request)?;
    Ok(Json(view))
}

pub(crate) fn standing(app: &AppState) -> Option<String> {
    let session = lock_unpoisoned(&app.session);
    let open = session.as_ref()?;
    let name = crate::practice::solve_name(&open.solver);
    let locks = open.lock_gen.load(Ordering::Relaxed);
    let solves = lock_unpoisoned(&app.status).solves;
    Some(format!("{name}/{solves}/{locks}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{install_session, Session, StatusInfo};
    use solver::{query::LockMode, SpotConfig};
    use std::sync::atomic::AtomicBool;

    fn act(index: usize) -> PathStep {
        PathStep::Action { index }
    }

    fn session(rounds: u32) -> (Arc<AppState>, Arc<Mutex<Solver>>) {
        let config: SpotConfig = serde_json::from_str(
            r#"{"board":"Ks8s4d2c7h",
            "range_oop":"QQ-99,AQs,KQs,JTs,AQo,88:0.5",
            "range_ip":"AA-TT,AKs,KQs,QJs,76s,AKo",
            "tree":{"starting_pot":20.0,"effective_stack":90.0,
                "oop":[{},{},{"bet":[{"PotPct":50.0}],"raise":[{"PrevMult":3.0}]}],
                "ip":[{},{},{"bet":[{"PotPct":66.0}],"raise":["AllIn"]}]}}"#,
        )
        .unwrap();
        let mut solver = Solver::new(Arc::new(Spot::new(config).unwrap()));
        for _ in 0..rounds {
            solver.iterate();
        }
        solver.ensure_symmetric();
        let solver = Arc::new(Mutex::new(solver));
        let state = Arc::new(AppState::default());
        install_session(
            &state,
            Session {
                solver: solver.clone(),
                stop: Arc::new(AtomicBool::new(false)),
                worker: None,
                lock_gen: Arc::new(AtomicU64::new(0)),
            },
            StatusInfo {
                state: "done".into(),
                ..Default::default()
            },
        );
        (state, solver)
    }

    async fn ask(
        state: &Arc<AppState>,
        path: Vec<PathStep>,
        menus: &[&str],
    ) -> Result<ResizeStatus, ApiError> {
        let req = ResizeRequest {
            path,
            menus: menus.iter().map(|m| m.to_string()).collect(),
            closer: false,
            by_itself: false,
        };
        start(State(state.clone()), Json(req)).await.map(|j| j.0)
    }

    async fn closer(state: &Arc<AppState>, path: Vec<PathStep>) -> Result<ResizeStatus, ApiError> {
        let req = ResizeRequest {
            path,
            menus: vec![],
            closer: true,
            by_itself: false,
        };
        start(State(state.clone()), Json(req)).await.map(|j| j.0)
    }

    async fn see(state: &Arc<AppState>, path: Vec<PathStep>) -> Result<ResizeStatus, ApiError> {
        loaded(State(state.clone()), Json(LoadedRequest { path }))
            .await
            .map(|j| j.0)
    }

    async fn ended(state: &Arc<AppState>) -> ResizeStatus {
        loop {
            let st = status(State(state.clone())).await.0;
            if !st.running {
                return st;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    async fn show(
        state: &Arc<AppState>,
        id: u64,
        row: usize,
        path: Vec<PathStep>,
    ) -> Result<NodeView, ApiError> {
        let shown = node(State(state.clone()), Json(ShowRequest { id, row, path })).await?;
        match shown.0 {
            Of::Two(view) => Ok(view),
            Of::Three(_) => panic!("two players are in this spot"),
        }
    }

    /// All a solve holds that a reader or a save could see.
    fn picture(solver: &Mutex<Solver>) -> String {
        let s = lock_unpoisoned(solver);
        let views: Vec<_> = [vec![], vec![act(0)], vec![act(1)], vec![act(0), act(1)]]
            .iter()
            .map(|p| s.node_view(p).unwrap())
            .collect();
        format!("{} {}", s.iteration, serde_json::to_string(&views).unwrap())
    }

    #[tokio::test]
    async fn sizes_are_compared_and_shown_and_the_solve_stays() {
        let (state, solver) = session(300);
        let before = picture(&solver);
        // 500% and 600% are both all-in: one row
        let first = ask(&state, vec![act(0)], &["33", "75", "33 75", "500", "600"])
            .await
            .unwrap();
        assert!(first.running && first.id > 0 && first.player == 1);
        let st = ended(&state).await;
        assert_eq!(st.error, "");
        let names: Vec<&str> = st.rows.iter().map(|r| r.menu.as_str()).collect();
        assert_eq!(names, ["33", "75", "33 75", "500"]);
        let best = st.best.unwrap();
        assert!(st.rows.iter().all(|r| r.ev <= st.rows[best].ev));
        for r in &st.rows {
            assert!(r.kept && r.gap / st.pot * 100.0 <= TARGET + 1e-6);
            assert_eq!(r.actions.len(), r.freqs.len());
        }
        // both sizes at once are worth at least either one
        let slack = st.rows[2].gap * 2.0 + st.rows[1].gap * 2.0;
        assert!(st.rows[2].ev >= st.rows[1].ev.max(st.rows[0].ev) - slack);
        // shown at the decision, and further down its own tree
        let v = show(&state, st.id, 1, vec![act(0)]).await.unwrap();
        assert_eq!(v.actions[1].label, "Bet 15 (75%)");
        assert_eq!(v.history.len(), 2);
        let v = show(&state, st.id, 2, vec![act(0), act(2)]).await.unwrap();
        assert_eq!(
            (v.player, v.actions.len(), v.history.len()),
            (Some(0), 3, 3)
        );
        // not before the decision, nor under an old id
        assert!(show(&state, st.id, 1, vec![]).await.is_err());
        let e = show(&state, st.id + 9, 1, vec![act(0)]).await.unwrap_err();
        assert_eq!(e.0, StatusCode::CONFLICT);
        assert!(before == picture(&solver));
    }

    /// The solve has all but dropped OOP's bet by now.
    #[tokio::test]
    async fn a_rare_line_is_solved_closer_and_the_solve_stays() {
        let (state, solver) = session(100);
        let before = picture(&solver);
        let bet = vec![act(1)];
        let now = see(&state, bet.clone()).await.unwrap();
        assert_eq!((now.id, now.running, now.rows.len()), (0, false, 0));
        assert!(now.gap / now.pot > 0.005, "{now:?}");
        let said = "OOP takes \"Bet 10 (50%)\" on the river only 0.2% of the time, so the hands";
        assert!(now.hands.starts_with(said), "{}", now.hands);
        // no sizes are compared there
        assert!(ask(&state, bet.clone(), &["50"]).await.is_err());
        let first = closer(&state, bet.clone()).await.unwrap();
        assert!(first.closer && first.running && first.target_pct <= CLOSER);
        assert_eq!((first.gap, &first.hands), (now.gap, &now.hands));
        let st = ended(&state).await;
        assert_eq!((st.error.as_str(), st.rows.len()), ("", 1));
        assert!(st.rows[0].gap / st.pot * 100.0 <= st.target_pct + 1e-6);
        // shown with the solve's own actions, here and further down
        for path in [bet, vec![act(1), act(2)]] {
            let own = show(&state, st.id, 0, path.clone()).await.unwrap();
            let full = lock_unpoisoned(&solver).node_view(&path).unwrap();
            let labels = |v: &NodeView| -> Vec<String> {
                v.actions.iter().map(|a| a.label.clone()).collect()
            };
            assert_eq!(labels(&own), labels(&full));
        }
        assert!(before == picture(&solver));
        // a line that is played has hands to go by
        assert_eq!(see(&state, vec![act(0)]).await.unwrap().hands, "");
    }

    #[tokio::test]
    async fn closer_keeps_the_solves_locks_until_one_changes() {
        let (state, solver) = session(100);
        let freqs = vec![0.75, 0.25];
        lock_unpoisoned(&solver)
            .lock_node(&[act(0)], LockMode::Range { freqs }, "IP".into())
            .unwrap();
        let e = ask(&state, vec![act(0)], &["50"]).await.unwrap_err();
        assert!(e.1.contains("locked"), "{}", e.1);
        closer(&state, vec![act(0)]).await.unwrap();
        let st = ended(&state).await;
        assert_eq!(st.error, "");
        assert!((st.rows[0].freqs[0] - 0.25).abs() < 1e-3, "{:?}", st.rows);
        let v = show(&state, st.id, 0, vec![act(0)]).await.unwrap();
        assert!(v.locked);
        let lock_gen = lock_unpoisoned(&state.session)
            .as_ref()
            .unwrap()
            .lock_gen
            .clone();
        lock_gen.fetch_add(1, Ordering::Relaxed);
        let e = show(&state, st.id, 0, vec![act(0)]).await.unwrap_err();
        assert_eq!(e.0, StatusCode::CONFLICT);
    }

    /// A lock behind an action the sizes have too comes along. One that a
    /// size leaves behind is said before anything starts, whichever size.
    /// Locks that come along are there three times: in the open solve, in what
    /// was read out of it and in the solve of that.
    #[test]
    fn locks_count_as_memory() {
        let (_, solver) = session(100);
        let bare = {
            let mut s = lock_unpoisoned(&solver);
            let freqs = vec![0.75, 0.25];
            s.lock_node(&[act(0)], LockMode::Range { freqs }, "IP".into())
                .unwrap();
            s.iterate();
            s.arena_bytes() + s.spot.tree_bytes()
        };
        let open = Of::Two(solver.clone());
        let read = read(&open, Arc::default(), vec![act(0)], true).unwrap();
        let locks = both!(&read.branch, b => b.lock_bytes());
        let theirs = bytes_of(&lock_unpoisoned(&solver).locks);
        assert!(locks > 0 && theirs > 0);
        let held = (bare + theirs + locks) as f64 / 1e6;
        assert!((read.held - held).abs() < 1e-9, "{} for {held}", read.held);
        let (tree, mb) = build(&read.branch, None, 1000.0).unwrap();
        let Of::Two(again) = solver_of(tree) else {
            panic!("two players are in this spot")
        };
        let s = &again.solver;
        let takes = s.arena_bytes() + s.spot.tree_bytes() + bytes_of(&s.locks);
        assert!(
            (mb - takes as f64 / 1e6).abs() < 1e-9,
            "{mb} MB for {takes}"
        );
    }

    #[tokio::test]
    async fn sizes_take_the_locks_behind_them_along() {
        let (state, solver) = session(100);
        let freqs = vec![0.1, 0.6, 0.3];
        lock_unpoisoned(&solver)
            .lock_node(
                &[act(0), act(1)],
                LockMode::Range { freqs },
                "OOP facing the bet".into(),
            )
            .unwrap();
        let e = ask(&state, vec![act(0)], &["33 66", "50"]).await;
        let e = e.unwrap_err().1;
        assert!(e.contains("after \"Bet 13.20 (66%)\""), "{e}");
        assert_eq!(status(State(state.clone())).await.0.id, 0);
        ask(&state, vec![act(0)], &["33 66", "66"]).await.unwrap();
        let st = ended(&state).await;
        assert_eq!((st.error.as_str(), st.rows.len()), ("", 2));
        for (row, bet, locked) in [(0, 1, false), (0, 2, true), (1, 1, true)] {
            let v = show(&state, st.id, row, vec![act(0), act(bet)]).await;
            assert_eq!(v.unwrap().locked, locked, "{row} {bet}");
        }
    }

    #[tokio::test]
    async fn it_ends_when_told_and_when_the_solve_moves() {
        let (state, solver) = session(100);
        let before = picture(&solver);
        // what makes the work leave the graphics card
        let flag = || lock_unpoisoned(&state.resize.job).stop.clone();
        ask(&state, vec![], &["20", "30", "45", "65", "95", "140"])
            .await
            .unwrap();
        let leaves = flag();
        assert!(!leaves.load(Ordering::Relaxed));
        let st = stop(State(state.clone())).await.0;
        assert!(!st.running && leaves.load(Ordering::Relaxed));
        let done = st.rows.len();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let later = status(State(state.clone())).await.0;
        assert_eq!((later.rows.len(), later.running), (done, false));
        assert_eq!(later.error, "");
        assert!(before == picture(&solver));

        // a newer request takes over
        let a = ask(&state, vec![], &["33", "75"]).await.unwrap();
        let leaves = flag();
        let b = ask(&state, vec![act(0)], &["50"]).await.unwrap();
        assert!(b.id > a.id && leaves.load(Ordering::Relaxed));
        assert!(!flag().load(Ordering::Relaxed));
        let st = ended(&state).await;
        assert_eq!((st.id, st.rows.len(), st.player), (b.id, 1, 1));

        // a lock changes: what was compared is gone, the lock is not
        let lock_gen = lock_unpoisoned(&state.session)
            .as_ref()
            .unwrap()
            .lock_gen
            .clone();
        let freqs = vec![0.5, 0.5];
        lock_unpoisoned(&solver)
            .lock_node(&[], LockMode::Range { freqs }, "OOP".into())
            .unwrap();
        lock_gen.fetch_add(1, Ordering::Relaxed);
        let e = show(&state, st.id, 0, vec![act(0)]).await.unwrap_err();
        assert_eq!(e.0, StatusCode::CONFLICT);
        let e = ask(&state, vec![], &["50"]).await.unwrap_err();
        assert!(e.1.contains("locked"), "{}", e.1);
        assert!(lock_unpoisoned(&solver).node_view(&[]).unwrap().locked);
        // a refusal leaves no work and no answers behind
        assert_eq!(status(State(state.clone())).await.0.id, 0);

        // a solve starts
        ask(&state, vec![act(0)], &["33", "75"]).await.unwrap();
        let leaves = flag();
        state.resize.forget();
        assert!(leaves.load(Ordering::Relaxed));
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(status(State(state.clone())).await.0.id, 0);
    }

    #[tokio::test]
    async fn what_cannot_be_done_is_said() {
        let (state, solver) = session(0);
        let said = |r: Result<ResizeStatus, ApiError>| r.err().unwrap();
        assert!(said(ask(&state, vec![], &["50"]).await)
            .1
            .contains("Solve this spot first"));
        for _ in 0..50 {
            lock_unpoisoned(&solver).iterate();
        }
        for menus in [&[][..], &["x"], &["0"], &["-5"], &[""], &["1 2 3 4 5 6"]] {
            assert!(ask(&state, vec![], menus).await.is_err(), "{menus:?}");
        }
        // a size that is no bet here ends nothing in the middle: 75 would
        // never be solved
        let e = said(ask(&state, vec![], &["50", "3x", "75"]).await);
        assert!(e.1.starts_with("One of these sizes is no bet"), "{}", e.1);
        assert!(ask(&state, vec![act(7)], &["50"]).await.is_err());
        assert!(see(&state, vec![act(7)]).await.is_err());
        let both = ResizeRequest {
            path: vec![],
            menus: vec!["50".into()],
            closer: true,
            by_itself: false,
        };
        assert!(start(State(state.clone()), Json(both)).await.is_err());
        // while the spot itself is being solved
        lock_unpoisoned(&state.status).state = "running".into();
        let e = said(ask(&state, vec![], &["50"]).await);
        assert_eq!(e.0, StatusCode::CONFLICT);
        assert!(e.1.contains("A solve is running"));
        assert_eq!(said(see(&state, vec![]).await).0, StatusCode::CONFLICT);
        lock_unpoisoned(&state.status).state = "done".into();
        assert!(ask(&state, vec![], &["50"]).await.is_ok());
        ended(&state).await;
        // too big for the memory there is
        let branch = lock_unpoisoned(&solver).branch_at(&[]).unwrap();
        let branch = Of::Two(Arc::new(branch));
        let e = build(&branch, None, 0.0001).err().unwrap();
        assert!(e.contains("more memory"), "{e}");
        // nobody waits for the answer any more
        let e = measure(&branch, &Of::Two(solver), &|| false).err().unwrap();
        assert_eq!(e.0, StatusCode::CONFLICT);
    }

    /// The page turns the dial off by setting it to 100%, and a save keeps the
    /// level: only one that changes the solve is in the way.
    #[tokio::test]
    async fn the_dial_is_in_the_way_only_where_it_acts() {
        let (state, solver) = session(20);
        let dial = |level: f32| {
            let mut s = lock_unpoisoned(&solver);
            s.set_trust(Some(level)).unwrap();
            (0..20).for_each(|_| s.iterate());
        };
        dial(0.5); // (nobody plays a model yet)
        ask(&state, vec![], &["50"]).await.unwrap();
        ended(&state).await;
        let stats = r#"{"cbet":[80,60,40],"fold_to_bet":[65,60,55],"raise_bet":8,"donk":10}"#;
        let stats = serde_json::from_str(stats).unwrap();
        (lock_unpoisoned(&solver).lock_profile(1, &stats, Some(1))).unwrap();
        dial(0.5);
        let e = ask(&state, vec![], &["50"]).await.err().unwrap();
        assert!(e.1.contains("Turn it off"), "{}", e.1);
        dial(1.0);
        ask(&state, vec![], &["50"]).await.unwrap();
        ended(&state).await;
    }

    #[tokio::test]
    async fn by_itself_it_does_not_start_beside_other_work() {
        let (state, _) = session(100);
        lock_unpoisoned(&state.report).running = true;
        let req = |by_itself| ResizeRequest {
            path: vec![],
            menus: vec!["50".into()],
            closer: false,
            by_itself,
        };
        assert_eq!(see(&state, vec![]).await.unwrap().pot, 0.0);
        let st = start(State(state.clone()), Json(req(true))).await.unwrap();
        assert_eq!(st.id, 0);
        lock_unpoisoned(&state.report).running = false;
        let st = start(State(state.clone()), Json(req(true))).await.unwrap();
        assert!(st.id > 0);
        assert_eq!(ended(&state).await.rows.len(), 1);
    }
}
