//! Save/load of preflop games: a JSON header line (config, iteration, seat
//! models, point locks) followed by the raw f32 regret and strategy-sum
//! arenas. The equity table is NOT stored â€” it is deterministic and
//! disk-cached separately; the tree is rebuilt from the config on load and
//! must produce identical arena sizes (the builder is deterministic).

use std::{
    collections::BTreeMap,
    io::{BufReader, BufWriter, Read, Write},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
    equity::{EquityTable, NUM_CLASSES},
    lock::{LockNote, Locks, PointLockKind},
    rnr::PfTrustReadout,
    PreflopConfig, PreflopSolver, SeatProfile, KIND_ACTION,
};

const MAGIC_LEGACY: &[u8] = b"GTOPREFLOP1\n";
// Older binaries must refuse coupled-deck arenas rather than reinterpret
// their regrets and strategy sums under the original product payoffs.
const MAGIC_COUPLED_DECK: &[u8] = b"GTOPREFLOP2\n";
const MAGIC_BALANCED: &[u8] = b"GTOPREFLOP4\n";
const MAGIC_STRADDLE: &[u8] = b"GTOPREFLOP3\n";
// Per-seat stacks change the tree and its payoffs; older binaries would drop
// the `stacks` field and rebuild an equal-stack game, so they must refuse.
// A superset of v4: model and realization are both required.
pub(super) const MAGIC_STACKS: &[u8] = b"GTOPREFLOP5\n";
// ICM payouts change every terminal's payoff; older binaries would drop the
// `icm` field and continue the arenas as a chip-EV game, so they must refuse.
// A superset of v5 (stacks may be equal or not).
pub(super) const MAGIC_ICM: &[u8] = b"GTOPREFLOP6\n";
// Sizes that follow the action (limpers, callers, position) change raise
// amounts but often not the tree's shape, so the arenas would still fit an
// older binary's rebuilt tree: it must refuse. A superset of v6 (ICM,
// unequal stacks and a straddle may each be present or not).
pub(super) const MAGIC_SIZING: &[u8] = b"GTOPREFLOP7\n";
// A big blind ante changes every payoff but not the tree's shape, so the
// arenas would fit an older binary's rebuilt tree: it would drop `bb_ante`
// and continue them as a game without it, so it must refuse. A superset of
// v7 (each earlier feature may be present or not).
pub(super) const MAGIC_BB_ANTE: &[u8] = b"GTOPREFLOP8\n";

// A straddle set-up beyond the single UTG straddle changes who acts when:
// an older binary would drop `straddle`, rebuild another tree and misread
// the arenas, so it must refuse. A superset of v8.
pub(super) const MAGIC_STRADDLE_SETUP: &[u8] = b"GTOPREFLOP9\n";
// A splash pot changes every payoff but not the tree's shape, so the arenas
// would fit an older binary's rebuilt tree: it would drop `splash` and
// continue them as a game without it, so it must refuse. Version 10: the
// magic stays twelve bytes, so the number is written "A". A superset of v9.
pub(super) const MAGIC_SPLASH: &[u8] = b"GTOPREFLOPA\n";
// The 3-bet rake rule changes preflop fold-win payoffs but not the tree's
// shape, so the arenas would fit an older binary's rebuilt tree: it would
// drop `rake_threebet` and continue them as a no-flop-no-drop game, so it
// must refuse. Version 11: the magic stays twelve bytes, so the number is
// written "B". A superset of v10 (each earlier feature may be present or not).
pub(super) const MAGIC_RAKE3BET: &[u8] = b"GTOPREFLOPB\n";
// The three-player leaf net changes the value of every flop three players
// see but not the tree's shape, so the arenas would fit an older binary's
// rebuilt tree: it would drop `leaf_net_3p` and continue them with those
// flops as check-downs, so it must refuse. Version 12, written "C". A
// superset of v11 (each earlier feature may be present or not).
pub(super) const MAGIC_LEAF3: &[u8] = b"GTOPREFLOPC\n";
// Bounties change every payoff of a tournament game but not the tree's shape,
// so the arenas would fit an older binary's rebuilt tree: it must refuse
// rather than continue them for the prizes alone. Version 13, written "D". A
// superset of v12 (each earlier feature may be present or not).
pub(super) const MAGIC_BOUNTIES: &[u8] = b"GTOPREFLOPD\n";
// The payout net changes the value of a tournament game's flops, again not
// the tree's shape: an older binary would drop `leaf_net_icm` and continue the
// game on the formula alone, so it must refuse. Version 14, written "E". A
// superset of v13 (each earlier feature may be present or not).
pub(super) const MAGIC_LEAF_ICM: &[u8] = b"GTOPREFLOPE\n";
// A side game (stand-up, squid) changes every payoff but not the tree's
// shape: an older binary would drop `side_game` and continue the arenas as a
// game without it, so it must refuse. Version 15, written "F", as in the
// original GTOpen: each opens the other's. A superset of v14 (each earlier
// feature may be present or not).
pub(super) const MAGIC_SIDE_GAME: &[u8] = b"GTOPREFLOPF\n";
// With "trust the read" on, the hero solves against his reads mixed with free
// types that learn, and their tables end the file: an older binary would drop
// both and go on with his numbers against the reads alone, so it must refuse.
// Version 16, written "G", as in the original GTOpen: each opens the other's.
// A superset of v15 (each earlier feature may be present or not).
pub(super) const MAGIC_TRUST: &[u8] = b"GTOPREFLOPG\n";
// The same as the versions from 1.118.4 to 1.122.1 of this fork wrote it, the
// second one of a game with a side game.
const MAGIC_TRUST_BEFORE: &[u8] = b"GTOPREFLOPT\n";
const MAGIC_TRUST_SIDE_GAME_BEFORE: &[u8] = b"GTOPREFLOPU\n";
// Seats without a cold call have a smaller tree: an older binary would drop
// `no_cold_call_seats`, rebuild the whole one and misread the arenas, so it
// must refuse. Version 17, written "H", as in the original GTOpen: each opens
// the other's. A superset of v16 (each earlier feature may be present or not).
pub(super) const MAGIC_COLD_CALLS: &[u8] = b"GTOPREFLOPH\n";
// So have seats that may not limp (`no_limp_seats`). Version 18, written "I",
// as in the original GTOpen. A superset of v17 (each earlier feature may be
// present or not).
pub(super) const MAGIC_LIMPS: &[u8] = b"GTOPREFLOPI\n";
// Folded players' cards (`folded_cards`) change what every hand is worth: an
// older binary would drop them and go on solving another game, so it must
// refuse. Version 19, written "J", as in the original GTOpen. A superset of
// v18 (each earlier feature may be present or not).
pub(super) const MAGIC_FOLDED_CARDS: &[u8] = b"GTOPREFLOPJ\n";

