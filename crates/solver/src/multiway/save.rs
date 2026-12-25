//! Save/load of three-player solves: a magic line, a JSON header line, then
//! each player's regrets and strategy sums as raw little-endian f32 (always
//! full precision, whatever the in-RAM storage). Locks are in the header.

use std::{
    io::{BufRead, BufReader, BufWriter, Read, Write},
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
/// Saves with locks, with or without payouts: a binary that does not know
/// locks would show the locked decisions as solved, so it refuses them.
const MAGIC_LOCKS: &str = "GTOMW3";
/// Saves where the players have different bet or raise menus, with or without
/// locks and payouts: older binaries show and rebuild a spot with the first
/// player's menu for all three, so they refuse them.
const MAGIC_SIZES: &str = "GTOMW4";

fn is_magic(line: &str) -> bool {
    [MAGIC, MAGIC_ICM, MAGIC_LOCKS, MAGIC_SIZES].contains(&line.trim_end())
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
    let magic = if s.spot.config.tree.shared_sizing().is_none() {
        MAGIC_SIZES
    } else if !s.locks.is_empty() {
        MAGIC_LOCKS
    } else if s.spot.config.tree.icm.is_some() {
        MAGIC_ICM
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

/// Reads just the header (cheap; for listings and pre-load checks).
pub fn peek(r: impl Read) -> Result<MwSaveHeader, String> {
    let mut r = BufReader::new(r);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if !is_magic(&line) {
        return Err("not a three-player save".into());
    }
    line.clear();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| format!("bad save header: {e}"))
}

pub fn load(r: impl Read, storage: Storage) -> Result<(MwSolver, MwSaveHeader), String> {
    let mut r = BufReader::new(r);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if !is_magic(&line) {
        return Err("not a three-player save".into());
    }
    line.clear();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let mut hdr: MwSaveHeader =
        serde_json::from_str(&line).map_err(|e| format!("bad save header: {e}"))?;
    let spot = Arc::new(MwSpot::new(hdr.config.clone())?);
    validate_locks(&spot, &hdr.locks)?;
    let mut s = MwSolver::new(spot.clone(), storage);
    s.iteration = hdr.iteration;
    s.locks = std::mem::take(&mut hdr.locks).into_iter().collect();
    s.lock_labels = std::mem::take(&mut hdr.lock_labels).into_iter().collect();
    s.locks_moved = hdr.locks_moved.unwrap_or(false);
    s.use_isomorphism = hdr.use_isomorphism.unwrap_or(true);
    if let Some(a) = &hdr.algo {
        s.algo = Algorithm::parse(a)?;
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
