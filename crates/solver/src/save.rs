//! Save/load of solved spots, in two kinds. Both start with a magic line and a
//! JSON header line.
//!
//! * The full one (`Solver::save`) holds the raw f32 arenas and goes on to
//!   the last bit. It is always full precision regardless of the in-RAM
//!   storage mode, so files written by compressed and uncompressed solvers
//!   are interchangeable (and older saves keep loading). It is the kind the
//!   original GTOpen writes, and each opens the other's.
//! * The small one (`Solver::save_small`) holds how often each hand takes
//!   each action, packed (`pack.rs`): about a thirtieth of the size. The app
//!   writes this kind. It answers everything the full one does; solving on
//!   from it takes more rounds (docs/technical_reference.md, "Small saves").
//!
//! The magic line also says what an older GTOpen would drop without a word:
//! tournament prizes, a side game, a dial below 100%, the seven-deuce prize. It
//! refuses the file then.
//!
//! A solve that trusts a player model less than fully (`rnr.rs`) has a second
//! villain, who learns against the hero. Either kind then holds his numbers
//! too, behind those of the two players, and the level of the dial.

use std::{
    io::{BufRead, BufReader, BufWriter, Read, Write},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::{
    cards::permute_card,
    cfr::{Algorithm, Solver},
    game::{Dealt, HandInfo, Spot, SpotConfig},
    pack::{self, PackedSolve, Step},
    query::PROFILE_LABEL,
    rnr::{villain_of, Trust, TrustReadout},
    store::{Storage, Store},
    tree::{TreeConfig, KIND_ACTION, KIND_CHANCE, SENTINEL},
};

const MAGIC: &[u8] = b"GTOSOLVE2\n";
/// Tournament (ICM) saves: older binaries refuse them instead of continuing
/// the arenas as a chip-EV game.
const MAGIC_ICM: &[u8] = b"GTOSOLVE3\n";
/// Full saves of a cash game with a side game, and of a solve with the "trust
/// the read" dial below 100%, whatever the game: older binaries would drop
/// either and go on. Small saves had the same two lines, up to 1.122.0 the one
/// and in 1.122.1 the other: `kinds` tells them apart by the header.
const MAGIC_SIDE_GAME: &[u8] = b"GTOSOLVE4\n";
const MAGIC_TRUST: &[u8] = b"GTOSOLVE5\n";
/// Full saves with the seven-deuce prize, whatever else they have.
const MAGIC_SEVEN_DEUCE: &[u8] = b"GTOSOLVE6\n";
/// Full saves with custom betting lines (`add_line` / `remove_line`), whatever
/// else they have: older binaries would ignore the lines and build the wrong
/// tree.
const MAGIC_LINES: &[u8] = b"GTOSOLVE7\n";
/// Small saves of a solve without the dial, with or without payouts or a side
/// game. The original GTOpen goes on counting its lines: with a letter neither
/// program takes a save of the other for another kind.
const MAGIC_SMALL: &[u8] = b"GTOSOLVER\n";
/// Small saves of a solve with the dial below 100%, without a side game and
/// with one.
const MAGIC_TRUST_SMALL: &[u8] = b"GTOSOLVEV\n";
const MAGIC_TRUST_SIDE_GAME_SMALL: &[u8] = b"GTOSOLVEW\n";
/// Small saves with the seven-deuce prize, whatever else they have.
const MAGIC_SEVEN_DEUCE_SMALL: &[u8] = b"GTOSOLVEX\n";
/// Small saves with custom betting lines, whatever else they have.
const MAGIC_LINES_SMALL: &[u8] = b"GTOSOLVEY\n";
/// The same from before there were traces of what a hand hardly ever does
/// (`pack.rs`). Read, never written.
const MAGIC_SMALL_BEFORE: &[u8] = b"GTOSOLVEP\n";
const MAGIC_TRUST_SMALL_BEFORE: &[u8] = b"GTOSOLVET\n";
const MAGIC_SIDE_GAME_SMALL_BEFORE: &[u8] = b"GTOSOLVES\n";
const MAGIC_SEVEN_DEUCE_SMALL_BEFORE: &[u8] = b"GTOSOLVED\n";
/// What full saves with the dial and with a side game had from 1.118.4 on,
/// up to 1.122.1.
const MAGIC_TRUST_BEFORE: &[u8] = b"GTOSOLVEU\n";
const MAGIC_SIDE_GAME_BEFORE: &[u8] = b"GTOSOLVEG\n";

/// Whether a file that starts with `magic` is a save this version reads.
pub fn known_magic(magic: &[u8]) -> bool {
    !kinds(magic).is_empty()
}

/// What a save with this magic line can be: small or full, with the dial or
/// without, with a side game or without. `None` where the header says. A full
/// one and a small one can have the same line: only a small one has a `shape`.
/// (The seven-deuce prize: `Kind::of`.)
fn kinds(magic: &[u8]) -> &'static [(bool, Option<bool>, Option<bool>)] {
    const NO: Option<bool> = Some(false);
    const YES: Option<bool> = Some(true);
    match magic {
        MAGIC | MAGIC_ICM => &[(false, NO, NO)],
        MAGIC_SIDE_GAME => &[(false, NO, YES), (true, NO, NO)],
        MAGIC_TRUST => &[(false, YES, None), (true, NO, None)],
        MAGIC_SMALL | MAGIC_SMALL_BEFORE => &[(true, NO, None)],
        MAGIC_TRUST_SMALL | MAGIC_TRUST_SMALL_BEFORE => &[(true, YES, NO)],
        MAGIC_TRUST_SIDE_GAME_SMALL => &[(true, YES, YES)],
        MAGIC_SIDE_GAME_SMALL_BEFORE => &[(true, None, YES)],
        MAGIC_TRUST_BEFORE => &[(false, YES, NO)],
        MAGIC_SIDE_GAME_BEFORE => &[(false, None, YES)],
        MAGIC_SEVEN_DEUCE | MAGIC_LINES => &[(false, None, None)],
        MAGIC_SEVEN_DEUCE_SMALL | MAGIC_SEVEN_DEUCE_SMALL_BEFORE | MAGIC_LINES_SMALL => {
            &[(true, None, None)]
        }
        _ => &[],
    }
}

