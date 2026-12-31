//! Three-player postflop API (`/api/mw/*`): build a 3-way spot, solve it on
//! the GPU when it fits (CPU otherwise), browse, save and load. Status and
//! node replies use the heads-up field names, so the Setup & Solve and
//! Browse pages read both kinds of spot the same way. One postflop spot is
//! loaded at a time: building or loading a 3-way spot drops the heads-up
//! session and the other way round (`drop_session`).

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, LazyLock, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use solver::{
    cfr::Algorithm,
    check_plan::CheckPlan,
    multiway::{
        query::{
            exploit_view, node_view, runout_cards, strategy_view, MwNodeView, MwRunoutsReport,
        },
        tree::MwTreeConfig,
        MwSolver, MwSpot, MwSpotConfig, NP,
    },
    query::{ExploitView, PathStep},
    store::Storage,
    tree::{parse_sizes, BetSize, StreetSizing},
};

use crate::{bad_request, lock_unpoisoned, panic_msg, saves::Save, ApiError, AppState};

/// Largest tree the builder will attempt (nodes).
pub(crate) const MAX_NODES: usize = 150_000_000;
const SAVE_DIR: &str = "saves/3way";

#[derive(Default)]
struct MwState {
    session: Mutex<Option<MwSession>>,
    status: Arc<Mutex<MwStatus>>,
    /// Held by whoever ends a solve until it has ended: a new spot waits for
    /// that, as the solve still writes into the status they share. It can take
    /// ten seconds, so it is not `session`, which every request needs for a
    /// moment, on one of the few threads that answer the page.
    ending: Mutex<()>,
}

struct MwSession {
    solver: Arc<Mutex<MwSolver>>,
    stop: Arc<AtomicBool>,
    /// Set when the session is being replaced: a solve stopped for that
    /// skips its last accuracy check, which nobody would read.
    discard: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    /// Counts the changes of the locks.
    lock_gen: Arc<AtomicU64>,
}

static MW: LazyLock<MwState> = LazyLock::new(MwState::default);

/// Handlers waiting on the solver. The CPU solve holds the solver for a
/// whole iteration and takes it again at once, and std's mutex is not fair,
/// so a Browse request made during a solve would wait until the solve ends.
/// Handlers lock through `handler_lock`; the solve gives way to them between
/// iterations.
static WAITERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn handler_lock(m: &Mutex<MwSolver>) -> std::sync::MutexGuard<'_, MwSolver> {
    WAITERS.fetch_add(1, Ordering::SeqCst);
    let g = lock_unpoisoned(m);
    WAITERS.fetch_sub(1, Ordering::SeqCst);
    g
}

/// Solve side (and WHY's): with the solver unlocked, let waiting handlers take it
/// (bounded, so a handler that never wakes cannot stall the solve).
pub(crate) fn yield_to_waiters() {
    for _ in 0..200 {
        if WAITERS.load(Ordering::SeqCst) == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[derive(Clone, Serialize, Default)]
pub struct MwTreeInfo {
    pub board: String,
    pub nodes: usize,
    pub action_nodes: usize,
    pub entries: u64,
    pub hands: [usize; NP],
    /// Solver memory (MB) as stored (compressed), the heads-up field name.
    pub arena_mb: f64,
    pub arena_mb_f32: f64,
    /// Estimated GPU memory for a fully resident f32 solve (`vram_mb`, the
    /// heads-up field name), and the least the GPU solver can work with
    /// (16-bit arenas, subtrees swept in groups; on a Mac the whole). 0 where
    /// no GPU would solve it.
    pub vram_mb: f64,
    pub gpu_min_mb: f64,
    /// GPU memory free for a solve (MB) and whether a GPU can be used.
    pub gpu_cap_mb: u64,
    pub gpu_available: bool,
    pub build_secs: f64,
}

#[derive(Clone, Serialize)]
pub struct MwHistoryPoint {
    pub iteration: u32,
    pub exploit_pct: f64,
    pub elapsed_secs: f64,
}

#[derive(Clone, Serialize, Default)]
pub struct MwStatus {
    /// idle | building | ready | running | done | stopped | error
    pub state: String,
    /// Solves started on this spot, the running one included: tells whether
    /// one ran since a lock was set (the iteration count restarts with it).
    pub solves: u32,
    pub iteration: u32,
    /// STOP left a round in the middle, and no check has measured since what
    /// that part of it changed.
    #[serde(skip)]
    part_of_round: bool,
    pub exploit_pct: f64,
    /// How accurate the strategies Browse reads are while a solve runs (as in
    /// the two-player status): None until this solve has some to show, and
    /// again once the locks change.
    pub shown_pct: Option<f64>,
    pub gaps: [f64; NP],
    pub evs: [f64; NP],
    pub elapsed_secs: f64,
    /// About how long a running solve still takes, as in the two-player status.
    pub left_secs: Option<f64>,
    #[serde(skip)]
    ends: Option<Instant>,
    pub iters_per_sec: f64,
    /// True while the current/last solve ran on the GPU, and the memory it
    /// took there (MB).
    pub gpu: bool,
    pub gpu_used_mb: f64,
    /// True once it runs on the CPU, as in the two-player status.
    pub cpu: bool,
    /// Why a solve that could have used the GPU is on the CPU.
    pub gpu_note: String,
    pub error: String,
    pub history: Vec<MwHistoryPoint>,
    pub tree: Option<MwTreeInfo>,
    /// The spot as built (or as rebuilt from a save), so the page can fill
    /// the form in.
    pub spot_request: Option<MwSpotRequest>,
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/mw/spot", post(build))
        .route("/api/mw/solve", post(solve))
        .route("/api/mw/stop", post(stop))
        .route("/api/mw/status", get(status))
        .route("/api/mw/node", post(node))
        .route("/api/mw/runouts", post(runouts))
        .route("/api/mw/exploit", post(exploit))
        .route("/api/mw/lock", post(lock))
        .route("/api/mw/unlock", post(unlock))
        .route("/api/mw/locks", get(list_locks))
        .route("/api/mw/locks/list", get(list_locks_detail))
        .route("/api/mw/locks/clear", post(clear_locks))
        .route(
            "/api/mw/profile_locks",
            post(profile_locks).delete(profile_locks_clear),
        )
        .route("/api/mw/locks/history", get(lock_history))
        .route("/api/mw/locks/undo", post(lock_undo))
        .route("/api/mw/locks/redo", post(lock_redo))
        .route("/api/mw/save", post(save))
        .route("/api/mw/load", post(load))
        .route("/api/mw/saves", get(list_saves))
        .route("/api/mw/why", post(crate::why_three::why_view))
        .route("/api/mw/why/progress", get(crate::why_three::why_progress))
        .route("/api/mw/practice/deal", post(crate::practice_three::deal))
        .route("/api/mw/practice/act", post(crate::practice_three::act))
        .route("/api/mw/practice/why", post(crate::practice_three::why))
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SizeRow {
    pub(crate) bet: String,
    pub(crate) raise: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MwSpotRequest {
    #[serde(deserialize_with = "crate::deserialize_board")]
    board: String,
    /// Ranges in postflop action order (first to act first).
    ranges: [String; NP],
    starting_pot: f64,
    stacks: [f64; NP],
    /// Flop, turn and river sizes (rows for streets before the board's are
    /// ignored), shared by all three players. Left out when `seat_sizes` is
    /// there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sizes: Option<Vec<SizeRow>>,
    /// The same rows for each player on their own, in action order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seat_sizes: Option<[Vec<SizeRow>; NP]>,
    #[serde(default)]
    rake_pct: f64,
    #[serde(default)]
    rake_cap: f64,
    #[serde(default)]
    max_raises: Option<u8>,
    #[serde(default)]
    allin_threshold: Option<f64>,
    #[serde(default)]
    add_allin: bool,
    /// Tournament payouts: terminals pay ICM prize-equity changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icm: Option<solver::icm::postflop::PostflopIcm>,
    /// A side game of the table: what each player gains when a given one wins
    /// the pot, in bb (rows: the winner, first to act first).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    side_gains: Option<solver::side_game::Gains>,
    /// The players' seat names in action order (labels only; kept in saves).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seats: Option<[String; NP]>,
}

impl MwSpotRequest {
    /// The same spot with another bet menu (a hand of My Hands tries several).
    pub(crate) fn set_sizes(&mut self, sizes: Vec<SizeRow>) {
        self.sizes = Some(sizes);
        self.seat_sizes = None;
    }
}

/// One seat name as it is kept: no markup characters, trimmed, capped to 12
/// characters (matches `cleanName` in `web/js/positions.js`).
pub(crate) fn clean_seat_name(name: &str) -> String {
    let stripped: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\'' | '`'))
        .collect();
    stripped
        .trim()
        .chars()
        .take(12)
        .collect::<String>()
        .trim()
        .to_string()
}

fn clean_seats(seats: Option<[String; NP]>) -> Option<[String; NP]> {
    seats.map(|s| s.map(|x| clean_seat_name(&x)))
}

/// The request that rebuilds `config` (a loaded save fills the form from it).
fn spot_request_from_config(config: &MwSpotConfig) -> MwSpotRequest {
    let t = &config.tree;
    let rows = |streets: &[StreetSizing; 3]| -> Vec<SizeRow> {
        let row = |x: &StreetSizing| SizeRow {
            bet: crate::sizes_to_string(&x.bet),
            raise: crate::sizes_to_string(&x.raise),
        };
        streets.iter().map(row).collect()
    };
    let shared = t.shared_sizing();
    MwSpotRequest {
        board: crate::board_text(&config.board),
        ranges: config.ranges.clone(),
        starting_pot: t.starting_pot,
        stacks: t.stacks,
        sizes: shared.map(rows),
        seat_sizes: shared.is_none().then(|| t.sizing.each_ref().map(rows)),
        rake_pct: t.rake_pct * 100.0,
        rake_cap: t.rake_cap,
        max_raises: Some(t.max_raises),
        allin_threshold: Some(t.allin_threshold * 100.0),
        add_allin: t.add_allin,
        icm: t.icm.clone(),
        side_gains: t.side_gains.clone(),
        seats: clean_seats(config.seats.clone()),
    }
}

/// One menu's rows as the tree builder takes them, also with four players.
/// `whose` starts the error messages (empty for the shared menu).
pub(crate) fn street_sizes(rows: &[SizeRow], whose: &str) -> Result<[StreetSizing; 3], String> {
    let mut streets: [StreetSizing; 3] = Default::default();
    for (i, row) in rows.iter().take(3).enumerate() {
        let street = ["flop", "turn", "river"][i];
        let at = |kind: &str, e: &str| format!("{whose}{street} {kind}: {e}");
        let bet = parse_sizes(&row.bet).map_err(|e| at("bet", &e))?;
        if bet.iter().any(|b| matches!(b, BetSize::PrevMult(_))) {
            return Err(at("bet", "'x' sizes are for raises only"));
        }
        streets[i] = StreetSizing {
            bet,
            raise: parse_sizes(&row.raise).map_err(|e| at("raise", &e))?,
            donk: Vec::new(),
        };
    }
    Ok(streets)
}

/// Each player's menus, from either form of the request.
fn sizing(req: &MwSpotRequest) -> Result<[[StreetSizing; 3]; NP], String> {
    match (&req.sizes, &req.seat_sizes) {
        (Some(rows), None) => {
            let shared = street_sizes(rows, "")?;
            Ok(std::array::from_fn(|_| shared.clone()))
        }
        (None, Some(seats)) => {
            let mut out: [[StreetSizing; 3]; NP] = Default::default();
            for (p, rows) in seats.iter().enumerate() {
                let who = match &req.seats {
                    Some(names) if !names[p].trim().is_empty() => names[p].trim().to_string(),
                    _ => format!("player {}", p + 1),
                };
                out[p] = street_sizes(rows, &format!("{who} "))?;
            }
            Ok(out)
        }
        (Some(_), Some(_)) => Err("give sizes or seat_sizes, not both".into()),
        (None, None) => Err("bet sizes are missing: give sizes or seat_sizes".into()),
    }
}

pub(crate) fn spot_config(req: &MwSpotRequest) -> Result<MwSpotConfig, String> {
    if req.starting_pot.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        || req
            .stacks
            .iter()
            .any(|&s| s.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater))
    {
        return Err("pot and stacks must be positive".into());
    }
    if !(0.0..=100.0).contains(&req.rake_pct) {
        return Err("rake % must be between 0 and 100".into());
    }
    let mut t = MwTreeConfig::uniform(req.starting_pot, req.stacks[0], &[], &[]);
    t.stacks = req.stacks;
    t.rake_pct = req.rake_pct / 100.0;
    t.rake_cap = req.rake_cap;
    t.sizing = sizing(req)?;
    if let Some(m) = req.max_raises {
        t.max_raises = m;
    }
    // left out: the same default as a two-player spot
    let a = req
        .allin_threshold
        .unwrap_or(crate::DEFAULT_ALLIN_THRESHOLD_PCT);
    if !(a > 0.0 && a <= 100.0) {
        return Err("all-in threshold must be in (0, 100]".into());
    }
    t.allin_threshold = a / 100.0;
    t.add_allin = req.add_allin;
    t.icm = req.icm.clone();
    t.side_gains = req.side_gains.clone();
    let seats = clean_seats(req.seats.clone());
    Ok(MwSpotConfig {
        board: req.board.clone(),
        ranges: req.ranges.clone(),
        tree: t,
        seats,
    })
}

/// What a flop report asks of its spot before it starts: everything that does
/// not depend on the flop.
pub(crate) fn check_report_spot(req: &MwSpotRequest) -> Result<(), String> {
    let cfg = spot_config(req)?;
    for (p, text) in cfg.ranges.iter().enumerate() {
        let who = match &cfg.seats {
            Some(seats) if !seats[p].is_empty() => seats[p].clone(),
            _ => format!("player {}", p + 1),
        };
        let range = solver::range::Range::parse(text).map_err(|e| format!("{who} range: {e}"))?;
        if range.weights.iter().all(|w| *w <= 0.0) {
            return Err(format!("{who} range is empty"));
        }
    }
    if let Some(icm) = &cfg.tree.icm {
        let least = cfg
            .tree
            .stacks
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        icm.validate(NP, least, cfg.tree.rake_pct)?;
    }
    solver::side_game::check_gains(cfg.tree.side_gains.as_ref(), cfg.tree.icm.is_some(), NP)
}

/// One flop of a report: the spot on `board`.
pub(crate) fn board_spot(req: &MwSpotRequest, board: &str) -> Result<MwSpot, String> {
    let mut cfg = spot_config(req)?;
    cfg.board = board.to_string();
    MwSpot::new_with_limit(cfg, Some(MAX_NODES))
}

fn tree_info(spot: &MwSpot, build_secs: f64) -> MwTreeInfo {
    #[cfg(feature = "card")]
    let (gpu_mb, gpu_min_mb) = {
        let (full, _, min) = solver::multiway::gpu::estimate_with_small(spot, Algorithm::Dcfr);
        (full as f64 / 1e6, min as f64 / 1e6)
    };
    #[cfg(not(feature = "card"))]
    let (gpu_mb, gpu_min_mb) = (0.0, 0.0);
    let (gpu_cap_mb, gpu_available) = crate::gpu_budget();
    let arena_mb = spot.arena_bytes(Storage::Compressed) as f64 / 1e6;
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    let (gpu_mb, gpu_min_mb, gpu_cap_mb, gpu_available) =
        match crate::metal::plan_three_mb(spot, arena_mb) {
            Some((need, room)) => (need, need, room, true),
            None => (gpu_mb, gpu_min_mb, gpu_cap_mb, gpu_available),
        };
    MwTreeInfo {
        board: spot.config.board.clone(),
        nodes: spot.tree.nodes.len(),
        action_nodes: spot.num_action_nodes(),
        entries: spot.tree.data_size.iter().sum(),
        hands: std::array::from_fn(|k| spot.hands[k].len()),
        arena_mb,
        arena_mb_f32: spot.arena_bytes(Storage::F32) as f64 / 1e6,
        vram_mb: gpu_mb,
        gpu_min_mb,
        gpu_cap_mb,
        gpu_available,
        build_secs,
    }
}

/// GPU memory (MB) a solve of the tree may use now: more than before, once the
/// spot that was open is gone and this one has its memory.
#[cfg_attr(
    not(all(feature = "metal", target_os = "macos", not(feature = "card"))),
    allow(unused_variables)
)]
fn gpu_cap_mb(info: &MwTreeInfo, solver: &MwSolver) -> u64 {
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    if info.gpu_available {
        return crate::metal::room_three_mb(solver).unwrap_or(info.gpu_cap_mb);
    }
    match crate::gpu_budget() {
        (mb, true) => mb,
        _ => info.gpu_cap_mb,
    }
}

