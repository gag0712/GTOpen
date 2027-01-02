//! KEEP TO COMPARE: what changed between two solves of one board.
//!
//! It puts the open solve aside, or a save from the disk, as the bytes of a
//! small save: in memory only, about a fifteenth of what the solve takes there.
//! It stays whatever is built, loaded or solved next, until the user drops it
//! or keeps another. For the decision on screen Browse then asks for the same
//! one of the kept solve (`solver::alike` finds it by what the actions are),
//! in the shape of `/api/node`, and shows the two beside each other.
//!
//! To be read, the bytes become a solver again, which needs the memory of a
//! second solve. It is held while it is used and let go when the user starts
//! work that wants the machine, builds or loads a spot, or has not looked for a
//! while.
//!
//! The open solver is locked only to ask what it solves and where the line
//! leads, never while the kept one is unpacked or read. While a solve runs
//! nothing is compared: reading would slow it down, and what it has so far is
//! not its answer.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Write},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use solver::{
    alike::{self, Lines, Missing},
    icm::postflop::PostflopIcm,
    multiway::{self, query::MwNodeView, MwSolver},
    query::{HistoryStep, PathStep, PROFILE_LABEL},
    seven_deuce::SevenDeucePrize,
    side_game::Gains,
    without_locks::KeepsPlay,
    NodeView, Range, Solver, Storage, StreetSizing,
};

use crate::{
    bad_request, lock_unpoisoned, multiway4_api, multiway_api, resize, saves, sizes_to_string,
    why::conflict, ApiError, AppState,
};

/// How long the kept solve stays unpacked with nobody looking at it.
const IDLE: Duration = Duration::from_secs(600);
/// What is only looked at needs no more.
const UNPACKED: Storage = Storage::Compressed;
const STREETS: [&str; 3] = ["flop", "turn", "river"];

const KEEP_WHILE_SOLVING: &str =
    "A solve is running. Stop it or let it finish, then keep it: until then it has no answer to keep.";
const UNSOLVED: &str = "Solve this spot first.";
const LOCKS_MOVED: &str = "The locks changed after this was solved. Solve it again, then keep it.";
const SAVE_LOCKS_MOVED: &str =
    "The locks of this save changed after it was solved. Open it, solve it again and keep that.";
const LATER: &str = "The kept solve is compared again when this solve is done.";
const REPLACED: &str = "a newer request replaced this one";
const NOT_FOUR: &str = "Solves with four players cannot be compared yet.";

pub(crate) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/kept", get(status).post(keep))
        .route("/api/kept/drop", post(discard))
        .route("/api/kept/node", post(node))
}

/// A thing of a spot with two players, or the same thing of one with three.
#[derive(Serialize)]
#[serde(untagged)]
enum Of<A, B> {
    Two(A),
    Three(B),
}

// ----- the open solve -----

/// The solve that is open, and how it stands: a name that changes with the
/// spot, with every solve of it and with the locks.
struct Open {
    solver: Of<Arc<Mutex<Solver>>, Arc<Mutex<MwSolver>>>,
    stands: String,
}

impl Open {
    fn of(app: &AppState) -> Result<Open, ApiError> {
        // One spot is open at a time. The app's own comes first: tests run
        // beside others, and all of those share the ones of three and four.
        let none = match (crate::session_solver(app), resize::standing(app)) {
            (Ok((solver, _)), Some(stands)) => {
                let solver = Of::Two(solver);
                return Ok(Open { solver, stands });
            }
            (Ok(_), None) => return Err(conflict(REPLACED)),
            (Err(none), _) => none,
        };
        if multiway4_api::is_open() {
            return Err(bad_request(NOT_FOUR));
        }
        let (solver, stands) = multiway_api::open_solve().map_err(|_| none)?;
        let solver = Of::Three(solver);
        Ok(Open { solver, stands })
    }
}

/// True while the open spot is being solved.
fn solving(app: &AppState) -> bool {
    // (the same order as in `Open::of`)
    lock_unpoisoned(&app.status).busy()
        || (lock_unpoisoned(&app.session).is_none()
            && (multiway_api::running() || multiway4_api::running()))
}

/// MB the open spot takes up (0 when none is open).
fn open_mb(app: &AppState) -> f64 {
    let two = lock_unpoisoned(&app.status)
        .tree
        .as_ref()
        .map(|t| t.arena_mb);
    two.unwrap_or(0.0) + multiway_api::open_mb() + multiway4_api::open_mb()
}