/// Whether a save with this magic line is a small one that says how rare the
/// rarest actions are.
fn has_traces(magic: &[u8]) -> bool {
    [
        MAGIC_SMALL,
        MAGIC_TRUST_SMALL,
        MAGIC_TRUST_SIDE_GAME_SMALL,
        MAGIC_SEVEN_DEUCE_SMALL,
        MAGIC_LINES_SMALL,
    ]
    .contains(&magic)
}

/// What a save is, by its magic line and its header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    /// The small kind, not the full one.
    pub small: bool,
    /// Solved with the "trust the read" dial below 100%.
    pub trust: bool,
    /// A cash game with a side game whose money goes with who wins the pot.
    pub side_game: bool,
}

impl Kind {
    /// `shape` and `dial`: whether the header has them. `tree` is the header's.
    pub fn of(magic: &[u8], shape: bool, tree: &TreeConfig, dial: bool) -> Result<Kind, String> {
        let side_game = tree.side_gains.is_some();
        let kinds = kinds(magic);
        // (a small one that lost its shape is refused with the tree)
        let (small, its_dial, its_side_game) = *(kinds.iter())
            .find(|kind| kind.0 == shape)
            .or(kinds.first())
            .ok_or("not a solver save file")?;
        if its_side_game.is_some_and(|there| there != side_game) {
            return Err("bad header: its side game does not fit this kind of save".into());
        }
        if its_dial.is_some_and(|there| there != dial) {
            return Err("bad header: its level of trust does not fit this kind of save".into());
        }
        let prize = [
            MAGIC_SEVEN_DEUCE,
            MAGIC_SEVEN_DEUCE_SMALL,
            MAGIC_SEVEN_DEUCE_SMALL_BEFORE,
        ]
        .contains(&magic);
        // (one with lines may have the prize too)
        let lines = [MAGIC_LINES, MAGIC_LINES_SMALL].contains(&magic);
        if lines != tree.has_lines() {
            return Err("bad header: its betting lines do not fit this kind of save".into());
        }
        if !lines && prize != tree.seven_deuce.is_some() {
            return Err("bad header: its seven-deuce prize does not fit this kind of save".into());
        }
        Ok(Kind {
            small,
            trust: dial,
            side_game,
        })
    }
}

/// The "trust the read" dial in the header of a small save where it changes
/// the solve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTrust {
    /// The dial, below 1.
    pub level: f32,
    /// Whether the numbers of the free villain are in the file. They are not
    /// when no round ran since the model was locked: he starts as a copy of
    /// the other villain then, in the loaded solve as in this one.
    pub free: bool,
    /// What the level was found to buy and cost when the solve ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readout: Option<TrustReadout>,
}