fn legacy_multiway_equity_model() -> String {
    "legacy_product".into()
}

#[derive(Serialize, Deserialize)]
struct Header {
    config: PreflopConfig,
    /// Old arenas must continue with the payoff model that generated them.
    #[serde(default = "legacy_multiway_equity_model")]
    multiway_equity_model: String,
    iteration: u32,
    seat_frozen: Vec<bool>,
    seat_profiles: Vec<Option<SeatProfile>>,
    point_locks: Vec<(u32, Vec<f32>)>,
    /// Hero-mode state (defaulted so pre-2026-07-16 saves keep loading).
    #[serde(default)]
    hero: Option<usize>,
    #[serde(default)]
    pre_hero_frozen: Option<Vec<bool>>,
    /// (hero seat, table iteration) when the hero's pre-hero arena blocks
    /// follow the arenas in the file (defaulted: older saves have none, and
    /// older readers simply never read past the arenas).
    #[serde(default)]
    hero_backup: Option<(usize, u32)>,
    /// How each point lock was made (defaulted: older saves do not say, and
    /// older readers play the locks all the same).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lock_notes: Vec<(u32, LockNote)>,
    /// The hands set one by one, in the original GTOpen's words: all it says
    /// about a lock. Read where a lock has no note.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    point_hands: BTreeMap<u32, Vec<usize>>,
    /// Whether the locks changed since the last solve: of the hero or the
    /// table on screen, and of the table behind hero mode (`locks_moved_behind`
    /// in the versions from 1.115.2 to 1.118.0 of this fork).
    #[serde(default, skip_serializing_if = "Moved::is_no")]
    locks_moved: Moved,
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        alias = "locks_moved_behind"
    )]
    table_locks_moved: bool,
    /// Where they did, the locks that solve was made with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    learned_locks: Option<LockList>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    learned_locks_behind: Option<LockList>,
    /// The last accuracy check of the solve, when it was taken on what is
    /// saved (older saves have none, older readers skip it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    measured: Option<Measured>,
    /// Split pots of all-ins count apart in this game, also without bounties.
    /// Versions before that priced them as half a win and half a loss: a save
    /// that does not say so keeps its strategies, but what was measured on
    /// them says nothing about the prices of today.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    split_pots: bool,
    /// Flops where somebody is all in and two others play on have the rate of
    /// two in this game. Before 1.129.0 they had that of three (`stack_off_3p`),
    /// so for a save that does not say so the same holds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    short_all_ins: bool,
    /// The "trust the read" dial, also where it waits for a hero or a read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trust: Option<SavedTrust>,
    /// The seats whose free types' tables end the file. Not before the first
    /// round with the dial: they are made from the seats' tables then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    free_seats: Option<Vec<usize>>,
}

/// The level of the dial. The versions from 1.118.4 to 1.122.1 of this fork
/// wrote with it whether the free types' tables end the file.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
enum SavedTrust {
    Level(f32),
    Before { level: f32, free: bool },
}

impl SavedTrust {
    fn level(self) -> f32 {
        match self {
            SavedTrust::Level(level) | SavedTrust::Before { level, .. } => level,
        }
    }
}

/// What the last accuracy check of a solve found. A save keeps it, so a game
/// that was stopped early still says so when it is opened again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// The round it was taken at.
    pub iteration: u32,
    /// What each seat could still gain, and what a held one loses (bb).
    pub gaps: Vec<f64>,
    /// The sum over the seats that still learn.
    pub gap_total: f64,
    pub evs: Vec<f64>,
    pub target_gap: Option<f64>,
    /// Why the solve ended ("target_reached", "iteration_limit", "stopped").
    pub stop_reason: String,
    /// What the "trust the read" dial bought and cost the hero, where it is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<PfTrustReadout>,
}