fn ram_cap_mb() -> f64 {
    if let Some(v) = std::env::var("SOLVER_MEM_MB")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
    {
        return v;
    }
    solver::sysmem::avail_mem_mb()
        .map(|a| a * 0.8)
        .unwrap_or(48_000.0)
}

/// Solver memory (MB) of the loaded 3-way spot, credited back to the RAM
/// cap while its replacement is checked (it is freed before the new arenas
/// are allocated). A manual SOLVER_MEM_MB cap gets no credit.
pub(crate) fn arena_credit_mb() -> f64 {
    if std::env::var("SOLVER_MEM_MB").is_ok() {
        return 0.0;
    }
    0.8 * loaded_mb()
}

/// Solver memory (MB) of the loaded 3-way spot, 0 when there is none.
pub(crate) fn loaded_mb() -> f64 {
    let st = lock_unpoisoned(&MW.status);
    st.tree.as_ref().map_or(0.0, |t| t.arena_mb)
}

/// Memory (MB) for a spot that takes the place of the one that is open. To be
/// asked before the new tree is there: that is part of what the spot needs.
fn room_for_spot_mb(app: &AppState) -> f64 {
    ram_cap_mb()
        + arena_credit_mb()
        + crate::old_arena_credit_mb(app)
        + crate::multiway4_api::arena_credit_mb()
}

/// Refuse a spot this computer has no memory for, while the one that is open
/// is still there.
fn fits_in_memory(spot: &MwSpot, room_mb: f64, what: &str, instead: &str) -> Result<(), ApiError> {
    let solver_mb = spot.arena_bytes(Storage::Compressed) as f64 / 1e6;
    let tree_mb = spot.tree.bytes() as f64 / 1e6;
    if solver_mb + tree_mb <= room_mb {
        return Ok(());
    }
    Err(bad_request(format!(
        "{what} needs {solver_mb:.0} MB of solver memory and {tree_mb:.0} MB for its tree, \
         over the RAM cap of {room_mb:.0} MB{instead}"
    )))
}

/// Tells a solve that nobody will read its result, so that it skips its last
/// accuracy check, also when it is being stopped already.
fn discard_solve() {
    if let Some(s) = lock_unpoisoned(&MW.session).as_ref() {
        s.discard.store(true, Ordering::Relaxed);
    }
}

/// Ends the solve of a session that goes, if one is running, and waits for it.
fn end_solve(session: &mut MwSession) {
    session.discard.store(true, Ordering::Relaxed);
    session.stop.store(true, Ordering::Relaxed);
    if let Some(w) = session.worker.take() {
        let _ = w.join();
    }
}

/// Stops and joins the solve worker, if one is running. The session stays, and
/// Browse can read it meanwhile.
fn stop_worker(mw: &MwState) {
    let _ending = lock_unpoisoned(&mw.ending);
    let worker = lock_unpoisoned(&mw.session).as_mut().and_then(|s| {
        s.stop.store(true, Ordering::Relaxed);
        s.worker.take()
    });
    if let Some(w) = worker {
        let _ = w.join();
    }
}

/// Whether a three-player solve runs on the card right now.
#[cfg(feature = "card")]
pub(crate) fn has_the_card() -> bool {
    let st = lock_unpoisoned(&MW.status);
    st.state == "running" && st.gpu
}

/// Stops any running 3-way solve and unloads the 3-way spot. Called when a
/// heads-up spot is built or loaded (one postflop spot at a time), and
/// before a new 3-way spot is installed. All under one lock: a solve that
/// started in between would run on with nobody left to stop it.
pub(crate) fn drop_session() {
    discard_solve();
    let _ending = lock_unpoisoned(&MW.ending);
    let mut open = lock_unpoisoned(&MW.session);
    if let Some(s) = open.as_mut() {
        end_solve(s);
    }
    *open = None;
    *lock_unpoisoned(&MW.status) = MwStatus::default();
}