/// What keeping asks of either engine.
trait Engine: KeepsPlay {
    fn solved(&mut self, look: impl FnOnce(&Self)) -> Option<()>;
    fn write(&self, pct: Option<f64>, to: &mut Bytes) -> Result<(), String>;
    fn game(&self) -> Game;
    fn rounds(&self) -> u32;
    /// Bytes it takes once it is unpacked.
    fn unpacked(&self) -> u64;
}

impl Engine for Solver {
    fn solved(&mut self, look: impl FnOnce(&Self)) -> Option<()> {
        self.as_solved(look)
    }

    fn write(&self, pct: Option<f64>, to: &mut Bytes) -> Result<(), String> {
        self.write_small(to, pct)
    }

    fn game(&self) -> Game {
        Game::two(self)
    }

    fn rounds(&self) -> u32 {
        self.iteration
    }

    fn unpacked(&self) -> u64 {
        let (arenas, [a, b]) = (
            self.spot.arena_bytes_for(UNPACKED),
            self.spot.tree.data_size,
        );
        // the free villain of "trust the read" has as much again as his own
        let free = (self.rnr_active()).map_or(0, |r| arenas * [a, b][r.villain] / (a + b).max(1));
        arenas + free + self.spot.tree_bytes()
    }
}

impl Engine for MwSolver {
    fn solved(&mut self, look: impl FnOnce(&Self)) -> Option<()> {
        self.as_solved(look)
    }

    fn write(&self, pct: Option<f64>, to: &mut Bytes) -> Result<(), String> {
        multiway::save::save_small(self, pct, to)
    }

    fn game(&self) -> Game {
        Game::three(self)
    }

    fn rounds(&self) -> u32 {
        self.iteration
    }

    fn unpacked(&self) -> u64 {
        self.spot.arena_bytes(UNPACKED) + self.spot.tree.bytes()
    }
}

// ----- the kept one -----

/// The kept solve as a solver.
type Unpacked = Arc<Of<Solver, MwSolver>>;

#[derive(Default)]
pub(crate) struct KeptState {
    ids: AtomicU64,
    kept: Mutex<Option<Arc<Kept>>>,
    /// It is unpacked while it is used; with its id.
    unpacked: Mutex<Option<(u64, Unpacked)>>,
    /// Held while the kept solve is unpacked or read: by one request at a time.
    reading: Mutex<()>,
    /// Counts the decisions asked for: of those that wait, only the newest is
    /// worked on.
    asked: AtomicU64,
    /// Spots being built or loaded and solves being started, whose memory is
    /// counted without it.
    closed: AtomicUsize,
}

impl KeptState {
    /// Give back the memory of the unpacked solve; the bytes bring it back.
    /// (Whoever reads it right now has it a moment longer.)
    pub(crate) fn let_go(&self) {
        let solve = lock_unpoisoned(&self.unpacked).take();
        drop(solve);
    }

    /// Keep this one, in the place of any other.
    fn put(&self, mut kept: Kept) -> About {
        kept.about.id = self.ids.fetch_add(1, Ordering::SeqCst) + 1;
        let about = kept.about.clone();
        *lock_unpoisoned(&self.kept) = Some(Arc::new(kept));
        self.let_go();
        about
    }

    fn holds(&self, id: u64) -> bool {
        let kept = lock_unpoisoned(&self.kept);
        kept.as_ref().is_some_and(|k| k.about.id == id)
    }

    /// The kept solve as a solver. `Err` says in words why it cannot be had.
    fn unpack(&self, app: &AppState, kept: &Kept) -> Result<Unpacked, String> {
        let id = kept.about.id;
        match &*lock_unpoisoned(&self.unpacked) {
            Some((open, solve)) if *open == id => return Ok(solve.clone()),
            _ => {}
        }
        let room = resize::room_mb(open_mb(app));
        if kept.need_mb > room {
            return Err(no_room("To compare, the kept solve", kept.need_mb, room));
        }
        let solve = Arc::new(kept.unpack()?);
        let mut unpacked = lock_unpoisoned(&self.unpacked);
        if self.holds(id) && !later(app) {
            *unpacked = Some((id, solve.clone()));
        }
        Ok(solve)
    }
}

/// While a solve runs, or a spot is built or loaded, nothing is compared.
fn later(app: &AppState) -> bool {
    app.kept.closed.load(Ordering::SeqCst) > 0 || solving(app)
}

/// Held by whoever builds or loads a spot or starts a solve (`make_room`).
pub(crate) struct Room(Arc<AppState>);