impl Measured {
    /// Whether it says something about this game as it is.
    fn fits(&self, s: &PreflopSolver) -> bool {
        self.iteration == s.iteration
            && !s.locks_moved()
            && self.gaps.len() == s.n
            && (self.evs.is_empty() || self.evs.len() == s.n)
            && (self.gaps.iter().chain(&self.evs)).all(|x| x.is_finite())
            && self.gap_total.is_finite()
            && self.trust.as_ref().is_none_or(|t| {
                let evs = [
                    t.hero_ev_vs_read,
                    t.hero_ev_vs_mixture,
                    t.hero_ev_vs_adapting,
                ];
                // (the level as the dial has it: a long number may come back
                // from the file with another last digit)
                s.rnr_active() == Some((t.trust as f32, t.hero))
                    && s.trust_seats() == t.seats
                    && evs.iter().all(|x| x.is_finite())
            })
    }
}

type LockList = Vec<(u32, Vec<f32>)>;

/// `Header::locks_moved`: yes or no. The versions from 1.94 to 1.115.1 of this
/// fork wrote both answers as a pair here.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Moved {
    Here(bool),
    HereAndBehind(bool, bool),
}

impl Default for Moved {
    fn default() -> Self {
        Moved::Here(false)
    }
}

impl Moved {
    fn is_no(&self) -> bool {
        *self == Self::default()
    }
}

fn write_slice(w: &mut BufWriter<std::fs::File>, slice: &[f32]) -> Result<(), String> {
    w.write_all(&(slice.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    // f32 slice as raw little-endian bytes (same convention as postflop saves)
    let bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(slice.as_ptr() as *const u8, slice.len() * 4) };
    w.write_all(bytes).map_err(|e| e.to_string())
}

fn read_slice(r: &mut BufReader<std::fs::File>, into: &mut [f32]) -> Result<(), String> {
    let mut lenb = [0u8; 8];
    r.read_exact(&mut lenb).map_err(|e| e.to_string())?;
    let len = u64::from_le_bytes(lenb) as usize;
    if len != into.len() {
        return Err(format!(
            "arena size mismatch: file has {len} entries, rebuilt tree needs {}",
            into.len()
        ));
    }
    let bytes: &mut [u8] =
        unsafe { std::slice::from_raw_parts_mut(into.as_mut_ptr() as *mut u8, len * 4) };
    r.read_exact(bytes).map_err(|e| e.to_string())
}

/// Strategy sums: no share of a hand is less than nothing, and none is without
/// end. (One that is would show as a strategy, and stay in every later round.)
fn read_sums(r: &mut BufReader<std::fs::File>, into: &mut [f32]) -> Result<(), String> {
    read_slice(r, into)?;
    match into.iter().all(|x| x.is_finite() && *x >= 0.0) {
        true => Ok(()),
        false => Err("this save is damaged: its strategies are no numbers of a strategy".into()),
    }
}

/// Validate a header's session state against the rebuilt tree BEFORE any of
/// it is installed (the preflop mirror of postflop's `validate_locks`,
/// save.rs). Every consumer of `point_locks` assumes the exact shape â€” the
/// traversal `copy_from_slice`s a forced sigma into an
/// `actions.len() x NUM_CLASSES` buffer and `average_strategy` returns it
/// as one â€” so a malformed entry that reached a live solver would panic at
/// the first query or solve step, under the server's session mutex.
///
/// `dial` is whether the format says that the trust dial shapes the solve, or
/// None where it leaves that open.
fn validate_header(s: &PreflopSolver, header: &Header, dial: Option<bool>) -> Result<(), String> {
    super::validate_profiles(&header.seat_profiles)?;
    if header.seat_frozen.len() != s.n || header.seat_profiles.len() != s.n {
        return Err("save is inconsistent (seat count mismatch)".to_string());
    }
    if let Some(h) = header.hero
        && h >= s.n
    {
        return Err(format!(
            "save is inconsistent (hero seat {h}, but the game has {} seats)",
            s.n
        ));
    }
    if let Some((seat, _)) = header.hero_backup
        && (seat >= s.n || header.hero != Some(seat))
    {
        return Err(format!(
            "save is inconsistent (hero backup for seat {seat}, hero is {:?})",
            header.hero
        ));
    }
    if let Some(f) = &header.pre_hero_frozen
        && f.len() != s.n
    {
        return Err(format!(
            "save is inconsistent (pre-hero frozen flags have {} entries for {} seats)",
            f.len(),
            s.n
        ));
    }
    let level = header.trust.map(SavedTrust::level);
    if let Some(level) = level
        && !(0.0..=1.0).contains(&level)
    {
        return Err(format!("save is inconsistent (a trust level of {level})"));
    }
    let ruled: Vec<usize> = (0..s.n)
        .filter(|&i| header.hero != Some(i) && header.seat_profiles[i].is_some())
        .collect();
    let acts = level.is_some() && header.hero.is_some() && !ruled.is_empty();
    if dial.is_some_and(|dial| acts != dial) {
        return Err(
            "saves of a game with the trust dial require the format for it and its level".into(),
        );
    }
    if let Some(seats) = &header.free_seats
        && (!acts || *seats != ruled)
    {
        return Err(format!(
            "save is inconsistent (free types for the seats {seats:?}, and reads for {ruled:?})"
        ));
    }
    for (idx, sigma) in &header.point_locks {
        let node = s.nodes.get(*idx as usize).ok_or_else(|| {
            format!(
                "point lock at node {idx}: index out of range (tree has {} nodes)",
                s.nodes.len()
            )
        })?;
        if node.kind != KIND_ACTION {
            return Err(format!("point lock at node {idx}: not an action node"));
        }
        let na = node.actions.len();
        if sigma.len() != na * NUM_CLASSES {
            return Err(format!(
                "point lock at node {idx}: sigma has {} entries, expected {na} actions x {NUM_CLASSES} classes = {}",
                sigma.len(),
                na * NUM_CLASSES
            ));
        }
        if let Some(v) = sigma.iter().find(|v| !v.is_finite() || **v < 0.0) {
            return Err(format!(
                "point lock at node {idx}: invalid frequency {v} (must be finite and >= 0)"
            ));
        }
        for h in 0..NUM_CLASSES {
            let sum: f64 = (0..na).map(|a| sigma[a * NUM_CLASSES + h] as f64).sum();
            if (sum - 1.0).abs() > 1e-2 {
                return Err(format!(
                    "point lock at node {idx}: class {} frequencies sum to {sum} (expected 1.0)",
                    super::equity::class_label(h)
                ));
            }
        }
    }
    for (idx, note) in &header.lock_notes {
        let lock = header.point_locks.iter().find(|(node, _)| node == idx);
        let fits = lock.is_some_and(|(_, sigma)| {
            (note.asked.is_empty() || note.asked.len() * NUM_CLASSES == sigma.len())
                && note.hands.iter().all(|h| *h < NUM_CLASSES)
                && note.guessed.iter().all(|a| *a < sigma.len() / NUM_CLASSES)
        });
        if !fits {
            return Err(format!(
                "point lock at node {idx}: what the save says about it does not fit it"
            ));
        }
    }
    for (idx, hands) in &header.point_hands {
        let locked = header.point_locks.iter().any(|(node, _)| node == idx);
        if !locked || hands.iter().any(|h| *h >= NUM_CLASSES) {
            return Err(format!(
                "point lock at node {idx}: the hands the save names do not fit it"
            ));
        }
    }
    Ok(())
}

fn sorted<T>(rows: impl Iterator<Item = (u32, T)>) -> Vec<(u32, T)> {
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|(node, _)| *node);
    rows
}

