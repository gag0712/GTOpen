//! Save/load of three-player solves: a magic line, a JSON header line, then
//! one of two things.
//!
//! * `save`: each player's regrets and strategy sums as raw little-endian f32
//!   (always full precision, whatever the in-RAM storage).
//! * `save_small`: how often each hand takes each action, packed (`pack.rs`).
//!   This is what the app writes; see `save.rs` of the two-player engine.
//!
//! Locks are in the header of both.

use std::{
    io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
    game::{MwSpot, MwSpotConfig},
    solver::MwSolver,
    tree::{MwRules, MwTree, KIND_ACTION, KIND_CHANCE, NP},
};
use crate::{
    cfr::Algorithm,
    game::HandInfo,
    pack::{self, PackedSolve, Step},
    store::Storage,
    tree::SENTINEL,
};

const MAGIC: &str = "GTOMW1";
/// Tournament (ICM) saves: older binaries refuse them.
const MAGIC_ICM: &str = "GTOMW2";
/// Saves with locks, with or without payouts: a binary that does not know
/// locks would show the locked decisions as solved, so it refuses them. The
/// original GTOpen has the same line over its saves of a game with a side game
/// (from its 1.74.0 on), which read the same way: the header says what is in
/// one.
const MAGIC_LOCKS: &str = "GTOMW3";
/// Saves where the players have different bet or raise menus, with or without
/// locks and payouts: older binaries show and rebuild a spot with the first
/// player's menu for all three, so they refuse them.
const MAGIC_SIZES: &str = "GTOMW4";
/// Small saves, with or without payouts.
const MAGIC_SMALL: &str = "GTOMW5";
/// Small saves with locks or with different menus, for binaries that know
/// small saves and not those.
const MAGIC_SMALL_MORE: &str = "GTOMW6";
/// Saves whose tree a binary that knows no `MwRules` would build by the old
/// ones, and get another: a full one, and a small one.
const MAGIC_RULES: &str = "GTOMW7";
const MAGIC_SMALL_RULES: &str = "GTOMW8";
/// Saves of a cash game with a side game, whatever else is in them, small and
/// full: older binaries would drop the side game and go on for the chips
/// alone. Letters, because the original GTOpen goes on counting.
const MAGIC_SIDE_GAME_SMALL: &str = "GTOMWS";
const MAGIC_SIDE_GAME: &str = "GTOMWG";

#[derive(Serialize, Deserialize)]
pub struct MwSaveHeader {
    pub config: MwSpotConfig,
    pub iteration: u32,
    #[serde(default)]
    pub algo: Option<String>,
    #[serde(default)]
    pub exploit_pct_pot: Option<f64>,
    // The fields below are left out when they hold nothing, so a save without
    // locks keeps the header it always had.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<(u32, Vec<f32>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lock_labels: Vec<(u32, String)>,
    /// `true` when the locks changed after the last round, so that the next
    /// solve restarts for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locks_moved: Option<bool>,
    /// `false` for a solve that walks every card on its own: its locks need
    /// not be the same for suits that mirror each other, and a small save of
    /// it holds every card's branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_isomorphism: Option<bool>,
    /// Nodes of the tree and numbers held for each player (small saves).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<[u64; 4]>,
    /// The rules of the tree; `None` in a save from before they were named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<MwRules>,
}

/// Whether a binary that knows no `MwRules` builds this very tree. The two
/// about all-ins are for stacks that differ: where all are the same nobody
/// covers another, and nobody has chips to raise over an all-in.
fn older_builds(tree: &MwTree) -> bool {
    let [a, b, c] = tree.config.stacks;
    let rules = tree.rules;
    (a == b && b == c) || !(rules.threshold_of_stake || rules.full_raise_reopens)
}

fn shape(spot: &MwSpot) -> [u64; 4] {
    let [a, b, c] = spot.tree.data_size;
    [spot.tree.nodes.len() as u64, a, b, c]
}

