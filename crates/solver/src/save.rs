//! Save/load of solved spots, in two kinds. Both start with a magic line and a
//! JSON header line.
//!
//! * The full one (`Solver::save`) holds the raw f32 arenas and goes on to
//!   the last bit. It is always full precision regardless of the in-RAM
//!   storage mode, so files written by compressed and uncompressed solvers
//!   are interchangeable (and older saves keep loading).
//! * The small one (`Solver::save_small`) holds how often each hand takes
//!   each action, packed (`pack.rs`): about a thirtieth of the size. The app
//!   writes this kind. It answers everything the full one does; solving on
//!   from it takes about a tenth more rounds.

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
    store::{Storage, Store},
    tree::{KIND_ACTION, KIND_CHANCE, SENTINEL},
};

const MAGIC: &[u8] = b"GTOSOLVE2\n";
/// Tournament (ICM) saves: older binaries refuse them instead of continuing
/// the arenas as a chip-EV game.
const MAGIC_ICM: &[u8] = b"GTOSOLVE3\n";
/// Small saves, with or without payouts.
const MAGIC_SMALL: &[u8] = b"GTOSOLVE4\n";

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
    // Small saves only: the measured accuracy in percent of the pot, and
    // `shape` of the tree the shares belong to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exploit_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<[u64; 3]>,
}

/// Nodes of the tree and numbers held for each player: a small save says what
/// each hand does decision by decision, so its tree must come out the same.
fn shape(spot: &Spot) -> [u64; 3] {
    let [a, b] = spot.tree.data_size;
    [spot.tree.nodes.len() as u64, a, b]
}

/// See that the rest of a small save, from behind its header line, is whole
/// and belongs to `spot`. `saved` is the header's `shape`.
pub fn check_small(spot: &Spot, saved: Option<[u64; 3]>, r: &mut impl Read) -> Result<(), String> {
    if saved != Some(shape(spot)) {
        return Err("the save does not fit its tree (tree config changed?)".into());
    }
    pack::check(r)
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
            if node.kind == KIND_ACTION && node.player as usize == p {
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
    /// it was measured at (percent of the pot) if that is known. It is left
    /// out where the solve trusts a player model less than fully: that is not
    /// saved, so what is loaded is another game.
    ///
    /// What each hand does is kept to about a tenth of a percent, so the
    /// loaded solve answers what this one does. Its regrets are a stand-in:
    /// solving on takes a little longer than from a full save.
    pub fn save_small(&self, path: &str, exploit_pct: Option<f64>) -> Result<(), String> {
        replace_file(path, |w| self.write_small(w, exploit_pct))
    }

    /// The same save into anything that takes bytes, such as memory.
    pub fn write_small(&self, w: &mut impl Write, exploit_pct: Option<f64>) -> Result<(), String> {
        w.write_all(MAGIC_SMALL).map_err(|e| e.to_string())?;
        let header = Header {
            exploit_pct: exploit_pct.filter(|_| self.rnr_active().is_none()),
            shape: Some(shape(&self.spot)),
            ..self.header()
        };
        write_header(w, &header)?;
        pack::write(self, self.algo, self.iteration, w)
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
            config: self.spot.config.clone(),
            iteration: self.iteration,
            algo: Some(self.algo.name().to_string()),
            use_isomorphism: Some(self.use_isomorphism),
            locks,
            lock_labels,
            positions: self.positions.clone(),
            board_swaps: self.spot.symmetry_moves_board().then_some(true),
            locks_moved: self.locks_moved().then_some(true),
            exploit_pct: None,
            shape: None,
        }
    }

    fn write_full(&self, w: &mut BufWriter<std::fs::File>) -> Result<(), String> {
        let magic = if self.spot.config.tree.icm.is_some() {
            MAGIC_ICM
        } else {
            MAGIC
        };
        w.write_all(magic).map_err(|e| e.to_string())?;
        write_header(w, &self.header())?;
        for (store, p) in [
            (&self.regrets[0], 0usize),
            (&self.regrets[1], 1),
            (&self.strat[0], 0),
            (&self.strat[1], 1),
        ] {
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
        let small = magic == MAGIC_SMALL;
        if !small && magic != MAGIC && magic != MAGIC_ICM {
            return Err("not a solver save file".to_string());
        }
        let mut header_line = Vec::new();
        r.read_until(b'\n', &mut header_line)
            .map_err(|e| e.to_string())?;
        let header: Header =
            serde_json::from_slice(&header_line).map_err(|e| format!("bad header: {e}"))?;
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
        if !solver.locks.is_empty() {
            // sibling branches must re-materialize the locked sigmas
            solver.mark_sym_dirty();
        }
        if small {
            if header.shape != Some(shape(&solver.spot)) {
                return Err("the save does not fit its tree (tree config changed?)".into());
            }
            pack::read(&solver, solver.algo, solver.iteration, &mut r)?;
            // it holds the branches the solver walks and no others
            solver.mark_sym_dirty();
            return Ok(solver);
        }
        for arena in [0usize, 1, 2, 3] {
            let p = arena % 2;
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
            let store = match arena {
                0 | 1 => &solver.regrets[p],
                _ => &solver.strat[p],
            };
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
                if node.kind == KIND_ACTION && node.player as usize == p {
                    let n = node.num_children as usize * nh;
                    let off = node.data_offset as usize;
                    unsafe {
                        store.write_f32(idx as u32, node.data_offset, n, &buf[off..off + n]);
                    }
                }
            }
        }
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
fn replace_file(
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

impl PackedSolve for Solver {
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
        let spot = &*self.spot;
        let at = (dealt.iter()).fold(Dealt::default(), |d, &c| d.push(c));
        // the solver walks one card of each group that is alike by suit
        let swaps = match self.use_isomorphism {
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
        5 - self.spot.board.len()
    }

    fn read(&self, node: u32, shares: &mut [f32], regrets: &mut [f32]) {
        let n = &self.spot.tree.nodes[node as usize];
        self.solved_strategy_into(n, shares);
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
