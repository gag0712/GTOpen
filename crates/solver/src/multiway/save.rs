//! Save/load of three-player solves: a magic line, a JSON header line, then
//! one of two things.
//!
//! * `save`: each player's regrets and strategy sums as raw little-endian f32
//!   (always full precision, whatever the in-RAM storage).
//! * `save_small`: how often each hand takes each action, packed (`pack.rs`).
//!   This is what the app writes; see `save.rs` of the two-player engine.

use std::{
    io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
    game::{MwSpot, MwSpotConfig},
    solver::MwSolver,
    tree::{KIND_ACTION, KIND_CHANCE, NP},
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
/// Saves of a cash game with a side game: older binaries would drop it.
const MAGIC_SIDE_GAME: &str = "GTOMW3";
/// Small saves, with or without payouts or a side game.
const MAGIC_SMALL: &str = "GTOMW5";

#[derive(Serialize, Deserialize)]
pub struct MwSaveHeader {
    pub config: MwSpotConfig,
    pub iteration: u32,
    #[serde(default)]
    pub algo: Option<String>,
    #[serde(default)]
    pub exploit_pct_pot: Option<f64>,
    /// `false` for a solve that walks every card on its own (small saves say
    /// so: they hold the branches the solver walks and no others).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_isomorphism: Option<bool>,
    /// Nodes of the tree and numbers held for each player (small saves).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<[u64; 4]>,
}

fn shape(spot: &MwSpot) -> [u64; 4] {
    let [a, b, c] = spot.tree.data_size;
    [spot.tree.nodes.len() as u64, a, b, c]
}

fn header(s: &MwSolver, exploit_pct_pot: Option<f64>) -> MwSaveHeader {
    MwSaveHeader {
        config: s.spot.config.clone(),
        iteration: s.iteration,
        algo: Some(s.algo.name().into()),
        exploit_pct_pot,
        use_isomorphism: (!s.use_isomorphism).then_some(false),
        shape: None,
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
    write_head(&mut w, MAGIC_SMALL, &hdr)?;
    pack::write(s, s.algo, s.iteration, &mut w)?;
    w.flush().map_err(|e| e.to_string())
}

/// Writes `s` (call `ensure_symmetric` first when it uses isomorphism).
pub fn save(s: &MwSolver, exploit_pct_pot: Option<f64>, w: impl Write) -> Result<(), String> {
    let mut w = BufWriter::new(w);
    let io = |e: std::io::Error| e.to_string();
    let magic = if s.spot.config.tree.icm.is_some() {
        MAGIC_ICM
    } else if s.spot.config.tree.side_gains.is_some() {
        MAGIC_SIDE_GAME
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
        MAGIC | MAGIC_ICM | MAGIC_SIDE_GAME => false,
        MAGIC_SMALL => true,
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

/// Reads the header and sees that the rest is whole and fits its tree: a small
/// save by its checksums and its `shape`, a full one by its length, for of a
/// flop it is gigabytes. For the moment before the loaded spot is dropped for
/// it, so it hands back the tree as well.
pub fn check(
    r: impl Read + Seek,
    max_nodes: Option<usize>,
) -> Result<(MwSaveHeader, MwSpot), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut r = BufReader::new(r);
    let (small, hdr) = read_head(&mut r)?;
    let spot = MwSpot::new_with_limit(hdr.config.clone(), max_nodes)?;
    if small {
        fits(&hdr, &spot)?;
        pack::check(&mut r)?;
        return Ok((hdr, spot));
    }
    let at = r.stream_position().map_err(io)?;
    let rest = r.seek(SeekFrom::End(0)).map_err(io)? - at;
    // regrets and strategy sums, four bytes each
    match rest.cmp(&(8 * spot.tree.data_size.iter().sum::<u64>())) {
        std::cmp::Ordering::Less => Err("the save is cut short".into()),
        std::cmp::Ordering::Equal => Ok((hdr, spot)),
        std::cmp::Ordering::Greater => {
            Err("the save does not fit its tree (tree config changed?)".into())
        }
    }
}

/// A small save says what each hand does decision by decision, so its tree
/// must come out the same.
fn fits(hdr: &MwSaveHeader, spot: &MwSpot) -> Result<(), String> {
    match hdr.shape == Some(shape(spot)) {
        true => Ok(()),
        false => Err("the save does not fit its tree (tree config changed?)".into()),
    }
}

pub fn load(r: impl Read, storage: Storage) -> Result<(MwSolver, MwSaveHeader), String> {
    load_with_limit(r, storage, None)
}

pub fn load_with_limit(
    r: impl Read,
    storage: Storage,
    max_nodes: Option<usize>,
) -> Result<(MwSolver, MwSaveHeader), String> {
    let mut r = BufReader::new(r);
    let (small, hdr) = read_head(&mut r)?;
    let algo = match &hdr.algo {
        Some(a) => Algorithm::parse(a)?,
        None => Algorithm::Dcfr,
    };
    let spot = Arc::new(MwSpot::new_with_limit(hdr.config.clone(), max_nodes)?);
    let mut s = MwSolver::new(spot.clone(), storage);
    s.iteration = hdr.iteration;
    s.algo = algo;
    s.use_isomorphism = hdr.use_isomorphism.unwrap_or(true);
    if small {
        fits(&hdr, &spot)?;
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
    let mut extra = [0u8; 1];
    if r.read(&mut extra).map_err(|e| e.to_string())? != 0 {
        return Err("corrupt save: trailing bytes after arena data".into());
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
        self.average_strategy_into(node, n, shares);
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

    fn lock(&self, _: u32) -> Option<&[f32]> {
        None
    }
}