/// Checks saved locks against the tree they are for; a wrong shape would
/// panic at the first look at the node.
pub fn validate_locks(spot: &MwSpot, locks: &[(u32, Vec<f32>)]) -> Result<(), String> {
    for (idx, sigma) in locks {
        let node = spot
            .tree
            .nodes
            .get(*idx as usize)
            .filter(|n| n.kind == KIND_ACTION)
            .ok_or_else(|| format!("bad lock section: node {idx} is not a decision"))?;
        let want = node.num_children as usize * spot.hands[node.player as usize].len();
        if sigma.len() != want {
            return Err(format!(
                "bad lock section: node {idx} has {} entries, expected {want}",
                sigma.len()
            ));
        }
        if sigma.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err(format!("bad lock section: invalid frequency at node {idx}"));
        }
    }
    Ok(())
}

fn header(s: &MwSolver, exploit_pct_pot: Option<f64>) -> MwSaveHeader {
    // by node, so the same solve always writes the same bytes
    let mut locks: Vec<(u32, Vec<f32>)> = s.locks.iter().map(|(k, v)| (*k, v.clone())).collect();
    locks.sort_unstable_by_key(|l| l.0);
    let mut lock_labels: Vec<(u32, String)> =
        s.lock_labels.iter().map(|(k, v)| (*k, v.clone())).collect();
    lock_labels.sort_unstable_by_key(|l| l.0);
    MwSaveHeader {
        config: s.spot.config.clone(),
        iteration: s.iteration,
        algo: Some(s.algo.name().into()),
        exploit_pct_pot,
        locks,
        lock_labels,
        locks_moved: s.locks_moved().then_some(true),
        use_isomorphism: (!s.use_isomorphism).then_some(false),
        shape: None,
        rules: Some(s.spot.tree.rules),
    }
}

fn write_head(w: &mut impl Write, magic: &str, hdr: &MwSaveHeader) -> Result<(), String> {
    let line = serde_json::to_string(hdr).map_err(|e| e.to_string())?;
    writeln!(w, "{magic}\n{line}").map_err(|e| e.to_string())
}

/// Writes `s` in the small kind.
pub fn save_small(s: &MwSolver, exploit_pct_pot: Option<f64>, w: impl Write) -> Result<(), String> {
    let mut w = BufWriter::new(w);
    let hdr = MwSaveHeader {
        shape: Some(shape(&s.spot)),
        ..header(s, exploit_pct_pot)
    };
    let magic = if s.spot.config.tree.side_gains.is_some() {
        MAGIC_SIDE_GAME_SMALL
    } else if !older_builds(&s.spot.tree) {
        MAGIC_SMALL_RULES
    } else if s.spot.config.tree.shared_sizing().is_none() || !s.locks.is_empty() {
        MAGIC_SMALL_MORE
    } else {
        MAGIC_SMALL
    };
    write_head(&mut w, magic, &hdr)?;
    pack::write(s, s.algo, s.iteration, &mut w)?;
    w.flush().map_err(|e| e.to_string())
}

/// Writes `s` (call `ensure_symmetric` first when it uses isomorphism).
pub fn save(s: &MwSolver, exploit_pct_pot: Option<f64>, w: impl Write) -> Result<(), String> {
    let mut w = BufWriter::new(w);
    let io = |e: std::io::Error| e.to_string();
    let magic = if s.spot.config.tree.side_gains.is_some() {
        MAGIC_SIDE_GAME
    } else if !older_builds(&s.spot.tree) {
        MAGIC_RULES
    } else if s.spot.config.tree.shared_sizing().is_none() {
        MAGIC_SIZES
    } else if !s.locks.is_empty() {
        MAGIC_LOCKS
    } else if s.spot.config.tree.icm.is_some() {
        MAGIC_ICM
    } else {
        MAGIC
    };
    write_head(&mut w, magic, &header(s, exploit_pct_pot))?;
    let spot = &*s.spot;
    let mut buf = Vec::new();
    for p in 0..NP {
        let nh = spot.hands[p].len();
        for store in [&s.regrets[p], &s.strat[p]] {
            for (i, n) in spot.tree.nodes.iter().enumerate() {
                if n.kind != KIND_ACTION || n.player as usize != p {
                    continue;
                }
                let k = n.num_children as usize * nh;
                buf.resize(k, 0f32);
                unsafe { store.read_f32(i as u32, n.data_offset, k, &mut buf) };
                for v in &buf {
                    w.write_all(&v.to_le_bytes()).map_err(io)?;
                }
            }
        }
    }
    w.flush().map_err(io)
}