impl Drop for Room {
    fn drop(&mut self) {
        self.0.kept.closed.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Before memory is counted for a spot or a solve: the kept one is let go, and
/// not unpacked again while the answer is held.
pub(crate) async fn make_room(app: &Arc<AppState>) -> Room {
    app.kept.closed.fetch_add(1, Ordering::SeqCst);
    let room = Room(app.clone());
    let app = app.clone();
    let wait = move || {
        let _done = lock_unpoisoned(&app.kept.reading);
        app.kept.let_go();
    };
    tokio::task::spawn_blocking(wait).await.ok();
    room
}

fn no_room(what: &str, need_mb: f64, room_mb: f64) -> String {
    format!(
        "{what} needs {need_mb:.0} MB of memory and {room_mb:.0} MB are free now. Close other programs, or compare on a later street."
    )
}

struct Kept {
    about: About,
    game: Game,
    /// A small save.
    bytes: Vec<u8>,
    /// Memory it takes as a solver, in MB.
    need_mb: f64,
    /// How the open solve stood when it was kept. None for one from the disk,
    /// and where the open one has other locks by now.
    stood: Option<String>,
}

impl Kept {
    /// Put a solve aside as it was solved: SAVE writes it with the locks it has
    /// now, here those that were set or taken off since are left out. So
    /// somebody who locks first and thinks of keeping then still gets the solve
    /// from before. `pct` is its accuracy, if that was measured.
    fn of(s: &mut impl Engine, pct: Option<f64>, save: &str) -> Result<Kept, ApiError> {
        if s.rounds() == 0 {
            return Err(bad_request(UNSOLVED));
        }
        // (the play from before its locks is not part of it)
        let aside = s.kept_slot().take();
        let mut kept = None;
        let known = s.solved(|s| {
            let mut bytes = Bytes::default();
            let wrote = s.write(pct, &mut bytes);
            kept = Some(wrote.map(|()| (s.game(), s.rounds(), s.unpacked(), bytes.0)));
        });
        *s.kept_slot() = aside;
        let kept = known.and(kept).ok_or_else(|| conflict(LOCKS_MOVED))?;
        let (game, rounds, need, mut bytes) = kept.map_err(bad_request)?;
        bytes.shrink_to_fit();
        let about = About {
            id: 0,
            save: save.to_string(),
            players: game.players(),
            board: solver::cards_to_string(&game.board),
            pot: game.pot,
            stacks: game.stacks.clone(),
            seats: game.names.clone(),
            sizes: game.sizes(),
            locks: game.locks.own,
            rounds,
            exploit_pct: pct,
            mb: bytes.len() as f64 / 1e6,
        };
        Ok(Kept {
            about,
            game,
            bytes,
            need_mb: need as f64 / 1e6,
            stood: None,
        })
    }

    fn unpack(&self) -> Result<Of<Solver, MwSolver>, String> {
        Ok(match self.about.players {
            2 => {
                let mut s = Solver::read_from(&self.bytes[..], UNPACKED, |_| false)?;
                s.ensure_symmetric();
                Of::Two(s)
            }
            _ => {
                let (mut s, _) = multiway::save::load(&self.bytes[..], UNPACKED)?;
                s.ensure_symmetric();
                Of::Three(s)
            }
        })
    }
}

/// What the page says about the kept solve.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct About {
    /// Names this one: another number once another solve is kept.
    id: u64,
    /// The save it was read from, empty for one kept from the page.
    save: String,
    players: usize,
    board: String,
    pot: f64,
    /// Chips behind: one number for two players, one each for three.
    stacks: Vec<f64>,
    /// The players' seats, first to act first; empty where they have no name.
    seats: Vec<String>,
    /// Their bet sizes in words, one line when all have the same.
    sizes: Vec<String>,
    locks: usize,
    rounds: u32,
    /// As it was measured, percent of the pot.
    exploit_pct: Option<f64>,
    /// Memory it takes while it is kept, in MB.
    mb: f64,
}

// ----- what a solve is of -----

/// What a solve is of, for telling two of them apart.
struct Game {
    names: Vec<String>,
    board: Vec<u8>,
    pot: f64,
    stacks: Vec<f64>,
    ranges: Vec<String>,
    menus: Vec<[StreetSizing; 3]>,
    /// The share of the stack from which a bet is all-in, and whether all-in
    /// is offered everywhere.
    allin: (f64, bool),
    /// The tree of a save from before unequal stacks were played by today's
    /// rules (`MwTreeConfig::old_unequal_stacks`).
    old_rules: bool,
    max_raises: u8,
    /// Share of the pot and the most it takes.
    rake: (f64, f64),
    icm: Option<PostflopIcm>,
    side_gains: Option<Gains>,
    seven_deuce: Option<SevenDeucePrize>,
    locks: Locks,
    /// "Trust the read", where a player model is on.
    trust: Option<f32>,
}

struct Locks {
    /// Those the user set, without the ones of a player model.
    own: usize,
    model: bool,
    /// Another number for other locks (or for the same in another tree).
    print: u64,
}

impl Locks {
    fn of(locks: &HashMap<u32, Vec<f32>>, labels: &HashMap<u32, String>) -> Locks {
        let model = labels.values().filter(|l| l.starts_with(PROFILE_LABEL));
        let model = model.count().min(locks.len());
        let one = |(node, play): (&u32, &Vec<f32>)| {
            let start = 0xcbf2_9ce4_8422_2325 ^ *node as u64;
            play.iter().fold(start, |h, x| {
                (h ^ x.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01b3)
            })
        };
        Locks {
            own: locks.len() - model,
            model: model > 0,
            print: locks.par_iter().map(one).reduce(|| 0, u64::wrapping_add),
        }
    }
}

impl Game {
    fn two(s: &Solver) -> Game {
        let config = &s.spot.config;
        let t = &config.tree;
        Game {
            names: (s.positions.clone()).map_or(vec![String::new(); 2], Vec::from),
            board: cards(&config.board),
            pot: t.starting_pot,
            stacks: vec![t.effective_stack],
            ranges: vec![config.range_oop.clone(), config.range_ip.clone()],
            menus: vec![t.oop.clone(), t.ip.clone()],
            allin: (t.allin_threshold, t.add_allin),
            old_rules: false,
            max_raises: t.max_raises,
            rake: (t.rake_pct, t.rake_cap),
            icm: t.icm.clone(),
            side_gains: t.side_gains.clone(),
            seven_deuce: t.seven_deuce,
            locks: Locks::of(&s.locks, &s.lock_labels),
            trust: s.trust(),
        }
    }

