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
    collections::HashSet,
    io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
    game::{MwSpot, MwSpotConfig},
    solver::{Dealt, MwSolver},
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
/// Full saves with locks or of a solve that walks every suit on its own, with
/// prizes or without: older binaries would drop that. The original GTOpen
/// writes the same.
const MAGIC_LOCKS: &str = "GTOMW4";
/// Full saves with something that the original does not know and would drop
/// without a word: a menu of its own for a player, or a tree by today's rules
/// where the older ones give another. This line and those below have letters,
/// because the original goes on counting: neither program may take a save of
/// the other for another kind.
const MAGIC_FULL: &str = "GTOMWF";
/// Small saves, whatever is in them.
const MAGIC_SMALL: &str = "GTOMWP";
/// Small and full saves of a cash game with a side game, whatever else is in
/// them: older binaries would drop it and go on for the chips alone.
const MAGIC_SIDE_GAME_SMALL: &str = "GTOMWS";
const MAGIC_SIDE_GAME: &str = "GTOMWG";
/// What the lines of full and of small saves were up to 1.122.1. The original
/// has some of the first over full saves of its own, such as those of a game
/// with a side game. They read the same way: the header says what is in one.
const MAGICS_FULL_BEFORE: [&str; 2] = ["GTOMW3", "GTOMW7"];
const MAGICS_SMALL_BEFORE: [&str; 3] = ["GTOMW5", "GTOMW6", "GTOMW8"];

/// The longest header line there can be, as in the original: thousands of
/// locks fit, and a damaged file is not read to its end for one.
const MAX_HEADER: u64 = 128 << 20;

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
    /// Whether a small save says how large each hand's regrets are. Before
    /// 1.133.0 it was said of groups of hands (`pack::Holds`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regret_sizes: Option<bool>,
    /// The rules of the tree; `None` in a save from before they were named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<MwRules>,
}

/// What the original GTOpen writes about the rules of a tree, in its config:
/// `false` for a tree by today's. The first is there from its 1.74.2 on, the
/// second (`MwRules::growing_limit`) from its 1.83.1 on.
#[derive(Deserialize)]
struct Theirs {
    config: TheirConfig,
}
#[derive(Deserialize)]
struct TheirConfig {
    tree: TheirTree,
}
#[derive(Deserialize)]
struct TheirTree {
    #[serde(default)]
    old_unequal_stacks: Option<bool>,
    #[serde(default)]
    old_chip_limit: Option<bool>,
}

/// The two lines a save starts with.
struct Head {
    small: bool,
    header: MwSaveHeader,
    /// The rules its tree can have, the likely ones first.
    rules: Vec<MwRules>,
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

/// Checks the locks of a save against the tree they are for. A wrong shape
/// would panic at the first look at the node; with the rest another game than
/// the one on screen would go on.
pub fn validate_locks(spot: &MwSpot, hdr: &MwSaveHeader) -> Result<(), String> {
    let mut seen = HashSet::new();
    for (idx, sigma) in &hdr.locks {
        let bad = |what: &str| Err(format!("bad lock section: node {idx} {what}"));
        let node = spot.tree.nodes.get(*idx as usize);
        let Some(node) = node.filter(|n| n.kind == KIND_ACTION) else {
            return bad("is not a decision");
        };
        let nh = spot.hands[node.player as usize].len();
        let want = node.num_children as usize * nh;
        if sigma.len() != want {
            return bad(&format!("has {} entries, expected {want}", sigma.len()));
        }
        if sigma.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return bad("has an invalid frequency");
        }
        let sum = |i: usize| sigma[i..].iter().step_by(nh).sum::<f32>();
        if (0..nh).any(|i| (sum(i) - 1.0).abs() > 1e-3) {
            return bad("has frequencies that do not add up to 1");
        }
        if !seen.insert(*idx) {
            return bad("is locked twice");
        }
        let mut dealt = Dealt::default();
        for &c in spot.dealt_to(*idx).as_slice() {
            let swaps = spot.perms_fixing(dealt.as_slice());
            if hdr.use_isomorphism != Some(false) && spot.card_rep(c, &swaps).0 != c {
                return bad("is on a card that another card stands for");
            }
            dealt = dealt.push(c);
        }
    }
    match hdr.lock_labels.iter().find(|(idx, _)| !seen.contains(idx)) {
        Some((idx, _)) => Err(format!("bad lock section: node {idx} has no lock")),
        None => Ok(()),
    }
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
        regret_sizes: None,
        rules: Some(s.spot.tree.rules),
    }
}

fn write_head(w: &mut impl Write, magic: &str, hdr: &MwSaveHeader) -> Result<(), String> {
    let line = serde_json::to_string(hdr).map_err(|e| e.to_string())?;
    if line.len() as u64 >= MAX_HEADER {
        return Err("a save cannot hold this many locks: remove some of them".into());
    }
    writeln!(w, "{magic}\n{line}").map_err(|e| e.to_string())
}

/// Writes `s` in the small kind.
pub fn save_small(s: &MwSolver, exploit_pct_pot: Option<f64>, w: impl Write) -> Result<(), String> {
    let mut w = BufWriter::new(w);
    let hdr = MwSaveHeader {
        shape: Some(shape(&s.spot)),
        regret_sizes: Some(true),
        ..header(s, exploit_pct_pot)
    };
    let magic = match s.spot.config.tree.side_gains {
        Some(_) => MAGIC_SIDE_GAME_SMALL,
        None => MAGIC_SMALL,
    };
    write_head(&mut w, magic, &hdr)?;
    // without traces (`pack.rs`): there are no player models for three
    pack::write(s, s.algo, s.iteration, false, &mut w)?;
    w.flush().map_err(|e| e.to_string())
}