/// The two lines a save starts with; `true` for a small one.
fn read_head(r: &mut impl BufRead) -> Result<(bool, MwSaveHeader), String> {
    let mut line = Vec::new();
    // no save starts with a longer line, and another file may hold none
    r.take(32)
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?;
    let small = match std::str::from_utf8(&line).unwrap_or("").trim_end() {
        MAGIC | MAGIC_ICM | MAGIC_LOCKS | MAGIC_SIZES | MAGIC_RULES | MAGIC_SIDE_GAME => false,
        MAGIC_SMALL | MAGIC_SMALL_MORE | MAGIC_SMALL_RULES | MAGIC_SIDE_GAME_SMALL => true,
        _ => return Err("not a three-player save".into()),
    };
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let hdr = serde_json::from_str(&line).map_err(|e| format!("bad save header: {e}"))?;
    Ok((small, hdr))
}

/// Reads just the header (cheap; for listings).
pub fn peek(r: impl Read) -> Result<MwSaveHeader, String> {
    read_head(&mut BufReader::new(r)).map(|(_, hdr)| hdr)
}

/// How a save was solved; the first ones do not say.
fn algo_of(hdr: &MwSaveHeader) -> Result<Algorithm, String> {
    let named = hdr.algo.as_deref().map(Algorithm::parse);
    named.unwrap_or(Ok(Algorithm::Dcfr))
}

/// Reads the header and sees that the locks and the rest fit the tree they
/// are for and that the file is whole. Gives the spot too, for a look at the
/// memory it needs. For the moment before the loaded spot is dropped for it.
pub fn check(
    r: impl Read + Seek,
    max_nodes: Option<usize>,
) -> Result<(MwSaveHeader, MwSpot), String> {
    let mut r = BufReader::new(r);
    let (small, hdr) = read_head(&mut r)?;
    algo_of(&hdr)?;
    let spot = spot_of(&mut r, small, &hdr, max_nodes)?;
    validate_locks(&spot, &hdr.locks)?;
    if small {
        pack::check(&mut r)?;
    }
    Ok((hdr, spot))
}

/// The spot of a save, with `r` behind the header. The file goes through the
/// tree decision by decision, so that must come out the same. A small save
/// says how large it is, and a full one holds its numbers and nothing else.
fn spot_of(
    r: &mut (impl Read + Seek),
    small: bool,
    hdr: &MwSaveHeader,
    max_nodes: Option<usize>,
) -> Result<MwSpot, String> {
    let io = |e: std::io::Error| e.to_string();
    let at = r.stream_position().map_err(io)?;
    let rest = r.seek(SeekFrom::End(0)).map_err(io)? - at;
    r.seek(SeekFrom::Start(at)).map_err(io)?;
    let fits = |spot: &MwSpot| match small {
        true => hdr.shape == Some(shape(spot)),
        // (a regret and a strategy sum, four bytes each)
        false => rest == 8 * spot.tree.data_size.iter().sum::<u64>(),
    };
    let spot = MwSpot::of_save(hdr.config.clone(), hdr.rules, max_nodes, fits)?;
    spot.ok_or_else(|| match small {
        true => "the save does not fit its tree (tree config changed?)".into(),
        false => "the save is cut short or does not fit its tree".into(),
    })
}