/// The dial in the header of a save.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedDial {
    /// That of a small one. (A full one had the same from 1.118.4 to 1.122.1.)
    Small(SavedTrust),
    /// The level alone: that of a full one, which says beside it whose free
    /// villain's numbers end the file, and in either kind one that changes
    /// nothing yet. (Small ones left such a level out before 1.133.0.)
    Level(f32),
}

impl SavedDial {
    pub fn level(&self) -> f32 {
        match self {
            SavedDial::Small(dial) => dial.level,
            SavedDial::Level(level) => *level,
        }
    }

    /// The dial of a save if it changes the solve. `free_villain` and
    /// `lock_labels` are the header's.
    pub fn acting(
        dial: Option<&SavedDial>,
        free_villain: Option<usize>,
        lock_labels: &[(u32, String)],
    ) -> Option<SavedTrust> {
        match dial? {
            SavedDial::Small(dial) => Some(dial.clone()),
            SavedDial::Level(level) => {
                let model = |(_, label): &(u32, String)| label.starts_with(PROFILE_LABEL);
                let acts = *level < 1.0 && lock_labels.iter().any(model);
                acts.then_some(SavedTrust {
                    level: *level,
                    free: free_villain.is_some(),
                    readout: None,
                })
            }
        }
    }

    /// See that the dial of a save has a level that can be, and a player model
    /// if it changes the solve (`acting`). Returns the villain whose numbers
    /// follow those of the two players, if they do. The locks and their labels
    /// must have been checked.
    pub fn check(
        dial: Option<&SavedDial>,
        acting: Option<&SavedTrust>,
        free_villain: Option<usize>,
        spot: &Spot,
        lock_labels: &[(u32, String)],
    ) -> Result<Option<usize>, String> {
        if dial.is_some_and(|dial| !(0.0..=1.0).contains(&dial.level())) {
            return Err("bad header: its level of trust is not between 0 and 1".into());
        }
        let labels = lock_labels.iter().map(|(idx, l)| (*idx, l.as_str()));
        let villain = acting.and_then(|_| villain_of(spot, labels));
        if acting.is_some_and(|dial| dial.level >= 1.0 || villain.is_none()) {
            return Err("bad header: a level of trust that changes nothing".into());
        }
        if free_villain.is_some_and(|free| villain != Some(free)) {
            return Err("bad header: a free villain, but no player model of his".into());
        }
        Ok(villain.filter(|_| acting.is_some_and(|dial| dial.free)))
    }
}

/// The player each part of a full save belongs to: the regrets, the strategy
/// sums, and both of the free villain where he is in it.
pub fn parts(free: Option<usize>) -> impl Iterator<Item = usize> {
    [0, 1, 0, 1].into_iter().chain(free).chain(free)
}

#[derive(Serialize, Deserialize)]
struct Header {
    config: SpotConfig,
    iteration: u32,
    // The algorithm and isomorphism switch are runtime settings, not tree
    // shape, but they decide how the arenas are updated: resuming a CFR+ or
    // non-isomorphic solve in a process with different defaults silently
    // continues the wrong update. `None` marks a save from before the fields
    // existed, which ran dcfr with isomorphism on.
    #[serde(default)]
    algo: Option<String>,
    #[serde(default)]
    use_isomorphism: Option<bool>,
    // Locked sigmas live only in the solver's maps (CFR freezes the arenas at
    // locked nodes), so they must ride along. serde defaults keep pre-lock
    // saves loading, and old readers ignore the extra fields.
    #[serde(default)]
    locks: Vec<(u32, Vec<f32>)>,
    #[serde(default)]
    lock_labels: Vec<(u32, String)>,
    // The players' position names (labels only). Left out when unknown, so a
    // save without names keeps the header it always had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    positions: Option<[String; 2]>,
    // Written (as `true`) only on a board where a suit symmetry moves board
    // cards (the two suits of a pair, the three of trips). A save of such a
    // board without it comes from a solver that did not use those swaps, so
    // its locks were never held to them. Every other board keeps the header
    // it always had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    board_swaps: Option<bool>,
    // Written (as `true`) only when the locks changed after the last solve
    // step, so that the next solve of the loaded spot restarts for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    locks_moved: Option<bool>,
    // The "trust the read" dial, left out when it was never set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trust: Option<SavedDial>,
    // Full saves only: the player whose free villain's numbers end the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    free_villain: Option<usize>,
    // Small saves only: the measured accuracy in percent of the pot, `shape` of
    // the tree the shares belong to, and whether they come with how large each
    // hand's regrets are. Before 1.133.0 that was said of groups of hands
    // (`pack::Holds`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exploit_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<[u64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regret_sizes: Option<bool>,
}