    fn three(s: &MwSolver) -> Game {
        let config = &s.spot.config;
        let t = &config.tree;
        Game {
            names: (config.seats.clone()).map_or(vec![String::new(); 3], Vec::from),
            board: cards(&config.board),
            pot: t.starting_pot,
            stacks: t.stacks.to_vec(),
            ranges: config.ranges.to_vec(),
            menus: t.sizing.to_vec(),
            allin: (t.allin_threshold, t.add_allin),
            old_rules: t.old_unequal_stacks == Some(true),
            max_raises: t.max_raises,
            rake: (t.rake_pct, t.rake_cap),
            icm: t.icm.clone(),
            side_gains: t.side_gains.clone(),
            seven_deuce: None,
            locks: Locks::of(&s.locks, &s.lock_labels),
            trust: None,
        }
    }

    fn players(&self) -> usize {
        self.ranges.len()
    }

    /// The street it starts on.
    fn root(&self) -> usize {
        self.board.len().saturating_sub(3).min(2)
    }

    /// A player's name in a sentence.
    fn name(&self, p: usize) -> String {
        match (self.names[p].trim(), self.players()) {
            ("", 2) => ["OOP", "IP"][p].to_string(),
            ("", _) => format!("player {}", p + 1),
            (name, _) => name.to_string(),
        }
    }

    /// A range as the weights of the combos the board leaves.
    fn range(&self, p: usize) -> Vec<f32> {
        let mut weights = Range::parse(&self.ranges[p]).unwrap_or_default().weights;
        for (i, w) in weights.iter_mut().enumerate() {
            let (a, b) = solver::combo_from_index(i);
            if self.board.contains(&a) || self.board.contains(&b) {
                *w = 0.0;
            }
        }
        weights
    }