pub fn load(r: impl Read + Seek, storage: Storage) -> Result<(MwSolver, MwSaveHeader), String> {
    let mut r = BufReader::new(r);
    let (small, mut hdr) = read_head(&mut r)?;
    let algo = algo_of(&hdr)?;
    let spot = Arc::new(spot_of(&mut r, small, &hdr, None)?);
    validate_locks(&spot, &hdr.locks)?;
    let mut s = MwSolver::new(spot.clone(), storage);
    s.iteration = hdr.iteration;
    s.locks = std::mem::take(&mut hdr.locks).into_iter().collect();
    s.lock_labels = std::mem::take(&mut hdr.lock_labels).into_iter().collect();
    s.locks_moved = hdr.locks_moved.unwrap_or(false);
    s.use_isomorphism = hdr.use_isomorphism.unwrap_or(true);
    s.algo = algo;
    if small {
        pack::read(&s, s.algo, s.iteration, &mut r)?;
        s.mark_sym_dirty();
        return Ok((s, hdr));
    }
    let mut bytes = Vec::new();
    let mut buf = Vec::new();
    for p in 0..NP {
        let nh = spot.hands[p].len();
        for which in 0..2 {
            for (i, n) in spot.tree.nodes.iter().enumerate() {
                if n.kind != KIND_ACTION || n.player as usize != p {
                    continue;
                }
                let k = n.num_children as usize * nh;
                bytes.resize(k * 4, 0u8);
                r.read_exact(&mut bytes)
                    .map_err(|e| format!("truncated save: {e}"))?;
                buf.clear();
                buf.extend(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                );
                let store = if which == 0 {
                    &s.regrets[p]
                } else {
                    &s.strat[p]
                };
                unsafe { store.write_f32(i as u32, n.data_offset, k, &buf) };
            }
        }
    }
    // The file holds every branch, so no symmetrization is pending.
    Ok((s, hdr))
}

impl PackedSolve for MwSolver {
    fn hands(&self) -> &[Vec<HandInfo>] {
        &self.spot.hands
    }

    fn weights(&self) -> &[Vec<f32>] {
        &self.spot.weights
    }

    fn step(&self, node: u32) -> Step {
        let node = &self.spot.tree.nodes[node as usize];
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
        let tree = &self.spot.tree;
        tree.children[tree.nodes[node as usize].children_start as usize + a]
    }

    fn deals(&self, node: u32, dealt: &[u8]) -> Vec<(u8, u32)> {
        // the solver walks one card of each group that is alike by suit
        let swaps = match self.use_isomorphism {
            true => self.spot.perms_fixing(dealt),
            false => Vec::new(),
        };
        (0..52u8)
            .map(|c| (c, self.after(node, c as usize)))
            .filter(|&(c, child)| {
                child != SENTINEL && !dealt.contains(&c) && self.spot.card_rep(c, &swaps).0 == c
            })
            .collect()
    }

    fn to_come(&self) -> usize {
        5 - self.spot.board.len()
    }

    fn read(&self, node: u32, shares: &mut [f32], regrets: &mut [f32]) {
        let n = &self.spot.tree.nodes[node as usize];
        self.solved_strategy_into(node, n, shares);
        let store = &self.regrets[n.player as usize];
        // SAFETY: nothing writes the arenas while a save is made of them
        unsafe { store.read_f32(node, n.data_offset, regrets.len(), regrets) };
    }

    fn write(&self, node: u32, sums: &[f32], regrets: &[f32]) {
        let n = &self.spot.tree.nodes[node as usize];
        let p = n.player as usize;
        // SAFETY: every node is written once, and nodes share no entry
        unsafe {
            self.strat[p].write_f32(node, n.data_offset, sums.len(), sums);
            self.regrets[p].write_f32(node, n.data_offset, regrets.len(), regrets);
        }
    }

    fn lock(&self, node: u32) -> Option<&[f32]> {
        self.locks.get(&node).map(Vec::as_slice)
    }
}