/// Nodes of the tree and numbers held for each player: a small save says what
/// each hand does decision by decision, so its tree must come out the same.
fn shape(spot: &Spot) -> [u64; 3] {
    let [a, b] = spot.tree.data_size;
    [spot.tree.nodes.len() as u64, a, b]
}

/// See that the rest of a small save, from behind its header line, is whole
/// and belongs to `spot`. `saved` is the header's `shape`; `free` says that the
/// free villain is in it (`SavedTrust::check`).
pub fn check_small(
    spot: &Spot,
    saved: Option<[u64; 3]>,
    free: bool,
    r: &mut impl Read,
) -> Result<(), String> {
    if saved != Some(shape(spot)) {
        return Err("the save does not fit its tree (tree config changed?)".into());
    }
    pack::check(r, 1 + free as usize)
}

/// Validate saved lock entries against the tree a [`Spot`] built.
///
/// Every consumer of `Solver::locks` assumes the exact shape — `sigma` copied
/// with `copy_from_slice`, indexed unchecked as `l[a * nh + j]`, the node
/// index used to address per-node offset tables — so a malformed entry that
/// reaches a live solver panics at the first query or solve step, under the
/// session mutex. Checks, per `(node_idx, sigma)` entry: the index is in
/// range, the node is an action node, `sigma.len()` is exactly
/// `num_children * num_hands(actor)`, and every value is finite and >= 0.
///
/// `load_with_storage` runs this before installing the locks, but callers
/// that vet a save file BEFORE discarding existing state (the server's
/// peek-then-swap load path) should also run it on the peeked header's lock
/// entries with the rebuilt spot, since a load-time error still fires after
/// the old session is gone.
pub fn validate_locks(spot: &Spot, locks: &[(u32, Vec<f32>)]) -> Result<(), String> {
    for (idx, sigma) in locks {
        let node = spot.tree.nodes.get(*idx as usize).ok_or_else(|| {
            format!(
                "lock at node {idx}: index out of range (tree has {} nodes)",
                spot.tree.nodes.len()
            )
        })?;
        if node.kind != KIND_ACTION {
            return Err(format!("lock at node {idx}: not an action node"));
        }
        let na = node.num_children as usize;
        let nh = spot.hands[node.player as usize].len();
        if sigma.len() != na * nh {
            return Err(format!(
                "lock at node {idx}: sigma has {} entries, expected {na} actions x {nh} hands = {}",
                sigma.len(),
                na * nh
            ));
        }
        if let Some(v) = sigma.iter().find(|v| !v.is_finite() || **v < 0.0) {
            return Err(format!(
                "lock at node {idx}: invalid frequency {v} (must be finite and >= 0)"
            ));
        }
    }
    Ok(())
}

/// Validate saved `lock_labels` entries against `spot` and the validated
/// `locks` slice: every labeled node index must be in range and present in
/// `locks` (consumers index `tree.nodes[idx]` and `locks[&idx]` directly).
pub fn validate_lock_labels(
    spot: &Spot,
    locks: &[(u32, Vec<f32>)],
    lock_labels: &[(u32, String)],
) -> Result<(), String> {
    if lock_labels.is_empty() {
        return Ok(());
    }
    let locked: std::collections::HashSet<u32> = locks.iter().map(|(idx, _)| *idx).collect();
    for (idx, _) in lock_labels {
        if (*idx as usize) >= spot.tree.nodes.len() {
            return Err(format!(
                "lock label at node {idx}: index out of range (tree has {} nodes)",
                spot.tree.nodes.len()
            ));
        }
        if !locked.contains(idx) {
            return Err(format!(
                "lock label at node {idx}: node is not present in locks"
            ));
        }
    }
    Ok(())
}

impl Solver {
    /// Decode one whole arena (player `p`'s action-node blocks) to f32.
    pub(crate) fn arena_to_f32(&self, store: &Store, p: usize) -> Vec<f32> {
        let len = self.spot.tree.data_size[p] as usize;
        let nh = self.spot.hands[p].len();
        let mut buf = vec![0f32; len];
        for (idx, node) in self.spot.tree.nodes.iter().enumerate() {
            if node.has_data() && node.player as usize == p {
                let n = node.num_children as usize * nh;
                let off = node.data_offset as usize;
                unsafe {
                    store.read_f32(idx as u32, node.data_offset, n, &mut buf[off..off + n]);
                }
            }
        }
        buf
    }