    /// Everybody's bet sizes, one line each, or one for all when they are the
    /// same.
    fn sizes(&self) -> Vec<String> {
        let line = |menu: &[StreetSizing; 3]| {
            let street = |s: usize| {
                let m = &menu[s];
                let mut text = format!("{} {}", STREETS[s], sizes_or(&m.bet, "no bets"));
                for (what, sizes) in [("raise", &m.raise), ("donk", &m.donk)] {
                    if !sizes.is_empty() {
                        text += &format!(", {what} {}", sizes_to_string(sizes));
                    }
                }
                text
            };
            (self.root()..3).map(street).collect::<Vec<_>>().join("; ")
        };
        let lines: Vec<String> = self.menus.iter().map(line).collect();
        if lines.iter().all(|l| *l == lines[0]) {
            return vec![lines[0].clone()];
        }
        let named = lines.iter().enumerate();
        named
            .map(|(p, l)| format!("{}: {l}", self.name(p)))
            .collect()
    }
}

fn cards(board: &str) -> Vec<u8> {
    solver::parse_cards(board).unwrap_or_default()
}

/// Bet sizes as they are typed, or the word for none.
fn sizes_or(sizes: &[solver::BetSize], none: &str) -> String {
    match sizes {
        [] => none.to_string(),
        sizes => sizes_to_string(sizes),
    }
}

/// "20", "5.5", "0.33".
fn num(x: f64) -> String {
    format!("{}", (x * 100.0).round() / 100.0)
}

/// "SB", "SB and BB", "SB, BB and BTN".
fn list(names: &[String]) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        names => names.concat(),
    }
}

/// Why two solves have no decision in common; none: they can be compared.
fn no_match(now: &Game, kept: &Game) -> Option<String> {
    let why = if now.players() != kept.players() {
        return Some(other_players(kept, now.players()));
    } else if now.root() != kept.root() {
        format!(
            "The kept solve starts on the {} and this one on the {}",
            STREETS[kept.root()],
            STREETS[now.root()]
        )
    } else {
        // the turn dealt first and the river second is the same board
        let cards = |g: &Game| {
            let mut cards = g.board.clone();
            cards.sort_unstable();
            cards
        };
        if cards(now) == cards(kept) {
            return None;
        }
        "The kept solve is of another board".to_string()
    };
    Some(format!("{why}, so there is nothing to compare."))
}

/// The same where the solve on screen has another number of players (`now`).
fn other_players(kept: &Game, now: usize) -> String {
    let [was, now] = [kept.players(), now].map(|n| ["two", "three", "four"][n - 2]);
    format!("The kept solve has {was} players and this one {now}, so there is nothing to compare.")
}