/// Writes `s` (call `ensure_symmetric` first when it uses isomorphism).
pub fn save(s: &MwSolver, exploit_pct_pot: Option<f64>, w: impl Write) -> Result<(), String> {
    let mut w = BufWriter::new(w);
    let io = |e: std::io::Error| e.to_string();
    let magic = if s.spot.config.tree.side_gains.is_some() {
        MAGIC_SIDE_GAME
    } else if !older_builds(&s.spot.tree) || s.spot.config.tree.shared_sizing().is_none() {
        MAGIC_FULL
    } else if !s.locks.is_empty() || !s.use_isomorphism {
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

fn read_head(r: &mut impl BufRead) -> Result<Head, String> {
    let mut line = Vec::new();
    // no save starts with a longer line, and another file may hold none
    r.take(32)
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?;
    let small = match std::str::from_utf8(&line).unwrap_or("").trim_end() {
        MAGIC | MAGIC_ICM | MAGIC_LOCKS | MAGIC_FULL | MAGIC_SIDE_GAME => false,
        MAGIC_SMALL | MAGIC_SIDE_GAME_SMALL => true,
        magic if MAGICS_FULL_BEFORE.contains(&magic) => false,
        magic if MAGICS_SMALL_BEFORE.contains(&magic) => true,
        _ => return Err("not a three-player save".into()),
    };
    let mut line = String::new();
    r.take(MAX_HEADER)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let bad = |e: serde_json::Error| format!("bad save header: {e}");
    let header: MwSaveHeader = serde_json::from_str(&line).map_err(bad)?;
    let rules = match header.rules {
        Some(rules) => vec![rules],
        None => {
            let theirs: Theirs = serde_json::from_str(&line).map_err(bad)?;
            // Never one for the other: the two trees can be of one size and
            // differ in what the bets are.
            let like = match theirs.config.tree.old_unequal_stacks {
                Some(false) => MwRules::NOW,
                _ => MwRules::OLD,
            };
            // In big tournament chips a rounding error could allow a raise over
            // an all-in. That tree is larger.
            match theirs.config.tree.old_chip_limit {
                Some(false) => vec![like],
                Some(true) => vec![like.with_fixed_limit()],
                None => vec![like, like.with_fixed_limit()],
            }
        }
    };
    Ok(Head {
        small,
        header,
        rules,
    })
}

/// Reads just the header (cheap; for listings).
pub fn peek(r: impl Read) -> Result<MwSaveHeader, String> {
    read_head(&mut BufReader::new(r)).map(|head| head.header)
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
    let head = read_head(&mut r)?;
    algo_of(&head.header)?;
    let spot = spot_of(&mut r, &head, max_nodes)?;
    validate_locks(&spot, &head.header)?;
    if head.small {
        pack::check(&mut r, 1)?;
    }
    Ok((head.header, spot))
}

/// The spot of a save, with `r` behind the header. The file goes through the
/// tree decision by decision, so that must come out the same. A small save
/// says how large it is, and a full one holds its numbers and nothing else.
fn spot_of(
    r: &mut (impl Read + Seek),
    head: &Head,
    max_nodes: Option<usize>,
) -> Result<MwSpot, String> {
    let io = |e: std::io::Error| e.to_string();
    let at = r.stream_position().map_err(io)?;
    let rest = r.seek(SeekFrom::End(0)).map_err(io)? - at;
    r.seek(SeekFrom::Start(at)).map_err(io)?;
    let fits = |spot: &MwSpot| match head.small {
        true => head.header.shape == Some(shape(spot)),
        // (a regret and a strategy sum, four bytes each)
        false => rest == 8 * spot.tree.data_size.iter().sum::<u64>(),
    };
    let spot = MwSpot::of_save(&head.header.config, &head.rules, max_nodes, fits)?;
    spot.ok_or_else(|| match head.small {
        true => "the save does not fit its tree (tree config changed?)".into(),
        false => "the save is cut short or does not fit its tree".into(),
    })
}

pub fn load(r: impl Read + Seek, storage: Storage) -> Result<(MwSolver, MwSaveHeader), String> {
    let mut r = BufReader::new(r);
    let head = read_head(&mut r)?;
    let algo = algo_of(&head.header)?;
    let spot = Arc::new(spot_of(&mut r, &head, None)?);
    let (small, mut hdr) = (head.small, head.header);
    validate_locks(&spot, &hdr)?;
    let mut s = MwSolver::new(spot.clone(), storage);
    s.iteration = hdr.iteration;
    s.locks_moved = hdr.locks_moved.unwrap_or(false);
    s.use_isomorphism = hdr.use_isomorphism.unwrap_or(true);
    s.algo = algo;
    s.lock_labels = std::mem::take(&mut hdr.lock_labels).into_iter().collect();
    for (idx, mut sigma) in std::mem::take(&mut hdr.locks) {
        let p = spot.tree.nodes[idx as usize].player as usize;
        s.play_alike(p, spot.dealt_to(idx), &mut sigma);
        s.locks.insert(idx, sigma);
        if s.lock_labels.get(&idx).is_none_or(String::is_empty) {
            let path = spot.path_to_node(idx).unwrap_or_default();
            s.lock_labels.insert(idx, s.path_description(&path)?);
        }
    }
    if small {
        let holds = pack::Holds {
            traces: false,
            sizes: hdr.regret_sizes.unwrap_or(false),
        };
        pack::read(&s, s.algo, s.iteration, holds, &mut r)?;
        pack::at_end(&mut r)?;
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