    /// Write the solved spot to `path`.
    ///
    /// Takes `&mut self` because it materializes the isomorphic sibling
    /// branches first: CFR traverses only orbit representatives, so without
    /// this a save is a valid-looking file whose non-canonical runouts hold
    /// stale data. `ensure_symmetric` is idempotent, so callers that already
    /// materialized (or disabled isomorphism) pay nothing.
    pub fn save(&mut self, path: &str) -> Result<(), String> {
        if !self.has_arenas() {
            return Err(
                "a solve without host arenas (Solver::without_arenas) cannot be saved".into(),
            );
        }
        self.ensure_symmetric();
        replace_file(path, |w| self.write_full(w))
    }

    /// Write the solved spot to `path` in the small kind, with the accuracy
    /// it was measured at (percent of the pot) if that is known.
    ///
    /// What each hand does is kept to about a tenth of a percent, and what it
    /// hardly ever does to a factor of two or so, so the loaded solve answers
    /// what this one does, also to a player model put on it. Its regrets are a
    /// stand-in: solving on takes a little longer than from a full save.
    ///
    /// Where the solve trusts a player model less than fully, the level and
    /// the free villain go with it, so that it is the same game that goes on.
    pub fn save_small(&self, path: &str, exploit_pct: Option<f64>) -> Result<(), String> {
        self.save_small_read(path, exploit_pct, None)
    }

    /// `save_small` with what the level of trust was found to buy and cost. It
    /// is left out when it is about another level or another player.
    pub fn save_small_read(
        &self,
        path: &str,
        exploit_pct: Option<f64>,
        readout: Option<&TrustReadout>,
    ) -> Result<(), String> {
        replace_file(path, |w| self.write_small_read(w, exploit_pct, readout))
    }

    /// The same save into anything that takes bytes, such as memory.
    pub fn write_small(&self, w: &mut impl Write, exploit_pct: Option<f64>) -> Result<(), String> {
        self.write_small_read(w, exploit_pct, None)
    }

    fn write_small_read(
        &self,
        w: &mut impl Write,
        exploit_pct: Option<f64>,
        readout: Option<&TrustReadout>,
    ) -> Result<(), String> {
        self.require_arenas()?;
        let dial = self.rnr_active();
        let tree = &self.spot.config.tree;
        let magic = match dial {
            _ if tree.has_lines() => MAGIC_LINES_SMALL,
            _ if tree.seven_deuce.is_some() => MAGIC_SEVEN_DEUCE_SMALL,
            None => MAGIC_SMALL,
            Some(_) if tree.side_gains.is_some() => MAGIC_TRUST_SIDE_GAME_SMALL,
            Some(_) => MAGIC_TRUST_SMALL,
        };
        w.write_all(magic).map_err(|e| e.to_string())?;
        let saved_dial = |dial: Trust| SavedTrust {
            level: dial.trust,
            free: Played::free(self).is_some(),
            readout: readout.filter(|r| r.is_of(&dial)).cloned(),
        };
        let mut header = Header {
            exploit_pct,
            shape: Some(shape(&self.spot)),
            regret_sizes: Some(true),
            ..self.header()
        };
        if let Some(dial) = dial {
            header.trust = Some(SavedDial::Small(saved_dial(dial)));
        }
        write_header(w, &header)?;
        let traces = has_traces(magic);
        pack::write(&Played::main(self), self.algo, self.iteration, traces, w)?;
        match Played::free(self) {
            Some(free) => pack::write(&free, self.algo, self.iteration, traces, w),
            None => Ok(()),
        }
    }

    /// The parts of a full save, in the order of `parts`.
    fn saved_arenas(&self) -> Vec<&Store> {
        let [a, b] = &self.regrets;
        let [c, d] = &self.strat;
        let mut all = vec![a, b, c, d];
        if let Some(free) = Played::free(self).and(self.free_arenas.as_deref()) {
            all.extend([&free.regrets, &free.strat]);
        }
        all
    }

    fn header(&self) -> Header {
        // Node-index order, not HashMap order: the header is part of the file
        // identity, and a load-then-save round trip must reproduce it byte for
        // byte even with several locks.
        let mut locks: Vec<(u32, Vec<f32>)> =
            self.locks.iter().map(|(k, v)| (*k, v.clone())).collect();
        locks.sort_unstable_by_key(|(idx, _)| *idx);
        let mut lock_labels: Vec<(u32, String)> = self
            .lock_labels
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        lock_labels.sort_unstable_by_key(|(idx, _)| *idx);
        Header {
            config: {
                let mut cfg = self.spot.config.clone();
                // An absent flag is the legacy layout. Preserve legacy file bytes.
                if cfg.tree.single_action_rows == Some(true) {
                    cfg.tree.single_action_rows = None;
                }
                cfg
            },
            iteration: self.iteration,
            algo: Some(self.algo.name().to_string()),
            use_isomorphism: Some(self.use_isomorphism),
            locks,
            lock_labels,
            positions: self.positions.clone(),
            board_swaps: self.spot.symmetry_moves_board().then_some(true),
            locks_moved: self.locks_moved().then_some(true),
            trust: self.trust().map(SavedDial::Level),
            free_villain: None,
            exploit_pct: None,
            shape: None,
            regret_sizes: None,
        }
    }