/// What is different about the spot now, one entry each: "pot 24, was 20".
/// The words are those of the setup form.
fn differences(now: &Game, kept: &Game) -> Vec<String> {
    // the locks come first: they are what is changed most
    let mut out = Vec::new();
    let (a, b) = (&now.locks, &kept.locks);
    if a.own != b.own {
        let count = |n: usize, none: &str| match n {
            0 => none.to_string(),
            n => n.to_string(),
        };
        let s = if a.own == 1 { "" } else { "s" };
        let (now, was) = (count(a.own, "no"), count(b.own, "none"));
        out.push(format!("{now} lock{s}, was {was}"));
    }
    let locks_moved = out.is_empty() && a.model == b.model && a.print != b.print;
    let trust = |g: &Game| num(g.trust.unwrap_or(1.0) as f64 * 100.0);
    match (a.model, b.model) {
        (true, false) => out.push(match trust(now).as_str() {
            "100" => "with a player model, was without".into(),
            t => format!("with a player model (trust the read {t}%), was without"),
        }),
        (false, true) => out.push("without a player model, was with".into()),
        (true, true) if trust(now) != trust(kept) => {
            let (a, b) = (trust(now), trust(kept));
            out.push(format!("trust the read {a}%, was {b}%"));
        }
        _ => {}
    }

    // the same change for several players is one entry
    let mut same: Vec<(String, Vec<String>)> = Vec::new();
    let mut say = |text: String, who: Option<String>| match same.iter_mut().find(|s| s.0 == text) {
        Some((_, names)) => names.extend(who),
        None => same.push((text, who.into_iter().collect())),
    };
    let every = 0..now.players();
    type Menu = fn(&StreetSizing) -> &Vec<solver::BetSize>;
    let menus: [(&str, Menu); 3] = [
        ("bets", |m| &m.bet),
        ("raises", |m| &m.raise),
        ("donk bets", |m| &m.donk),
    ];
    for (street, name) in STREETS.iter().enumerate().skip(now.root()) {
        for (what, menu) in menus {
            for p in every.clone() {
                let (a, b) = (menu(&now.menus[p][street]), menu(&kept.menus[p][street]));
                if a != b {
                    let (a, b) = (sizes_or(a, "none"), sizes_or(b, "none"));
                    say(format!("{name} {what} {a}, was {b}"), Some(now.name(p)));
                }
            }
        }
    }
    for p in every.clone() {
        if now.range(p) != kept.range(p) {
            say(String::new(), Some(now.name(p)));
        }
    }
    let mut fact = |what: &str, who: Option<String>, now: String, was: String| {
        if now != was {
            say(format!("{what} {now}, was {was}"), who);
        }
    };
    fact("pot", None, num(now.pot), num(kept.pot));
    for (p, (a, b)) in now.stacks.iter().zip(&kept.stacks).enumerate() {
        let who = (now.stacks.len() > 1).then(|| now.name(p));
        fact("stack", who, num(*a), num(*b));
    }
    let rake = |g: &Game| match g.rake {
        (share, _) if share <= 0.0 => "none".to_string(),
        (share, cap) if cap <= 0.0 => format!("{}%", num(share * 100.0)),
        (share, cap) => format!("{}% up to {}", num(share * 100.0), num(cap)),
    };
    fact("rake", None, rake(now), rake(kept));
    let raises = |g: &Game| g.max_raises.to_string();
    fact("max raises", None, raises(now), raises(kept));
    let from = |g: &Game| format!("{}%", num(g.allin.0 * 100.0));
    fact("all-in threshold", None, from(now), from(kept));
    let on = |g: &Game| if g.allin.1 { "on" } else { "off" }.to_string();
    fact("add all-in", None, on(now), on(kept));
    // (the same stacks for all have the same tree by both)
    let uneven = |g: &Game| g.stacks.iter().any(|&s| s != g.stacks[0]);
    if uneven(now) || uneven(kept) {
        let by = |g: &Game| if g.old_rules { "old" } else { "new" }.to_string();
        fact("all-in rules", None, by(now), by(kept));
    }
    let who = |g: &Game| list(&(0..g.players()).map(|p| g.name(p)).collect::<Vec<_>>());
    let named = |g: &Game| g.names.iter().any(|n| !n.trim().is_empty());
    if named(now) && named(kept) {
        fact("players", None, who(now), who(kept));
    }
    match (&now.icm, &kept.icm) {
        (Some(_), None) => say("with tournament payouts, was without".into(), None),
        (None, Some(_)) => say("without tournament payouts, was with".into(), None),
        (a, b) if a != b => say("other tournament payouts".into(), None),
        _ => {}
    }
    // (a spot has gains or a prize for 7-2, never both)
    let side = |g: &Game| (g.side_gains.clone(), g.seven_deuce);
    let without = (None, None);
    match (side(now), side(kept)) {
        (a, b) if a == b => {}
        (_, b) if b == without => say("with a side game, was without".into(), None),
        (a, _) if a == without => say("without a side game, was with".into(), None),
        (a, b) if a.1.is_some() != b.1.is_some() => say("another side game".into(), None),
        _ => say("other side game amounts".into(), None),
    }
    let all: Vec<String> = every.map(|p| now.name(p)).collect();
    let said = same.into_iter().map(|(text, who)| match who.len() {
        _ if text.is_empty() => format!("another range for {}", list(&who)),
        0 => text,
        _ if who == all => text,
        _ => format!("{}'s {text}", list(&who)),
    });
    let rest: Vec<String> = said.collect();
    if locks_moved {
        // a lock lives at a place in its tree: in another tree nobody can tell
        // whether it is the same
        out.push(match rest.is_empty() {
            true => "locks set differently".into(),
            false => "maybe other locks".into(),
        });
    }
    out.extend(rest);
    out
}

// ----- keep, status, drop -----