impl PreflopSolver {
    pub fn save_game(&self, path: &str) -> Result<(), String> {
        self.save_measured(path, None)
    }

    /// Saves the game with the last accuracy check of its solve. One that was
    /// taken at another round, or at another level of trust, is left out.
    pub fn save_measured(&self, path: &str, measured: Option<Measured>) -> Result<(), String> {
        let measured = measured.filter(|m| m.fits(self));
        // Stage into `{path}.tmp`, then rename over the destination (the
        // idiom the server's report writer uses): creating the destination
        // directly truncates the previous valid save BEFORE the new bytes
        // exist, so disk-full or a kill mid-write destroyed the only copy.
        let tmp = format!("{path}.tmp");
        let res = self
            .write_game(&tmp, measured)
            .and_then(|()| std::fs::rename(&tmp, path).map_err(|e| e.to_string()));
        if res.is_err() {
            std::fs::remove_file(&tmp).ok();
        }
        res
    }

    /// Everything a save holds beside its tables, with the lists sorted, so the
    /// same game always gives the same text.
    fn header(&self, measured: Option<Measured>) -> Header {
        // of the table behind hero mode, where its locks were others
        let behind = self
            .hero_backup
            .as_ref()
            .map(|b| &b.learned)
            .filter(|l| l.as_ref() != Some(&self.point_locks));
        let list = |locks: &Locks| sorted(locks.iter().map(|(k, v)| (*k, v.clone())));
        let mut point_hands = BTreeMap::new();
        for (node, note) in &self.lock_book.notes {
            let mut hands = note.hands.clone();
            hands.sort_unstable();
            hands.dedup();
            if !hands.is_empty() {
                point_hands.insert(*node, hands);
            }
        }
        Header {
            config: self.cfg.clone(),
            multiway_equity_model: self.multiway_equity_model().into(),
            iteration: self.iteration,
            seat_frozen: self.seat_frozen.clone(),
            seat_profiles: self.seat_profiles.clone(),
            point_locks: list(&self.point_locks),
            hero: self.hero,
            pre_hero_frozen: self.pre_hero_frozen.clone(),
            hero_backup: self.hero_backup_meta(),
            lock_notes: sorted(self.lock_book.notes.iter().map(|(k, v)| (*k, v.clone()))),
            point_hands,
            locks_moved: Moved::Here(self.locks_moved()),
            table_locks_moved: behind.is_some(),
            learned_locks: self
                .locks_moved()
                .then(|| self.learned_locks().map(list))
                .flatten(),
            learned_locks_behind: behind.and_then(|b| b.as_ref().map(list)),
            measured,
            trust: self.trust().map(SavedTrust::Level),
            free_seats: self.free_types().map(|free| free.seats.clone()),
            split_pots: self.split_pots_count(),
            short_all_ins: self.short_all_ins_count(),
        }
    }

    /// One number for what a save of this game holds beside its tables. It
    /// moves with every round, lock, player model and hero seat. Two equal
    /// numbers mean that the game is still the one that was saved, as long as
    /// no solve ran in between: that can end at the same round with other
    /// tables. Only for comparing within one run of the program.
    pub fn save_mark(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        serde_json::to_string(&self.header(None))
            .unwrap_or_default()
            .hash(&mut hasher);
        hasher.finish()
    }