    fn write_full(&self, w: &mut BufWriter<std::fs::File>) -> Result<(), String> {
        let magic = if self.spot.config.tree.has_lines() {
            MAGIC_LINES
        } else if self.spot.config.tree.seven_deuce.is_some() {
            MAGIC_SEVEN_DEUCE
        } else if self.rnr_active().is_some() {
            MAGIC_TRUST
        } else if self.spot.config.tree.icm.is_some() {
            MAGIC_ICM
        } else if self.spot.config.tree.side_gains.is_some() {
            MAGIC_SIDE_GAME
        } else {
            MAGIC
        };
        w.write_all(magic).map_err(|e| e.to_string())?;
        let free = Played::free(self).and(self.read_villain());
        let header = Header {
            free_villain: free,
            ..self.header()
        };
        write_header(w, &header)?;
        for (store, p) in self.saved_arenas().into_iter().zip(parts(free)) {
            let write_slice = |w: &mut BufWriter<std::fs::File>, slice: &[f32]| {
                w.write_all(&(slice.len() as u64).to_le_bytes())
                    .map_err(|e| e.to_string())?;
                // f32 slice as raw little-endian bytes
                let bytes: &[u8] = unsafe {
                    std::slice::from_raw_parts(slice.as_ptr() as *const u8, slice.len() * 4)
                };
                w.write_all(bytes).map_err(|e| e.to_string())
            };
            match store {
                Store::F32(b) => write_slice(w, b.as_slice())?,
                _ => write_slice(w, &self.arena_to_f32(store, p))?,
            }
        }
        Ok(())
    }

    pub fn load(path: &str) -> Result<Solver, String> {
        Solver::load_with_storage(path, Storage::F32)
    }