/// Memory that says so when there is no more of it: a `Vec` that cannot grow
/// ends the program.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Write for Bytes {
    fn write(&mut self, part: &[u8]) -> io::Result<usize> {
        (self.0.try_reserve(part.len()))
            .map_err(|_| io::Error::other("There is not enough memory to keep this solve."))?;
        self.0.extend_from_slice(part);
        Ok(part.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeepRequest {
    /// A save to keep instead of the open solve.
    #[serde(default)]
    save: Option<String>,
    /// How many players the save has: the kinds are listed apart.
    #[serde(default)]
    players: Option<usize>,
}

async fn keep(
    State(state): State<Arc<AppState>>,
    Json(req): Json<KeepRequest>,
) -> Result<Json<About>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let kept = match req.save {
            None => keep_open(&state)?,
            Some(name) => keep_save(&state, &name, req.players.unwrap_or(2))?,
        };
        Ok(Json(state.kept.put(kept)))
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
}

fn keep_open(app: &AppState) -> Result<Kept, ApiError> {
    /// Whether the open solve has other locks by now than what was kept of it.
    fn other(s: &impl Engine, kept: &Kept) -> bool {
        !differences(&s.game(), &kept.game).is_empty()
    }
    let at_rest = || match solving(app) {
        true => Err(conflict(KEEP_WHILE_SOLVING)),
        false => Ok(()),
    };
    at_rest()?;
    let open = Open::of(app)?;
    let (mut kept, other) = match &open.solver {
        Of::Two(solver) => {
            let mut s = crate::browse_lock(solver);
            at_rest()?;
            // the accuracy only while it is true of what is kept
            let measured = {
                let st = lock_unpoisoned(&app.status);
                st.history.last().map(|h| (h.iteration, h.exploit_pct))
            };
            let pct = measured.filter(|m| m.0 == s.iteration).map(|m| m.1);
            let kept = Kept::of(&mut *s, pct, "")?;
            let other = other(&*s, &kept);
            (kept, other)
        }
        Of::Three(solver) => {
            let mut s = multiway_api::handler_lock(solver);
            at_rest()?;
            let pct = multiway_api::solved_pct(&s);
            let kept = Kept::of(&mut *s, pct, "")?;
            let other = other(&*s, &kept);
            (kept, other)
        }
    };
    kept.stood = (!other).then_some(open.stands);
    Ok(kept)
}

/// A save from the disk, which is unpacked for it.
fn keep_save(app: &AppState, name: &str, players: usize) -> Result<Kept, ApiError> {
    let room = resize::room_mb(open_mb(app));
    let fits = |need: u64| {
        let need_mb = need as f64 / 1e6;
        match need_mb <= room {
            true => Ok(()),
            false => Err(bad_request(no_room("This save", need_mb, room))),
        }
    };
    let moved = |e: ApiError| match e.1 == LOCKS_MOVED {
        true => conflict(SAVE_LOCKS_MOVED),
        false => e,
    };
    let name = crate::sanitize_name(name)?;
    if players == 3 {
        let path = multiway_api::save_path(&name).map_err(bad_request)?;
        let _reading = saves::reading(&path);
        crate::still_there(&path, &name)?;
        let file = || File::open(&path).map_err(|e| bad_request(format!("{name}: {e}")));
        let nodes = Some(multiway_api::MAX_NODES);
        let (_, spot) = multiway::save::check(file()?, nodes).map_err(bad_request)?;
        fits(spot.arena_bytes(UNPACKED) + spot.tree.bytes())?;
        drop(spot);
        let load = multiway::save::load_with_room(file()?, UNPACKED, nodes, |_| false);
        let (mut s, hdr) = load.map_err(bad_request)?;
        return Kept::of(&mut s, hdr.exploit_pct_pot, &name).map_err(moved);
    }
    if players != 2 {
        return Err(bad_request(NOT_FOUR));
    }
    let path = crate::solve_path(&name)?;
    let _reading = saves::reading(&path);
    crate::still_there(&path, &name)?;
    let path = path.to_str().ok_or_else(|| bad_request("bad path"))?;
    let save = crate::peek_save(path, room, UNPACKED).map_err(bad_request)?;
    // (a full save is read through a buffer as large as one player's half)
    let [a, b] = save.spot.tree.data_size;
    let buffer = if save.small { 0 } else { a.max(b) * 4 };
    fits(save.spot.arena_bytes_for(UNPACKED) + save.spot.tree_bytes() + buffer)?;
    let pct = save.exploit_pct;
    drop(save);
    let mut s = Solver::load_with_room(path, UNPACKED, |_| false).map_err(bad_request)?;
    Kept::of(&mut s, pct, &name).map_err(moved)
}

/// What is kept, null when nothing is.
async fn status(State(state): State<Arc<AppState>>) -> Json<Option<About>> {
    let kept = lock_unpoisoned(&state.kept.kept);
    Json(kept.as_ref().map(|k| k.about.clone()))
}

async fn discard(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let kept = lock_unpoisoned(&state.kept.kept).take();
    drop(kept);
    state.kept.let_go();
    Json(serde_json::json!({"ok": true}))
}

// ----- one decision -----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AtRequest {
    /// In the open solve.
    path: Vec<PathStep>,
}