/// Tests of other spots must not close the one for three or four players that
/// another test is at work with.
#[cfg(test)]
pub(crate) static MW_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Opens a spot, with the status the page reads (within `replace_postflop`,
/// which has closed the one before).
fn install(solver: MwSolver, status: MwStatus) -> Arc<Mutex<MwSolver>> {
    let _ending = lock_unpoisoned(&MW.ending);
    let solver = Arc::new(Mutex::new(solver));
    *lock_unpoisoned(&MW.session) = Some(MwSession {
        solver: solver.clone(),
        stop: Arc::new(AtomicBool::new(false)),
        discard: Arc::new(AtomicBool::new(false)),
        worker: None,
        lock_gen: Arc::new(AtomicU64::new(0)),
    });
    *lock_unpoisoned(&MW.status) = status;
    solver
}

async fn build(
    State(app): State<Arc<AppState>>,
    Json(mut req): Json<MwSpotRequest>,
) -> Result<Json<MwTreeInfo>, ApiError> {
    let cfg = spot_config(&req).map_err(bad_request)?;
    let room = crate::kept::make_room(&app).await;
    let room_mb = room_for_spot_mb(&app);
    req.seats = cfg.seats.clone();
    // Validate, then swap: the new spot is built and sized before the loaded
    // one is touched, so a refused build leaves an unsaved solve intact.
    let (spot, secs) = tokio::task::spawn_blocking(move || -> Result<(MwSpot, f64), String> {
        let t0 = Instant::now();
        let spot = MwSpot::new_with_limit(cfg, Some(MAX_NODES))?;
        Ok((spot, t0.elapsed().as_secs_f64()))
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
    .map_err(bad_request)?;
    let mut info = tree_info(&spot, secs);
    let instead = "; use fewer bet sizes or a later street";
    fits_in_memory(&spot, room_mb, "this spot", instead)?;
    crate::replace_postflop(app, move |_, old| {
        let _room = room;
        drop(old);
        let solver = MwSolver::new(Arc::new(spot), Storage::Compressed);
        info.gpu_cap_mb = gpu_cap_mb(&info, &solver);
        // the request goes back word for word, so the page can tell that its
        // form still describes the tree
        let status = MwStatus {
            state: "ready".into(),
            tree: Some(info.clone()),
            spot_request: Some(req),
            ..Default::default()
        };
        install(solver, status);
        Ok(info)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SolveRequest {
    #[serde(default = "default_iters")]
    pub(crate) max_iterations: u32,
    #[serde(default = "default_target")]
    pub(crate) target_exploit_pct: f64,
    /// Measure the accuracy every so many rounds. Left out (the page does),
    /// the solve works out by itself when to look (`CheckPlan`).
    #[serde(default)]
    pub(crate) check_every: Option<u32>,
    /// auto | gpu | cpu
    #[serde(default)]
    pub(crate) engine: Option<String>,
    #[serde(default)]
    pub(crate) algorithm: Option<String>,
}
fn default_iters() -> u32 {
    1000
}
fn default_target() -> f64 {
    0.3
}

/// True while a three-player solve runs.
pub(crate) fn running() -> bool {
    lock_unpoisoned(&MW.status).state == "running"
}

/// Names the answer the loaded solver holds: another number once a solve
/// starts, a round is run or a lock changes.
pub(crate) fn answer_id(s: &MwSolver) -> u64 {
    let mut id = DefaultHasher::new();
    (lock_unpoisoned(&MW.status).solves, s.iteration).hash(&mut id);
    let mut locks: Vec<_> = s.locks.iter().collect();
    locks.sort_unstable_by_key(|l| l.0);
    for (node, play) in locks {
        node.hash(&mut id);
        play.iter().for_each(|x| x.to_bits().hash(&mut id));
    }
    id.finish()
}

/// A solve starts, on the answer `st` tells of. `moved`: the locks changed
/// since that was worked out.
fn starts(st: &mut MwStatus, moved: bool) {
    st.state = "running".into();
    st.solves += 1;
    st.error.clear();
    st.gpu_note.clear();
    (st.gpu, st.cpu) = (false, false);
    st.gpu_used_mb = 0.0;
    // the last accuracy measured stays, with its round: STOP may come before
    // the next check. It is that of the answer, or of one a few rounds older
    // where the solve before was stopped without a check
    let older = st.history.len().saturating_sub(1);
    st.history.drain(..older);
    // (Browse reads that answer until there is something newer; with other
    // locks the figure is not that of the game any more)
    let known = st.history.last().filter(|_| !moved);
    st.shown_pct = known.map(|h| h.exploit_pct);
    st.ends = None;
}

async fn solve(
    State(app): State<Arc<AppState>>,
    Json(req): Json<SolveRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // (what cannot be is said before anything has changed)
    let engine = req.engine.clone().unwrap_or_else(|| "auto".into());
    if !matches!(engine.as_str(), "auto" | "gpu" | "cpu") {
        return Err(bad_request("engine must be auto, gpu or cpu"));
    }
    let algo = req.algorithm.as_deref().map(Algorithm::parse);
    let algo = algo.transpose().map_err(bad_request)?;
    let asked = session_solver()?;
    if !running() {
        // SAVE has the solver until its file is written. That is waited for
        // here and not with the session in hand (`MwState::ending`).
        let solver = asked.clone();
        let free = tokio::task::spawn_blocking(move || drop(handler_lock(&solver)));
        free.await.map_err(|e| bad_request(e.to_string()))?;
    }
    let mut g = lock_unpoisoned(&MW.session);
    let sess = still_open(&mut g, &asked)?;
    if lock_unpoisoned(&MW.status).state == "running" {
        return Err((StatusCode::CONFLICT, "already running".into()));
    }
    if let Some(w) = sess.worker.take() {
        let _ = w.join();
    }
    {
        let mut s = lock_unpoisoned(&sess.solver);
        let algo = algo.unwrap_or(s.algo);
        if algo == Algorithm::PcfrPlus && s.preds.is_none() && !fits_format(&s, algo, s.storage) {
            return Err(bad_request(
                "PCFR+ needs more memory for predictions. Try DCFR.",
            ));
        }
        s.algo = algo;
    }
    sess.stop.store(false, Ordering::Relaxed);
    app.resize.forget();
    let moved = lock_unpoisoned(&sess.solver).locks_moved();
    starts(&mut lock_unpoisoned(&MW.status), moved);
    app.kept.solve_starts();
    let solver = sess.solver.clone();
    let open = crate::resize::Of::Three(solver.clone());
    let ending = Ending::new(sess.stop.clone(), sess.discard.clone());
    let status = MW.status.clone();
    sess.worker = Some(std::thread::spawn(move || {
        let st2 = status.clone();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::share::make_way(&app); // (as in `start_solve`)
            run(solver, ending, status, req, engine)
        }));
        if let Ok(Ok(_)) = r {
            app.kept.settled(&open);
        }
        let mut st = lock_unpoisoned(&st2);
        match r {
            Ok(Ok(final_state)) => st.state = final_state.into(),
            Ok(Err(e)) => {
                st.state = "error".into();
                st.error = e;
            }
            Err(p) => {
                st.state = "error".into();
                st.error = format!("solver panicked: {}", panic_msg(&*p));
            }
        }
    }));
    Ok(Json(serde_json::json!({"ok": true})))
}

/// How long a solve that is being stopped goes on for the sake of what it
/// leaves: a last accuracy check, or the first round of a solve that has
/// nothing to show before it. Either can take minutes on a big spot.
const LAST_WORDS: Duration = Duration::from_secs(10);

/// Whether a running solve has to end.
pub(crate) struct Ending {
    stop: Arc<AtomicBool>,
    discard: Arc<AtomicBool>,
    /// When the solve saw that it has to end.
    since: OnceLock<Instant>,
    /// `LAST_WORDS`; longer in a test that has to see the end.
    patience: Duration,
}

impl Ending {
    pub(crate) fn new(stop: Arc<AtomicBool>, discard: Arc<AtomicBool>) -> Ending {
        Ending {
            stop,
            discard,
            since: OnceLock::new(),
            patience: LAST_WORDS,
        }
    }

    /// Another spot takes this one's place: nobody reads what is left.
    fn discarded(&self) -> bool {
        self.discard.load(Ordering::Relaxed)
    }

    /// STOP, or `discarded`.
    fn asked(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.discarded()
    }

    /// Whether to give up on what began at `began` and takes `whole` (as far as
    /// that is known): once it has to end, as soon as it cannot be done in time.
    pub(crate) fn too_late(&self, began: Instant, whole: Duration) -> bool {
        if self.discarded() || !self.asked() {
            return self.discarded();
        }
        let now = Instant::now();
        now.max(began + whole) > *self.since.get_or_init(|| now) + self.patience
    }

    /// Whether there is time for something that takes `long`.
    fn has_time_for(&self, long: Duration) -> bool {
        !self.too_late(Instant::now(), long)
    }

    /// Whether even `LAST_WORDS` are over.
    fn overdue(&self) -> bool {
        !self.has_time_for(Duration::ZERO)
    }
}

/// A round is done, of a solve that began with round `base`. (Its accuracy is
/// `record`ed only now and then.)
fn count(status: &Mutex<MwStatus>, iteration: u32, elapsed: Duration, base: u32) {
    let mut st = lock_unpoisoned(status);
    st.iteration = iteration;
    st.elapsed_secs = elapsed.as_secs_f64();
    st.iters_per_sec = (iteration - base) as f64 / st.elapsed_secs.max(1e-9);
}

/// The locks changed: the accuracy on show is not that of the answer any more,
/// which goes on from round `base`.
fn forget_accuracy(status: &Mutex<MwStatus>, base: u32) {
    let mut st = lock_unpoisoned(status);
    st.iteration = base;
    st.exploit_pct = 0.0;
    st.shown_pct = None;
    st.history.clear();
}

fn record(status: &Mutex<MwStatus>, pr: &solver::multiway::MwProgress, base_iter: u32, gpu: bool) {
    let mut st = lock_unpoisoned(status);
    st.iteration = pr.iteration;
    st.part_of_round = false;
    st.exploit_pct = pr.exploit_pct_pot;
    st.gaps = pr.gaps;
    st.evs = pr.evs;
    st.elapsed_secs = pr.elapsed_secs;
    st.iters_per_sec = if pr.elapsed_secs > 0.0 {
        (pr.iteration - base_iter) as f64 / pr.elapsed_secs
    } else {
        0.0
    };
    st.gpu = gpu;
    if !gpu {
        // the CPU solves on the very copy Browse reads
        st.shown_pct = Some(pr.exploit_pct_pot);
    }
    if st
        .history
        .last()
        .is_some_and(|h| h.iteration == pr.iteration)
    {
        st.history.pop();
    }
    st.history.push(MwHistoryPoint {
        iteration: pr.iteration,
        exploit_pct: pr.exploit_pct_pot,
        elapsed_secs: pr.elapsed_secs,
    });
}

/// Whether the locks changed before this solve. An answer that still meets the
/// target with the locks as they are (`measure`: None when STOP ended it) goes
/// on as it was; any other restarts from there. STOP by then leaves that to
/// the next solve, as with two players (`restart_for_locks`).
fn settle_locks(
    s: &mut MwSolver,
    ending: &Ending,
    status: &Mutex<MwStatus>,
    req: &SolveRequest,
    measure: impl FnOnce(&MwSolver) -> Option<solver::multiway::MwProgress>,
) -> bool {
    if !s.locks_moved() {
        return false;
    }
    let still_meets_it = s.iteration > solver::warm::WARM_CLOCK
        && measure(s).is_some_and(|pr| pr.exploit_pct_pot <= req.target_exploit_pct);
    match still_meets_it {
        _ if ending.asked() => {}
        true => s.accept_locks(),
        false => s.restart_after_locks(),
    }
    forget_accuracy(status, s.iteration);
    true
}

/// Where a solve began. When a GPU gives up on the way the CPU goes on from the
/// last copy of it, which is in the session's solver, and it is still this one.
#[derive(Clone, Copy)]
struct Begun {
    base: u32,
    /// The locks changed before it.
    moved: bool,
    start: Instant,
    /// It had a quick first pass, so there is no strategy to show before its
    /// first round.
    warm: bool,
}

/// Give a solve that starts from nothing its quick first pass
/// (`solver::first_pass`) where that saves time. When it had one the solver
/// holds a warm start, and what comes back is its start on the card. Whatever
/// goes wrong here, the solve just starts from nothing, as it would have
/// without.
#[cfg(feature = "card")]
fn first_pass(
    solver: &Mutex<MwSolver>,
    ending: &Ending,
    status: &Mutex<MwStatus>,
    req: &SolveRequest,
    budget_bytes: Option<u64>,
    started: Instant,
) -> Option<solver::multiway::gpu::MwGpuReady> {
    use solver::first_pass::{MwFirstPass, Plan};
    let (plan, mut pass) = {
        let s = lock_unpoisoned(solver);
        let plan = Plan::of_three(&s, req.target_exploit_pct)?;
        (plan, MwFirstPass::new(&s, plan, budget_bytes).ok()?)
    };
    lock_unpoisoned(status).gpu = true;
    let mut rounds = 0;
    // STOP: go on with what it knows by now (`run` then plays one round of
    // the real game, if there is time for it, and measures that)
    let mut done = Ok(true);
    while !ending.asked() && done == Ok(true) {
        done = pass.round();
        rounds += (done == Ok(true)) as u32;
        // (rounds of a smaller game: they tell nothing about the speed)
        let round = plan.counts_as(rounds);
        count(status, round, started.elapsed(), round);
    }
    let of_use = done.is_ok() && rounds > 0 && !ending.discarded();
    let Some((warm, ready)) = of_use.then(|| pass.hand_over().ok()).flatten() else {
        // nothing came of it: no round is played yet
        lock_unpoisoned(status).gpu = false;
        count(status, 0, started.elapsed(), 0);
        return None;
    };
    replace_solver(solver, warm);
    Some(ready)
}

/// Put what a solve on the card found in the session's place, with the undo
/// history of the locks that was there.
fn replace_solver(solver: &Mutex<MwSolver>, mut new: MwSolver) {
    let mut old = lock_unpoisoned(solver);
    new.keep_lock_history(&mut old);
    *old = new;
}

/// The solve on this Mac's GPU. Returns the final state name. `Err`: why the
/// CPU has to solve it, or the rest of it. The session's solver then holds a
/// finished round to go on from.
#[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
fn on_metal(
    solver: &Mutex<MwSolver>,
    ending: &Ending,
    status: &Mutex<MwStatus>,
    req: &SolveRequest,
    begun: &Begun,
) -> Result<&'static str, String> {
    use solver::{check_plan::CopyPace, metal::three::MwMetalSolver};
    let Begun {
        base, moved, start, ..
    } = *begun;
    let _card = crate::card::take(&ending.stop, || {});
    let mut gpu = MwMetalSolver::for_solve(&lock_unpoisoned(solver))?;
    ready_host(&mut lock_unpoisoned(solver), status);
    println!(
        "solving on the GPU (Metal), {:.1} GB",
        gpu.bytes() as f64 / 1e9
    );
    {
        let mut st = lock_unpoisoned(status);
        (st.gpu, st.gpu_used_mb) = (true, gpu.bytes() as f64 / 1e6);
    }
    let last = base.saturating_add(req.max_iterations);
    let mut plan = CheckPlan::postflop(base, req.target_exploit_pct).every(base, req.check_every);
    let mut copies = CopyPace::new();
    // the rounds of the last check, and of what Browse reads
    let (mut checked, mut copied) = (base, base);
    let mut part = false; // (see `on_cpu`)
    let mut check = Duration::ZERO;
    let mut done = false;
    while !done && gpu.iteration < last && !ending.asked() {
        let round = Instant::now();
        if !gpu.iterate_until(&|| ending.asked())? {
            part = gpu.iteration > 0;
            lock_unpoisoned(status).part_of_round = part;
            break;
        }
        if check.is_zero() {
            // (a round is only queued so far)
            gpu.synchronize()?;
            check = 2 * round.elapsed();
        }
        count(status, gpu.iteration, start.elapsed(), base);
        if plan.due(gpu.iteration) || gpu.iteration >= last {
            let began = Instant::now();
            let elapsed = start.elapsed().as_secs_f64();
            let late = || ending.too_late(began, check);
            let Some(pr) = gpu.progress_until(elapsed, &late)? else {
                break;
            };
            check = began.elapsed();
            checked = gpu.iteration;
            plan.measured(checked, pr.exploit_pct_pot);
            copies.measured(pr.exploit_pct_pot);
            record(status, &pr, base, true);
            let ends = plan.ends(last);
            lock_unpoisoned(status).ends = ends;
            done = pr.exploit_pct_pot <= req.target_exploit_pct;
        }
        if done || gpu.iteration >= last || copies.due_to_read() {
            // Browse waits for the copy only, not for the rounds before it
            gpu.synchronize()?;
            copies.copied(|| gpu.sync_to_cpu(&mut lock_unpoisoned(solver)))?;
            copied = gpu.iteration;
            let mut st = lock_unpoisoned(status);
            st.shown_pct = st.history.last().map(|h| h.exploit_pct);
        }
    }
    if !ending.discarded() {
        // a stopped solve measures its accuracy once more, and so does one
        // whose locks moved before it (as on the CPU, below)
        let unseen = gpu.iteration > checked || part || (moved && checked == base);
        if unseen && ending.has_time_for(check) {
            let (began, elapsed) = (Instant::now(), start.elapsed().as_secs_f64());
            let late = || ending.too_late(began, check);
            if let Some(pr) = gpu.progress_until(elapsed, &late)? {
                record(status, &pr, base, true);
            }
        }
        if gpu.iteration > copied || part {
            gpu.sync_to_cpu(&mut lock_unpoisoned(solver))?;
        }
    }
    Ok(if done || !ending.asked() {
        "done"
    } else {
        "stopped"
    })
}

/// A GPU did not take the solve, or not the rest of it: the CPU goes on from the
/// round the session's solver holds. `Err` when nothing but a GPU was to solve.
#[cfg(any(feature = "card", all(feature = "metal", target_os = "macos")))]
fn leave_the_gpu(
    solver: &Mutex<MwSolver>,
    status: &Mutex<MwStatus>,
    begun: &Begun,
    engine: &str,
    why: &str,
) -> Result<(), String> {
    // (never the solver with the status held: Browse has them the other way
    // round, `answer_id`)
    let round = lock_unpoisoned(solver).iteration;
    back_to(&mut lock_unpoisoned(status), begun.base, round);
    if engine == "gpu" {
        if begun.warm && round == begun.base {
            leave_it_unsolved(solver, status, begun.start);
        }
        return Err(format!("GPU solve unavailable: {why}"));
    }
    println!("three players: solving on the CPU from round {round}: {why}");
    lock_unpoisoned(status).gpu_note = format!("on the CPU: {why}");
    Ok(())
}

/// A GPU is done with a solve from round `base` on, and `round` is the last one
/// that was copied from it: what was measured after that is lost with it.
#[cfg(any(feature = "card", all(feature = "metal", target_os = "macos")))]
fn back_to(st: &mut MwStatus, base: u32, round: u32) {
    (st.gpu, st.gpu_used_mb, st.ends) = (false, 0.0, None);
    let checks = st.history.len();
    st.history.retain(|h| h.iteration <= round);
    st.iteration = round;
    if round > base || st.history.len() < checks {
        st.exploit_pct = st.history.last().map_or(0.0, |h| h.exploit_pct);
    }
}

/// A solve with a quick first pass ended before its first round, so there is no
/// strategy to show: the spot is as unsolved as it was.
fn leave_it_unsolved(solver: &Mutex<MwSolver>, status: &Mutex<MwStatus>, start: Instant) {
    let blank = {
        let s = lock_unpoisoned(solver);
        let mut blank = MwSolver::new(s.spot.clone(), s.storage);
        blank.algo = s.algo;
        blank
    };
    replace_solver(solver, blank);
    count(status, 0, start.elapsed(), 0);
}

/// The solve on the graphics card. Returns the final state name. `Err`: why the
/// CPU has to solve it, or the rest of it, from what `begun` says then and the
/// last copy in the session's solver.
#[cfg(feature = "card")]
fn on_card(
    solver: &Mutex<MwSolver>,
    ending: &Ending,
    status: &Mutex<MwStatus>,
    req: &SolveRequest,
    begun: &mut Begun,
) -> Result<&'static str, String> {
    use solver::{check_plan::CopyPace, multiway::gpu::MwGpuSolver};
    let _card = crate::card::take(&ending.stop, || {});
    let mut options = crate::three_on_card();
    begun.start = Instant::now();
    let not_taken = |why: String| format!("the GPU could not take it ({why})");
    // (asked first: no first pass is planned for a card that is not used)
    let refused = solver::device::refused_three();
    let headstart = match refused {
        None => first_pass(
            solver,
            ending,
            status,
            req,
            options.budget_bytes,
            begun.start,
        ),
        Some(_) => None,
    };
    begun.warm = headstart.is_some();
    if ending.discarded() {
        return Ok("stopped");
    }
    if ending.asked() && !begun.warm {
        let s = lock_unpoisoned(solver);
        if s.locks_moved() {
            // (measured before they did, and not again)
            forget_accuracy(status, s.iteration);
        }
        return Ok("stopped");
    }
    let mut g = {
        let mut s = lock_unpoisoned(solver);
        // (the card reads none of the branches this fills)
        if !begun.warm {
            s.ensure_symmetric();
        }
        begun.base = s.iteration;
        if let Some(why) = refused {
            return Err(not_taken(why));
        }
        // Downloads build a fresh solver before replacing the last good copy.
        // Keep room for both even when the card itself can hold full numbers.
        let cap = ram_cap_mb();
        let fits = |storage| {
            let mb = arena_mb_for(&s, s.algo, storage);
            let old = s.arena_bytes() as f64 / 1e6;
            mb + old.max(mb) + s.spot.tree.bytes() as f64 / 1e6 <= cap
        };
        if !fits(Storage::F32) {
            if !fits(Storage::Compressed) {
                return Err(not_taken(
                    "not enough RAM for a safe copy of this solve".into(),
                ));
            }
            options.storage = Some(Storage::Compressed);
        }
        let make = |s: &MwSolver, ready| {
            MwGpuSolver::from_solver_ready(s, &options, ready).map_err(not_taken)
        };
        let mut g = make(&s, headstart)?;
        begun.moved = settle_locks(&mut s, ending, status, req, |_| {
            g.progress_until(0.0, Some(&|| ending.asked())).ok()?
        });
        if begun.moved && s.iteration != g.iteration {
            // it starts over from fewer rounds of the old answer
            begun.base = s.iteration;
            drop(g);
            g = make(&s, None)?;
        }
        g
    };
    println!("solving three players: {}", g.describe());
    {
        let mut st = lock_unpoisoned(status);
        (st.gpu, st.gpu_used_mb) = (true, g.device_bytes() as f64 / 1e6);
    }
    if !begun.warm {
        // (the time shown is the user's wait, so a first pass counts)
        begun.start = Instant::now();
    }
    let Begun {
        base,
        moved,
        start,
        warm,
    } = *begun;
    // Keeps the browsable copy fresh.
    let mut copies = CopyPace::new();
    let mut synced = true;
    let mut checked = base;
    let mut part = false; // (see `on_cpu`)
    let mut done = false;
    // how long a check takes, as far as that is known
    let mut check = Duration::ZERO;
    let mut plan = CheckPlan::postflop(base, req.target_exploit_pct).every(base, req.check_every);
    let last = base.saturating_add(req.max_iterations);
    while g.iteration < last {
        // a warm start has no strategy to show before its first round
        let bare = warm && g.iteration == base;
        if ending.asked() && !bare {
            break;
        }
        let round = Instant::now();
        let enough = || {
            if bare {
                ending.overdue()
            } else {
                ending.asked()
            }
        };
        if !g.iterate_until(&enough)? {
            part = g.iteration > 0;
            lock_unpoisoned(status).part_of_round = part;
            break;
        }
        synced = false;
        count(status, g.iteration, start.elapsed(), base);
        let k = g.iteration - base;
        // (the first round also loads the kernels)
        if k > 1 && checked == base {
            let two = 2 * round.elapsed();
            check = if k == 2 { two } else { check.min(two) };
        }
        if plan.due(g.iteration) || k >= req.max_iterations {
            let began = Instant::now();
            let elapsed = start.elapsed().as_secs_f64();
            let late = || ending.too_late(began, check);
            let Some(pr) = g.progress_until(elapsed, Some(&late))? else {
                break;
            };
            check = began.elapsed();
            checked = g.iteration;
            plan.measured(checked, pr.exploit_pct_pot);
            copies.measured(pr.exploit_pct_pot);
            record(status, &pr, base, true);
            let ends = plan.ends(last);
            lock_unpoisoned(status).ends = ends;
            done = pr.exploit_pct_pot <= req.target_exploit_pct;
        }
        if done || k >= req.max_iterations || copies.due_to_read() {
            let s = copies.copied(|| g.to_cpu())?;
            let mb = s.arena_bytes() as f64 / 1e6;
            replace_solver(solver, s);
            let mut st = lock_unpoisoned(status);
            if let Some(tree) = &mut st.tree {
                tree.arena_mb = mb;
            }
            st.shown_pct = st.history.last().map(|h| h.exploit_pct);
            synced = true;
        }
        if done {
            break;
        }
    }
    if warm && g.iteration == base {
        leave_it_unsolved(solver, status, start);
    } else if !ending.discarded() {
        // a stopped solve measures its accuracy once more (see `on_cpu`), and
        // so does one whose locks moved before it
        let unseen = g.iteration > checked || part || (moved && checked == base);
        if unseen && ending.has_time_for(check) {
            let (began, elapsed) = (Instant::now(), start.elapsed().as_secs_f64());
            let late = || ending.too_late(began, check);
            if let Some(pr) = g.progress_until(elapsed, Some(&late))? {
                record(status, &pr, base, true);
            }
        }
        if !synced || part {
            let s = g.to_cpu()?;
            let mb = s.arena_bytes() as f64 / 1e6;
            replace_solver(solver, s);
            if let Some(tree) = &mut lock_unpoisoned(status).tree {
                tree.arena_mb = mb;
            }
        }
    }
    Ok(if done || !ending.asked() {
        "done"
    } else {
        "stopped"
    })
}

/// Solve worker: GPU when allowed and it fits, else CPU. Returns the final
/// state name.
fn run(
    solver: Arc<Mutex<MwSolver>>,
    ending: Ending,
    status: Arc<Mutex<MwStatus>>,
    req: SolveRequest,
    engine: String,
) -> Result<&'static str, String> {
    lock_unpoisoned(&status).cpu = engine == "cpu";
    #[cfg(feature = "card")]
    if engine == "gpu" && !crate::gpu_enabled() {
        return Err("GPU solve unavailable: it is switched off (SOLVER_GPU=0)".into());
    }
    #[cfg_attr(not(feature = "card"), allow(unused_mut))]
    let mut begun = None;
    // ("auto" on a computer without a card is the processor, with no reason to give)
    #[cfg(feature = "card")]
    if engine == "gpu" || (engine == "auto" && crate::gpu_there()) {
        let on_it = begun.insert(Begun {
            base: lock_unpoisoned(&solver).iteration,
            moved: false,
            start: Instant::now(),
            warm: false,
        });
        match on_card(&solver, &ending, &status, &req, on_it) {
            Ok(end) => return Ok(end),
            Err(why) => leave_the_gpu(&solver, &status, on_it, &engine, &why)?,
        }
        if !on_it.moved && lock_unpoisoned(&solver).locks_moved() {
            // (it did not even get to the locks)
            begun = None;
        }
    }
    // (a card that was asked has answered above, and so has a Mac's GPU)
    #[cfg(any(feature = "card", not(all(feature = "metal", target_os = "macos"))))]
    if engine == "gpu" {
        let why = if cfg!(feature = "card") {
            "the GPU is switched off (SOLVER_GPU=0)"
        } else {
            "this copy of GTOpen cannot use a GPU"
        };
        return Err(format!("{why}: set Solve on to Auto or CPU"));
    }
    let begun = begun.unwrap_or_else(|| {
        let start = Instant::now();
        let mut s = lock_unpoisoned(&solver);
        let measure = |s: &MwSolver| s.progress_until(0.0, &|| ending.asked());
        let moved = settle_locks(&mut s, &ending, &status, &req, measure);
        Begun {
            base: s.iteration,
            moved,
            start,
            warm: false,
        }
    });
    #[cfg(all(feature = "metal", target_os = "macos", not(feature = "card")))]
    if engine == "gpu"
        || (engine == "auto" && crate::metal::tries_three(&lock_unpoisoned(&solver).spot))
    {
        let end = if crate::metal::enabled() {
            on_metal(&solver, &ending, &status, &req, &begun)
        } else {
            Err("it is switched off (SOLVER_GPU=0)".into())
        };
        match end {
            Ok(end) => return Ok(end),
            Err(why) => leave_the_gpu(&solver, &status, &begun, &engine, &why)?,
        }
    }
    Ok(on_cpu(&solver, &ending, &status, &req, &begun))
}