    pub fn load_with_storage(path: &str, storage: Storage) -> Result<Solver, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        Solver::read_from(BufReader::new(file), storage)
    }

    /// Load a save of either kind from anywhere, such as from memory.
    pub fn read_from(mut r: impl BufRead, storage: Storage) -> Result<Solver, String> {
        let mut magic = [0u8; 10];
        r.read_exact(&mut magic).map_err(|e| e.to_string())?;
        if !known_magic(&magic) {
            return Err("not a solver save file".to_string());
        }
        let mut header_line = Vec::new();
        r.read_until(b'\n', &mut header_line)
            .map_err(|e| e.to_string())?;
        let header: Header =
            serde_json::from_slice(&header_line).map_err(|e| format!("bad header: {e}"))?;
        let (dial, free_villain) = (header.trust.as_ref(), header.free_villain);
        let acting = SavedDial::acting(dial, free_villain, &header.lock_labels);
        let kind = Kind::of(
            &magic,
            header.shape.is_some(),
            &header.config.tree,
            acting.is_some(),
        )?;
        let small = kind.small;
        // Lenient: a saved config may carry sizing quirks the pre-validation
        // builder silently dropped; the arenas match that dropped-size tree,
        // so the rebuild must reproduce it rather than reject the config.
        // a save without the shape switch predates the check-through fix:
        // rebuild the tree the way it was built, or the arenas won't line up
        let mut config = header.config;
        config
            .tree
            .carry_aggressor_through_checks
            .get_or_insert(true);
        // how many numbers the file holds: a full save says it right behind
        // the header, before each part
        let mut first = match small {
            true => header.shape.map(|s| s[1]),
            false => Some(length(&mut r)?),
        };
        let spot = Spot::of_save(config, None, first)?;
        // Refuse malformed lock entries here, while no state depends on them:
        // installed unchecked they would panic at the first query instead.
        validate_locks(&spot, &header.locks).map_err(|e| format!("bad lock section: {e}"))?;
        validate_lock_labels(&spot, &header.locks, &header.lock_labels)
            .map_err(|e| format!("bad lock_labels section: {e}"))?;
        let labels = &header.lock_labels;
        let free = SavedDial::check(dial, acting.as_ref(), free_villain, &spot, labels)?;
        let mut solver = Solver::with_storage(Arc::new(spot), storage);
        solver.iteration = header.iteration;
        // A save without these fields predates them and was solved with the
        // engine defaults, so leave today's defaults in place. An unknown
        // tag is corruption, not an invitation to guess a different update.
        if let Some(tag) = &header.algo {
            solver.algo = Algorithm::parse(tag).map_err(|e| format!("bad header: {e}"))?;
        }
        if let Some(use_isomorphism) = header.use_isomorphism {
            solver.use_isomorphism = use_isomorphism;
        }
        // A save from before the pair and trips swaps were used may hold a
        // lock those swaps cannot honor: one suit of a mirrored pair of
        // combos, or one of two turn cards that are now the same branch. The
        // shared-branch traversal would silently solve a different game with
        // it (wrong EVs, a gap that can read below zero). Such a solve keeps
        // running the way it was made, every branch on its own; a save it
        // writes records that, so the choice sticks.
        if solver.use_isomorphism
            && header.board_swaps.is_none()
            && solver.spot.symmetry_moves_board()
            && !solver.spot.locks_hold_with_symmetry(&header.locks)
        {
            solver.use_isomorphism = false;
        }
        solver.locks = header.locks.into_iter().collect();
        solver.lock_labels = header.lock_labels.into_iter().collect();
        solver.positions = header.positions;
        solver.locks_moved = header.locks_moved.unwrap_or(false);
        solver.trust = dial.map(SavedDial::level);
        if free.is_some() {
            // (still empty, like the arenas they are made after)
            solver.sync_free_arenas(solver.rnr_active());
        }
        if !solver.locks.is_empty() {
            // sibling branches must re-materialize the locked sigmas
            solver.mark_sym_dirty();
        }
        if small {
            if header.shape != Some(shape(&solver.spot)) {
                return Err("the save does not fit its tree (tree config changed?)".into());
            }
            let (algo, rounds) = (solver.algo, solver.iteration);
            let holds = pack::Holds {
                traces: has_traces(&magic),
                sizes: header.regret_sizes.unwrap_or(false),
            };
            pack::read(&Played::main(&solver), algo, rounds, holds, &mut r)?;
            if let Some(free) = Played::free(&solver) {
                pack::read(&free, algo, rounds, holds, &mut r)?;
            }
            pack::at_end(&mut r)?;
            // it holds the branches the solver walks and no others
            solver.mark_sym_dirty();
            crate::subgame::restore_average_epoch(&mut solver);
            return Ok(solver);
        }
        for (store, p) in solver.saved_arenas().into_iter().zip(parts(free)) {
            let len = match first.take() {
                Some(len) => len,
                None => length(&mut r)?,
            } as usize;
            let expected = solver.spot.tree.data_size[p] as usize;
            if len != expected {
                return Err(format!(
                    "arena size mismatch: file {len}, expected {expected} (tree config changed?)"
                ));
            }
            if let Store::F32(b) = store {
                // This solver is still private to the loader. Read directly
                // into its arena; an incomplete read drops the whole solver.
                // No extra full-size allocation or copy is needed for f32.
                let bytes: &mut [u8] = unsafe {
                    std::slice::from_raw_parts_mut(b.slice(0, len).as_mut_ptr() as *mut u8, len * 4)
                };
                r.read_exact(bytes).map_err(|e| e.to_string())?;
                continue;
            }
            let mut buf = vec![0f32; len];
            {
                let bytes: &mut [u8] =
                    unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, len * 4) };
                r.read_exact(bytes).map_err(|e| e.to_string())?;
            }
            let nh = solver.spot.hands[p].len();
            for (idx, node) in solver.spot.tree.nodes.iter().enumerate() {
                if node.has_data() && node.player as usize == p {
                    let n = node.num_children as usize * nh;
                    let off = node.data_offset as usize;
                    unsafe {
                        store.write_f32(idx as u32, node.data_offset, n, &buf[off..off + n]);
                    }
                }
            }
        }
        crate::subgame::restore_average_epoch(&mut solver);
        Ok(solver)
    }
}

/// How many numbers the next part of a full save has.
fn length(r: &mut impl Read) -> Result<u64, String> {
    let mut len_bytes = [0u8; 8];
    r.read_exact(&mut len_bytes).map_err(|e| e.to_string())?;
    Ok(u64::from_le_bytes(len_bytes))
}

fn write_header(w: &mut impl Write, header: &Header) -> Result<(), String> {
    let line = serde_json::to_string(header).map_err(|e| e.to_string())?;
    writeln!(w, "{line}").map_err(|e| e.to_string())
}

