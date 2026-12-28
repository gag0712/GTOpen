//! Browse's kept solve: what changed between two solves of one board.
//!
//! KEEP puts the open solve aside, or a save from the disk, as the bytes of a
//! small save: in memory only, about a fifteenth of what the solve takes there.
//! It stays whatever is built, loaded or solved next, until the user drops it
//! or keeps another. For the decision on screen the page then asks for the same
//! one of the kept solve (`solver::alike` finds it by what the actions are),
//! in the shape of `/api/node`, and shows the two beside each other.
//!
//! To be read, the bytes become a solver again, which needs the memory of a
//! second solve. It is held while it is used and let go when a solve starts
//! (a report, a check of hands and the Preflop Lab's too), a spot is built or
//! loaded, or nobody has looked for a while.
//!
//! The session's solver is locked only to ask what it solves and where the line
//! leads, never while the kept one is unpacked or read. While a solve runs
//! nothing is compared: reading would slow it down, and what it has so far is
//! not its answer.

use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex, Weak,
    },
    time::Duration,
};

use axum::{extract::State, Json};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use solver::{
    alike::{self, Missing},
    icm::postflop::PostflopIcm,
    multiway::{self, query::MwNodeView, tree::MwRules, MwSolver, MwSpotConfig},
    query::{HistoryStep, PathStep, PROFILE_LABEL},
    seven_deuce::SevenDeucePrize,
    side_game::Gains,
    store::Storage,
    tree::StreetSizing,
    NodeView, Range, Solver, SpotConfig,
};

use crate::{
    bad_request, lock_unpoisoned, multiway4_api, multiway_api,
    resize::{self, conflict, Loaded, Of},
    sizes_to_string, storage_from_env, ApiError, AppState,
};

/// How long the kept solve stays unpacked with nobody looking at it.
const IDLE: Duration = Duration::from_secs(600);
const STREETS: [&str; 3] = ["flop", "turn", "river"];

const KEEP_WHILE_SOLVING: &str =
    "A solve is running. Stop it or let it finish, then keep it: until then it has no answer to keep.";
const UNSOLVED: &str = "Solve this spot first.";
const LOCKS_MOVED: &str = "The locks changed after this was solved. Solve it again, then keep it.";
const LATER: &str = "The kept solve is compared again when this solve is done.";
const REPLACED: &str = "a newer request replaced this one";

type Solve = Of<Solver, MwSolver>;
/// Which solver of the session it is.
type Which = Of<Weak<Mutex<Solver>>, Weak<Mutex<MwSolver>>>;
/// A solver's `locks` and `lock_labels`.
type LockMaps = (HashMap<u32, Vec<f32>>, HashMap<u32, String>);

/// Past this many bytes (a player model on a flop) no copy of the locks is held.
const MOST_LOCKS: usize = 16_000_000;

fn which(solver: &Loaded) -> Which {
    match solver {
        Of::Two(s) => Of::Two(Arc::downgrade(s)),
        Of::Three(s) => Of::Three(Arc::downgrade(s)),
    }
}