fn arena_mb_for(s: &MwSolver, algo: Algorithm, storage: Storage) -> f64 {
    let factor = if algo == Algorithm::PcfrPlus || s.preds.is_some() {
        1.5
    } else {
        1.0
    };
    factor * s.spot.arena_bytes(storage) as f64 / 1e6
}

fn fits_format(s: &MwSolver, algo: Algorithm, storage: Storage) -> bool {
    let held = if s.iteration > 0 && !crate::mem_cap_is_manual() && storage == s.storage {
        0.8 * s.arena_bytes() as f64 / 1e6
    } else {
        0.0
    };
    arena_mb_for(s, algo, storage) + s.spot.tree.bytes() as f64 / 1e6 <= ram_cap_mb() + held
}

fn ready_host(s: &mut MwSolver, status: &Mutex<MwStatus>) {
    if s.storage == Storage::Compressed && fits_format(s, s.algo, Storage::F32) {
        s.keep_in(Storage::F32);
    }
    if let Some(tree) = &mut lock_unpoisoned(status).tree {
        tree.arena_mb = arena_mb_for(s, s.algo, s.storage);
    }
}

/// The solve on the CPU, or the rest of one a GPU gave up. Returns the final
/// state name.
fn on_cpu(
    solver: &Mutex<MwSolver>,
    ending: &Ending,
    status: &Mutex<MwStatus>,
    req: &SolveRequest,
    begun: &Begun,
) -> &'static str {
    let Begun {
        base, moved, start, ..
    } = *begun;
    lock_unpoisoned(status).cpu = true;
    ready_host(&mut lock_unpoisoned(solver), status);
    let from = lock_unpoisoned(solver).iteration;
    let mut bare = begun.warm && from == base;
    let mut done = false;
    let mut checked = base;
    // STOP ended a round partway: what it changed by then counts too (a part of
    // the very first is no answer)
    let mut part = false;
    let mut check = Duration::ZERO;
    let last = base.saturating_add(req.max_iterations);
    let mut plan = CheckPlan::postflop(from, req.target_exploit_pct).every(from, req.check_every);
    loop {
        if ending.asked() && !bare {
            break;
        }
        yield_to_waiters();
        let mut s = lock_unpoisoned(solver);
        if s.iteration >= last {
            break;
        }
        let round = Instant::now();
        let enough = || {
            if bare {
                ending.overdue()
            } else {
                ending.asked()
            }
        };
        if !s.iterate_until(&enough) {
            let mut st = lock_unpoisoned(status);
            st.part_of_round |= s.iteration > 0 && s.part_learned();
            part = st.part_of_round;
            break;
        }
        bare = false;
        if check.is_zero() {
            check = 2 * round.elapsed();
        }
        count(status, s.iteration, start.elapsed(), base);
        if plan.due(s.iteration) || s.iteration >= last {
            let began = Instant::now();
            let elapsed = start.elapsed().as_secs_f64();
            let late = || ending.too_late(began, check);
            let Some(pr) = s.progress_until(elapsed, &late) else {
                break;
            };
            check = began.elapsed();
            checked = s.iteration;
            plan.measured(checked, pr.exploit_pct_pot);
            drop(s);
            record(status, &pr, base, false);
            let ends = plan.ends(last);
            lock_unpoisoned(status).ends = ends;
            if pr.exploit_pct_pot <= req.target_exploit_pct {
                done = true;
                break;
            }
        }
    }
    if bare {
        leave_it_unsolved(solver, status, start);
        return "stopped";
    }
    // A stopped solve measures its accuracy once more, so the figure shown
    // belongs to the strategies it leaves (skipped when the spot is being
    // replaced, or when it would take long). The one from before the locks
    // moved is not of them either.
    if ending.has_time_for(check) {
        let s = lock_unpoisoned(solver);
        if s.iteration > checked || part || (moved && checked == base) {
            let (began, elapsed) = (Instant::now(), start.elapsed().as_secs_f64());
            let pr = s.progress_until(elapsed, &|| ending.too_late(began, check));
            drop(s);
            if let Some(pr) = pr {
                record(status, &pr, base, false);
            }
        }
    }
    if done || !ending.asked() {
        "done"
    } else {
        "stopped"
    }
}

