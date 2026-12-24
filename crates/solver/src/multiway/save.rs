//! Save/load of three-player solves: a magic line, a JSON header line, then
//! each player's regrets and strategy sums as raw little-endian f32 (always
//! full precision, whatever the in-RAM storage). Locks are in the header.

use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Seek, Write},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
    game::{MwSpot, MwSpotConfig},
    solver::MwSolver,
    tree::{KIND_ACTION, NP},
};
use crate::{cfr::Algorithm, store::Storage};

const MAGIC: &str = "GTOMW1";
/// Tournament (ICM) saves: older binaries refuse them.
const MAGIC_ICM: &str = "GTOMW2";
/// Saves of a cash game with a side game: older binaries would drop it.
const MAGIC_SIDE_GAME: &str = "GTOMW3";
/// Saves with locks, with or without payouts or a side game: a binary that
/// does not know locks would show the locked decisions as solved, so it
/// refuses them. (The header says what else is in one.)
const MAGIC_LOCKS: &str = "GTOMW6";

fn known(line: &str) -> bool {
    [MAGIC, MAGIC_ICM, MAGIC_SIDE_GAME, MAGIC_LOCKS].contains(&line.trim_end())
}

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
    /// not be the same for suits that mirror each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_isomorphism: Option<bool>,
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

/// Writes `s` (call `ensure_symmetric` first when it uses isomorphism).
pub fn save(s: &MwSolver, exploit_pct_pot: Option<f64>, w: impl Write) -> Result<(), String> {
    let mut w = BufWriter::new(w);
    // by node, so the same solve always writes the same bytes
    let mut locks: Vec<(u32, Vec<f32>)> = s.locks.iter().map(|(k, v)| (*k, v.clone())).collect();
    locks.sort_unstable_by_key(|l| l.0);
    let mut lock_labels: Vec<(u32, String)> =
        s.lock_labels.iter().map(|(k, v)| (*k, v.clone())).collect();
    lock_labels.sort_unstable_by_key(|l| l.0);
    let hdr = MwSaveHeader {
        config: s.spot.config.clone(),
        iteration: s.iteration,
        algo: Some(s.algo.name().into()),
        exploit_pct_pot,
        locks,
        lock_labels,
        locks_moved: s.locks_moved().then_some(true),
        use_isomorphism: (!s.use_isomorphism).then_some(false),
    };
    let io = |e: std::io::Error| e.to_string();
    let magic = if !s.locks.is_empty() {
        MAGIC_LOCKS
    } else if s.spot.config.tree.icm.is_some() {
        MAGIC_ICM
    } else if s.spot.config.tree.side_gains.is_some() {
        MAGIC_SIDE_GAME
    } else {
        MAGIC
    };
    writeln!(w, "{magic}").map_err(io)?;
    writeln!(
        w,
        "{}",
        serde_json::to_string(&hdr).map_err(|e| e.to_string())?
    )
    .map_err(io)?;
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

/// Reads just the header (cheap; for listings).
pub fn peek(r: impl Read) -> Result<MwSaveHeader, String> {
    read_head(&mut BufReader::new(r))
}

/// Reads the header and sees by the length of the file that all the numbers of
/// its tree are there: of a flop they are gigabytes. Its locks have to fit that
/// tree too. For the moment before the loaded spot is dropped for it, so it
/// hands back that tree as well.
pub fn check(file: &File, max_nodes: Option<usize>) -> Result<(MwSaveHeader, MwSpot), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut r = BufReader::new(file);
    let hdr = read_head(&mut r)?;
    let spot = MwSpot::new_with_limit(hdr.config.clone(), max_nodes)?;
    let end = file.metadata().map_err(io)?.len();
    let rest = end.saturating_sub(r.stream_position().map_err(io)?);
    // regrets and strategy sums, four bytes each
    match rest.cmp(&(8 * spot.tree.data_size.iter().sum::<u64>())) {
        std::cmp::Ordering::Less => Err("the save is cut short".into()),
        std::cmp::Ordering::Equal => validate_locks(&spot, &hdr.locks).map(|()| (hdr, spot)),
        std::cmp::Ordering::Greater => {
            Err("the save does not fit its tree (tree config changed?)".into())
        }
    }
}

fn read_head(r: &mut impl BufRead) -> Result<MwSaveHeader, String> {
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if !known(&line) {
        return Err("not a three-player save".into());
    }
    line.clear();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| format!("bad save header: {e}"))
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
    let mut hdr = read_head(&mut r)?;
    let algo = match &hdr.algo {
        Some(a) => Algorithm::parse(a)?,
        None => Algorithm::Dcfr,
    };
    let spot = Arc::new(MwSpot::new_with_limit(hdr.config.clone(), max_nodes)?);
    validate_locks(&spot, &hdr.locks)?;
    let mut s = MwSolver::new(spot.clone(), storage);
    s.iteration = hdr.iteration;
    s.locks = std::mem::take(&mut hdr.locks).into_iter().collect();
    s.lock_labels = std::mem::take(&mut hdr.lock_labels).into_iter().collect();
    s.locks_moved = hdr.locks_moved.unwrap_or(false);
    s.use_isomorphism = hdr.use_isomorphism.unwrap_or(true);
    s.algo = algo;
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