/// Write a file under a name that may be taken: into `{path}.tmp`, then
/// renamed over the destination (the idiom the server's report writer uses).
/// Creating the destination directly truncates the previous valid save BEFORE
/// the new bytes exist, so disk-full or a kill mid-write destroyed the only
/// copy.
pub(crate) fn replace_file(
    path: &str,
    write: impl FnOnce(&mut BufWriter<std::fs::File>) -> Result<(), String>,
) -> Result<(), String> {
    let tmp = format!("{path}.tmp");
    let all = || {
        let file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut w = BufWriter::new(file);
        write(&mut w)?;
        w.flush().map_err(|e| e.to_string())?;
        // the data must be durable before the rename unlinks the old save
        w.get_ref().sync_all().map_err(|e| e.to_string())?;
        drop(w);
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    };
    let res = all();
    if res.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    res
}

/// What a small save packs of a solve: the play of the two players, or that of
/// the free villain while the dial is below 100%.
struct Played<'a> {
    solver: &'a Solver,
    /// The free villain. The hero's play is packed with the other two.
    free: Option<usize>,
}

impl Played<'_> {
    fn main(solver: &Solver) -> Played<'_> {
        Played { solver, free: None }
    }

    /// None where the dial is off, and where the free villain has nothing of
    /// his own yet.
    fn free(solver: &Solver) -> Option<Played<'_>> {
        let villain = solver.rnr_active()?.villain;
        let free = solver.free_villain()?.0;
        (free == villain).then_some(Played {
            solver,
            free: Some(villain),
        })
    }
}

impl PackedSolve for Played<'_> {
    fn hands(&self) -> &[Vec<HandInfo>] {
        &self.solver.spot.hands
    }

    fn weights(&self) -> &[Vec<f32>] {
        &self.solver.spot.weights
    }

    fn packs(&self, player: usize) -> bool {
        self.free.is_none_or(|villain| villain == player)
    }

    fn step(&self, node: u32) -> Step {
        let node = &self.solver.spot.tree.nodes[node as usize];
        match node.kind {
            KIND_ACTION => Step::Decision {
                player: node.player as usize,
                actions: node.num_children as usize,
            },
            KIND_CHANCE => Step::Deal,
            _ => Step::End,
        }
    }

    fn after(&self, node: u32, a: usize) -> u32 {
        let tree = &self.solver.spot.tree;
        tree.children[tree.nodes[node as usize].children_start as usize + a]
    }

    fn deals(&self, node: u32, dealt: &[u8]) -> Vec<(u8, u32)> {
        let spot = &*self.solver.spot;
        let at = (dealt.iter()).fold(Dealt::default(), |d, &c| d.push(c));
        // the solver walks one card of each group that is alike by suit
        let swaps = match self.solver.use_isomorphism {
            true => spot.perms_fixing(&at),
            false => Vec::new(),
        };
        (0..52u8)
            .map(|c| (c, self.after(node, c as usize)))
            .filter(|&(c, child)| {
                child != SENTINEL
                    && !dealt.contains(&c)
                    && (swaps.iter()).all(|&k| permute_card(c, &spot.suit_perms[k]) >= c)
            })
            .collect()
    }

    fn to_come(&self) -> usize {
        5 - self.solver.spot.board.len()
    }

    fn read(&self, node: u32, shares: &mut [f32], regrets: &mut [f32]) {
        let n = &self.solver.spot.tree.nodes[node as usize];
        if !n.has_data() {
            shares.fill(1.0);
            regrets.fill(0.0);
            return;
        }
        let (store, sums, _) = self.solver.arenas(n.player as usize, self.free.is_some());
        self.solver.strategy_from(sums, n, shares);
        // SAFETY: nothing writes the arenas while a save is made of them
        unsafe { store.read_f32(node, n.data_offset, regrets.len(), regrets) };
    }

    fn write(&self, node: u32, sums: &[f32], regrets: &[f32]) {
        let n = &self.solver.spot.tree.nodes[node as usize];
        if !n.has_data() {
            return;
        }
        let (store, strat, _) = self.solver.arenas(n.player as usize, self.free.is_some());
        // SAFETY: every node is written once, and nodes share no entry
        unsafe {
            strat.write_f32(node, n.data_offset, sums.len(), sums);
            store.write_f32(node, n.data_offset, regrets.len(), regrets);
        }
    }

    fn lock(&self, node: u32) -> Option<&[f32]> {
        let lock = self.solver.lock_view(node, self.free.is_some());
        lock.map(Vec::as_slice)
    }
}