/// Returns when the solve has ended (after its last accuracy check, if that
/// is one of `LAST_WORDS`).
async fn stop() -> Json<serde_json::Value> {
    tokio::task::spawn_blocking(|| stop_worker(&MW)).await.ok();
    Json(serde_json::json!({"ok": true}))
}

async fn status() -> Json<MwStatus> {
    let mut st = lock_unpoisoned(&MW.status).clone();
    if st.state.is_empty() {
        st.state = "idle".into();
    }
    st.left_secs = crate::seconds_to(st.ends, &st.state);
    Json(st)
}

pub(crate) fn session_solver() -> Result<Arc<Mutex<MwSolver>>, ApiError> {
    session_with_locks().map(|s| s.0)
}

/// The session, unless another spot was opened since it had this solver.
fn still_open<'a>(
    open: &'a mut Option<MwSession>,
    solver: &Arc<Mutex<MwSolver>>,
) -> Result<&'a mut MwSession, ApiError> {
    open.as_mut()
        .filter(|s| Arc::ptr_eq(&s.solver, solver))
        .ok_or_else(|| (StatusCode::CONFLICT, crate::OTHER_SPOT.into()))
}

/// The loaded spot's solver, and the count of the changes of its locks.
pub(crate) fn session_with_locks() -> Result<(Arc<Mutex<MwSolver>>, Arc<AtomicU64>), ApiError> {
    lock_unpoisoned(&MW.session)
        .as_ref()
        .map(|s| (s.solver.clone(), s.lock_gen.clone()))
        .ok_or_else(|| bad_request("no 3-way spot built yet"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeRequest {
    path: Vec<PathStep>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeViewRequest {
    path: Vec<PathStep>,
    /// Leave out the equities and EVs, which take nearly all of the time.
    #[serde(default)]
    strategy_only: bool,
}

/// A node as Browse shows it.
#[derive(Serialize)]
struct NodeReply {
    #[serde(flatten)]
    view: MwNodeView,
    /// PRACTICE can deal hands at this decision (`MwSolver::can_deal_at`; not
    /// asked with `strategy_only`).
    drill: bool,
    /// The solve it was read from, for the drill.
    solve: String,
}

async fn node(Json(req): Json<NodeViewRequest>) -> Result<Json<NodeReply>, ApiError> {
    let solver = session_solver()?;
    let solve = crate::practice_three::solve_name(&solver);
    let v = tokio::task::spawn_blocking(move || {
        let mut s = handler_lock(&solver);
        s.ensure_symmetric();
        Ok::<_, String>(if req.strategy_only {
            NodeReply {
                view: strategy_view(&s, &req.path)?,
                drill: false,
                solve,
            }
        } else {
            NodeReply {
                view: node_view(&s, &req.path)?,
                drill: s.can_deal_at(&req.path)?,
                solve,
            }
        })
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
    .map_err(bad_request)?;
    Ok(Json(v))
}

/// Every card that can come next, one row each. The solver is let go after
/// each card, so a running solve and Browse wait for one card at most; the
/// rows of a running solve can then come from different rounds.
async fn runouts(Json(req): Json<NodeRequest>) -> Result<Json<MwRunoutsReport>, ApiError> {
    let solver = session_solver()?;
    let v = tokio::task::spawn_blocking(move || {
        let mut out = MwRunoutsReport::new();
        let cards = runout_cards(&handler_lock(&solver), &req.path)?;
        for card in cards {
            let mut path = req.path.clone();
            path.push(PathStep::Card { card: card.clone() });
            let v = {
                let mut s = handler_lock(&solver);
                s.ensure_symmetric();
                node_view(&s, &path)?
            };
            out.add(&card, &v);
        }
        Ok(out)
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
    .map_err(|e: String| bad_request(e))?;
    Ok(Json(v))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExploitRequest {
    pub(crate) path: Vec<PathStep>,
    pub(crate) exploiter: usize,
}

async fn exploit(Json(req): Json<ExploitRequest>) -> Result<Json<ExploitView>, ApiError> {
    let solver = session_solver()?;
    let v = tokio::task::spawn_blocking(move || {
        let mut s = handler_lock(&solver);
        s.ensure_symmetric();
        exploit_view(&s, &req.path, req.exploiter)
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
    .map_err(bad_request)?;
    Ok(Json(v))
}

// ----- node locks: the replies of /api/lock and its relatives -----

/// Run `f` on the loaded spot's solver, refused while a solve runs: the locks
/// are part of the game being solved.
async fn edit_locks<T: Send + 'static>(
    f: impl FnOnce(&mut MwSolver) -> Result<T, String> + Send + 'static,
) -> Result<T, ApiError> {
    let (solver, lock_gen) = session_with_locks()?;
    let busy = || {
        let e = "a solve is running: stop it first, then change the locks";
        running().then(|| (StatusCode::CONFLICT, e.to_string()))
    };
    if let Some(e) = busy() {
        return Err(e);
    }
    let its = solver.clone();
    let done = tokio::task::spawn_blocking(move || {
        let mut s = handler_lock(&its);
        // a solve that started since cannot take a round before this ends
        if let Some(e) = busy() {
            return Err(e);
        }
        let done = f(&mut s).map_err(bad_request)?;
        lock_gen.fetch_add(1, Ordering::Relaxed);
        Ok(done)
    })
    .await
    .map_err(|e| bad_request(e.to_string()))??;
    let mut open = lock_unpoisoned(&MW.session);
    still_open(&mut open, &solver)?;
    // (what Browse reads answers the game without this edit)
    lock_unpoisoned(&MW.status).shown_pct = None;
    Ok(done)
}

async fn read_locks<T: Send + 'static>(
    f: impl FnOnce(&MwSolver) -> T + Send + 'static,
) -> Result<Json<T>, ApiError> {
    let solver = session_solver()?;
    tokio::task::spawn_blocking(move || f(&handler_lock(&solver)))
        .await
        .map(Json)
        .map_err(|e| bad_request(e.to_string()))
}

async fn lock(Json(req): Json<crate::LockRequest>) -> Result<Json<serde_json::Value>, ApiError> {
    let (frozen, history) = edit_locks(move |s| {
        let at = if req.label.is_empty() {
            s.path_description(&req.path)?
        } else {
            req.label
        };
        let frozen = s.record_lock_edit(|s| {
            // the target first: a refused lock leaves nothing frozen
            s.lock_node(&req.path, req.mode.clone(), at.clone())?;
            let frozen = if req.lock_path_own || req.lock_path {
                s.freeze_line(&req.path, &at, req.lock_path_own)?
            } else {
                0
            };
            Ok((frozen, crate::lock_edit_label(&req.mode, &at, frozen)))
        })?;
        Ok((frozen, s.lock_history()))
    })
    .await?;
    Ok(Json(
        serde_json::json!({"ok": true, "frozen": frozen, "history": history}),
    ))
}

async fn unlock(Json(req): Json<NodeRequest>) -> Result<Json<serde_json::Value>, ApiError> {
    let (removed, history) = edit_locks(move |s| {
        let label = format!("Unlock · {}", s.path_description(&req.path)?);
        let removed = s.record_lock_edit(|s| Ok((s.unlock_node(&req.path)?, label)))?;
        Ok((removed, s.lock_history()))
    })
    .await?;
    Ok(Json(
        serde_json::json!({"ok": true, "removed": removed, "history": history}),
    ))
}

async fn clear_locks() -> Result<Json<serde_json::Value>, ApiError> {
    let (removed, history) = edit_locks(|s| {
        let removed =
            s.record_lock_edit(|s| Ok((s.clear_all_locks(), "Clear all locks".to_string())))?;
        Ok((removed, s.lock_history()))
    })
    .await?;
    Ok(Json(
        serde_json::json!({"ok": true, "removed": removed, "history": history}),
    ))
}

async fn step_lock_history(undo: bool) -> Result<Json<serde_json::Value>, ApiError> {
    let (label, history) =
        edit_locks(move |s| Ok((s.step_lock_history(undo)?, s.lock_history()))).await?;
    Ok(Json(
        serde_json::json!({"ok": true, "label": label, "history": history}),
    ))
}

async fn lock_undo() -> Result<Json<serde_json::Value>, ApiError> {
    step_lock_history(true).await
}

async fn lock_redo() -> Result<Json<serde_json::Value>, ApiError> {
    step_lock_history(false).await
}

async fn lock_history() -> Result<Json<solver::LockHistoryView>, ApiError> {
    read_locks(|s| s.lock_history()).await
}

async fn list_locks() -> Result<Json<Vec<String>>, ApiError> {
    read_locks(|s| s.list_locks()).await
}

use axum::{body::Bytes, extract::Query};
use solver::query::{PostflopPotType, PostflopStats};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MwProfileLocksRequest {
    /// The player to model: 0, 1 or 2 in acting order.
    player: usize,
    stats: PostflopStats,
    /// Who arrives with the initiative (the last preflop raiser), if any of
    /// the three does.
    #[serde(default)]
    aggressor: Option<usize>,
    #[serde(default)]
    pot_type: Option<PostflopPotType>,
    /// Profile name for the undo history ("Profile locks · BTN = Whale").
    #[serde(default)]
    name: Option<String>,
}

/// Whether there is memory for a player model: a number for each of the
/// player's hands and actions at every decision (about a third of what the
/// solve takes), and as much again for the copy that takes it back.
fn room_for_model(s: &MwSolver, player: usize) -> Result<(), String> {
    let entries = s.spot.tree.data_size.get(player).copied().unwrap_or(0);
    let need = 2.0 * 4.0 * entries as f64 / 1e9;
    let free = ram_cap_mb() / 1e3;
    if need > free {
        return Err(format!(
            "a player model needs {need:.1} GB of memory here and {free:.1} GB are free: \
             use fewer bet sizes or a later street"
        ));
    }
    Ok(())
}

/// Compile a postflop stat profile into locks on every decision of one player,
/// as heads-up `/api/profile_locks`. The models of the other two stay on.
/// Returns {locked, rows: [{label, target, achieved}], root_evidence, history}.
async fn profile_locks(
    Json(req): Json<MwProfileLocksRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let out = edit_locks(move |s| {
        room_for_model(s, req.player)?;
        let summary = s.record_lock_edit(|s| {
            let summary =
                s.lock_profile_context(req.player, &req.stats, req.aggressor, req.pot_type)?;
            let who = s.seat_name(req.player);
            let name = req.name.as_deref().unwrap_or_default().trim();
            let label = if name.is_empty() {
                format!("Profile locks · {who}")
            } else {
                format!("Profile locks · {who} = {name}")
            };
            Ok((summary, label))
        })?;
        let mut out = serde_json::json!(summary);
        out["history"] = serde_json::json!(s.lock_history());
        Ok(out)
    })
    .await?;
    Ok(Json(out))
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearProfileRequest {
    #[serde(default)]
    player: Option<usize>,
}

/// Take player models off: that of `player`, named in the query or in a JSON
/// body, or all of them when neither names one. Locks the user set stay.
async fn profile_locks_clear(
    Query(query): Query<ClearProfileRequest>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    // What cannot be read is an error, and not a request to clear them all.
    // (Serde would take [] for a request without a player: hence the map.)
    let body = match body.trim_ascii() {
        [] => ClearProfileRequest::default(),
        text => serde_json::from_slice::<serde_json::Map<_, _>>(text)
            .and_then(|map| serde_json::from_value(map.into()))
            .map_err(|e| bad_request(e.to_string()))?,
    };
    let player = match (query.player, body.player) {
        (Some(a), Some(b)) if a != b => {
            return Err(bad_request("the query and the body name different players"));
        }
        (a, b) => a.or(b),
    };
    let (cleared, history) = edit_locks(move |s| {
        let n = s.record_lock_edit(|s| match player {
            Some(p) => Ok((
                s.clear_profile_locks_for(p)?,
                format!("Clear profile locks · {}", s.seat_name(p)),
            )),
            None => Ok((s.clear_profile_locks(), "Clear profile locks".into())),
        })?;
        Ok((n, s.lock_history()))
    })
    .await?;
    Ok(Json(
        serde_json::json!({"cleared":cleared,"history":history}),
    ))
}

async fn list_locks_detail() -> Result<Json<solver::multiway::profile::MwLocksView>, ApiError> {
    read_locks(|s| s.locks_view_by_seat()).await
}

/// The file of a save. Its name is made as with two players, which is also
/// what the page goes by when it asks before a save is written over.
pub(crate) fn save_path(name: &str) -> Result<std::path::PathBuf, ApiError> {
    let name = crate::sanitize_name(name)?;
    crate::named_file(SAVE_DIR, &name, "gtomw").map_err(bad_request)
}

impl MwStatus {
    /// The last accuracy the spot was measured at (percent of the pot), and
    /// after how many rounds. None once a part of the next round came on top.
    fn measured(&self) -> Option<(u32, f64)> {
        let last = self.history.last().filter(|_| !self.part_of_round);
        last.map(|h| (h.iteration, h.exploit_pct))
    }
}

/// `MwStatus::measured` of the loaded spot.
pub(crate) fn measured() -> Option<(u32, f64)> {
    lock_unpoisoned(&MW.status).measured()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NameRequest {
    name: String,
}

async fn save(Json(req): Json<NameRequest>) -> Result<Json<serde_json::Value>, ApiError> {
    if running() {
        return Err((StatusCode::CONFLICT, crate::SAVE_WHILE_SOLVING.into()));
    }
    let solver = session_solver()?;
    let path = save_path(&req.name)?;
    let writing = crate::saves::writing(&path);
    let measured = measured();
    let out = path.clone();
    tokio::task::spawn_blocking(move || -> Result<(), ApiError> {
        let _writing = writing;
        std::fs::create_dir_all(SAVE_DIR).map_err(|e| bad_request(e.to_string()))?;
        let s = handler_lock(&solver);
        if running() {
            // (SOLVE came first after all)
            return Err((StatusCode::CONFLICT, crate::SAVE_WHILE_SOLVING.into()));
        }
        // the accuracy only while it is true of what is saved
        let exploit = measured
            .filter(|m| m.0 == s.iteration && !s.locks_moved())
            .map(|m| m.1);
        let tmp = path.with_extension("tmp");
        let write = || -> Result<(), String> {
            let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            solver::multiway::save::save_small(&s, exploit, &f)?;
            // on the disk before the save it replaces goes
            f.sync_all().map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
        };
        let done = write();
        if done.is_err() {
            std::fs::remove_file(&tmp).ok();
        }
        done.map_err(bad_request)
    })
    .await
    .map_err(|e| bad_request(e.to_string()))??;
    Ok(Json(
        serde_json::json!({"ok": true, "path": out.to_string_lossy()}),
    ))
}

async fn load(
    State(app): State<Arc<AppState>>,
    Json(req): Json<NameRequest>,
) -> Result<Json<MwStatus>, ApiError> {
    let path = save_path(&req.name)?;
    let reading = crate::saves::reading(&path);
    crate::still_there(&path, &req.name)?;
    let room = crate::kept::make_room(&app).await;
    // Vet the file, and the memory it needs, before the loaded spot is
    // dropped for it.
    let room_mb = room_for_spot_mb(&app);
    let probe = path.clone();
    tokio::task::spawn_blocking(move || {
        let f = std::fs::File::open(&probe)
            .map_err(|e| bad_request(format!("{}: {e}", probe.display())))?;
        let (hdr, spot) = solver::multiway::save::check(f, Some(MAX_NODES)).map_err(bad_request)?;
        let locks_mb = solver::multiway::save::lock_bytes(&hdr, &spot) as f64 / 1e6;
        fits_in_memory(
            &spot,
            (room_mb - locks_mb).max(0.0),
            "this save",
            " after allowing for locks",
        )
    })
    .await
    .map_err(|e| bad_request(e.to_string()))??;
    crate::replace_postflop(app, move |app, old| {
        let _room = room;
        let _reading = reading;
        drop(old);
        let t0 = Instant::now();
        let f = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (s, hdr) = solver::multiway::save::load(f, Storage::Compressed)?;
        let iteration = s.iteration;
        let exploit_pct = hdr.exploit_pct_pot;
        let mut info = tree_info(&s.spot, t0.elapsed().as_secs_f64());
        info.gpu_cap_mb = gpu_cap_mb(&info, &s);
        let status = MwStatus {
            state: "done".into(),
            iteration,
            exploit_pct: exploit_pct.unwrap_or(0.0),
            history: exploit_pct
                .map(|exploit_pct| MwHistoryPoint {
                    iteration,
                    exploit_pct,
                    elapsed_secs: 0.0,
                })
                .into_iter()
                .collect(),
            tree: Some(info),
            // a save has no request: one is made from its config
            spot_request: Some(spot_request_from_config(&s.spot.config)),
            ..Default::default()
        };
        let open = install(s, status.clone());
        app.kept.settled(&crate::resize::Of::Three(open));
        Ok(status)
    })
    .await
}

#[derive(Serialize)]
struct SaveEntry {
    #[serde(flatten)]
    save: Save,
    board: String,
    iteration: u32,
    exploit_pct: Option<f64>,
}

/// The saves whose header can be read.
pub(crate) fn saved_files() -> Vec<Save> {
    saved_entries().into_iter().map(|s| s.save).collect()
}

async fn list_saves() -> Json<Vec<SaveEntry>> {
    Json(saved_entries())
}

fn saved_entries() -> Vec<SaveEntry> {
    let mut out = Vec::new();
    for save in crate::saves::files(SAVE_DIR, "gtomw") {
        let path = std::path::Path::new(SAVE_DIR).join(format!("{}.gtomw", save.name));
        let Ok(f) = std::fs::File::open(path) else {
            continue;
        };
        if let Ok(h) = solver::multiway::save::peek(f) {
            out.push(SaveEntry {
                save,
                board: h.config.board,
                iteration: h.iteration,
                exploit_pct: h.exploit_pct_pot,
            });
        }
    }
    out
}

#[cfg(all(
    test,
    any(feature = "card", all(feature = "metal", target_os = "macos"))
))]
#[path = "gpu_three_tests.rs"]
mod gpu_tests;

#[cfg(test)]
mod seat_tests {
    use super::*;

    fn sample_request(seats: Option<[String; NP]>) -> MwSpotRequest {
        MwSpotRequest {
            board: "Ks9d4c".into(),
            ranges: ["AA", "KK", "QQ"].map(String::from),
            starting_pot: 30.0,
            stacks: [45.0, 45.0, 45.0],
            sizes: Some(vec![SizeRow {
                bet: "50".into(),
                raise: "60".into(),
            }]),
            seat_sizes: None,
            rake_pct: 0.0,
            rake_cap: 0.0,
            max_raises: Some(3),
            allin_threshold: Some(67.0),
            add_allin: true,
            icm: None,
            side_gains: None,
            seats,
        }
    }

    #[test]
    fn seat_sanitization_strips_markup_and_caps_length_on_build_and_load() {
        let dirty = [
            "<img src=x onerror=alert(1)>".to_string(),
            "  \"CO\" & 'x' `y`  ".to_string(),
            "a-very-long-seat-name".to_string(),
        ];
        let expected = [
            "img src=x on".to_string(),
            "CO  x y".to_string(),
            "a-very-long-".to_string(),
        ];

        // Build path (`spot_config`)
        let cfg = spot_config(&sample_request(Some(dirty.clone()))).unwrap();
        assert_eq!(cfg.seats, Some(expected.clone()));

        // Load path (`spot_request_from_config`, e.g. crafted `.gtomw` save)
        let raw_cfg = MwSpotConfig {
            board: "Ks9d4c".into(),
            ranges: ["AA", "KK", "QQ"].map(String::from),
            tree: MwTreeConfig::uniform(30.0, 45.0, &[], &[]),
            seats: Some(dirty),
        };
        let loaded = spot_request_from_config(&raw_cfg);
        assert_eq!(loaded.seats, Some(expected));
        for seat in loaded.seats.as_ref().unwrap() {
            assert!(seat.chars().count() <= 12);
            assert!(!seat.contains(['<', '>', '&', '"', '\'', '`']));
        }

        // Trailing space exposed by the 12-char cap is trimmed too
        assert_eq!(clean_seat_name("hello world !"), "hello world");
        assert_eq!(clean_seat_name("<b>BTN</b>"), "bBTN/b");
        assert_eq!(clean_seat_name("<>&\"'`"), "");
        assert_eq!(clean_seat_name("UTG+1"), "UTG+1");
        // Multi-byte UTF-8 caps cleanly by Unicode scalar values (12 chars)
        assert_eq!(clean_seat_name("ИгрокПервыйДваТри"), "ИгрокПервыйД");
        assert_eq!(
            clean_seat_name("プレイヤー名前テスト一二三四"),
            "プレイヤー名前テスト一二"
        );

        // Valid seats and omitted seats pass through unchanged
        let clean = ["BB", "CO", "BTN"].map(String::from);
        let ok_cfg = spot_config(&sample_request(Some(clean.clone()))).unwrap();
        assert_eq!(ok_cfg.seats, Some(clean.clone()));
        assert_eq!(spot_request_from_config(&ok_cfg).seats, Some(clean));

        let none_cfg = spot_config(&sample_request(None)).unwrap();
        assert_eq!(none_cfg.seats, None);
        assert_eq!(spot_request_from_config(&none_cfg).seats, None);
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;
    use serde_json::{json, Value};

    /// A turn spot with the given size fields.
    fn request(sizes: Value) -> Result<MwSpotRequest, serde_json::Error> {
        let mut spot = json!({
            "board": "Ks9d4c7h", "starting_pot": 30, "stacks": [60, 90, 75],
            "ranges": ["AA,KQs,QJs", "KK,AKs,JTs", "QQ,AQs,T9s"], "seats": ["SB", " ", "BTN"],
        });
        for (k, v) in sizes.as_object().unwrap() {
            spot[k] = v.clone();
        }
        serde_json::from_value(spot)
    }

    fn rows(bets: [&str; 3], raises: [&str; 3]) -> Value {
        (0..3)
            .map(|i| json!({"bet": bets[i], "raise": raises[i]}))
            .collect()
    }

    fn solved(cfg: MwSpotConfig) -> MwSolver {
        let mut s = MwSolver::new(Arc::new(MwSpot::new(cfg).unwrap()), Storage::Compressed);
        (0..8).for_each(|_| s.iterate());
        s
    }

    #[test]
    fn one_menu_or_the_same_one_per_seat_is_one_game() {
        let menu = rows(["33", "50 100", "75"], ["", "60", "a"]);
        let shared = request(json!({"sizes": menu})).unwrap();
        let apart = request(json!({"seat_sizes": [menu, menu, menu]})).unwrap();
        let [a, b] = [&shared, &apart].map(|r| solved(spot_config(r).unwrap()));
        let tree = |s: &MwSolver| serde_json::to_string(&s.spot.tree).unwrap();
        assert_eq!(tree(&a), tree(&b));
        for (i, n) in a.spot.tree.nodes.iter().enumerate() {
            if n.kind == solver::multiway::tree::KIND_ACTION {
                assert_eq!(a.average_strategy(i as u32), b.average_strategy(i as u32));
            }
        }
        // a save of either comes back as the shared menu
        let back = spot_request_from_config(&b.spot.config);
        assert!(back.seat_sizes.is_none());
        assert_eq!(json!(back.sizes), menu);
    }

    #[test]
    fn each_seat_keeps_its_own_menu() {
        let menus = json!([
            rows(["", "33", "50"], ["", "", ""]),
            rows(["", "50 100", "75"], ["", "2.5x", "a"]),
            rows(["", "", "150"], ["", "60", "60"]),
        ]);
        let req = request(json!({"seat_sizes": menus})).unwrap();
        // the echo is word for word, without the form that was not sent
        let echo = json!(req);
        assert_eq!(echo["seat_sizes"], menus);
        assert!(echo.get("sizes").is_none());
        let cfg = spot_config(&req).unwrap();
        assert_eq!(cfg.tree.sizing[1][1].raise, [BetSize::PrevMult(2.5)]);
        assert_eq!(cfg.tree.sizing[2][2].bet, [BetSize::PotPct(150.0)]);
        let back = spot_request_from_config(&cfg);
        assert!(back.sizes.is_none());
        assert_eq!(json!(back.seat_sizes), menus);
    }

    /// As with two players: the page reads a board two letters at a time.
    #[test]
    fn a_board_comes_back_the_way_the_page_writes_it() {
        let menu = rows(["", "50", "75"], ["", "", ""]);
        let req = request(json!({"sizes": menu, "board": "ks 9D,4c 7h"})).unwrap();
        assert_eq!(req.board, "Ks9d4c7h");
        let mut saved = spot_config(&req).unwrap();
        saved.board = "ks 9d 4c 7h".into();
        assert_eq!(spot_request_from_config(&saved).board, "Ks9d4c7h");
    }

    #[test]
    fn wrong_sizes_say_where() {
        let menu = rows(["33", "50", "75"], ["", "60", "a"]);
        let why = |sizes: Value| spot_config(&request(sizes).unwrap()).unwrap_err();
        assert!(why(json!({})).contains("missing"));
        assert!(why(json!({"sizes": menu, "seat_sizes": [menu, menu, menu]})).contains("not both"));
        let bad = rows(["33", "50", "75"], ["", "sixty", "a"]);
        let e = why(json!({"seat_sizes": [menu, menu, bad]}));
        assert!(e.starts_with("BTN turn raise: invalid size"), "{e}");
        let bad = rows(["2x", "50", "75"], ["", "", ""]);
        let e = why(json!({"seat_sizes": [menu, bad, menu]}));
        assert!(e.starts_with("player 2 flop bet: 'x' sizes"), "{e}");
        let e = why(json!({"sizes": bad}));
        assert!(e.starts_with("flop bet: 'x' sizes"), "{e}");
        assert!(request(json!({"seat_sizes": [menu, menu]})).is_err());
    }
}

#[cfg(all(test, feature = "card"))]
mod first_pass_tests {
    use super::*;
    use solver::{first_pass::Plan, multiway::MwTreeConfig, tree::parse_sizes, warm::WARM_CLOCK};

    /// While it lives, small flops get a first pass too.
    struct EveryFlop(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl EveryFlop {
        fn new() -> Self {
            static ONE_TEST: Mutex<()> = Mutex::new(());
            let turn = lock_unpoisoned(&ONE_TEST);
            // SAFETY: only Rust code reads the environment in these tests, and
            // the standard library puts reads and writes behind one lock.
            unsafe { std::env::set_var("SOLVER_FIRST_PASS", "1") };
            EveryFlop(turn)
        }
    }
    impl Drop for EveryFlop {
        fn drop(&mut self) {
            // SAFETY: as in `new`.
            unsafe { std::env::remove_var("SOLVER_FIRST_PASS") };
        }
    }

    fn small_flop() -> MwSolver {
        let bets = parse_sizes("66").unwrap();
        let spot = MwSpot::new(MwSpotConfig {
            board: "Ks9d4c".into(),
            ranges: ["AA,KQs,QJs,99,44", "KK-JJ,AKs,JTs,77", "QQ-88,AQs,T9s,KQo"].map(String::from),
            tree: MwTreeConfig::uniform(30.0, 45.0, &bets, &[]),
            seats: None,
        })
        .unwrap();
        MwSolver::new(Arc::new(spot), Storage::Compressed)
    }

    fn rounds(max_iterations: u32) -> SolveRequest {
        SolveRequest {
            max_iterations,
            target_exploit_pct: 0.1,
            check_every: None,
            engine: None,
            algorithm: None,
        }
    }

    /// A small flop, solved until the first pass has gone a few rounds and is
    /// then stopped (`discard`: because another spot takes its place; `late`:
    /// so long ago that nothing more is waited for).
    fn stopped_early(discard: bool, late: bool) -> (MwSolver, MwStatus) {
        let _every = EveryFlop::new();
        let solver = small_flop();
        assert!(Plan::of_three(&solver, 0.1).is_some());
        let solver = Arc::new(Mutex::new(solver));
        let status = Arc::new(Mutex::new(MwStatus::default()));
        let [stop, thrown_away] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
        let req = rounds(1000);
        let solve = {
            let (solver, status) = (solver.clone(), status.clone());
            let mut ending = Ending::new(stop.clone(), thrown_away.clone());
            if late {
                let _ = ending.since.set(Instant::now() - LAST_WORDS);
            } else {
                ending.patience = Duration::from_secs(3600);
            }
            std::thread::spawn(move || run(solver, ending, status, req, "gpu".into()))
        };
        while lock_unpoisoned(&status).iteration == 0 && !solve.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        thrown_away.store(discard, Ordering::Relaxed);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(solve.join().unwrap(), Ok("stopped"));
        let status = lock_unpoisoned(&status).clone();
        let solver = Arc::into_inner(solver).unwrap().into_inner().unwrap();
        (solver, status)
    }

    #[test]
    fn stop_in_the_first_pass_shows_the_real_accuracy() {
        let (solver, st) = stopped_early(false, false);
        assert!(st.gpu);
        assert_eq!(
            (st.iteration, solver.iteration),
            (WARM_CLOCK + 1, WARM_CLOCK + 1)
        );
        let real = solver.progress(0.0).exploit_pct_pot;
        let shown = st.exploit_pct;
        assert!((shown - real).abs() < 0.05, "{shown} shown, really {real}");
    }

    /// The card has room for the first pass and not for the real game: the
    /// processor goes on from what was learned, not from nothing.
    #[test]
    fn the_processor_goes_on_from_the_first_pass() {
        let _every = EveryFlop::new();
        let mut room_gb = 1.0;
        let (round, st) = loop {
            // SAFETY: as in `EveryFlop::new`.
            unsafe { std::env::set_var("SOLVER_GPU_MEM_GB", format!("{room_gb}")) };
            let solver = Arc::new(Mutex::new(small_flop()));
            let status = Arc::new(Mutex::new(MwStatus::default()));
            let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
            let ending = Ending::new(stop, discard);
            let end = run(
                solver.clone(),
                ending,
                status.clone(),
                rounds(1),
                "auto".into(),
            );
            assert_eq!(end, Ok("done"));
            let st = lock_unpoisoned(&status).clone();
            if !st.gpu {
                break (lock_unpoisoned(&solver).iteration, st);
            }
            room_gb *= 0.93;
        };
        // SAFETY: as in `EveryFlop::new`.
        unsafe { std::env::remove_var("SOLVER_GPU_MEM_GB") };
        let after_it = WARM_CLOCK + 1;
        assert!(st.gpu_note.contains("could not take it"), "{}", st.gpu_note);
        assert_eq!((round, st.iteration), (after_it, after_it));
    }

    #[test]
    fn a_new_spot_ends_the_first_pass_at_once() {
        let (solver, st) = stopped_early(true, false);
        assert!(st.history.is_empty() && solver.iteration <= WARM_CLOCK);
    }

    /// A first round takes too long to wait for: there is no strategy to show
    /// then, and the spot is as unsolved as it was.
    #[test]
    fn stop_before_the_first_round_leaves_the_spot_unsolved() {
        let (solver, st) = stopped_early(false, true);
        assert!(st.history.is_empty());
        assert_eq!((st.iteration, solver.iteration), (0, 0));
        assert!(solver
            .regrets
            .iter()
            .chain(&solver.strat)
            .all(|s| s.is_blank()));
    }
}

#[cfg(test)]
mod ending_tests {
    use super::*;

    fn ending() -> Ending {
        let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
        Ending::new(stop, discard)
    }

    #[test]
    fn a_stopped_solve_waits_for_what_is_short() {
        let e = ending();
        assert!(!e.asked() && !e.overdue());
        assert!(
            e.has_time_for(Duration::from_secs(3600)),
            "nobody pressed STOP"
        );
        e.stop.store(true, Ordering::Relaxed);
        assert!(e.asked() && !e.overdue());
        assert!(e.has_time_for(LAST_WORDS / 2));
        assert!(!e.has_time_for(LAST_WORDS * 2));
        // most of it was done when STOP came
        let before = Instant::now()
            .checked_sub(LAST_WORDS * 3 / 2)
            .expect("the computer runs for longer");
        assert!(!e.too_late(before, LAST_WORDS * 2));
        // a check that cannot be done in time ends at once, not after the ten seconds
        assert!(e.too_late(before, LAST_WORDS * 3));
        // the clock starts when the solve sees STOP
        let e = ending();
        e.since.set(Instant::now() - LAST_WORDS).unwrap();
        assert!(!e.overdue());
        e.stop.store(true, Ordering::Relaxed);
        assert!(e.overdue());
    }

    /// STOP comes in a round after a check, with no time for another. The
    /// accuracy on show is from before that round, and a save has none.
    #[test]
    fn a_part_of_a_round_nobody_measured_has_no_accuracy() {
        let bets = solver::tree::parse_sizes("66").unwrap();
        let ranges = [
            "22+,A2s+,KTs+,QJo",
            "77+,A8s+,KQo,J9s+",
            "TT+,ATo+,T8s+,65s",
        ];
        let spot = MwSpot::new(MwSpotConfig {
            board: "Ks9d4c7h".into(),
            ranges: ranges.map(String::from),
            tree: MwTreeConfig::uniform(30.0, 90.0, &bets, &bets),
            seats: None,
        });
        let solver = MwSolver::new(Arc::new(spot.unwrap()), Storage::Compressed);
        let solver = Mutex::new(solver);
        let req = SolveRequest {
            max_iterations: 100_000_000,
            target_exploit_pct: 0.0,
            check_every: Some(1),
            engine: None,
            algorithm: None,
        };
        let mut parts = 0;
        for later in 0..60 {
            let (status, e) = (Mutex::default(), ending());
            e.since.set(Instant::now() - LAST_WORDS).unwrap();
            let begun = Begun {
                base: lock_unpoisoned(&solver).iteration,
                moved: false,
                start: Instant::now(),
                warm: false,
            };
            std::thread::scope(|scope| {
                let solve = scope.spawn(|| on_cpu(&solver, &e, &status, &req, &begun));
                while lock_unpoisoned(&status).history.is_empty() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                std::thread::sleep(Duration::from_millis(7 * later));
                e.stop.store(true, Ordering::Relaxed);
                assert_eq!(solve.join().unwrap(), "stopped");
            });
            let solver = lock_unpoisoned(&solver);
            let real = solver.progress(0.0);
            let of_it = |st: &MwStatus| {
                let last = st.measured().filter(|m| m.0 == solver.iteration);
                last.map(|m| m.1)
            };
            let st: MwStatus = lock_unpoisoned(&status).clone();
            let last = st.history.last().unwrap();
            if let Some(pct) = of_it(&st) {
                assert!((pct - real.exploit_pct_pot).abs() < 1e-6, "{pct}");
            } else if last.iteration == solver.iteration {
                // (on one thread the first decisions of a round learn without
                // a change of the accuracy, to its last digit)
                parts += u32::from(last.exploit_pct != real.exploit_pct_pot);
            }
            // measured after all
            record(&status, &real, 0, false);
            let now = of_it(&lock_unpoisoned(&status));
            assert_eq!(now, Some(real.exploit_pct_pot));
            if parts == 3 {
                return;
            }
        }
        panic!("STOP came in the middle of a round {parts} times");
    }

    #[test]
    fn nothing_is_waited_for_when_another_spot_comes() {
        let e = ending();
        e.discard.store(true, Ordering::Relaxed);
        assert!(e.asked() && e.overdue() && !e.has_time_for(Duration::ZERO));
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use solver::tree::parse_sizes;

    /// STOP on a slow spot skips the last check. The solve that goes on from
    /// there still says how accurate the answer was, and after which round.
    #[test]
    fn a_solve_that_goes_on_keeps_the_last_accuracy_and_its_round() {
        let at = |iteration, exploit_pct| MwHistoryPoint {
            iteration,
            exploit_pct,
            elapsed_secs: 0.0,
        };
        let stopped = MwStatus {
            state: "stopped".into(),
            iteration: 47,
            exploit_pct: 1.32,
            history: vec![at(30, 2.5), at(40, 1.32)],
            ..Default::default()
        };
        for moved in [false, true] {
            let mut st = stopped.clone();
            starts(&mut st, moved);
            let kept: Vec<_> = st.history.iter().map(|h| h.iteration).collect();
            assert_eq!((kept, st.exploit_pct), (vec![40], 1.32));
            // with other locks it is not the accuracy of what Browse reads
            assert_eq!(st.shown_pct, (!moved).then_some(1.32));
        }
        let mut st = MwStatus::default();
        starts(&mut st, false);
        assert!(st.history.is_empty() && st.shown_pct.is_none());
    }

    /// STOP waits for the solve to end. Every request takes the session for a
    /// moment on one of the few threads that answer the page, so it has to be
    /// free all that time.
    #[test]
    fn stop_leaves_the_session_to_others_while_it_waits() {
        let bets = parse_sizes("66").unwrap();
        let spot = MwSpot::new(MwSpotConfig {
            board: "Ks9s4s2cQd".into(),
            ranges: ["AA", "JJ", "88"].map(String::from),
            tree: MwTreeConfig::uniform(30.0, 45.0, &bets, &[]),
            seats: None,
        })
        .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        // a solve at its last accuracy check, until this test lets it end
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let mw = MwState::default();
        *lock_unpoisoned(&mw.session) = Some(MwSession {
            solver: Arc::new(Mutex::new(MwSolver::new(Arc::new(spot), Storage::F32))),
            stop: stop.clone(),
            discard: Arc::new(AtomicBool::new(false)),
            worker: Some(std::thread::spawn(move || ended.recv().unwrap())),
            lock_gen: Arc::new(AtomicU64::new(0)),
        });
        std::thread::scope(|s| {
            let stopping = s.spawn(|| stop_worker(&mw));
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let free = (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(2));
                mw.session.try_lock().is_ok()
            });
            let waits = !stopping.is_finished();
            end.send(()).unwrap();
            assert!(free, "the session is held until the solve has ended");
            assert!(waits, "STOP did not wait for the end of the solve");
        });
    }

    /// What was asked of a spot that is gone is not done to the next one
    /// (`what_was_asked_of_a_spot_is_not_done_to_the_next_one` has the same
    /// through the calls of two players).
    #[test]
    fn a_spot_is_told_from_the_one_before_it() {
        let [before, now] = [(); 2].map(|_| Arc::new(Mutex::new(river())));
        let mut open = Some(MwSession {
            solver: now.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            discard: Arc::new(AtomicBool::new(false)),
            worker: None,
            lock_gen: Arc::new(AtomicU64::new(0)),
        });
        assert!(still_open(&mut open, &now).is_ok());
        let why = still_open(&mut open, &before).err();
        assert_eq!(why, Some((StatusCode::CONFLICT, crate::OTHER_SPOT.into())));
        assert!(still_open(&mut None, &now).is_err());
    }

    const RANGES: [&str; 3] = ["AA,KQs,QJs,99,44", "KK-JJ,AKs,JTs,77", "QQ-88,AQs,T9s,KQo"];

    fn river() -> MwSolver {
        solver_on("Ks9s4s2cQd", RANGES)
    }

    fn solver_on(board: &str, ranges: [&str; 3]) -> MwSolver {
        let bets = parse_sizes("66").unwrap();
        let spot = MwSpot::new(MwSpotConfig {
            board: board.into(),
            ranges: ranges.map(String::from),
            tree: MwTreeConfig::uniform(30.0, 45.0, &bets, &bets),
            seats: None,
        });
        MwSolver::new(Arc::new(spot.unwrap()), Storage::Compressed)
    }

    fn rounds(max_iterations: u32) -> SolveRequest {
        SolveRequest {
            max_iterations,
            target_exploit_pct: 0.0,
            check_every: None,
            engine: None,
            algorithm: None,
        }
    }

    /// A GPU gave up on the way: the CPU goes on from the last copy and ends
    /// where the solve was to end.
    #[test]
    fn the_cpu_ends_what_a_gpu_gave_up() {
        let mut copy = river();
        (0..17).for_each(|_| copy.iterate());
        let solver = Mutex::new(copy);
        let status = Mutex::new(MwStatus::default());
        let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
        let mut ending = Ending::new(stop.clone(), discard);
        ending.patience = Duration::from_secs(3600);
        let begun = Begun {
            base: 0,
            moved: false,
            start: Instant::now(),
            warm: false,
        };
        let real = || lock_unpoisoned(&solver).progress(0.0).exploit_pct_pot;
        // STOP before it has done a round of its own
        stop.store(true, Ordering::Relaxed);
        let end = on_cpu(&solver, &ending, &status, &rounds(40), &begun);
        let st = lock_unpoisoned(&status).clone();
        assert_eq!((end, st.iteration, st.exploit_pct), ("stopped", 17, real()));
        stop.store(false, Ordering::Relaxed);
        let end = on_cpu(&solver, &ending, &status, &rounds(40), &begun);
        let st = lock_unpoisoned(&status).clone();
        assert_eq!((end, st.iteration, st.exploit_pct), ("done", 40, real()));
        assert_eq!(lock_unpoisoned(&solver).iteration, 40);
        assert_eq!(lock_unpoisoned(&solver).storage, Storage::F32);
    }

    /// STOP in the round after a check: that round does not count, but what it
    /// had changed by then is in the strategies, and so in their accuracy.
    #[test]
    fn stop_in_the_round_after_a_check_counts_what_it_changed() {
        let solver = Mutex::new(solver_on("Ks9d4c7h", ["22+,ATs+,KTs+,AJo+"; 3]));
        let status = Mutex::new(MwStatus::default());
        let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
        let mut ending = Ending::new(stop.clone(), discard);
        ending.patience = Duration::from_secs(3600);
        let begun = Begun {
            base: 0,
            moved: false,
            start: Instant::now(),
            warm: false,
        };
        let every_round = SolveRequest {
            check_every: Some(1),
            ..rounds(1000)
        };
        let end = std::thread::scope(|s| {
            let solve = s.spawn(|| on_cpu(&solver, &ending, &status, &every_round, &begun));
            // the next round has the solver, and is not counted yet
            let under_way = || {
                let st = lock_unpoisoned(&status);
                let checked = st.history.last().map(|h| h.iteration);
                checked == Some(st.iteration) && solver.try_lock().is_err()
            };
            while !under_way() {
                std::thread::sleep(Duration::from_micros(200));
            }
            // half of it (a check takes as long as two rounds)
            let checked = lock_unpoisoned(&status).history[0].elapsed_secs;
            std::thread::sleep(Duration::from_secs_f64(checked / 6.0));
            stop.store(true, Ordering::Relaxed);
            solve.join().unwrap()
        });
        let (s, st) = (lock_unpoisoned(&solver), lock_unpoisoned(&status));
        assert_eq!((end, st.iteration), ("stopped", s.iteration));
        let (shown, real) = (st.exploit_pct, s.progress(0.0).exploit_pct_pot);
        assert!((shown - real).abs() < 1e-6, "{shown} shown, really {real}");
    }

    /// ... and right after its quick first pass, when there is no strategy to
    /// show yet: STOP waits for one round, and if that takes too long the spot
    /// is as unsolved as before.
    #[test]
    fn a_warm_start_a_gpu_left_is_no_answer() {
        use solver::warm::WARM_CLOCK;
        for overdue in [false, true] {
            let mut learned = river();
            (0..5).for_each(|_| learned.iterate());
            learned.iteration = WARM_CLOCK;
            let solver = Mutex::new(learned);
            let status = Mutex::new(MwStatus::default());
            let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
            stop.store(true, Ordering::Relaxed);
            let mut ending = Ending::new(stop, discard);
            match overdue {
                true => ending.since.set(Instant::now() - LAST_WORDS).unwrap(),
                false => ending.patience = Duration::from_secs(3600),
            }
            let begun = Begun {
                base: WARM_CLOCK,
                moved: false,
                start: Instant::now(),
                warm: true,
            };
            let end = on_cpu(&solver, &ending, &status, &rounds(40), &begun);
            assert_eq!(end, "stopped");
            let (s, st) = (lock_unpoisoned(&solver), lock_unpoisoned(&status));
            let round = if overdue { 0 } else { WARM_CLOCK + 1 };
            assert_eq!((s.iteration, st.iteration), (round, round));
            assert_eq!(st.history.is_empty(), overdue);
            assert_eq!(s.regrets.iter().all(|r| r.is_blank()), overdue);
        }
    }

    /// The first player bets every hand.
    fn always_bets(s: &mut MwSolver) {
        let freqs = vec![0.0, 1.0];
        s.lock_node(&[], solver::LockMode::Range { freqs }, "bets".into())
            .unwrap();
    }

    /// STOP before the first round with new locks, and SOLVE for no round at
    /// all: the accuracy on show is that with them, but nobody has adapted to
    /// them yet, so the next SOLVE still starts over for them.
    #[test]
    fn locks_no_round_has_played_are_left_to_the_next_solve() {
        use solver::warm::WARM_CLOCK;
        let solver = Arc::new(Mutex::new(river()));
        let status = Arc::new(Mutex::new(MwStatus::default()));
        let solve = |max_iterations, stopped| {
            let [stop, discard] = [stopped, false].map(|on| Arc::new(AtomicBool::new(on)));
            let mut ending = Ending::new(stop, discard);
            ending.patience = Duration::from_secs(3600);
            let req = rounds(max_iterations);
            let end = run(solver.clone(), ending, status.clone(), req, "cpu".into());
            let (s, st) = (lock_unpoisoned(&solver), lock_unpoisoned(&status));
            assert_eq!(st.iteration, s.iteration);
            assert_eq!(st.exploit_pct, s.progress(0.0).exploit_pct_pot);
            (
                (end.unwrap(), st.iteration, s.locks_moved()),
                st.exploit_pct,
            )
        };
        let (_, free) = solve(60, false);
        always_bets(&mut lock_unpoisoned(&solver));
        let (end, with) = solve(40, true);
        assert_eq!(end, ("stopped", 60, true));
        assert!(with > 2.0 * free, "{with} with the lock, {free} without");
        assert_eq!(solve(0, false).0, ("done", WARM_CLOCK, true));
        assert_eq!(solve(40, false).0, ("done", WARM_CLOCK + 40, false));
    }

    /// STOP while the old answer is measured with the new locks: neither what
    /// that says nor a restart counts, whether it still meets the target or not.
    #[test]
    fn stop_while_the_locks_are_settled_leaves_the_solve_as_it_was() {
        for target_exploit_pct in [0.0, 1000.0] {
            let mut s = river();
            (0..60).for_each(|_| s.iterate());
            always_bets(&mut s);
            let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
            let ending = Ending::new(stop.clone(), discard);
            let status = Mutex::new(MwStatus::default());
            let req = SolveRequest {
                target_exploit_pct,
                ..rounds(40)
            };
            let measure = |s: &MwSolver| {
                stop.store(true, Ordering::Relaxed);
                Some(s.progress(0.0))
            };
            assert!(settle_locks(&mut s, &ending, &status, &req, measure));
            assert!(s.locks_moved() && s.iteration == 60);
        }
    }

    /// A river solved on the CPU, with somebody looking at it or not.
    fn solved(look: bool) -> (MwStatus, String, usize) {
        let solver = Arc::new(Mutex::new(river()));
        let status = Arc::new(Mutex::new(MwStatus::default()));
        let [stop, discard] = [(); 2].map(|_| Arc::new(AtomicBool::new(false)));
        let req = rounds(400);
        let view = || {
            let mut s = handler_lock(&solver);
            s.ensure_symmetric();
            serde_json::to_string(&node_view(&s, &[]).unwrap()).unwrap()
        };
        let solve = {
            let (solver, status) = (solver.clone(), status.clone());
            let ending = Ending::new(stop, discard);
            std::thread::spawn(move || run(solver, ending, status, req, "cpu".into()))
        };
        let mut looks = 0;
        while !solve.is_finished() {
            if look {
                view();
                looks += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(solve.join().unwrap(), Ok("done"));
        let st = lock_unpoisoned(&status).clone();
        // (the user's own choice of the CPU has no reason to give)
        assert!(st.cpu && !st.gpu && st.gpu_note.is_empty());
        (st, view(), looks)
    }

    #[test]
    fn looking_at_a_running_solve_changes_nothing_in_it() {
        let (alone, untouched, _) = solved(false);
        let (watched, node, looks) = solved(true);
        assert!(looks > 1);
        assert_eq!(watched.iteration, alone.iteration);
        assert_eq!(watched.exploit_pct, alone.exploit_pct);
        assert!(node == untouched, "the same solve to the last digit");
        assert_eq!(watched.shown_pct, Some(watched.exploit_pct));
    }
}