    fn write_game(&self, path: &str, measured: Option<Measured>) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut w = BufWriter::new(file);
        let magic = if self.cfg.folded_cards {
            MAGIC_FOLDED_CARDS
        } else if !self.cfg.no_limp_seats.is_empty() {
            MAGIC_LIMPS
        } else if !self.cfg.no_cold_call_seats.is_empty() {
            MAGIC_COLD_CALLS
        } else if self.rnr_active().is_some() {
            MAGIC_TRUST
        } else if self.cfg.side_game.is_some() {
            MAGIC_SIDE_GAME
        } else if self.cfg.leaf_net_icm.is_some() {
            MAGIC_LEAF_ICM
        } else if self.cfg.has_bounties() {
            MAGIC_BOUNTIES
        } else if self.cfg.leaf_net_3p.is_some() {
            MAGIC_LEAF3
        } else if self.cfg.rake_threebet {
            MAGIC_RAKE3BET
        } else if self.cfg.splash != 0.0 {
            MAGIC_SPLASH
        } else if self.cfg.straddle.is_some() {
            MAGIC_STRADDLE_SETUP
        } else if self.cfg.bb_ante != 0.0 {
            MAGIC_BB_ANTE
        } else if self.cfg.situational_sizing() {
            MAGIC_SIZING
        } else if self.cfg.icm.is_some() {
            MAGIC_ICM
        } else if self.cfg.unequal_stacks() {
            MAGIC_STACKS
        } else if super::balanced_family(&self.cfg.realization)
            || self.cfg.fourbet_mults.is_some()
            || self.cfg.fourbet_mults_by_seat.is_some()
        {
            MAGIC_BALANCED
        } else if self.cfg.utg_straddle {
            MAGIC_STRADDLE
        } else if self.multiway_equity_model() == "legacy_product" {
            MAGIC_LEGACY
        } else {
            MAGIC_COUPLED_DECK
        };
        w.write_all(magic).map_err(|e| e.to_string())?;
        let hjson = serde_json::to_string(&self.header(measured)).map_err(|e| e.to_string())?;
        w.write_all(hjson.as_bytes()).map_err(|e| e.to_string())?;
        w.write_all(b"\n").map_err(|e| e.to_string())?;
        // SAFETY: callers hold exclusive access (the server serializes solver
        // use through a mutex); no traversal mutates the arenas while we read
        unsafe {
            write_slice(&mut w, self.regrets.slice())?;
            write_slice(&mut w, self.strat_sum.slice())?;
        }
        if let Some(b) = &self.hero_backup {
            write_slice(&mut w, &b.regrets)?;
            write_slice(&mut w, &b.sums)?;
        }
        if let Some(f) = self.free_types() {
            // SAFETY: as above
            unsafe {
                write_slice(&mut w, f.regrets.slice())?;
                write_slice(&mut w, f.strat.slice())?;
            }
        }
        w.flush().map_err(|e| e.to_string())?;
        // the data must be durable before the rename unlinks the old save
        w.get_ref().sync_all().map_err(|e| e.to_string())
    }

    pub fn load_game(path: &str, eq: Arc<EquityTable>) -> Result<PreflopSolver, String> {
        Self::load_measured(path, eq).map(|(s, _)| s)
    }

    /// A saved game, and the accuracy check it was saved with.
    pub fn load_measured(
        path: &str,
        eq: Arc<EquityTable>,
    ) -> Result<(PreflopSolver, Option<Measured>), String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut r = BufReader::new(file);
        let mut magic = [0u8; 12];
        r.read_exact(&mut magic).map_err(|e| e.to_string())?;
        if magic != MAGIC_LEGACY
            && magic != MAGIC_COUPLED_DECK
            && magic != MAGIC_STRADDLE
            && magic != MAGIC_BALANCED
            && magic != MAGIC_STACKS
            && magic != MAGIC_ICM
            && magic != MAGIC_SIZING
            && magic != MAGIC_BB_ANTE
            && magic != MAGIC_STRADDLE_SETUP
            && magic != MAGIC_SPLASH
            && magic != MAGIC_RAKE3BET
            && magic != MAGIC_LEAF3
            && magic != MAGIC_BOUNTIES
            && magic != MAGIC_LEAF_ICM
            && magic != MAGIC_SIDE_GAME
            && magic != MAGIC_TRUST
            && magic != MAGIC_TRUST_BEFORE
            && magic != MAGIC_TRUST_SIDE_GAME_BEFORE
            && magic != MAGIC_COLD_CALLS
            && magic != MAGIC_LIMPS
            && magic != MAGIC_FOLDED_CARDS
        {
            return Err("not a preflop game save".to_string());
        }
        let folded_cards = magic == MAGIC_FOLDED_CARDS;
        // from v19 on limps are off for some seats or not, like the rest
        let limps = magic == MAGIC_LIMPS || folded_cards;
        // from v18 on cold calls are off or not, like the rest
        let cold_calls = magic == MAGIC_COLD_CALLS || limps;
        // from v16 on a side game is present or not, like the rest, and from
        // v17 on so is the trust dial
        let side_game_open = magic == MAGIC_TRUST || cold_calls;
        let side_game = magic == MAGIC_SIDE_GAME || magic == MAGIC_TRUST_SIDE_GAME_BEFORE;
        let trust = magic == MAGIC_TRUST
            || magic == MAGIC_TRUST_BEFORE
            || magic == MAGIC_TRUST_SIDE_GAME_BEFORE;
        // with a side game, the trust dial or a format after them the payout net
        // is present or not, like the rest
        let leaf_icm = magic == MAGIC_LEAF_ICM || trust || side_game || cold_calls;
        // from v14 on bounties are present or not, like the rest
        let bounties = magic == MAGIC_BOUNTIES || leaf_icm;
        // from v13 on the three-player net is present or not, like the rest
        let leaf3 = magic == MAGIC_LEAF3 || bounties;
        // from v12 on the 3-bet rake rule is present or not, like the rest
        let rake_threebet = magic == MAGIC_RAKE3BET || leaf3;
        let splash = magic == MAGIC_SPLASH || rake_threebet;
        // from v10 on a straddle set-up is present or not, like the rest
        let setup = magic == MAGIC_STRADDLE_SETUP;
        // from v9 on a big blind ante is present or not, like the rest
        let bb_ante = magic == MAGIC_BB_ANTE || setup || splash;
        // from v7 on, the earlier features are each present or not
        let sizing = magic == MAGIC_SIZING || bb_ante;
        let mut line = Vec::new();
        loop {
            let mut b = [0u8; 1];
            r.read_exact(&mut b).map_err(|e| e.to_string())?;
            if b[0] == b'\n' {
                break;
            }
            line.push(b[0]);
        }
        // V1 predates explicit model provenance; V2 must never silently
        // substitute that default when its required provenance is missing.
        let raw_header: serde_json::Value =
            serde_json::from_slice(&line).map_err(|e| e.to_string())?;
        if (magic == MAGIC_COUPLED_DECK
            || magic == MAGIC_STRADDLE
            || magic == MAGIC_BALANCED
            || magic == MAGIC_STACKS
            || magic == MAGIC_ICM
            || sizing)
            && raw_header.get("multiway_equity_model").is_none()
        {
            return Err("preflop v2 save is missing its multiway equity model".into());
        }
        if (magic == MAGIC_BALANCED || magic == MAGIC_STACKS || magic == MAGIC_ICM || sizing)
            && raw_header
                .get("config")
                .and_then(|c| c.get("realization"))
                .is_none()
        {
            return Err("preflop v4 save is missing its heads-up realization model".into());
        }
        let header: Header = serde_json::from_value(raw_header).map_err(|e| e.to_string())?;
        if folded_cards != header.config.folded_cards {
            return Err(
                "saves of a game that counts folded cards require preflop v19 format and its setting"
                    .into(),
            );
        }
        if !folded_cards && limps == header.config.no_limp_seats.is_empty() {
            return Err(
                "saves of a game with limps off for some seats require preflop v18 format and those seats"
                    .into(),
            );
        }
        if !limps && cold_calls == header.config.no_cold_call_seats.is_empty() {
            return Err(
                "saves of a game with cold calls off require preflop v17 format and its seats"
                    .into(),
            );
        }
        if !side_game_open && side_game != header.config.side_game.is_some() {
            return Err(
                "saves of a game with a side game require preflop v15 format and its settings"
                    .into(),
            );
        }
        if !trust && !side_game && !cold_calls && leaf_icm != header.config.leaf_net_icm.is_some() {
            return Err(
                "saves of a game with the payout net require preflop v14 format and the net's name"
                    .into(),
            );
        }
        if !leaf_icm && bounties != header.config.has_bounties() {
            return Err("saves of a game with bounties require preflop v13 format and them".into());
        }
        if !bounties && leaf3 != header.config.leaf_net_3p.is_some() {
            return Err(
                "saves of a game with the three-player leaf net require preflop v12 format and the net's name".into(),
            );
        }
        if !leaf3 && rake_threebet != header.config.rake_threebet {
            return Err(
                "3-bet rake saves require preflop v11 format and their rake setting".into(),
            );
        }
        if !rake_threebet && splash != (header.config.splash != 0.0) {
            return Err("splash pot saves require preflop v10 format and their splash".into());
        }
        if !rake_threebet && !splash && setup != header.config.straddle.is_some() {
            return Err("straddle set-ups require preflop v9 format and their settings".into());
        }
        if !rake_threebet && !setup && !splash && bb_ante != (header.config.bb_ante != 0.0) {
            return Err("big blind ante saves require preflop v8 format and their ante".into());
        }
        if !bb_ante && sizing != header.config.situational_sizing() {
            return Err(
                "action-dependent raise sizes require preflop v7 format and their settings".into(),
            );
        }
        if !sizing && (magic == MAGIC_ICM) != header.config.icm.is_some() {
            return Err("ICM saves require preflop v6 format and their payouts".into());
        }
        if !sizing
            && magic != MAGIC_ICM
            && (magic == MAGIC_STACKS) != header.config.unequal_stacks()
        {
            return Err(
                "unequal-stack saves require preflop v5 format and their per-seat stacks".into(),
            );
        }
        if !sizing
            && magic != MAGIC_BALANCED
            && magic != MAGIC_STACKS
            && magic != MAGIC_ICM
            && (magic == MAGIC_STRADDLE) != header.config.utg_straddle
        {
            return Err(
                "UTG straddle saves require preflop v3 format and explicit straddle metadata"
                    .into(),
            );
        }
        let mut s = PreflopSolver::new(header.config.clone(), eq)?;
        s.set_multiway_equity_model(&header.multiway_equity_model)?;
        // Refuse malformed session state here, while nothing depends on it:
        // installed unchecked it would panic at the first query instead.
        validate_header(&s, &header, (!cold_calls).then_some(trust))?;
        // SAFETY: `s` is exclusively ours; nothing else touches its arenas
        unsafe {
            read_slice(&mut r, s.regrets.slice_mut())?;
            read_sums(&mut r, s.strat_sum.slice_mut())?;
        }
        s.iteration = header.iteration;
        s.seat_frozen = header.seat_frozen;
        s.seat_profiles = header.seat_profiles;
        s.point_locks = header.point_locks.into_iter().collect();
        s.lock_book.notes = header.lock_notes.into_iter().collect();
        for (node, hands) in header.point_hands {
            s.lock_book.notes.entry(node).or_insert(LockNote {
                kind: PointLockKind::Hands,
                hands,
                ..Default::default()
            });
        }
        let locks = s.point_locks.clone();
        let learned = |moved: bool, with: Option<LockList>| match moved {
            false => Some(locks.clone()),
            true => with.map(|l| l.into_iter().collect()),
        };
        let (moved, moved_behind) = match header.locks_moved {
            Moved::Here(moved) => (moved, header.table_locks_moved),
            Moved::HereAndBehind(moved, behind) => (moved, behind),
        };
        s.set_learned_locks(learned(moved, header.learned_locks));
        s.hero = header.hero;
        s.pre_hero_frozen = header.pre_hero_frozen;
        if let Some((seat, iteration)) = header.hero_backup {
            let total: usize = s.seat_blocks(seat).iter().map(|b| b.1).sum();
            let mut regrets = vec![0f32; total];
            let mut sums = vec![0f32; total];
            read_slice(&mut r, &mut regrets)?;
            read_sums(&mut r, &mut sums)?;
            s.set_hero_backup(Some(super::HeroBackup {
                seat,
                iteration,
                regrets,
                sums,
                learned: learned(moved_behind, header.learned_locks_behind),
            }));
        }
        s.trust = header.trust.map(SavedTrust::level);
        let free = match header.trust {
            Some(SavedTrust::Before { free, .. }) => free,
            _ => header.free_seats.is_some(),
        };
        if free {
            // the rooms for the tables, which are read into them
            s.sync_pf_free();
            let free = s.pf_free.as_deref().expect("the dial shapes the solve");
            // SAFETY: as above
            unsafe {
                read_slice(&mut r, free.regrets.slice_mut())?;
                read_sums(&mut r, free.strat.slice_mut())?;
            }
        }
        // The learned correction is not saved: recompute it from the loaded
        // averages. A solve measures against exactly these values and is
        // left priced with them when it ends (leaf_settle), so the loaded
        // game shows the EVs and the gap the solve reported.
        if s.iteration > 0 {
            s.refresh_leaf_values();
            s.refresh_leaf3_values();
        }
        // (with bounties they always counted)
        let splits = header.split_pots || s.cfg.has_bounties() || !s.split_pots_count();
        let priced_alike = splits && (header.short_all_ins || !s.short_all_ins_count());
        let measured = header.measured.filter(|m| priced_alike && m.fits(&s));
        Ok((s, measured))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use super::*;
    use crate::query::LockMode;

    fn fixture() -> PreflopSolver {
        static EQ: OnceLock<Arc<EquityTable>> = OnceLock::new();
        let cfg = PreflopConfig {
            bb_ante: 0.0,
            splash: 0.0,
            side_game: None,
            leaf_net: None,
            leaf_net_3p: None,
            leaf_net_icm: None,
            card_removal: false,
            folded_cards: false,
            limper_extra: 0.0,
            caller_extra: 0.0,
            raise_mults_oop: None,
            fourbet_mults_oop: None,
            utg_straddle: false,
            straddle: None,
            positions: vec!["BTN".into(), "SB".into(), "BB".into()],
            stack: 2.0,
            stacks: None,
            posts: vec![0.0, 0.5, 1.0],
            ante: 0.0,
            limp: false,
            open_raises: vec![],
            raise_mults: vec![],
            max_raises: 1,
            add_allin: true,
            allin_threshold: 0.85,
            rake_pct: 0.0,
            rake_cap: 0.0,
            no_flop_no_drop: true,
            rake_threebet: false,
            realization: "raw".into(),
            call_only_seats: vec![],
            no_cold_call_seats: vec![],
            no_limp_seats: vec![],
            open_raises_by_seat: None,
            fourbet_mults: None,
            fourbet_mults_by_seat: None,
            raise_mults_by_seat: None,
            icm: None,
        };
        PreflopSolver::new(
            cfg,
            EQ.get_or_init(|| Arc::new(EquityTable::build(8))).clone(),
        )
        .unwrap()
    }

    /// A game is the one in its file until something of it changes.
    #[test]
    fn a_saved_game_is_known_until_it_changes() {
        let dir = std::env::temp_dir().join(format!("gtopen-save-mark-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("game.gtop");
        let mut s = fixture();
        for _ in 0..3 {
            s.iterate();
        }
        let saved = s.save_mark();
        s.save_game(file.to_str().unwrap()).unwrap();
        assert_eq!(s.save_mark(), saved);
        let opened = PreflopSolver::load_game(file.to_str().unwrap(), s.eq.clone()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(opened.save_mark(), saved);
        // a hero seat and back again: his table was started over
        s.set_hero(Some(0)).unwrap();
        assert_ne!(s.save_mark(), saved);
        // a lock, a round
        let mut s = opened;
        let jams = super::super::BucketPolicy {
            call: vec![0.0; super::super::equity::NUM_CLASSES],
            raise: vec![0.0; super::super::equity::NUM_CLASSES],
            jam: vec![1.0; super::super::equity::NUM_CLASSES],
            raise_size: "min".into(),
            raise_sizes: vec![],
            raise_multiples: vec![],
        };
        s.lock_point(&[], Some(jams)).unwrap();
        let locked = s.save_mark();
        assert_ne!(locked, saved);
        s.iterate();
        assert_ne!(s.save_mark(), locked);
    }

    fn rewrite_model(path: &str, model: Option<&str>) {
        let bytes = std::fs::read(path).unwrap();
        let start = MAGIC_LEGACY.len();
        let end = start + bytes[start..].iter().position(|&b| b == b'\n').unwrap();
        let mut header: serde_json::Value = serde_json::from_slice(&bytes[start..end]).unwrap();
        if let Some(model) = model {
            header["multiway_equity_model"] = model.into();
        } else {
            header
                .as_object_mut()
                .unwrap()
                .remove("multiway_equity_model");
        }
        let mut out = bytes[..start].to_vec();
        out.extend(serde_json::to_vec(&header).unwrap());
        out.extend_from_slice(&bytes[end..]);
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn a_save_keeps_the_accuracy_it_was_measured_at() {
        let mut s = fixture();
        (0..20).for_each(|_| s.iterate());
        let path =
            std::env::temp_dir().join(format!("gtopen-measured-{}.gtop", std::process::id()));
        let path = path.to_str().unwrap();
        let found = Measured {
            iteration: 20,
            gaps: vec![0.25, 0.1, 0.05],
            gap_total: 0.4,
            evs: vec![-0.1, 0.0, 0.1],
            target_gap: Some(0.005),
            stop_reason: "stopped".into(),
            trust: None,
        };
        let back = |s: &PreflopSolver, m: Measured| {
            s.save_measured(path, Some(m)).unwrap();
            let (loaded, m) = PreflopSolver::load_measured(path, s.eq.clone()).unwrap();
            assert_eq!(loaded.iteration, s.iteration);
            m
        };
        assert_eq!(back(&s, found.clone()), Some(found.clone()));
        // what was measured before the last rounds, or cannot be, is left out
        for wrong in [
            Measured {
                iteration: 10,
                ..found.clone()
            },
            Measured {
                gaps: vec![0.4],
                ..found.clone()
            },
            Measured {
                evs: vec![f64::NAN; 3],
                ..found.clone()
            },
        ] {
            assert_eq!(back(&s, wrong), None);
        }
        // a save made without one says nothing
        s.save_game(path).unwrap();
        assert_eq!(
            PreflopSolver::load_measured(path, s.eq.clone()).unwrap().1,
            None
        );
        // nor one with a lock the table has not adjusted to
        let freqs = vec![1.0; s.nodes[0].actions.len()];
        s.lock_spot(&[], &LockMode::Range { freqs }).unwrap();
        assert_eq!(back(&s, found.clone()), None);
        s.restart_after_locks();
        s.iterate();
        let found = Measured {
            iteration: s.iteration,
            ..found
        };
        assert_eq!(back(&s, found.clone()), Some(found));
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn multiway_save_preserves_version_and_old_arenas() {
        let mut original = fixture();
        let path =
            std::env::temp_dir().join(format!("gtopen-multiway-save-{}.gtop", std::process::id()));
        let path = path.to_str().unwrap();
        for model in ["coupled_deck_v1", "legacy_product"] {
            original.iteration = 0;
            unsafe {
                original.regrets.slice_mut().fill(0.0);
                original.strat_sum.slice_mut().fill(0.0);
            }
            original.set_multiway_equity_model(model).unwrap();
            original.iteration = 37;
            unsafe {
                original.regrets.slice_mut()[0] = 1.25;
                original.strat_sum.slice_mut()[0] = 3.75;
            }
            original.save_game(path).unwrap();
            let saved = std::fs::read(path).unwrap();
            let expected_magic = if model == "legacy_product" {
                MAGIC_LEGACY
            } else {
                MAGIC_COUPLED_DECK
            };
            assert_eq!(&saved[..expected_magic.len()], expected_magic);
            let loaded = PreflopSolver::load_game(path, original.eq.clone()).unwrap();
            assert_eq!(loaded.multiway_equity_model(), model);
            assert_eq!(loaded.iteration, 37);
            unsafe {
                assert_eq!(loaded.regrets.slice(), original.regrets.slice());
                assert_eq!(loaded.strat_sum.slice(), original.strat_sum.slice());
            }
            if model == "coupled_deck_v1" {
                rewrite_model(path, None);
                assert!(PreflopSolver::load_game(path, original.eq.clone())
                    .err()
                    .unwrap()
                    .contains("missing its multiway equity model"));
            }
        }
        // Files predating this field are legacy, even under a new default.
        rewrite_model(path, None);
        let loaded = PreflopSolver::load_game(path, original.eq.clone()).unwrap();
        assert_eq!(loaded.multiway_equity_model(), "legacy_product");
        assert_eq!(loaded.iteration, 37);
        unsafe {
            assert_eq!(loaded.regrets.slice(), original.regrets.slice());
            assert_eq!(loaded.strat_sum.slice(), original.strat_sum.slice());
        }
        // A future/unknown payoff model must never silently reinterpret arenas.
        rewrite_model(path, Some("unknown_future_model"));
        assert!(PreflopSolver::load_game(path, original.eq.clone()).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