fn is(which: &Which, solver: &Loaded) -> bool {
    match (which, solver) {
        (Of::Two(a), Of::Two(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Of::Three(a), Of::Three(b)) => a.as_ptr() == Arc::as_ptr(b),
        _ => false,
    }
}

#[derive(Default)]
pub(crate) struct KeptState {
    ids: AtomicU64,
    kept: Mutex<Option<Arc<Kept>>>,
    /// The kept solve as a solver while it is used, with its id.
    open: Mutex<Option<(u64, Arc<Solve>)>>,
    /// Held while the kept solve is unpacked or read: by one request at a time.
    reading: Mutex<()>,
    /// Counts the decisions asked for: of those that wait, only the newest is
    /// worked on.
    asked: AtomicU64,
    /// Spots being built or loaded, whose memory was counted without it.
    closed: AtomicUsize,
    /// The locks the open solve was solved with: one that was set since then
    /// is not in its answer.
    solved_with: Mutex<Option<(Which, LockMaps)>>,
}

impl KeptState {
    /// Give back the memory of the unpacked solve, before a solve of any kind
    /// measures what is free; the bytes bring it back. (Whoever reads it right
    /// now has it a moment longer.)
    pub(crate) fn let_go(&self) {
        let solve = lock_unpoisoned(&self.open).take();
        drop(solve);
    }

    /// Call it once the status says that a solve runs.
    pub(crate) fn solve_starts(&self) {
        self.let_go();
        *lock_unpoisoned(&self.solved_with) = None;
    }

    /// A solve has ended, or a save was loaded: its answer goes by the locks
    /// it has now, unless no round has played one of them yet (`locks_moved`).
    pub(crate) fn settled(&self, solver: &Loaded) {
        let small = |locks: &HashMap<u32, Vec<f32>>| {
            locks.values().map(|play| play.len() * 4).sum::<usize>() <= MOST_LOCKS
        };
        let locks = match solver {
            Of::Two(s) => {
                let s = lock_unpoisoned(s);
                (!s.locks_moved() && small(&s.locks))
                    .then(|| (s.locks.clone(), s.lock_labels.clone()))
            }
            Of::Three(s) => {
                let s = lock_unpoisoned(s);
                (!s.locks_moved() && small(&s.locks))
                    .then(|| (s.locks.clone(), s.lock_labels.clone()))
            }
        };
        *lock_unpoisoned(&self.solved_with) = locks.map(|l| (which(solver), l));
    }

    /// The locks to keep a solve with, when it has others `now` than it was
    /// solved with. `moved`: a lock was touched since.
    fn locks_before(
        &self,
        solver: &Loaded,
        now: &HashMap<u32, Vec<f32>>,
        moved: bool,
    ) -> Result<Option<LockMaps>, ApiError> {
        if !moved {
            return Ok(None);
        }
        match &*lock_unpoisoned(&self.solved_with) {
            Some((of, then)) if is(of, solver) => Ok((then.0 != *now).then(|| then.clone())),
            _ => Err(conflict(LOCKS_MOVED)),
        }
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
        lock_unpoisoned(&self.kept)
            .as_ref()
            .is_some_and(|k| k.about.id == id)
    }

    /// The kept solve as a solver. `Err` says in words why it cannot be had.
    fn unpacked(&self, app: &AppState, kept: &Kept) -> Result<Arc<Solve>, String> {
        let id = kept.about.id;
        if let Some((open, solve)) = &*lock_unpoisoned(&self.open)
            && *open == id
        {
            return Ok(solve.clone());
        }
        let room = resize::room_mb(loaded_mb(app));
        if kept.need_mb > room {
            return Err(no_room("To compare, the kept solve", kept.need_mb, room));
        }
        let solve = Arc::new(kept.unpack()?);
        let mut open = lock_unpoisoned(&self.open);
        if self.holds(id) && !later(app) {
            *open = Some((id, solve.clone()));
        }
        Ok(solve)
    }
}

/// While a solve runs, or a spot is built or loaded, nothing is compared.
fn later(app: &AppState) -> bool {
    resize::solving(app) || app.kept.closed.load(Ordering::SeqCst) > 0
}

/// Held by whoever builds or loads a spot (`make_room`).
pub(crate) struct Room(Arc<AppState>);

impl Drop for Room {
    fn drop(&mut self) {
        self.0.kept.closed.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Before a spot is built or loaded, whose memory is counted next: the kept
/// solve is let go, and not unpacked again while the answer is held.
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

/// MB the open spot takes up (0 when none is open).
fn loaded_mb(app: &AppState) -> f64 {
    let two = lock_unpoisoned(&app.status)
        .tree
        .as_ref()
        .map(|t| t.arena_mb);
    two.unwrap_or(0.0) + multiway_api::loaded_mb() + multiway4_api::loaded_mb()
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
    from: Option<From>,
}

impl Kept {
    fn unpack(&self) -> Result<Solve, String> {
        Ok(match self.about.players {
            2 => {
                let mut s = Solver::read_from(&self.bytes[..], storage_from_env())?;
                s.ensure_symmetric();
                Of::Two(s)
            }
            _ => {
                let file = io::Cursor::new(&self.bytes[..]);
                let (mut s, _) = multiway::save::load(file, Storage::Compressed)?;
                s.ensure_symmetric();
                Of::Three(s)
            }
        })
    }
}

/// What the page says about the kept solve.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct About {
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

/// The open solve as it was when it was kept.
struct From {
    solver: Which,
    locks: u64,
    rounds: u32,
}

impl From {
    /// It is still open, and neither solved on nor locked differently.
    fn holds(&self, now: &Now) -> bool {
        is(&self.solver, &now.solver) && (self.locks, self.rounds) == (now.locks, now.rounds)
    }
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
    /// Those of a three-player tree.
    rules: Option<MwRules>,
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
    fn of<'a>(
        locks: impl ParallelIterator<Item = (&'a u32, &'a Vec<f32>)>,
        labels: impl Iterator<Item = &'a String>,
        count: usize,
    ) -> Locks {
        let model = labels.filter(|l| l.starts_with(PROFILE_LABEL)).count();
        Locks {
            own: count - model.min(count),
            model: model > 0,
            print: solver::locks_print(locks),
        }
    }
}

impl Game {
    fn two(config: &SpotConfig, names: Option<[String; 2]>, locks: Locks) -> Game {
        let t = &config.tree;
        Game {
            names: names.map_or(vec![String::new(); 2], Vec::from),
            board: cards(&config.board),
            pot: t.starting_pot,
            stacks: vec![t.effective_stack],
            ranges: vec![config.range_oop.clone(), config.range_ip.clone()],
            menus: vec![t.oop.clone(), t.ip.clone()],
            allin: (t.allin_threshold, t.add_allin),
            rules: None,
            max_raises: t.max_raises,
            rake: (t.rake_pct, t.rake_cap),
            icm: t.icm.clone(),
            side_gains: t.side_gains.clone(),
            seven_deuce: t.seven_deuce,
            locks,
            trust: None,
        }
    }

    fn three(config: &MwSpotConfig, rules: MwRules, locks: Locks) -> Game {
        let t = &config.tree;
        Game {
            names: (config.seats.clone()).map_or(vec![String::new(); 3], Vec::from),
            board: cards(&config.board),
            pot: t.starting_pot,
            stacks: t.stacks.to_vec(),
            ranges: config.ranges.to_vec(),
            menus: t.sizing.to_vec(),
            allin: (t.allin_threshold, t.add_allin),
            rules: Some(rules),
            max_raises: t.max_raises,
            rake: (t.rake_pct, t.rake_cap),
            icm: t.icm.clone(),
            side_gains: t.side_gains.clone(),
            seven_deuce: None,
            locks,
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
    if let (Some(a), Some(b)) = (now.rules, kept.rules)
        && (a.threshold_of_stake, a.full_raise_reopens)
            != (b.threshold_of_stake, b.full_raise_reopens)
        && (uneven(now) || uneven(kept))
    {
        let by = |r: MwRules| if r == MwRules::NOW { "new" } else { "old" };
        fact("all-in rules", None, by(a).into(), by(b).into());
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
pub(crate) struct KeepRequest {
    /// A save to keep instead of the open solve.
    #[serde(default)]
    save: Option<String>,
    /// How many players the save has: the two kinds are listed apart.
    #[serde(default)]
    players: Option<usize>,
}

pub(crate) async fn keep(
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

/// The open solve as it was solved. SAVE writes it with the locks it has now;
/// here one that was set since the solve is left out, so that somebody who
/// locks first and then thinks of keeping still gets the solve before the lock.
fn keep_open(app: &AppState) -> Result<Kept, ApiError> {
    if resize::solving(app) {
        return Err(conflict(KEEP_WHILE_SOLVING));
    }
    let (solver, lock_gen) = resize::open(app)?;
    let locks = lock_gen.load(Ordering::Relaxed);
    let mut bytes = Bytes::default();
    // (the locks lie over what was solved, so taking one away shows the play
    // that was found there)
    let swap = |locks: &mut _, labels: &mut _, before: &mut Option<LockMaps>| {
        if let Some((then, named)) = before {
            std::mem::swap(locks, then);
            std::mem::swap(labels, named);
        }
    };
    let (wrote, game, rounds, exploit_pct, need, as_it_is) = match &solver {
        Of::Two(open) => {
            let (names, measured) = {
                let st = lock_unpoisoned(&app.status);
                let last = st.history.last().map(|h| (h.iteration, h.exploit_pct));
                (names_of(&st), last)
            };
            let mut s = crate::browse_lock(open);
            if s.iteration == 0 {
                return Err(bad_request(UNSOLVED));
            }
            let mut before = app.kept.locks_before(&solver, &s.locks, s.locks_moved())?;
            // the accuracy only while it is true of what is kept
            let pct = measured.filter(|m| m.0 == s.iteration).map(|m| m.1);
            let Solver {
                locks, lock_labels, ..
            } = &mut *s;
            swap(locks, lock_labels, &mut before);
            let wrote = s.write_small(&mut bytes, pct);
            let game = game_of_two(&s, names);
            let storage = storage_from_env();
            // (unpacked it holds the learning villain of the trust dial too)
            let free = match s.rnr_active() {
                Some(r) => s.spot.free_bytes_for(storage, r.villain),
                None => 0,
            };
            let Solver {
                locks, lock_labels, ..
            } = &mut *s;
            swap(locks, lock_labels, &mut before);
            let need = s.spot.arena_bytes_for(storage) + free + s.spot.tree_bytes();
            (wrote, game, s.iteration, pct, need, before.is_none())
        }
        Of::Three(open) => {
            let measured = multiway_api::measured();
            let mut s = multiway_api::handler_lock(open);
            if s.iteration == 0 {
                return Err(bad_request(UNSOLVED));
            }
            let mut before = app.kept.locks_before(&solver, &s.locks, s.locks_moved())?;
            let pct = measured.filter(|m| m.0 == s.iteration).map(|m| m.1);
            let MwSolver {
                locks, lock_labels, ..
            } = &mut *s;
            swap(locks, lock_labels, &mut before);
            let wrote = multiway::save::save_small(&s, pct, &mut bytes);
            let game = game_of_three(&s);
            let MwSolver {
                locks, lock_labels, ..
            } = &mut *s;
            swap(locks, lock_labels, &mut before);
            let need = s.spot.arena_bytes(Storage::Compressed) + s.spot.tree.bytes();
            (wrote, game, s.iteration, pct, need, before.is_none())
        }
    };
    wrote.map_err(bad_request)?;
    let mut kept = Kept::new(game, String::new(), bytes, rounds, exploit_pct, need);
    kept.from = as_it_is.then(|| From {
        solver: which(&solver),
        locks,
        rounds,
    });
    Ok(kept)
}

/// A save from the disk. A small one is taken as it is; an older, full one is
/// read once and packed.
fn keep_save(app: &AppState, name: &str, players: usize) -> Result<Kept, ApiError> {
    let name = crate::sanitize_name(name)?;
    let room = resize::room_mb(loaded_mb(app));
    let fits = |need: u64, more_mb: f64| {
        let need = need as f64 / 1e6 + more_mb;
        match need <= room {
            true => Ok(()),
            false => Err(bad_request(no_room("This save", need, room))),
        }
    };
    let io = |e: io::Error| bad_request(format!("{name}: {e}"));
    let mut bytes = Bytes::default();
    if players == 3 {
        let path = multiway_api::save_path(&name)?;
        let _reading = crate::saves::reading(&path);
        crate::still_there(&path, &name)?;
        let open = || std::fs::File::open(&path).map_err(io);
        let nodes = Some(multiway_api::MAX_NODES);
        let (hdr, spot) = multiway::save::check(open()?, nodes).map_err(bad_request)?;
        let need = spot.arena_bytes(Storage::Compressed) + spot.tree.bytes();
        let rules = spot.tree.rules;
        drop(spot);
        if hdr.shape.is_some() {
            io::copy(&mut open()?, &mut bytes).map_err(io)?;
        } else {
            fits(need, 0.0)?;
            let (s, _) = multiway::save::load(open()?, Storage::Compressed).map_err(bad_request)?;
            multiway::save::save_small(&s, hdr.exploit_pct_pot, &mut bytes).map_err(bad_request)?;
        }
        let locks = locks_of(&hdr.locks, &hdr.lock_labels);
        let game = Game::three(&hdr.config, rules, locks);
        let (rounds, pct) = (hdr.iteration, hdr.exploit_pct_pot);
        return Ok(Kept::new(game, name, bytes, rounds, pct, need));
    }
    let path = crate::solve_path(&name)?;
    let _reading = crate::saves::reading(&path);
    crate::still_there(&path, &name)?;
    let path = path.to_str().ok_or_else(|| bad_request("bad path"))?;
    let storage = storage_from_env();
    let save = crate::peek_save(path, room, storage).map_err(|e| {
        bad_request(match e.contains("max_nodes") {
            true => "There is not enough memory to compare with this save.".to_string(),
            false => e,
        })
    })?;
    let need = save.arena_bytes(storage) + save.spot.tree_bytes();
    let names = crate::clean_positions(save.positions);
    let locks = locks_of(&save.locks, &save.lock_labels);
    let game = Game {
        trust: save.trust.map(|dial| dial.level),
        ..Game::two(&save.spot.config, names, locks)
    };
    drop(save.spot);
    if save.small {
        let mut file = std::fs::File::open(path).map_err(io)?;
        io::copy(&mut file, &mut bytes).map_err(io)?;
    } else {
        fits(need, save.staging_mb)?;
        let s = Solver::load_with_storage(path, storage).map_err(bad_request)?;
        s.write_small(&mut bytes, None).map_err(bad_request)?;
    }
    let (rounds, pct) = (save.iteration, save.exploit_pct);
    Ok(Kept::new(game, name, bytes, rounds, pct, need))
}

impl Kept {
    fn new(
        game: Game,
        save: String,
        Bytes(mut bytes): Bytes,
        rounds: u32,
        exploit_pct: Option<f64>,
        need: u64,
    ) -> Kept {
        bytes.shrink_to_fit();
        let about = About {
            id: 0,
            save,
            players: game.players(),
            board: solver::cards_to_string(&game.board),
            pot: game.pot,
            stacks: game.stacks.clone(),
            seats: game.names.clone(),
            sizes: game.sizes(),
            locks: game.locks.own,
            rounds,
            exploit_pct,
            mb: bytes.len() as f64 / 1e6,
        };
        Kept {
            about,
            game,
            bytes,
            need_mb: need as f64 / 1e6,
            from: None,
        }
    }
}

/// The position names of the open two-player spot.
fn names_of(status: &crate::StatusInfo) -> Option<[String; 2]> {
    status.spot_request.as_ref()?.positions.clone()
}

fn locks_of(locks: &[(u32, Vec<f32>)], labels: &[(u32, String)]) -> Locks {
    let each = locks.par_iter().map(|(node, play)| (node, play));
    Locks::of(each, labels.iter().map(|l| &l.1), locks.len())
}

fn game_of_two(s: &Solver, names: Option<[String; 2]>) -> Game {
    let locks = Locks::of(s.locks.par_iter(), s.lock_labels.values(), s.locks.len());
    Game {
        trust: s.trust(),
        ..Game::two(&s.spot.config, names, locks)
    }
}

fn game_of_three(s: &MwSolver) -> Game {
    let locks = Locks::of(s.locks.par_iter(), s.lock_labels.values(), s.locks.len());
    Game::three(&s.spot.config, s.spot.tree.rules, locks)
}

/// What is kept, null when nothing is.
pub(crate) async fn status(State(state): State<Arc<AppState>>) -> Json<Option<About>> {
    let kept = lock_unpoisoned(&state.kept.kept);
    Json(kept.as_ref().map(|k| k.about.clone()))
}

pub(crate) async fn discard(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let kept = lock_unpoisoned(&state.kept.kept).take();
    drop(kept);
    state.kept.let_go();
    Json(serde_json::json!({"ok": true}))
}

// ----- one decision -----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AtRequest {
    /// In the open solve.
    path: Vec<PathStep>,
}

/// A decision of the open solve in the kept one.
#[derive(Default, Serialize)]
pub(crate) struct AtReply {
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

/// The open solve at the moment it is compared.
struct Now {
    solver: Loaded,
    game: Game,
    locks: u64,
    rounds: u32,
    /// The way to the decision on screen.
    line: Vec<HistoryStep>,
}

impl Now {
    fn read(app: &AppState, path: &[PathStep]) -> Result<Now, ApiError> {
        let (solver, lock_gen) = resize::open(app)?;
        let locks = lock_gen.load(Ordering::Relaxed);
        let (game, rounds, line) = match &solver {
            Of::Two(solver) => {
                let names = names_of(&lock_unpoisoned(&app.status));
                let s = crate::browse_lock(solver);
                (game_of_two(&s, names), s.iteration, line_of_two(&s, path))
            }
            Of::Three(solver) => {
                let s = multiway_api::handler_lock(solver);
                (game_of_three(&s), s.iteration, line_of_three(&s, path))
            }
        };
        Ok(Now {
            solver,
            game,
            locks,
            rounds,
            line: line.map_err(bad_request)?,
        })
    }
}

fn line_of_two(s: &Solver, path: &[PathStep]) -> Result<Vec<HistoryStep>, String> {
    s.walk_path(path)?; // the history is not for a path that leads nowhere
    s.build_history(path)
}

fn line_of_three(s: &MwSolver, path: &[PathStep]) -> Result<Vec<HistoryStep>, String> {
    multiway::query::walk(s, path)?;
    multiway::query::build_history(s, path)
}

/// The kept solve at the decision on screen.
pub(crate) async fn node(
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
    let now = match Now::read(app, path) {
        Err((_, e)) if e == resize::NOT_FOUR => {
            return note(reply, "apart", &other_players(&kept.game, 4));
        }
        now => now?,
    };
    if let Some(text) = no_match(&now.game, &kept.game) {
        return note(reply, "apart", &text);
    }
    reply.differences = differences(&now.game, &kept.game);
    if now.rounds == 0 {
        return note(reply, "unsolved", "Solve this spot to see what changed.");
    }
    reply.unchanged = kept.from.as_ref().is_some_and(|f| f.holds(&now));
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
    let solve = match app.kept.unpacked(app, kept) {
        Ok(solve) => solve,
        Err(e) => return note(reply, "memory", &e),
    };
    // (that took its time)
    if later(app) {
        return note(reply, "later", LATER);
    }
    let found = match &*solve {
        Of::Two(s) => alike::find(&now.line, |p| line_of_two(s, p)),
        Of::Three(s) => alike::find(&now.line, |p| line_of_three(s, p)),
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
mod tests {
    use super::*;
    use crate::{
        build_spot, lock_node, start_solve, unlock_node, LockRequest, NodeRequest, SpotRequest,
    };
    use serde_json::json;
    use solver::LockMode;

    fn act(index: usize) -> PathStep {
        PathStep::Action { index }
    }

    fn spot(ip: &str, bets: &str) -> SpotRequest {
        let sizes = json!({"bet": bets, "raise": "3x", "donk": ""});
        serde_json::from_value(json!({
            "board": "Ks8s4d2c7h", "range_oop": "QQ-99,AQs,KQs,JTs,AQo,88:0.5", "range_ip": ip,
            "starting_pot": 20, "effective_stack": 90,
            "oop": [sizes, sizes, sizes], "ip": [sizes, sizes, sizes],
            "positions": ["BB", "BTN"],
        }))
        .unwrap()
    }

    const IP: &str = "AA-TT,AKs,KQs,QJs,76s,AKo";

    async fn build(state: &Arc<AppState>, req: SpotRequest) {
        let _ = build_spot(State(state.clone()), Json(req)).await.unwrap();
    }

    async fn solve(state: &Arc<AppState>) {
        let req = json!({"max_iterations": 200, "target_exploit_pct": 0.3});
        let req = serde_json::from_value(req).unwrap();
        let _ = start_solve(State(state.clone()), Json(req)).await.unwrap();
        while resize::solving(state) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn lock(state: &Arc<AppState>, path: &[PathStep], freqs: Vec<f32>) {
        let lock = LockRequest {
            path: path.to_vec(),
            mode: LockMode::Range { freqs },
            label: String::new(),
            lock_path: false,
            lock_path_own: false,
        };
        let _ = lock_node(State(state.clone()), Json(lock)).await.unwrap();
    }

    async fn unlock(state: &Arc<AppState>, path: &[PathStep]) {
        let path = path.to_vec();
        let req = Json(NodeRequest { path });
        let _ = unlock_node(State(state.clone()), req).await.unwrap();
    }

    async fn keep_it(state: &Arc<AppState>) -> Result<About, ApiError> {
        let req = Json(KeepRequest::default());
        keep(State(state.clone()), req).await.map(|j| j.0)
    }

    async fn ask(state: &Arc<AppState>, path: &[PathStep]) -> AtReply {
        let req = Json(AtRequest {
            path: path.to_vec(),
        });
        node(State(state.clone()), req).await.unwrap().0
    }

    /// What the open solve shows.
    fn open(state: &Arc<AppState>, path: &[PathStep]) -> NodeView {
        let (solver, _) = crate::session_solver(state).unwrap();
        let mut s = lock_unpoisoned(&solver);
        s.ensure_symmetric();
        s.node_view(path).unwrap()
    }

    fn two(reply: AtReply) -> NodeView {
        match reply.view {
            Some(Of::Two(view)) => view,
            _ => panic!("no view: {}", reply.note),
        }
    }

    /// Whether two views show the same play: a small save rounds a little.
    fn alike(a: &NodeView, b: &NodeView) -> bool {
        let plays = |v: &NodeView| -> Vec<f32> {
            let hands = v.players.iter().flat_map(|p| &p.hands);
            hands
                .flat_map(|h| h.strategy.clone().unwrap_or_default())
                .collect()
        };
        let (x, y) = (plays(a), plays(b));
        assert_eq!(x.len(), y.len());
        x.iter().zip(&y).all(|(x, y)| (x - y).abs() < 0.02)
    }

    #[tokio::test]
    async fn a_lock_is_compared_with_the_solve_before_it() {
        let state = Arc::new(AppState::default());
        build(&state, spot(IP, "50 100")).await;
        assert_eq!(keep_it(&state).await.unwrap_err().1, UNSOLVED);
        assert!(status(State(state.clone())).await.0.is_none());
        assert_eq!(ask(&state, &[]).await.id, 0);
        solve(&state).await;
        let lines = [vec![], vec![act(0)], vec![act(1)], vec![act(0), act(1)]];
        let before: Vec<_> = lines.iter().map(|p| open(&state, p)).collect();

        let about = keep_it(&state).await.unwrap();
        assert_eq!((about.id, about.players, about.locks), (1, 2, 0));
        assert_eq!((about.board.as_str(), about.pot), ("Ks8s4d2c7h", 20.0));
        assert_eq!(
            (&about.seats[..], &about.stacks[..]),
            (&["BB".to_string(), "BTN".into()][..], &[90.0][..])
        );
        assert_eq!(about.sizes, ["river 50 100, raise 3x"]);
        assert!(about.exploit_pct.unwrap() <= 0.3 && about.rounds > 0);
        // it is the open solve still: nothing to read
        let same = ask(&state, &[]).await;
        assert!(same.unchanged && same.view.is_none() && same.differences.is_empty());
        assert!(lock_unpoisoned(&state.kept.open).is_none());

        // the button checks every hand: at once the lock is what is different
        lock(&state, &[act(0)], vec![1.0, 0.0, 0.0]).await;
        let reply = ask(&state, &[act(0)]).await;
        assert!(!reply.unchanged);
        assert_eq!(
            (reply.id, &reply.differences[..]),
            (1, &["1 lock, was none".to_string()][..])
        );
        assert_eq!(reply.same, [Some(0), Some(1), Some(2)]);
        assert!(alike(&two(reply), &before[1]));

        // solved again: the kept one shows the play from before everywhere,
        // and reading it leaves the open one alone
        solve(&state).await;
        assert!(
            lock_unpoisoned(&state.kept.open).is_none(),
            "a solve wants the memory"
        );
        let now: Vec<_> = lines.iter().map(|p| open(&state, p)).collect();
        for (path, was) in lines.iter().zip(&before) {
            assert!(alike(&two(ask(&state, path).await), was), "{path:?}");
        }
        assert!(!alike(&now[0], &before[0]), "BB bets more into a check");
        assert!(lines
            .iter()
            .zip(&now)
            .all(|(p, v)| alike(&open(&state, p), v)));
        assert!(
            lock_unpoisoned(&state.kept.open).is_some(),
            "held while it is used"
        );
        // the EVs too
        let ev = |v: &NodeView| {
            let hands = v.players[0].hands.iter().filter(|h| h.ev.is_some());
            let sums = hands.map(|h| (h.reach as f64 * h.ev.unwrap() as f64, h.reach as f64));
            let (ev, all) = sums.fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            ev / all
        };
        let kept = ev(&two(ask(&state, &[]).await));
        assert!((kept - ev(&before[0])).abs() < 0.05);
        assert!(ev(&now[0]) > kept - 0.05, "BB can only gain by the lock");

        // a report measures what is free too; a look brings the kept one back
        crate::claim_report(&state, "a report", 1).unwrap();
        assert!(lock_unpoisoned(&state.kept.open).is_none());
        assert!(ask(&state, &[]).await.view.is_some());

        // while a solve runs nothing is read or kept
        lock_unpoisoned(&state.status).state = "running".into();
        let e = keep_it(&state).await.unwrap_err();
        assert_eq!(e, conflict(KEEP_WHILE_SOLVING));
        let reply = ask(&state, &[]).await;
        assert!(reply.note == LATER && reply.why == "later" && reply.view.is_none());
        lock_unpoisoned(&state.status).state = "done".into();
        // nor while a spot is built
        let room = make_room(&state).await;
        assert!(lock_unpoisoned(&state.kept.open).is_none());
        assert_eq!(ask(&state, &[]).await.note, LATER);
        drop(room);
        assert_eq!(ask(&state, &[]).await.note, "");

        let _ = discard(State(state.clone())).await;
        assert!(status(State(state.clone())).await.0.is_none());
        assert!(lock_unpoisoned(&state.kept.open).is_none());
        assert_eq!(ask(&state, &[]).await.id, 0);
    }

    #[tokio::test]
    async fn a_solve_is_kept_with_the_locks_it_was_solved_with() {
        let state = Arc::new(AppState::default());
        build(&state, spot(IP, "50 100")).await;
        solve(&state).await;
        let [root, btn] = [vec![], vec![act(0)]];
        let before = [open(&state, &root), open(&state, &btn)];
        // locked first and kept then: it is the solve from before the lock
        lock(&state, &btn, vec![1.0, 0.0, 0.0]).await;
        let about = keep_it(&state).await.unwrap();
        assert!(about.locks == 0 && about.exploit_pct.unwrap() <= 0.3);
        let reply = ask(&state, &btn).await;
        assert_eq!(
            (reply.unchanged, &reply.differences[..]),
            (false, &["1 lock, was none".to_string()][..])
        );
        assert!(alike(&two(reply), &before[1]));
        // ... and the open one has its lock still
        let now = open(&state, &btn);
        assert!(now.locked && !alike(&now, &before[1]));
        // the lock taken back, it is the solve that would be kept
        unlock(&state, &btn).await;
        keep_it(&state).await.unwrap();
        assert!(ask(&state, &btn).await.unchanged);

        lock(&state, &btn, vec![1.0, 0.0, 0.0]).await;
        solve(&state).await;
        let with = open(&state, &root);
        assert_eq!(keep_it(&state).await.unwrap().locks, 1);
        assert!(ask(&state, &root).await.unchanged);
        // the same with a lock that was there and is gone
        unlock(&state, &btn).await;
        assert_eq!(keep_it(&state).await.unwrap().locks, 1);
        let reply = ask(&state, &root).await;
        assert_eq!(reply.differences, ["no locks, was 1"]);
        assert!(alike(&two(reply), &with));
        let reply = two(ask(&state, &btn).await);
        assert!(reply.locked && !open(&state, &btn).locked);

        // nobody knows what it was solved with: refused, and nothing is lost
        lock_unpoisoned(&state.kept.solved_with).take();
        assert_eq!(keep_it(&state).await.unwrap_err(), conflict(LOCKS_MOVED));
        assert!(status(State(state.clone())).await.0.is_some());
        solve(&state).await;
        assert_eq!(keep_it(&state).await.unwrap().locks, 0);
    }

    /// A solve that was stopped before it had played a new lock is not one
    /// with that lock.
    #[tokio::test]
    async fn a_lock_no_round_has_played_is_not_in_the_answer() {
        let state = Arc::new(AppState::default());
        build(&state, spot(IP, "50 100")).await;
        solve(&state).await;
        lock(&state, &[], vec![1.0, 0.0, 0.0]).await;
        let (solver, _) = crate::session_solver(&state).unwrap();
        state.kept.solve_starts();
        state.kept.settled(&Of::Two(solver));
        assert_eq!(keep_it(&state).await.unwrap_err(), conflict(LOCKS_MOVED));
    }

    #[tokio::test]
    async fn other_sizes_and_ranges_are_compared_and_named() {
        let state = Arc::new(AppState::default());
        build(&state, spot(IP, "50 100")).await;
        solve(&state).await;
        let before = open(&state, &[act(0)]);
        keep_it(&state).await.unwrap();
        build(&state, spot("AA-TT,AKs,KQs,QJs,76s,AKo,65s", "33 50")).await;
        // not solved yet: what is different is said already
        let reply = ask(&state, &[]).await;
        assert_eq!(
            reply.differences,
            ["river bets 33 50, was 50 100", "another range for BTN"]
        );
        assert_eq!(reply.why, "unsolved");
        assert!(reply.note.starts_with("Solve this spot"), "{}", reply.note);
        solve(&state).await;
        let reply = ask(&state, &[act(0)]).await;
        assert_eq!(reply.same, [Some(0), None, Some(1)]);
        assert!(alike(&two(reply), &before));
        // after the bet that only this solve has there is nothing
        let reply = ask(&state, &[act(0), act(1)]).await;
        assert!(
            reply.why == "missing" && reply.note.contains("no \"Bet 6.60 (33%)\" on the river"),
            "{}",
            reply.note
        );
        let reply = ask(&state, &[act(0), act(2)]).await;
        assert_eq!((reply.same.len(), two(reply).history.len()), (3, 3));
        // a path that leads nowhere is refused, not read
        let req = Json(AtRequest { path: vec![act(9)] });
        assert!(node(State(state.clone()), req).await.is_err());

        // another board has nothing in common
        let mut req = spot(IP, "50 100");
        req.board = "Ks8s4d2c7d".into();
        build(&state, req).await;
        let reply = ask(&state, &[]).await;
        assert_eq!(reply.why, "apart");
        assert_eq!(
            reply.note,
            "The kept solve is of another board, so there is nothing to compare."
        );
        assert!(reply.differences.is_empty());
    }

    fn game(board: &str) -> Game {
        let mut req = spot(IP, "50");
        req.board = board.into();
        let names = req.positions.clone();
        let locks = Locks {
            own: 0,
            model: false,
            print: 0,
        };
        Game::two(&req.to_spot_config().unwrap(), names, locks)
    }

    #[test]
    fn what_is_different_is_said_in_the_words_of_the_form() {
        let kept = game("Ks8s4d2c7h");
        assert!(differences(&game("Ks8s4d2c7h"), &kept).is_empty());
        let mut now = game("Ks8s4d2c7h");
        now.pot = 24.5;
        now.stacks = vec![120.0];
        now.menus[1][2].bet = solver::parse_sizes("33 75 a").unwrap();
        now.menus[0][2].raise.clear();
        // (a street that is not played any more says nothing)
        now.menus[0][0].bet.clear();
        now.rake = (0.05, 3.0);
        now.max_raises = 2;
        now.allin = (1.0, true);
        now.locks = Locks {
            own: 2,
            model: true,
            print: 7,
        };
        now.trust = Some(0.6);
        now.names = vec!["SB".into(), "BTN".into()];
        let said = differences(&now, &kept);
        assert_eq!(
            said,
            [
                "2 locks, was none",
                "with a player model (trust the read 60%), was without",
                "BTN's river bets 33 75 a, was 50",
                "SB's river raises none, was 3x",
                "pot 24.5, was 20",
                "stack 120, was 90",
                "rake 5% up to 3, was none",
                "max raises 2, was 10",
                "all-in threshold 100%, was 67%",
                "add all-in on, was off",
                "players SB and BTN, was BB and BTN",
            ]
        );
        // the dial says nothing where only one has a model
        now.trust = None;
        assert_eq!(
            differences(&now, &kept)[1],
            "with a player model, was without"
        );
        assert_eq!(
            differences(&kept, &now)[1],
            "without a player model, was with"
        );
        let dial = |trust| Game {
            trust,
            locks: Locks {
                own: 0,
                model: true,
                print: 7,
            },
            ..game("Ks8s4d2c7h")
        };
        assert_eq!(
            differences(&dial(Some(0.5)), &dial(None)),
            ["trust the read 50%, was 100%"]
        );
        // the same number of locks: the same ones, others, or not to tell
        let locks = |print| Locks {
            own: 1,
            model: false,
            print,
        };
        let with = |locks, pot| Game {
            locks,
            pot,
            ..game("Ks8s4d2c7h")
        };
        let kept = with(locks(1), 20.0);
        assert!(differences(&with(locks(1), 20.0), &kept).is_empty());
        assert_eq!(
            differences(&with(locks(2), 20.0), &kept),
            ["locks set differently"]
        );
        assert_eq!(
            differences(&with(locks(2), 30.0), &kept),
            ["maybe other locks", "pot 30, was 20"]
        );
    }

    #[test]
    fn a_side_game_is_told_apart() {
        let with = |gain: Option<f64>| Game {
            side_gains: gain.map(|g| vec![vec![g, -g], vec![-g, g]]),
            ..game("Ks8s4d2c7h")
        };
        let said = |now, kept| differences(&with(now), &with(kept));
        assert_eq!(said(Some(6.0), None), ["with a side game, was without"]);
        assert_eq!(said(None, Some(6.0)), ["without a side game, was with"]);
        assert_eq!(said(Some(6.0), Some(3.0)), ["other side game amounts"]);
        assert!(said(Some(6.0), Some(6.0)).is_empty() && said(None, None).is_empty());
        // and so is a prize for 7-2
        let prize = |gain: f64, suited| Game {
            seven_deuce: Some(SevenDeucePrize {
                gain,
                pay: 5.0,
                suited,
            }),
            ..game("Ks8s4d2c7h")
        };
        let now = prize(25.0, true);
        assert!(differences(&now, &prize(25.0, true)).is_empty());
        for other in [prize(20.0, true), prize(25.0, false)] {
            assert_eq!(differences(&now, &other), ["other side game amounts"]);
        }
        assert_eq!(differences(&now, &with(Some(6.0))), ["another side game"]);
        assert_eq!(
            differences(&now, &with(None)),
            ["with a side game, was without"]
        );
        assert_eq!(
            differences(&with(None), &now),
            ["without a side game, was with"]
        );
    }

    #[test]
    fn a_range_is_what_the_board_leaves_of_it() {
        let kept = game("Ks8s4d2c7h");
        let mut now = game("Ks8s4d2c7h");
        now.ranges[1] = "AA-TT,AKs,KQs,QJs,76s,AKo,KsKd".into(); // (KK is in it)
        assert!(differences(&now, &kept).is_empty());
        now.ranges[1] = "AA-TT,AKs,KQs,QJs,76s,AKo:0.5".into();
        assert_eq!(differences(&now, &kept), ["another range for BTN"]);
        now.ranges[0] = "AA".into();
        assert_eq!(differences(&now, &kept), ["another range for BB and BTN"]);
    }

    #[test]
    fn a_board_is_its_cards() {
        let kept = game("Ks8s4d2c7h");
        assert_eq!(no_match(&game("4d8sKs7h2c"), &kept), None);
        let why = |board| no_match(&game(board), &kept).unwrap();
        assert!(why("Ks8s4d2c7d").starts_with("The kept solve is of another board"));
        assert!(why("Ks8s4d2c")
            .starts_with("The kept solve starts on the river and this one on the turn"));
    }
}