/// A decision of the open solve in the kept one.
#[derive(Default, Serialize)]
struct AtReply {
    /// The kept solve this is from; 0 when none is kept.
    id: u64,
    /// The open solve is the kept one still.
    unchanged: bool,
    /// What is different about the spot now, in words.
    differences: Vec<String>,
    /// Why there is no `view`: "later" (a solve runs), "apart" (the two have no
    /// decision in common), "unsolved", "memory", "missing" (the kept solve does
    /// not have this one); and the same in words.
    why: &'static str,
    note: String,
    /// The decision there, shaped like `/api/node`, with three players like
    /// `/api/mw/node`.
    view: Option<Of<NodeView, MwNodeView>>,
    /// For each action of the open solve the index of the same one in `view`.
    same: Vec<Option<usize>>,
}

/// The kept solve at the decision on screen.
async fn node(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AtRequest>,
) -> Result<Json<AtReply>, ApiError> {
    let Some(kept) = lock_unpoisoned(&state.kept.kept).clone() else {
        return Ok(Json(AtReply::default()));
    };
    let me = state.kept.asked.fetch_add(1, Ordering::SeqCst) + 1;
    let app = state.clone();
    let reply = tokio::task::spawn_blocking(move || at(&app, &kept, me, &req.path))
        .await
        .map_err(|e| bad_request(e.to_string()))??;
    if reply.view.is_some() {
        tokio::spawn(async move {
            tokio::time::sleep(IDLE).await;
            if state.kept.asked.load(Ordering::SeqCst) == me {
                state.kept.let_go();
            }
        });
    }
    Ok(Json(reply))
}

fn at(app: &AppState, kept: &Kept, me: u64, path: &[PathStep]) -> Result<AtReply, ApiError> {
    let mut reply = AtReply {
        id: kept.about.id,
        ..Default::default()
    };
    let note = |reply, why, note: &str| {
        Ok(AtReply {
            why,
            note: note.into(),
            ..reply
        })
    };
    if later(app) {
        return note(reply, "later", LATER);
    }
    let open = match Open::of(app) {
        Err((_, e)) if e == NOT_FOUR => {
            return note(reply, "apart", &other_players(&kept.game, 4));
        }
        open => open?,
    };
    /// What is open, its rounds, and the way to the decision on screen.
    type Now = (Game, u32, Result<Vec<HistoryStep>, String>);
    fn now(s: &(impl Engine + Lines), path: &[PathStep]) -> Now {
        (s.game(), s.rounds(), s.line(path))
    }
    let (game, rounds, line) = match &open.solver {
        Of::Two(s) => now(&*crate::browse_lock(s), path),
        Of::Three(s) => now(&*multiway_api::handler_lock(s), path),
    };
    let line = line.map_err(bad_request)?;
    if let Some(text) = no_match(&game, &kept.game) {
        return note(reply, "apart", &text);
    }
    reply.differences = differences(&game, &kept.game);
    if rounds == 0 {
        return note(reply, "unsolved", "Solve this spot to see what changed.");
    }
    reply.unchanged = kept.stood.as_ref() == Some(&open.stands);
    if reply.unchanged {
        return Ok(reply);
    }
    let _alone = lock_unpoisoned(&app.kept.reading);
    if app.kept.asked.load(Ordering::SeqCst) != me {
        return Err(conflict(REPLACED));
    }
    if later(app) {
        return note(reply, "later", LATER);
    }
    let solve = match app.kept.unpack(app, kept) {
        Ok(solve) => solve,
        Err(e) => return note(reply, "memory", &e),
    };
    // (that took its time)
    if later(app) {
        return note(reply, "later", LATER);
    }
    let found = match &*solve {
        Of::Two(s) => alike::find(&line, s),
        Of::Three(s) => alike::find(&line, s),
    };
    let found = match found.map_err(bad_request)? {
        Ok(found) => found,
        Err(Missing::Action { label, street }) => {
            let street = STREETS[(street as usize).min(2)];
            let text = format!(
                "The kept solve has no \"{label}\" on the {street}: nothing to compare after it."
            );
            return note(reply, "missing", &text);
        }
        Err(Missing::Elsewhere) => {
            return note(reply, "missing", "In the kept solve this line goes on in another way, so there is nothing to compare here.");
        }
    };
    let view = match &*solve {
        Of::Two(s) => s.node_view(&found.path).map(Of::Two),
        Of::Three(s) => multiway::query::node_view(s, &found.path).map(Of::Three),
    };
    reply.view = Some(view.map_err(bad_request)?);
    reply.same = found.same;
    Ok(reply)
}

#[cfg(test)]
mod tests;
