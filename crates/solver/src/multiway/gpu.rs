//! Three-player CFR on the graphics card (`crate::device`): level-synchronous
//! sweeps over the public tree with the arenas resident in VRAM.
//!
//! Suit isomorphism: when a suit swap leaves the board and all three ranges
//! as they are, only one card of every group of equivalent turn or river
//! cards is swept (as the CPU solver does). The branches left out are not in
//! the arenas, reaches or work lists; chance nodes read their values from the
//! twin card's branch with the hands' suits swapped (`Card::how`), and
//! `MwSolver::ensure_symmetric` fills them in after a download. Boards without
//! such a swap run exactly the full tree.
//!
//! The card is told only of the nodes that are swept, numbered without gaps
//! (`Layout::nodes`), so its records and per-node scales have no room for the
//! rest. With every node swept a node has the same number as in the tree.
//!
//! One iteration is a traversal for each player who is in where the tree
//! begins. Before traversal p only the player updated last needs its reach
//! recomputed; the up sweep then evaluates terminals, chance averages and
//! action nodes level by level.
//! Each traversal is captured into a CUDA graph after the first iteration.
//!
//! Large trees: the arenas can be stored compressed on the device (i16
//! regrets, u16 strategy sums, per-node scales, as in `Storage::Compressed`),
//! and the subtrees below the first chance layer (turn cards for a flop
//! root, river cards for a turn root) can be swept in groups that share one
//! scratch region for reaches and values. Only the root part's reaches and
//! the group roots' values stay resident.
//!
//! Spots too large even for that: with [`SmallNumbers`] the reaches take 16
//! bits instead of 32 and the river's numbers 8 or 16 (kernels.cu compiled
//! with `SMALL_NUMBERS`). Only the app asks for it, and it runs only when
//! nothing above fits.
//!
//! Locks (`multiway/locks.rs`): a decision that is held fixed plays from a
//! table of its own (`Act::lock`), whatever the arenas hold.

use std::{collections::HashMap, sync::Arc};

use rayon::prelude::*;

use super::{
    game::MwSpot,
    solver::{Dealt, MwProgress, MwSolver},
    tree::{others, MwNode, KIND_ACTION, KIND_CHANCE, KIND_TERM_FOLD, KIND_TERM_SHOWDOWN, NP},
};
use crate::{
    cards,
    cfr::{Algorithm, Discounts},
    clusters::{self, Branch, CardGroups, Clusters},
    device::driver::{
        sys, CudaContext, CudaFunction, CudaGraph, CudaModule, CudaSlice, CudaStream, DevicePtr,
        DeviceRepr, LaunchConfig, PushKernelArg, ValidAsZeroBits,
    },
    game::HandInfo,
    gpu::{small, RiverMode},
    store::{Storage, Store},
    tree::SENTINEL,
};

/// Threads of a block where each has a number of its own to work on.
const BLOCK: u32 = 128;
/// VRAM left free for the driver, graphs and fragmentation.
const HEADROOM: u64 = 512 << 20;
/// The most ends of hands that a block of ends.cu takes, one after the other
/// (GTO_ENDS there), and how many a list must have for each of them (the games of
/// the tests are small).
const ENDS_IN_A_ROW: i32 = 4;
const ENDS_FOR_EACH: i32 = if cfg!(test) { 25 } else { 500 };
/// Most actions a node may have on compressed arenas (the kernels have been tried
/// with so many, and would take more).
const MAX_ACTIONS_Q: usize = 16;
/// Most actions of a node for a check in one walk (`Act::ends`).
const MAX_ACTIONS_BOTH: usize = 32;

pub(crate) const KERNELS: &str = concat!(include_str!("kernels.cu"), "\n", include_str!("ends.cu"));
/// The same for solves in small numbers.
pub(crate) const SMALL_KERNELS: &str = concat!(
    "#define SMALL_NUMBERS 1\n",
    include_str!("kernels.cu"),
    "\n",
    include_str!("ends.cu")
);

fn e(err: impl std::fmt::Debug) -> String {
    crate::device::said(err)
}

/// Threads of a block that goes through the hands of players, each of whom has one of
/// `hands` at a node: all threads take a hand, then the next, until there are no more,
/// and as few as possible are to be left without one. (Below 64 the card has no room
/// for enough blocks; above 128 each does too little between two waits.)
fn threads_for(hands: &[i32]) -> u32 {
    let taken = |t: &u32| -> u32 { hands.iter().map(|&n| (n as u32).next_multiple_of(*t)).sum() };
    [128, 96, 64].into_iter().min_by_key(taken).unwrap_or(BLOCK)
}

/// Pushes every argument (bound to a local so it outlives the launch) and
/// launches `$f` on `$stream`.
macro_rules! launch {
    ($stream:expr, $f:expr, $cfg:expr, [$($a:expr),* $(,)?]) => {
        launch!($stream, $f, $cfg, [$($a),*], &[])
    };
    // `$more`: 64-bit arguments after those, for a solve in small numbers.
    ($stream:expr, $f:expr, $cfg:expr, [$($a:expr),* $(,)?], $more:expr) => {{
        let mut b = $stream.launch_builder($f);
        $( let v = $a; b.arg(&v); )*
        let more: &[u64] = $more;
        for v in more { b.arg(v); }
        unsafe { b.launch($cfg) }.map(|_| ()).map_err(e)
    }};
}

#[derive(Clone, Copy, Default, Debug)]
struct Span {
    start: i32,
    count: i32,
}

#[derive(Clone, Copy, Default, Debug)]
struct LevelSpans {
    /// Decisions: player 0's, then player 1's, then player 2's.
    acts: [Span; NP],
    deals: Span,
    edges: Span,
    ends: [Ends; NP],
}

/// Where the hands end on a level, by the kernel of ends.cu that works out what
/// they come to for one player (stretches of `Plan::ends`).
#[derive(Clone, Copy, Default, Debug)]
struct Ends {
    /// The player's own hand does not matter: folds, and showdowns without him.
    fold: Span,
    show: Span,
    /// Under ICM, showdowns that the order of the two opponents changes: when
    /// both beat the player or he is out, and when he beats both.
    order: [Span; 2],
}

impl LevelSpans {
    /// The decisions of one player, or with -1 everybody's.
    fn acts(&self, only: i32) -> Span {
        match only {
            -1 => Span {
                start: self.acts[0].start,
                count: self.acts.iter().map(|x| x.count).sum(),
            },
            p => self.acts[p as usize],
        }
    }
}

// What the kernels are told of a node lies in one record, so that a block has to
// wait for it only once. The structures have the same names in kernels.cu and
// ends.cu, with a small letter and `_t`.

/// A decision. The children of a node have slots side by side, so the first one's
/// is enough.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Act {
    /// Where its numbers start in the player's arenas (`RIVER_BIT`: in the river's).
    off: u64,
    /// Where its locked strategy starts in `lock_sigma` (`SENTINEL`: none).
    lock: u32,
    /// Its number on the card.
    node: u32,
    /// Player | number of actions << 8.
    who: u32,
    /// Bit a: the hand ends with action a (of the first `MAX_ACTIONS_BOTH`).
    ends: u32,
    /// Slots of values, of the player's reach and of average values: its own
    /// and its first child's (of average values: the first child's that has one).
    value: [u32; 2],
    reach: [u32; 2],
    avg: [u32; 2],
}

/// An end of the hand.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct End {
    /// Slots of its values and of everybody's reach.
    value: u32,
    reach: [u32; NP],
    /// Which coefficients it has, and which board (`SENTINEL`: a fold).
    class: u32,
    board: u32,
}

/// A node where a card is dealt.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Deal {
    /// Slots of its values and of the average ones.
    value: u32,
    avg: u32,
    /// One card's share, for a hand that is still possible.
    part: f32,
    /// Its cards in the list, and how many cards they stand for.
    first: u32,
    count: u32,
    all: u32,
}

/// One card of a deal.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Card {
    /// Slots of the values below it (average: `SENTINEL` where the hand ends).
    value: u32,
    avg: u32,
    /// Card | suit permutation onto the branch that is solved << 8 | cards it stands for << 16.
    how: u32,
    spare: u32,
}

/// The branch below a dealt card, on the way down.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Edge {
    /// Slots of everybody's reach, before the card and after it.
    from: [u32; NP],
    to: [u32; NP],
    card: u32,
    spare: u32,
}

macro_rules! records {
    ($($t:ty),*) => {$(
        // SAFETY: numbers without a gap between them.
        unsafe impl DeviceRepr for $t {}
        unsafe impl ValidAsZeroBits for $t {}
    )*};
}
records!(Act, End, Deal, Card, Edge);

/// How many records a layout needs.
#[derive(Clone, Copy, Debug, Default)]
struct Records {
    acts: u64,
    ends: u64,
    deals: u64,
    cards: u64,
    edges: u64,
}

/// One level-synchronous sweep: the root part, or one group of subtrees
/// below the first chance layer (entered through `entry` chance edges).
#[derive(Clone, Default, Debug)]
struct Sweep {
    levels: Vec<LevelSpans>,
    entry: Span,
}

/// Tree structure shared by every grouping choice.
struct Layout {
    order: Vec<u32>,
    /// 0 = root part, 1 + c = below first-layer card c.
    seg: Vec<u8>,
    /// Level within the node's segment (group roots are level 0).
    level: Vec<u32>,
    dealt: Vec<Dealt>,
    /// Reach slots per player and level widths of the root part.
    root_slots: [usize; NP],
    root_width: Vec<u32>,
    /// Per first-layer card: reach slots per player and level widths
    /// (level 0, the group roots, excluded: their values are resident).
    card_slots: Vec<[usize; NP]>,
    card_width: Vec<Vec<u32>>,
    num_roots: usize,
    /// Suit isomorphism (None when every branch is swept, or with `folded`).
    twins: Option<Twins>,
    /// One card solved for each group of similar ones (a first pass).
    folded: Option<Folded>,
    /// Arena offset of every swept action node, and entries per player: the
    /// tree's own offsets with the branches left out squeezed out.
    data_offset: Vec<u64>,
    data_size: [u64; NP],
    /// The swept nodes in the tree's order: the card knows a node by its
    /// place here (its own number in the tree when every node is swept).
    nodes: Vec<u32>,
    records: Records,
}

/// Chance children under suit isomorphism, parallel to `MwTree::children`.
struct Twins {
    /// The tree's children, with a card's twin branch in place of its own
    /// where that is not swept.
    children: Vec<u32>,
    /// Suit permutation taking the card onto its twin (0 = itself).
    perm: Vec<u8>,
}

/// Chance children when only one card of each group of similar ones is solved
/// (`clusters.rs`), parallel to `MwTree::children`. Suit twins fall into the
/// same group by themselves.
struct Folded {
    /// The tree's children without the branches left out.
    children: Vec<u32>,
    /// How many cards each branch counts for (0 = left out).
    count: Vec<u8>,
    /// The turn and river branches left out, and what each learns from.
    turns: Vec<Branch>,
    rivers: Vec<Branch>,
    /// Precomputed river equity tables from `CardGroups`, reused in `hand_over`.
    rivers_cache: Option<clusters::Rivers>,
}

/// A stretch of a player's arena that lies in one piece both on the device
/// and in the full tree.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    dev: usize,
    host: usize,
    len: usize,
}

impl Layout {
    fn build(spot: &MwSpot, use_iso: bool, clusters: Option<Clusters>) -> Result<Layout, String> {
        let tree = &spot.tree;
        let nn = tree.nodes.len();
        let mut twins =
            (use_iso && clusters.is_none() && spot.suit_perms.len() > 1).then(|| Twins {
                children: tree.children.clone(),
                perm: vec![0u8; tree.children.len()],
            });
        let groups = clusters.map(|size| {
            let left = |dealt: &crate::game::Dealt| {
                (0..52u8)
                    .filter(|&c| spot.board_mask >> c & 1 == 0 && !dealt.contains(c))
                    .map(|c| (c, 1))
                    .collect()
            };
            CardGroups::new(spot, tree.root_street == 0, size, left)
        });
        let mut folded = groups.as_ref().map(|_| Folded {
            children: tree.children.clone(),
            count: tree
                .children
                .iter()
                .map(|&c| (c != SENTINEL) as u8)
                .collect(),
            turns: Vec::new(),
            rivers: Vec::new(),
            rivers_cache: None,
        });
        let mut seg = vec![0u8; nn];
        let mut level = vec![u32::MAX; nn];
        let mut dealt = vec![Dealt::default(); nn];
        let mut order: Vec<u32> = Vec::with_capacity(nn);
        level[0] = 0;
        order.push(0);
        let mut head = 0;
        let mut root_slots = [1usize; NP];
        let mut card_slots = vec![[0usize; NP]; 52];
        let mut num_roots = 0;
        let mut kids: Vec<(usize, Option<u8>)> = Vec::new();
        while head < order.len() {
            let n = order[head] as usize;
            head += 1;
            let node = &tree.nodes[n];
            kids.clear();
            match node.kind {
                KIND_ACTION => kids.extend(
                    (0..node.num_children as usize).map(|a| (tree.child(node, a) as usize, None)),
                ),
                KIND_CHANCE => {
                    let cs = node.children_start as usize;
                    let children = &tree.children[cs..cs + 52];
                    let valid = match use_iso {
                        true => spot.perms_fixing(dealt[n].as_slice()),
                        false => Vec::new(),
                    };
                    // runouts after an all-in have no decisions: every card is dealt
                    let decides =
                        |&c: &u32| c != SENTINEL && tree.nodes[c as usize].kind == KIND_ACTION;
                    let solved = (groups.as_ref())
                        .filter(|_| children.iter().any(decides))
                        .map(|g| g.after(&dealt[n].into()));
                    for c in 0..52u8 {
                        let ch = children[c as usize];
                        if ch == SENTINEL {
                            continue;
                        }
                        let (twin, k) = spot.card_rep(c, &valid);
                        if let (Some(f), Some(solved)) = (&mut folded, solved) {
                            let rep = solved[c as usize];
                            if rep == c {
                                let group = solved.iter().zip(children);
                                let group = group.filter(|g| *g.0 == c && *g.1 != SENTINEL);
                                f.count[cs + c as usize] = group.count() as u8;
                                kids.push((ch as usize, Some(c)));
                                continue;
                            }
                            f.children[cs + c as usize] = SENTINEL;
                            f.count[cs + c as usize] = 0;
                            // (the real solve fills suit twins itself)
                            if twin == c {
                                let branches = match node.street {
                                    1 => &mut f.turns,
                                    _ => &mut f.rivers,
                                };
                                branches.push(Branch {
                                    from: children[rep as usize],
                                    to: ch,
                                    from_dealt: dealt[n].push(rep).into(),
                                    to_dealt: dealt[n].push(c).into(),
                                });
                            }
                        } else if let (Some(t), true) = (&mut twins, twin != c) {
                            t.children[cs + c as usize] = children[twin as usize];
                            t.perm[cs + c as usize] = k as u8;
                        } else {
                            kids.push((ch as usize, Some(c)));
                        }
                    }
                }
                _ => {}
            }
            for &(c, card) in &kids {
                if level[c] != u32::MAX {
                    return Err("tree node reached twice".into());
                }
                if let (Some(k), 0) = (card, seg[n]) {
                    seg[c] = 1 + k;
                    level[c] = 0;
                    num_roots += 1;
                } else {
                    seg[c] = seg[n];
                    level[c] = level[n] + 1;
                }
                dealt[c] = match card {
                    Some(k) => dealt[n].push(k),
                    None => dealt[n],
                };
                let slots = if seg[c] == 0 {
                    &mut root_slots
                } else {
                    &mut card_slots[seg[c] as usize - 1]
                };
                for (k, s) in slots.iter_mut().enumerate() {
                    if card.is_some() || (node.kind == KIND_ACTION && node.player as usize == k) {
                        *s += 1;
                    }
                }
                order.push(c as u32);
            }
        }
        if twins.is_none() && folded.is_none() && order.len() != nn {
            return Err("tree has unreachable nodes".into());
        }
        if order.len() == nn {
            twins = None; // nothing left out: no card is dealt below the root
        }
        // The tree hands out arena offsets in node order.
        let mut data_offset = vec![0u64; nn];
        let mut data_size = [0u64; NP];
        let mut nodes = Vec::with_capacity(order.len());
        for (n, node) in tree.nodes.iter().enumerate() {
            if level[n] == u32::MAX {
                continue;
            }
            nodes.push(n as u32);
            if node.kind == KIND_ACTION {
                let p = node.player as usize;
                data_offset[n] = data_size[p];
                data_size[p] += node.num_children as u64 * spot.hands[p].len() as u64;
            }
        }
        let mut root_width = Vec::new();
        let mut card_width: Vec<Vec<u32>> = vec![Vec::new(); 52];
        for &n in &order {
            let (l, s) = (level[n as usize] as usize, seg[n as usize]);
            let w = if s == 0 {
                &mut root_width
            } else {
                &mut card_width[s as usize - 1]
            };
            if w.len() <= l {
                w.resize(l + 1, 0);
            }
            if s == 0 || l > 0 {
                w[l] += 1;
            }
        }
        if let (Some(f), Some(g)) = (&mut folded, groups) {
            f.rivers_cache = Some(g.into_rivers());
        }
        let mut layout = Layout {
            order,
            seg,
            level,
            dealt,
            root_slots,
            root_width,
            card_slots,
            card_width,
            num_roots,
            twins,
            folded,
            data_offset,
            data_size,
            nodes,
            records: Records::default(),
        };
        layout.records = layout.count(spot);
        Ok(layout)
    }

    fn count(&self, spot: &MwSpot) -> Records {
        let mut n = Records::default();
        for &i in &self.nodes {
            let node = &spot.tree.nodes[i as usize];
            match node.kind {
                KIND_ACTION => n.acts += 1,
                KIND_CHANCE => {
                    let of = |table: &[u32]| {
                        let start = node.children_start as usize;
                        let on = |&&c: &&u32| c != SENTINEL && self.swept(c as usize);
                        table[start..start + 52].iter().filter(on).count() as u64
                    };
                    n.deals += 1;
                    n.cards += of(self.children(spot));
                    n.edges += of(&spot.tree.children);
                }
                _ => n.ends += 1,
            }
        }
        n
    }

    /// Whether the node is swept (false: its branch is another one's twin, or
    /// left out by a first pass).
    fn swept(&self, n: usize) -> bool {
        self.level[n] != u32::MAX
    }

    /// The tree's children, below a deal those that are solved for each card.
    fn children<'a>(&'a self, spot: &'a MwSpot) -> &'a [u32] {
        match (&self.twins, &self.folded) {
            (Some(t), _) => &t.children,
            (_, Some(f)) => &f.children,
            _ => &spot.tree.children,
        }
    }

    /// Where each player's device arena lies in the full tree's arena.
    fn runs(&self, spot: &MwSpot) -> [Vec<Run>; NP] {
        let mut runs: [Vec<Run>; NP] = Default::default();
        for (n, node) in spot.tree.nodes.iter().enumerate() {
            if node.kind != KIND_ACTION || !self.swept(n) {
                continue;
            }
            let p = node.player as usize;
            let len = node.num_children as usize * spot.hands[p].len();
            let (dev, host) = (self.data_offset[n] as usize, node.data_offset as usize);
            match runs[p].last_mut() {
                Some(r) if r.dev + r.len == dev && r.host + r.len == host => r.len += len,
                _ => runs[p].push(Run { dev, host, len }),
            }
        }
        runs
    }

    /// Reach bytes (`entry` each) and widest level of one group of
    /// first-layer cards.
    fn group_bytes(&self, cards: &[u8], nh: &[usize; NP], entry: usize) -> (u64, u32) {
        let mut reach = 0u64;
        let mut width: Vec<u32> = Vec::new();
        for &c in cards {
            let s = &self.card_slots[c as usize];
            reach += (0..NP).map(|k| (s[k] * nh[k] * entry) as u64).sum::<u64>();
            let w = &self.card_width[c as usize];
            if width.len() < w.len() {
                width.resize(w.len(), 0);
            }
            for (l, &x) in w.iter().enumerate() {
                width[l] += x;
            }
        }
        (reach, width.into_iter().max().unwrap_or(0))
    }

    /// Where the players' numbers lie when a solve keeps the river's apart,
    /// in arenas of their own (`RiverMode::is_compact`).
    fn split_river(&self, spot: &MwSpot) -> SplitRiver {
        let mut out = SplitRiver {
            offset: vec![0; spot.tree.nodes.len()],
            ..Default::default()
        };
        for (n, node) in spot.tree.nodes.iter().enumerate() {
            if node.kind != KIND_ACTION || !self.swept(n) {
                continue;
            }
            let (p, river) = (node.player as usize, node.street >= 2);
            let len = node.num_children as usize * spot.hands[p].len();
            let part = &mut out.parts[river as usize][p];
            let (dev, host) = (part.len, node.data_offset as usize);
            out.offset[n] = dev as u64 | if river { RIVER_BIT } else { 0 };
            part.len += len;
            match part.runs.last_mut() {
                Some(r) if r.dev + r.len == dev && r.host + r.len == host => r.len += len,
                _ => part.runs.push(Run { dev, host, len }),
            }
        }
        out
    }

    fn cards_present(&self) -> Vec<u8> {
        (0..52u8)
            .filter(|&c| self.card_slots[c as usize].iter().any(|&x| x > 0))
            .collect()
    }
}

/// Set in a node's arena offset when it lies in the river arenas
/// (`RIVER_BIT` in kernels.cu).
const RIVER_BIT: u64 = 1 << 63;

/// One player's numbers in the arenas of the first streets or of the river.
#[derive(Clone, Debug, Default)]
struct ArenaPart {
    len: usize,
    runs: Vec<Run>,
}

#[derive(Default)]
struct SplitRiver {
    /// By node, with `RIVER_BIT`.
    offset: Vec<u64>,
    /// The first streets, the river.
    parts: [[ArenaPart; NP]; 2],
}

/// When a solve may use small numbers ([`RiverMode`]): 16-bit reaches, and
/// fewer bits for the river than `Storage::Compressed` has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SmallNumbers {
    /// Never: a spot that does not fit otherwise is refused.
    #[default]
    Never,
    /// Only for a spot that does not fit otherwise.
    ToFit,
    /// Always, in this mode (tests and tuning).
    Always(RiverMode),
}

/// Memory of a plan, by part.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuBytes {
    pub arenas: u64,
    pub reach: u64,
    pub values: u64,
    pub tables: u64,
}

impl GpuBytes {
    pub fn total(&self) -> u64 {
        self.arenas + self.reach + self.values + self.tables
    }
}

/// Arena bytes of a solve in small numbers.
fn small_arena_bytes(spot: &MwSpot, layout: &Layout, river: RiverMode) -> u64 {
    let (mut early, mut last) = (0u64, 0u64);
    for (n, node) in spot.tree.nodes.iter().enumerate() {
        if node.kind == KIND_ACTION && layout.swept(n) {
            let len = node.num_children as u64 * spot.hands[node.player as usize].len() as u64;
            *(if node.street >= 2 {
                &mut last
            } else {
                &mut early
            }) += len;
        }
    }
    let river_bytes = if river.is_compact() {
        river.river_bytes(0) + river.river_bytes(1)
    } else {
        4
    };
    let gpu_nn = layout.order.len() as u64;
    early * 4 + last * river_bytes as u64 + gpu_nn * 4 * NP as u64 * 2
}

fn arena_bytes(layout: &Layout, storage: Storage, algo: Algorithm) -> u64 {
    let e: u64 = layout.data_size.iter().sum();
    let gpu_nn = layout.order.len() as u64;
    let pcfr = algo == Algorithm::PcfrPlus;
    match storage {
        Storage::F32 => e * if pcfr { 12 } else { 8 },
        Storage::Compressed => {
            e * if pcfr { 6 } else { 4 } + gpu_nn * 4 * NP as u64 * if pcfr { 3 } else { 2 }
        }
    }
}

fn table_bytes(spot: &MwSpot, layout: &Layout, river_slots: usize) -> u64 {
    let bytes = |n: u64, record: usize| n * record as u64;
    let n = &layout.records;
    // Every player has a list with each end, and under ICM up to two more.
    let lists = if spot.icm.is_some() { 9 } else { 3 };
    // (the hands under every suit permutation)
    let twins = layout.twins.as_ref().map_or(0, |_| spot.suit_perms.len());
    bytes(n.acts, size_of::<Act>())
        + bytes(n.ends, size_of::<End>() + lists * 4)
        + bytes(n.deals, size_of::<Deal>())
        + bytes(n.cards, size_of::<Card>())
        + bytes(n.edges, size_of::<Edge>())
        + river_slots as u64 * Boards::bytes_of_one(spot)
        + (spot.hands.iter())
            .map(|h| (h.len() * (64 + 4 * twins)) as u64)
            .sum::<u64>()
}

/// Bytes of one reach on the device.
fn reach_entry(small: Option<RiverMode>) -> usize {
    if small.is_some() {
        2
    } else {
        4
    }
}

/// Groups first-layer cards so each group's scratch fits `scratch` bytes.
/// None when even single cards do not fit.
fn group_cards(
    layout: &Layout,
    nh: &[usize; NP],
    scratch: u64,
    entry: usize,
) -> Option<Vec<Vec<u8>>> {
    let nh_max = *nh.iter().max().unwrap() as u64;
    let root_width = layout.root_width.iter().copied().max().unwrap_or(0) as u64;
    let cost = |cards: &[u8]| {
        let (reach, w) = layout.group_bytes(cards, nh, entry);
        reach + 2 * (w as u64).max(root_width) * nh_max * 4
    };
    let mut groups: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    for c in layout.cards_present() {
        cur.push(c);
        if cost(&cur) > scratch {
            cur.pop();
            if cur.is_empty() {
                return None;
            }
            groups.push(std::mem::take(&mut cur));
            cur.push(c);
            if cost(&cur) > scratch {
                return None;
            }
        }
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    Some(groups)
}

/// `small` replaces `storage`'s arenas and the f32 reaches by small numbers.
fn plan_bytes(
    spot: &MwSpot,
    layout: &Layout,
    groups: &[Vec<u8>],
    (storage, small): (Storage, Option<RiverMode>),
    algo: Algorithm,
    river_slots: usize,
) -> GpuBytes {
    let entry = reach_entry(small);
    let nh: [usize; NP] = std::array::from_fn(|k| spot.hands[k].len());
    let nh_max = *nh.iter().max().unwrap() as u64;
    let mut reach_slots = layout.root_slots;
    let mut width = layout.root_width.iter().copied().max().unwrap_or(0);
    let mut max_group = [0usize; NP];
    for g in groups {
        let mut s = [0usize; NP];
        for &c in g {
            for k in 0..NP {
                s[k] += layout.card_slots[c as usize][k];
            }
        }
        for k in 0..NP {
            max_group[k] = max_group[k].max(s[k]);
        }
        width = width.max(layout.group_bytes(g, &nh, entry).1);
    }
    for k in 0..NP {
        reach_slots[k] += max_group[k];
    }
    GpuBytes {
        arenas: match small {
            None => arena_bytes(layout, storage, algo),
            Some(river) => small_arena_bytes(spot, layout, river),
        },
        reach: (0..NP)
            .map(|k| (reach_slots[k] * nh[k] * entry) as u64)
            .sum(),
        values: (2 * width as u64 + layout.num_roots as u64) * nh_max * 4,
        tables: table_bytes(spot, layout, river_slots),
    }
}

/// How a spot runs within `budget` device bytes: storage, first-layer card
/// groups and memory. Prefers f32 arenas, then as few groups as fit, and
/// small numbers (when `opts` allows them) only after all of those: groups
/// cost next to nothing (on a T4 a round of 3.6M nodes took 3.2 to 3.4 s whole
/// and in up to 18 groups, in f32 and in every smaller format).
fn choose(
    spot: &MwSpot,
    layout: &Layout,
    algo: Algorithm,
    budget: u64,
    opts: &MwGpuOptions,
    river_slots: usize,
) -> Result<(Storage, Option<RiverMode>, Vec<Vec<u8>>, GpuBytes), String> {
    let nh: [usize; NP] = std::array::from_fn(|k| spot.hands[k].len());
    let nh_max = *nh.iter().max().unwrap() as u64;
    let all = layout.cards_present();
    let max_na = max_actions(spot);
    let storages: Vec<Storage> = match opts.storage {
        Some(Storage::Compressed) if max_na > MAX_ACTIONS_Q => {
            return Err(format!(
                "compressed GPU arenas support at most {MAX_ACTIONS_Q} actions per node"
            ));
        }
        Some(s) => vec![s],
        None if max_na > MAX_ACTIONS_Q => vec![Storage::F32],
        None => vec![Storage::F32, Storage::Compressed],
    };
    let mut kinds: Vec<(Storage, Option<RiverMode>)> =
        storages.into_iter().map(|s| (s, None)).collect();
    match opts.small {
        SmallNumbers::Never => {}
        SmallNumbers::ToFit => {
            if can_be_small(spot, algo) {
                kinds.extend(RiverMode::ALL.map(|river| (Storage::Compressed, Some(river))));
            }
        }
        SmallNumbers::Always(river) => {
            if !can_be_small(spot, algo) {
                return Err("this spot cannot be solved in small numbers".into());
            }
            kinds = vec![(Storage::Compressed, Some(river))];
        }
    }
    let mut smallest: Option<GpuBytes> = None;
    for kind in kinds {
        let entry = reach_entry(kind.1);
        let groups: Vec<Vec<u8>> = match opts.max_cards_per_group {
            Some(k) => all.chunks(k.max(1)).map(|c| c.to_vec()).collect(),
            None => {
                let single: Vec<Vec<u8>> = if all.is_empty() {
                    vec![]
                } else {
                    vec![all.clone()]
                };
                let b = plan_bytes(spot, layout, &single, kind, algo, river_slots);
                if b.total() <= budget {
                    single
                } else {
                    let resident = b.arenas
                        + b.tables
                        + layout
                            .root_slots
                            .iter()
                            .zip(&nh)
                            .map(|(&s, &h)| (s * h * entry) as u64)
                            .sum::<u64>()
                        + layout.num_roots as u64 * nh_max * 4;
                    match budget
                        .checked_sub(resident)
                        .and_then(|scratch| group_cards(layout, &nh, scratch, entry))
                    {
                        Some(g) => g,
                        None => {
                            let singles: Vec<Vec<u8>> = all.iter().map(|&c| vec![c]).collect();
                            let b = plan_bytes(spot, layout, &singles, kind, algo, river_slots);
                            if smallest.is_none_or(|x| b.total() < x.total()) {
                                smallest = Some(b);
                            }
                            continue;
                        }
                    }
                }
            }
        };
        let b = plan_bytes(spot, layout, &groups, kind, algo, river_slots);
        if b.total() <= budget {
            return Ok((kind.0, kind.1, groups, b));
        }
        if smallest.is_none_or(|x| b.total() < x.total()) {
            smallest = Some(b);
        }
    }
    let b = smallest.unwrap_or_default();
    Err(format!(
        "spot needs at least {:.2} GB of GPU memory ({:.2} GB arenas, {:.2} GB reach, {:.2} GB values, {:.2} GB tables); {:.2} GB available",
        b.total() as f64 / 1e9,
        b.arenas as f64 / 1e9,
        b.reach as f64 / 1e9,
        b.values as f64 / 1e9,
        b.tables as f64 / 1e9,
        budget as f64 / 1e9
    ))
}

/// Small numbers hold no PCFR+ predictions, and reaches up to 1.
fn can_be_small(spot: &MwSpot, algo: Algorithm) -> bool {
    algo != Algorithm::PcfrPlus
        && max_actions(spot) <= MAX_ACTIONS_Q
        && spot.weights.iter().flatten().all(|&w| w <= 1.0)
}

fn max_actions(spot: &MwSpot) -> usize {
    spot.tree
        .nodes
        .iter()
        .filter(|n| n.kind == KIND_ACTION)
        .map(|n| n.num_children as usize)
        .max()
        .unwrap_or(0)
}

/// Terminal payoff classes and river boards (independent of grouping).
struct Terminals {
    node_class: Vec<i32>,
    node_river: Vec<i32>,
    coef: Vec<f32>,
    /// ICM order coefficients, 6 per player per class (mw_quick_order).
    ocoef: Vec<f32>,
    /// By class and player: which kernels a showdown of it goes to.
    ways: Vec<[Ways; NP]>,
    river_keys: Vec<usize>,
}

/// What has to be worked out for one player where the hand ends with a showdown.
#[derive(Clone, Copy, Debug, Default)]
struct Ways {
    /// Whose strength counts: q's alone (0), r's alone (1), both together (2, or 3
    /// with either alone too), nobody's (None: as good as a fold).
    show: Option<u8>,
    /// Bit k: the order of the opponents counts when both are above the player's
    /// hand (0), below it (1), or whatever they hold (2).
    order: u8,
}

impl Ways {
    fn of(coef: &[f32], ocoef: &[f32]) -> Ways {
        let on = |at: &[usize]| at.iter().any(|&k| coef[k] != 0.0);
        let show = match (on(&[0, 1, 3, 4]), on(&[2, 5]), on(&[6, 7])) {
            (false, false, false) => None,
            (false, true, false) => Some(0),
            (false, false, true) => Some(1),
            (true, false, false) => Some(2),
            _ => Some(3),
        };
        let orders = ocoef.chunks(2).enumerate();
        let order = orders.fold(0, |all, (k, c)| all | u8::from(c != [0.0; 2]) << k);
        Ways { show, order }
    }
}

fn terminals(spot: &MwSpot, layout: &Layout) -> Terminals {
    let tree = &spot.tree;
    let nn = tree.nodes.len();
    let mut node_class = vec![-1i32; nn];
    let mut node_river = vec![-1i32; nn];
    let mut classes: HashMap<Vec<u32>, i32> = HashMap::new();
    let mut coef: Vec<f32> = Vec::new();
    let mut ocoef: Vec<f32> = Vec::new();
    let mut river_slots = vec![-1i32; spot.river.entries.len()];
    let mut river_keys: Vec<usize> = Vec::new();
    let mut class_of = |node: &MwNode| {
        let mut c27 = [0f32; 27];
        for p in 0..NP {
            let cf = super::eval::basis_coeffs(&spot.payoff_table(node, p));
            for x in 0..3 {
                for y in 0..3 {
                    c27[p * 9 + x * 3 + y] = cf[x][y] as f32;
                }
            }
        }
        // Opponents' order under ICM: above / below p when p is live,
        // over all hands when p has folded (see multiway::icm).
        let mut o18 = [0f32; 18];
        if let (Some(icm), KIND_TERM_SHOWDOWN) = (&spot.icm, node.kind) {
            for p in 0..NP {
                let o = icm.order(node, p);
                let at = if node.live & (1 << p) == 0 {
                    [4, 5, 99, 99]
                } else {
                    [0, 1, 2, 3]
                };
                for k in 0..4 {
                    if at[k] < 6 {
                        o18[p * 6 + at[k]] = o[k] as f32;
                    }
                }
            }
        }
        let key: Vec<u32> = c27.iter().chain(&o18).map(|v| v.to_bits()).collect();
        let next = classes.len() as i32;
        *classes.entry(key).or_insert_with(|| {
            coef.extend_from_slice(&c27);
            ocoef.extend_from_slice(&o18);
            next
        })
    };
    // An end's money follows from what everybody put in and who is still in. Every
    // board has the same few ends, so a table of the last ones knows nearly all.
    let mut seen = vec![(u128::MAX, 0); 1 << 10];
    for (n, node) in tree.nodes.iter().enumerate() {
        if (node.kind != KIND_TERM_FOLD && node.kind != KIND_TERM_SHOWDOWN) || !layout.swept(n) {
            continue;
        }
        let [a, b, c] = node.put.map(|x| u128::from(x.to_bits()));
        let end = u128::from(node.live) << 96 | a << 64 | b << 32 | c;
        let mixed = end.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835);
        let last = &mut seen[(mixed >> 118) as usize];
        if last.0 != end {
            *last = (end, class_of(node));
        }
        node_class[n] = last.1;
        if node.kind == KIND_TERM_SHOWDOWN {
            let k = spot.river.key(layout.dealt[n].as_slice());
            if river_slots[k] < 0 {
                river_slots[k] = river_keys.len() as i32;
                river_keys.push(k);
            }
            node_river[n] = river_slots[k];
        }
    }
    let ways = (coef.chunks(27).zip(ocoef.chunks(18)))
        .map(|(c, o)| std::array::from_fn(|p| Ways::of(&c[p * 9..][..9], &o[p * 6..][..6])))
        .collect();
    if coef.is_empty() {
        coef.push(0.0);
        ocoef.push(0.0);
    }
    Terminals {
        node_class,
        node_river,
        coef,
        ocoef,
        ways,
        river_keys,
    }
}

/// Host-side layout of the tree for the kernels.
struct Plan {
    sweeps: Vec<Sweep>,
    /// Decisions, level by level (with their place in the f32 or 16-bit arenas).
    acts: Vec<Act>,
    ends: Vec<End>,
    /// Lists of ends for the kernels of ends.cu: number | kind << 30.
    lists: Vec<u32>,
    deals: Vec<Deal>,
    cards: Vec<Card>,
    edges: Vec<Edge>,
    cfv_slots: usize,
    avg_cfv_slots: usize,
    reach_slots: [usize; NP],
    coef: Vec<f32>,
    ocoef: Vec<f32>,
}

/// The nodes of one level, by the tree's numbers (ends: by their own).
#[derive(Clone, Default)]
struct Level {
    acts: [Vec<u32>; NP],
    deals: Vec<u32>,
    folds: Vec<u32>,
    shows: Vec<u32>,
    edges: Vec<Edge>,
}

impl Plan {
    fn build(
        spot: &MwSpot,
        layout: &Layout,
        term: Terminals,
        groups: &[Vec<u8>],
    ) -> Result<Plan, String> {
        let tree = &spot.tree;
        let nn = tree.nodes.len();
        let gpu_nn = layout.order.len();
        // The card's number of each swept node: the tree's own when all are.
        let whole = gpu_nn == nn;
        let mut dense_of = vec![u32::MAX; if whole { 0 } else { nn }];
        if !whole {
            for (d, &orig_n) in layout.nodes.iter().enumerate() {
                dense_of[orig_n as usize] = d as u32;
            }
        }
        let on_card = |n: u32| if whole { n } else { dense_of[n as usize] };
        let mut group_of = [usize::MAX; 52];
        for (g, cards) in groups.iter().enumerate() {
            for &c in cards {
                group_of[c as usize] = g;
            }
        }
        // Sweep of each node: 0 = root part, 1 + group.
        let sweep_of = |n: usize| -> usize {
            match layout.seg[n] {
                0 => 0,
                s => 1 + group_of[s as usize - 1],
            }
        };
        let num_sweeps = 1 + groups.len();
        let mut num_levels = vec![0usize; num_sweeps];
        for &n in &layout.order {
            let s = sweep_of(n as usize);
            num_levels[s] = num_levels[s].max(layout.level[n as usize] as usize + 1);
        }

        // cfv slots: index within (sweep, level); halves alternate by level
        // parity; group roots get resident slots after both halves.
        let mut width: Vec<Vec<u32>> = num_levels.iter().map(|&l| vec![0u32; l]).collect();
        let mut cfv_slot = vec![0u32; gpu_nn];
        let mut root_idx = vec![u32::MAX; gpu_nn];
        let mut roots = 0u32;
        for &orig_n in &layout.order {
            let (n, d) = (orig_n as usize, on_card(orig_n) as usize);
            let s = sweep_of(n);
            let l = layout.level[n] as usize;
            if s > 0 && l == 0 {
                root_idx[d] = roots;
                roots += 1;
            } else {
                cfv_slot[d] = width[s][l];
                width[s][l] += 1;
            }
        }
        let w = width
            .iter()
            .flat_map(|v| v.iter().copied())
            .max()
            .unwrap_or(0);
        for (d, &orig_n) in layout.nodes.iter().enumerate() {
            if root_idx[d] != u32::MAX {
                cfv_slot[d] = 2 * w + root_idx[d];
            } else if layout.level[orig_n as usize] % 2 == 1 {
                cfv_slot[d] += w;
            }
        }

        // avg_cfv slots (internal nodes only: terminals are read from `cfv`).
        let mut avg_width: Vec<Vec<u32>> = num_levels.iter().map(|&l| vec![0u32; l]).collect();
        let mut avg_cfv_slot = vec![0u32; gpu_nn];
        let mut avg_root_idx = vec![u32::MAX; gpu_nn];
        let mut avg_roots = 0u32;
        for &orig_n in &layout.order {
            let (n, d) = (orig_n as usize, on_card(orig_n) as usize);
            if term.node_class[n] >= 0 {
                continue;
            }
            let s = sweep_of(n);
            let l = layout.level[n] as usize;
            if s > 0 && l == 0 {
                avg_root_idx[d] = avg_roots;
                avg_roots += 1;
            } else {
                avg_cfv_slot[d] = avg_width[s][l];
                avg_width[s][l] += 1;
            }
        }
        let avg_w = avg_width
            .iter()
            .flat_map(|v| v.iter().copied())
            .max()
            .unwrap_or(0);
        for (d, &orig_n) in layout.nodes.iter().enumerate() {
            if term.node_class[orig_n as usize] >= 0 {
                continue;
            }
            if avg_root_idx[d] != u32::MAX {
                avg_cfv_slot[d] = 2 * avg_w + avg_root_idx[d];
            } else if layout.level[orig_n as usize] % 2 == 1 {
                avg_cfv_slot[d] += avg_w;
            }
        }

        // Reach slots (BFS order: parents first). The root part counts from
        // 0 with the owner trick; every group counts from the root part's
        // total, sharing one scratch region.
        let mut reach_slot: [Vec<u32>; NP] = std::array::from_fn(|_| vec![0u32; gpu_nn]);
        let mut next_slot: Vec<[usize; NP]> = vec![layout.root_slots; num_sweeps];
        next_slot[0] = [1; NP];
        let mut kids: Vec<(usize, bool)> = Vec::new();
        for &orig_n in &layout.order {
            let (n, d) = (orig_n as usize, on_card(orig_n) as usize);
            let node = &tree.nodes[n];
            kids.clear();
            match node.kind {
                KIND_ACTION => kids.extend(
                    (0..node.num_children as usize).map(|a| (tree.child(node, a) as usize, false)),
                ),
                KIND_CHANCE => kids.extend(
                    (0..52usize)
                        .map(|c| tree.children[node.children_start as usize + c])
                        .filter(|&ch| ch != SENTINEL && layout.swept(ch as usize))
                        .map(|ch| (ch as usize, true)),
                ),
                _ => {}
            }
            for &(c, chance) in &kids {
                let cd = on_card(c as u32) as usize;
                let s = sweep_of(c);
                for k in 0..NP {
                    if chance || (node.kind == KIND_ACTION && node.player as usize == k) {
                        reach_slot[k][cd] = next_slot[s][k] as u32;
                        next_slot[s][k] += 1;
                    } else {
                        reach_slot[k][cd] = reach_slot[k][d];
                    }
                }
            }
        }
        let reach_slots: [usize; NP] =
            std::array::from_fn(|k| next_slot.iter().map(|x| x[k]).max().unwrap());

        // The nodes of every level, and everything the kernels ask of them.
        let mut by: Vec<Vec<Level>> = (num_levels.iter())
            .map(|&l| vec![Level::default(); l])
            .collect();
        let mut entry: Vec<Vec<Edge>> = vec![Vec::new(); num_sweeps];
        let mut ends = Vec::with_capacity(layout.records.ends as usize);
        for &n in &layout.order {
            let node = &tree.nodes[n as usize];
            let (s, d) = (sweep_of(n as usize), on_card(n) as usize);
            let level = &mut by[s][layout.level[n as usize] as usize];
            match node.kind {
                KIND_ACTION => level.acts[node.player as usize].push(n),
                KIND_CHANCE => {
                    level.deals.push(n);
                    let start = node.children_start as usize;
                    for (card, &child) in tree.children[start..start + 52].iter().enumerate() {
                        if child == SENTINEL || !layout.swept(child as usize) {
                            continue;
                        }
                        let to = on_card(child) as usize;
                        let edge = Edge {
                            from: std::array::from_fn(|k| reach_slot[k][d]),
                            to: std::array::from_fn(|k| reach_slot[k][to]),
                            card: card as u32,
                            spare: 0,
                        };
                        match sweep_of(child as usize) {
                            own if own == s => level.edges.push(edge),
                            group => entry[group].push(edge),
                        }
                    }
                }
                KIND_TERM_FOLD | KIND_TERM_SHOWDOWN => {
                    if ends.len() >= (1 << 30) {
                        return Err("too many terminal ends for the graphics card".into());
                    }
                    let list = match node.kind {
                        KIND_TERM_FOLD => &mut level.folds,
                        _ => &mut level.shows,
                    };
                    list.push(ends.len() as u32);
                    ends.push(End {
                        value: cfv_slot[d],
                        reach: std::array::from_fn(|k| reach_slot[k][d]),
                        class: term.node_class[n as usize] as u32,
                        board: term.node_river[n as usize] as u32,
                    });
                }
                _ => return Err("unknown node kind".into()),
            }
        }
        let is_end = |n: u32| term.node_class[n as usize] >= 0;
        let act = |&n: &u32| {
            let node = &tree.nodes[n as usize];
            let (p, na) = (node.player as usize, node.num_children as usize);
            let to = |a: usize| on_card(tree.child(node, a)) as usize;
            let goes_on = |&a: &usize| !is_end(tree.child(node, a));
            let (d, first) = (on_card(n) as usize, to(0));
            Act {
                off: layout.data_offset[n as usize],
                lock: SENTINEL,
                node: d as u32,
                who: p as u32 | (na as u32) << 8,
                ends: (0..na.min(MAX_ACTIONS_BOTH))
                    .filter(|a| !goes_on(a))
                    .fold(0, |bits, a| bits | 1 << a),
                value: [cfv_slot[d], cfv_slot[first]],
                reach: [reach_slot[p][d], reach_slot[p][first]],
                avg: [
                    avg_cfv_slot[d],
                    (0..na).find(goes_on).map_or(0, |a| avg_cfv_slot[to(a)]),
                ],
            }
        };
        let deal = |n: u32, cards: &mut Vec<Card>| {
            let (node, d) = (&tree.nodes[n as usize], on_card(n) as usize);
            let (start, first) = (node.children_start as usize, cards.len());
            for at in start..start + 52 {
                let child = layout.children(spot)[at];
                if child == SENTINEL {
                    continue;
                }
                let to = on_card(child) as usize;
                let swap = layout.twins.as_ref().map_or(0, |t| t.perm[at]);
                let count = layout.folded.as_ref().map_or(1, |f| f.count[at]);
                cards.push(Card {
                    value: cfv_slot[to],
                    avg: match is_end(child) {
                        true => SENTINEL,
                        false => avg_cfv_slot[to],
                    },
                    how: (at - start) as u32 | u32::from(swap) << 8 | u32::from(count) << 16,
                    spare: 0,
                });
            }
            Deal {
                value: cfv_slot[d],
                avg: avg_cfv_slot[d],
                part: 1.0 / (44 - node.street as i32) as f32,
                first: first as u32,
                count: (cards.len() - first) as u32,
                all: cards[first..].iter().map(|c| c.how >> 16).sum(),
            }
        };

        // Work lists, sweep by sweep, level by level.
        let (mut acts, mut deals, mut cards) = (Vec::new(), Vec::new(), Vec::new());
        let (mut edges, mut lists) = (Vec::new(), Vec::new());
        let mut sweeps = Vec::with_capacity(num_sweeps);
        for (levels, entry) in by.iter().zip(&entry) {
            let mut sw = Sweep {
                entry: add_list(&mut edges, entry),
                levels: Vec::new(),
            };
            for level in levels {
                let own: Vec<Deal> = level.deals.iter().map(|&n| deal(n, &mut cards)).collect();
                sw.levels.push(LevelSpans {
                    acts: level.acts.each_ref().map(|nodes| {
                        let nodes: Vec<Act> = nodes.iter().map(act).collect();
                        add_list(&mut acts, &nodes)
                    }),
                    deals: add_list(&mut deals, &own),
                    edges: add_list(&mut edges, &level.edges),
                    ends: term.ends(&ends, level, &mut lists),
                });
            }
            sweeps.push(sw);
        }
        if i32::try_from(acts.len()).is_err()
            || i32::try_from(lists.len()).is_err()
            || i32::try_from(deals.len()).is_err()
            || i32::try_from(edges.len()).is_err()
            || u32::try_from(cards.len()).is_err()
        {
            return Err("too many GPU work items for 32-bit span indices".into());
        }

        Ok(Plan {
            sweeps,
            acts,
            ends,
            lists,
            deals,
            cards,
            edges,
            cfv_slots: 2 * w as usize + roots as usize,
            avg_cfv_slots: 2 * avg_w as usize + avg_roots as usize,
            reach_slots,
            coef: term.coef,
            ocoef: term.ocoef,
        })
    }
}

/// What a list has gained since it was `start` long.
fn since<T>(list: &[T], start: usize) -> Span {
    Span {
        start: start as i32,
        count: (list.len() - start) as i32,
    }
}

/// Puts `more` at the end of `list`.
fn add_list<T: Copy>(list: &mut Vec<T>, more: &[T]) -> Span {
    let start = list.len();
    list.extend_from_slice(more);
    since(list, start)
}

impl Terminals {
    /// The lists of the hands that end on a level, by the player whose values are
    /// worked out. One board's showdowns come together, and of those the ones for
    /// one kernel.
    fn ends(&self, all: &[End], level: &Level, lists: &mut Vec<u32>) -> [Ends; NP] {
        let board = |n: &u32| all[*n as usize].board as usize;
        // (counted out by board: there are too many to be sorted)
        let mut from = vec![0u32; self.river_keys.len() + 1];
        level.shows.iter().for_each(|n| from[board(n) + 1] += 1);
        (1..from.len()).for_each(|b| from[b] += from[b - 1]);
        let mut shows = vec![0; level.shows.len()];
        for n in &level.shows {
            let to = &mut from[board(n)];
            shows[*to as usize] = *n;
            *to += 1;
        }
        std::array::from_fn(|p| {
            let ways = |n: &u32| self.ways[all[*n as usize].class as usize][p];
            let used = |on: &dyn Fn(&Ways) -> bool| self.ways.iter().any(|w| on(&w[p]));
            // every board's showdowns of the first of these kinds, of the next...
            let mut add = |kinds: &[u8], on: &dyn Fn(&Ways, u8) -> bool| {
                let start = lists.len();
                let kinds: Vec<u8> = (kinds.iter().copied())
                    .filter(|&k| used(&|w| on(w, k)))
                    .collect();
                for same in shows.chunk_by(|a, b| board(a) == board(b)) {
                    for &k in &kinds {
                        let of_kind = same.iter().filter(|&n| on(&ways(n), k));
                        lists.extend(of_kind.map(|&n| u32::from(k) << 30 | n));
                    }
                }
                since(lists, start)
            };
            // (1 comes last: q's and r's reaches change places for it)
            let show = add(&[0, 2, 3, 1], &|w, k| w.show == Some(k));
            let order = [&[0, 2][..], &[1]].map(|kinds| add(kinds, &|w, k| w.order >> k & 1 == 1));
            let start = lists.len();
            lists.extend_from_slice(&level.folds);
            lists.extend(level.shows.iter().filter(|&n| ways(n).show.is_none()));
            Ends {
                show,
                order,
                fold: since(lists, start),
            }
        })
    }
}

/// No card of a board: its 47 others are numbered from 0.
const NO_CARD: u8 = 47;

/// What the showdown kernels look up about the river boards (`gto_boards` in
/// ends.cu says what the numbers mean). Every board has as much room in a table
/// as the one that needs the most.
struct Boards {
    /// Places for reaches, strengths, hands that anyone can hold, rows of sums.
    places: usize,
    strengths: usize,
    pairs: usize,
    sums: usize,
    rows: Vec<u32>,
    tab: Vec<u16>,
    below: Vec<u8>,
    pair: Vec<u32>,
    /// The cards that somebody holds, for pots that a fold decided: they count
    /// from 0 there, in `dealt` (the five of each board) and `BoardHands::held`.
    cards: usize,
    dealt: Vec<u64>,
    players: [BoardHands; NP],
}

/// One player's hands in [`Boards`].
#[derive(Default)]
struct BoardHands {
    lines: usize,
    fours: usize,
    cell: Vec<u16>,
    line: Vec<u32>,
    four: Vec<u32>,
    /// Of no board: the first hand of each four, and how many they are << 16;
    /// and the two cards of each hand, a | b << 8.
    first: Vec<u32>,
    held: Vec<u16>,
}

/// The part of [`Boards`] about one board.
struct Board {
    dealt: u64,
    places: usize,
    sums: usize,
    rows: [[u32; 4]; 48],
    tab: Vec<[u16; 50]>,
    below: Vec<[u8; 48]>,
    pairs: Vec<[u32; 2]>,
    cell: [Vec<u16>; NP],
    line: [Vec<[u32; 2]>; NP],
    four: [Vec<[u32; 2]>; NP],
}

impl Boards {
    fn new(spot: &MwSpot, keys: &[usize]) -> Result<Boards, String> {
        let first: [Vec<u32>; NP] = std::array::from_fn(|p| fours_of(&spot.hands[p]));
        let boards: Vec<Board> = keys
            .par_iter()
            .map(|&key| Board::new(spot, key, &first))
            .collect::<Result<_, _>>()?;
        let most = |of: fn(&Board) -> usize| boards.iter().map(of).max().unwrap_or(0);
        let (places, strengths) = (most(|b| b.places), most(|b| b.below.len()));
        let (pairs, sums) = (most(|b| b.pairs.len()), most(|b| b.sums));
        // (what the kernels have bits for; no board and ranges come near it)
        if places > 4096 || strengths > 256 || sums > 32 {
            return Err("a river board has too many strengths for the graphics card".into());
        }
        assert_eq!(
            places % 2,
            0,
            "shared-memory places must stay 16-byte aligned"
        );
        let held = (spot.hands.iter().flatten()).fold(0u64, |all, h| all | h.mask);
        let number = |c: cards::Card| (held & ((1 << c) - 1)).count_ones();
        let dealt = |b: &Board| {
            let cards = (0..52).filter(|&c| b.dealt & held & 1 << c != 0);
            cards.fold(0, |all, c| all | 1 << number(c))
        };
        let mut players: [BoardHands; NP] = Default::default();
        for (p, (player, first)) in players.iter_mut().zip(first).enumerate() {
            let lines = boards.iter().map(|b| b.line[p].len()).max().unwrap_or(0);
            if lines > 512 {
                return Err("a range has too many strengths for the graphics card".into());
            }
            *player = BoardHands {
                lines,
                fours: first.len(),
                cell: boards.iter().flat_map(|b| &b.cell[p]).copied().collect(),
                line: even(&boards, lines, [u32::MAX, 0], |b| &b.line[p]),
                four: even(&boards, 4 * first.len(), [0; 2], |b| &b.four[p]),
                first,
                held: (spot.hands[p].iter())
                    .map(|h| (number(h.c1) | number(h.c2) << 8) as u16)
                    .collect(),
            };
        }
        let empty = u32::from(NO_CARD) << 12 | u32::from(NO_CARD) << 18;
        Ok(Boards {
            places,
            strengths,
            pairs,
            sums,
            rows: even(&boards, 48, [0; 4], |b| &b.rows),
            tab: even(&boards, 48, [0; 50], |b| &b.tab),
            below: even(&boards, strengths, [0; 48], |b| &b.below),
            pair: even(&boards, pairs, [empty, 0], |b| &b.pairs),
            cards: held.count_ones() as usize,
            dealt: boards.iter().map(dealt).collect(),
            players,
        })
    }

    /// Shared memory that a block of ends.cu takes for player p: folds, showdowns,
    /// the opponents' order (`gto_fold_room`, `gto_show` and `gto_order`).
    fn shared(&self, p: usize) -> [usize; 3] {
        let ends = ENDS_IN_A_ROW as usize * 24;
        let cards = self.cards.next_multiple_of(4);
        let lines = self.players[p].lines;
        let tables = 96 + 48 * 100 + self.strengths * 52;
        let both = self.places * 8
            + self.sums * 384
            + 48 * (8 + 16)
            + (self.strengths + 1) * 16
            + 40
            + tables
            + ends;
        [
            cards * ((self.cards | 1) * 8 + 8 + 16 + 4) + 32 + 16 + 40 + ends,
            both + 16 + lines * 16 + 16 + 36,
            both + lines.max(12) * 16 + 16 + 48 + self.places * 4,
        ]
        .map(|bytes| bytes.next_multiple_of(16))
    }

    /// Room for one board, at most.
    fn bytes_of_one(spot: &MwSpot) -> u64 {
        let mut anyone: Vec<u16> = spot.hand_combo.iter().flatten().copied().collect();
        anyone.sort_unstable();
        anyone.dedup();
        let mut bytes = 48 * (16 + 100 + anyone.len().min(140)) + 8 + 8 * anyone.len();
        for hands in &spot.hands {
            let mut with = [0usize; 52];
            for h in hands {
                with[h.c1 as usize] += 1;
                with[h.c2 as usize] += 1;
            }
            // (a card's hands have at most 22 strengths)
            let lines: usize = with.iter().map(|n| n.min(&22).div_ceil(4)).sum();
            bytes += 2 * hands.len() + 8 * lines + 32 * fours_of(hands).len();
        }
        bytes as u64
    }

    fn upload(&self, stream: &Arc<CudaStream>) -> Result<DevBoards, String> {
        let [a, b, c] = &self.players;
        let player = |x: &BoardHands| -> Result<_, String> {
            Ok(DevHands {
                lines: x.lines as i32,
                fours: x.fours as i32,
                cell: upload(stream, &x.cell, 1)?,
                line: upload(stream, &x.line, 1)?,
                four: upload(stream, &x.four, 1)?,
                first: upload(stream, &x.first, 1)?,
                held: upload(stream, &x.held, 1)?,
            })
        };
        Ok(DevBoards {
            sizes: [self.places, self.strengths, self.pairs, self.sums].map(|x| x as i32),
            cards: self.cards as i32,
            rows: upload(stream, &self.rows, 1)?,
            tab: upload(stream, &self.tab, 1)?,
            below: upload(stream, &self.below, 1)?,
            pair: upload(stream, &self.pair, 1)?,
            dealt: upload(stream, &self.dealt, 1)?,
            players: [player(a)?, player(b)?, player(c)?],
        })
    }
}

/// `of` of all boards one after the other, each filled up to `len`.
fn even<T: Copy, const N: usize>(
    boards: &[Board],
    len: usize,
    empty: [T; N],
    of: impl Fn(&Board) -> &[[T; N]],
) -> Vec<T> {
    let mut all = Vec::with_capacity(boards.len() * len * N);
    for (k, b) in boards.iter().enumerate() {
        all.extend_from_slice(of(b).as_flattened());
        all.extend(std::iter::repeat_n(empty, (k + 1) * len - all.len() / N).flatten());
    }
    all
}

/// Neighbours in the list of hands with the same first card, up to four together.
fn fours_of(hands: &[HandInfo]) -> Vec<u32> {
    let mut first = 0;
    let mut fours = Vec::new();
    for same in hands.chunk_by(|a, b| a.c1 == b.c1) {
        for four in same.chunks(4) {
            fours.push(first | (four.len() as u32) << 16);
            first += four.len() as u32;
        }
    }
    fours
}

impl Board {
    fn new(spot: &MwSpot, key: usize, first: &[Vec<u32>; NP]) -> Result<Board, String> {
        let ev = spot.river.entries[key]
            .as_deref()
            .ok_or("river eval missing")?;
        // (`MwRiverTable::key`)
        let dealt = spot.board_mask
            | match spot.river.root_street {
                2 => 0,
                1 => 1 << key,
                _ => 1 << (key / 52) | 1 << (key % 52),
            };
        let mut number = [NO_CARD; 52];
        let left = (0..52).filter(|c| dealt >> c & 1 == 0);
        left.enumerate().for_each(|(i, c)| number[c] = i as u8);
        let of = |c: cards::Card| number[c as usize];

        // every hand that someone holds, the weakest first
        let mut hands: Vec<(u16, u8, u8)> = (ev.places.iter().flatten())
            .map(|h| {
                let [a, b] = h.cards.map(of);
                (h.class, a.min(b), a.max(b))
            })
            .collect();
        hands.sort_unstable();
        hands.dedup();
        let ends = |i: usize| hands.get(i + 1).is_none_or(|next| next.0 != hands[i].0);
        let mut with: [Vec<(u16, u8)>; 48] = std::array::from_fn(|_| Vec::new());
        for &(strength, a, b) in &hands {
            with[a as usize].push((strength, b));
            with[b as usize].push((strength, a));
        }

        let mut rows = [[0u32; 4]; 48];
        let mut tab = vec![[0u16; 50]; 48];
        let mut below = vec![[0u8; 48]; hands.last().map_or(0, |h| h.0 as usize + 1)];
        let mut places = 2; // (the row of cards nobody holds: these two stay empty)
        let mut sums = 2;
        // A thread adds up a card's row, two places at a time: no more threads of a
        // warp than have to may begin a multiple of 16 places apart.
        let mut begin = [[0u8; 8]; 2];
        for (c, hands) in with.iter().enumerate().filter(|(_, h)| !h.is_empty()) {
            let (warp, share) = if c < 32 { (0, 4) } else { (1, 2) };
            while begin[warp][places / 2 % 8] == share {
                places += 2;
            }
            begin[warp][places / 2 % 8] += 1;
            // (nobody holds the others: they are at the empty place behind the last)
            tab[c] = [hands.len() as u16; 50];
            let mut last = 0u64;
            let mut lower = 0;
            let mut from = 0;
            for (j, &(strength, other)) in hands.iter().enumerate() {
                tab[c][other as usize] = strength << 6 | j as u16;
                if hands.get(j + 1).is_some_and(|next| next.0 == strength) {
                    continue;
                }
                last |= 1 << j;
                let to = strength as usize;
                below[from..to].iter_mut().for_each(|b| b[c] = 2 * lower);
                below[to][c] = 2 * lower + 1;
                (lower, from) = (lower + 1, to + 1);
            }
            below[from..].iter_mut().for_each(|b| b[c] = 2 * lower);
            sums = sums.max(lower as usize + 1);
            let room = hands.len() / 4 * 4 + 4;
            rows[c] = [places as u32, room as u32, last as u32, (last >> 32) as u32];
            places += room;
        }
        let place = |a: u8, b: u8| u32::from(tab[a as usize][b as usize] & 63);
        let lower = |strength: u16, c: u8| u32::from(below[strength as usize][c as usize] >> 1);
        let pairs = (hands.iter().enumerate())
            .map(|(i, &(s, a, b))| {
                let at = rows[a as usize][0] + place(a, b);
                let cards = u32::from(a) << 12 | u32::from(b) << 18;
                let below = lower(s, a) | lower(s, b) << 6;
                [
                    at | cards | u32::from(ends(i)) << 31,
                    below | u32::from(s) << 12,
                ]
            })
            .collect();

        let classes = ev.class_pair();
        let mut line: [Vec<[u32; 2]>; NP] = Default::default();
        let four = std::array::from_fn(|p| {
            // the strengths the player has with each card, by fours
            let mut own: [Vec<u16>; 48] = std::array::from_fn(|_| Vec::new());
            for h in &ev.places[p] {
                for c in h.cards.map(of) {
                    let own = &mut own[c as usize];
                    if own.last() != Some(&h.class) {
                        own.push(h.class);
                    }
                }
            }
            let mut start = [0; 48];
            for (c, own) in own.iter().enumerate() {
                start[c] = line[p].len() * 4;
                for s in own.chunks(4) {
                    let s = |i: usize| u32::from(s[i.min(s.len() - 1)]);
                    line[p].push([c as u32 | s(0) << 8 | s(1) << 17, s(2) | s(3) << 9]);
                }
            }
            let line_of = |c: u8, s: u16| {
                (start[c as usize] + own[c as usize].partition_point(|&x| x < s)) as u32
            };
            let hand = |first: u32, i: usize| {
                let (first, count) = (first as usize & 0xffff, first as usize >> 16);
                let h = &spot.hands[p][first + i.min(count - 1)];
                let (a, b) = (of(h.c1), of(h.c2));
                let cards = |b: u8| u32::from(a) | u32::from(b) << 6;
                if i >= count {
                    return [u32::MAX, cards(NO_CARD)];
                }
                if h.mask & dealt != 0 {
                    return [1 << 31, cards(NO_CARD)];
                }
                let s = classes[h.c1 as usize * 52 + h.c2 as usize] as u16;
                [
                    u32::from(s) | line_of(a, s) << 8 | line_of(b, s) << 19,
                    cards(b) | lower(s, a) << 12 | lower(s, b) << 17 | place(a, b) << 22,
                ]
            };
            let hand = &hand;
            (first[p].iter())
                .flat_map(|&first| (0..4).map(move |i| hand(first, i)))
                .collect()
        });
        let cell = std::array::from_fn(|p| {
            let cards = |h: &HandInfo| u16::from(of(h.c1)) | u16::from(of(h.c2)) << 8;
            spot.hands[p].iter().map(cards).collect()
        });
        Ok(Board {
            dealt,
            places,
            sums,
            rows,
            tab,
            below,
            pairs,
            cell,
            line,
            four,
        })
    }
}

/// [`Boards`] on the card.
struct DevBoards {
    /// places, strengths, pairs, sums
    sizes: [i32; 4],
    cards: i32,
    rows: CudaSlice<u32>,
    tab: CudaSlice<u16>,
    below: CudaSlice<u8>,
    pair: CudaSlice<u32>,
    dealt: CudaSlice<u64>,
    players: [DevHands; NP],
}

struct DevHands {
    lines: i32,
    fours: i32,
    cell: CudaSlice<u16>,
    line: CudaSlice<u32>,
    four: CudaSlice<u32>,
    first: CudaSlice<u32>,
    held: CudaSlice<u16>,
}

/// The kernels of ends.cu, each for up to 512 hands of both opponents together
/// and for more, and the shared memory their blocks take for each player.
struct EndKernels {
    fold: [CudaFunction; 2],
    show: [CudaFunction; 2],
    /// Tournament prizes only.
    order: Option<[CudaFunction; 2]>,
    /// fold, show, order
    shared: [[usize; 3]; NP],
}

impl EndKernels {
    fn load(module: &Arc<CudaModule>, boards: &Boards, icm: bool) -> Result<EndKernels, String> {
        let shared = std::array::from_fn(|p| boards.shared(p));
        let load = |name: &str, k: usize| -> Result<CudaFunction, String> {
            let f = module.load_function(name).map_err(e)?;
            let need = shared.iter().map(|x| x[k]).max().unwrap_or(0);
            // (a card gives 48 KB without being asked)
            f.set_attribute(
                sys::CUfunction_attribute::CU_FUNC_ATTRIBUTE_MAX_DYNAMIC_SHARED_SIZE_BYTES,
                need as i32,
            )
            .map_err(|err| format!("{name} needs {need} bytes of shared memory: {err:?}"))?;
            Ok(f)
        };
        let order =
            || Ok::<_, String>([load("mw_quick_order", 2)?, load("mw_quick_order_wide", 2)?]);
        Ok(EndKernels {
            fold: [load("mw_quick_fold", 0)?, load("mw_quick_fold_wide", 0)?],
            show: [load("mw_quick_show", 1)?, load("mw_quick_show_wide", 1)?],
            order: icm.then(order).transpose()?,
            shared,
        })
    }
}

/// Device memory a spot needs: (fully resident with f32 arenas, smallest
/// workable plan). The second decides whether the GPU can take it at all.
pub fn estimate_device_bytes(spot: &MwSpot, algo: Algorithm) -> (u64, u64) {
    let (full, min, _) = estimate(spot, algo, false);
    (full, min)
}

/// `estimate_device_bytes`, then the least memory a solve needs when it may
/// use small numbers ([`SmallNumbers::ToFit`]).
pub fn estimate_with_small(spot: &MwSpot, algo: Algorithm) -> (u64, u64, u64) {
    estimate(spot, algo, true)
}

fn estimate(spot: &MwSpot, algo: Algorithm, with_small: bool) -> (u64, u64, u64) {
    let Ok(layout) = Layout::build(spot, true, None) else {
        return (0, 0, 0);
    };
    let rivers = terminals(spot, &layout).river_keys.len();
    let all = layout.cards_present();
    let single: Vec<Vec<u8>> = if all.is_empty() {
        vec![]
    } else {
        vec![all.clone()]
    };
    let full =
        plan_bytes(spot, &layout, &single, (Storage::F32, None), algo, rivers).total() + HEADROOM;
    let singles: Vec<Vec<u8>> = all.iter().map(|&c| vec![c]).collect();
    let max_na = max_actions(spot);
    let storage = if max_na > MAX_ACTIONS_Q {
        Storage::F32
    } else {
        Storage::Compressed
    };
    let min = plan_bytes(spot, &layout, &singles, (storage, None), algo, rivers).total() + HEADROOM;
    let min = min.min(full);
    let small = if with_small && can_be_small(spot, algo) {
        let kind = (Storage::Compressed, Some(RiverMode::CompactU8Sqrt));
        plan_bytes(spot, &layout, &singles, kind, algo, rivers).total() + HEADROOM
    } else {
        min
    };
    (full, min, small.min(min))
}

/// `SOLVER_GPU_MEM_GB`: the bytes a solve may plan for, whatever is free.
fn budget_override() -> Option<u64> {
    let gb = std::env::var("SOLVER_GPU_MEM_GB").ok()?.parse::<f64>().ok();
    gb.map(|gb| (gb * 1e9) as u64)
}

/// How much of a card with `total` bytes a three-player solve may need by
/// `estimate_with_small`, however much of it is free. On Windows (WDDM)
/// allocations past physical VRAM succeed but page to system RAM, where a solve
/// runs ten times slower. What other programs hold now is counted
/// (`device::memory`, `device::left_now`), but they may want more while a long
/// solve runs, so 12% of the card stay free there.
pub fn card_share(total: u64) -> u64 {
    match budget_override() {
        Some(bytes) => bytes + HEADROOM,
        None if cfg!(windows) => total - total / 8,
        None => total,
    }
}

/// Device bytes a solve may plan for.
fn device_budget(free: u64, total: u64) -> u64 {
    budget_override().unwrap_or_else(|| free.min(card_share(total)).saturating_sub(HEADROOM))
}

/// Overrides for tests and tuning.
#[derive(Clone, Debug, Default)]
pub struct MwGpuOptions {
    /// Arena storage on the device (default: f32 when it fits).
    pub storage: Option<Storage>,
    /// Device bytes to plan for (default: free memory minus headroom).
    pub budget_bytes: Option<u64>,
    /// Sweep the subtrees below the first chance layer in groups of at most
    /// this many cards (default: as few groups as fit).
    pub max_cards_per_group: Option<usize>,
    /// Sweep every branch, equivalent suits included.
    pub no_isomorphism: bool,
    /// Small numbers, for spots that do not fit otherwise.
    pub small: SmallNumbers,
    /// Solve one card of each group of similar turn and river cards: a smaller
    /// game, only good to start the real one from (`first_pass.rs`).
    pub clusters: Option<Clusters>,
}

/// Every player's root value per hand: best responding, playing its average.
type RootValues = ([Vec<f32>; NP], [Vec<f32>; NP]);

enum DevArenas {
    F32 {
        reg: [CudaSlice<f32>; NP],
        str: [CudaSlice<f32>; NP],
        prd: Option<[CudaSlice<f32>; NP]>,
    },
    Q {
        reg: [CudaSlice<i16>; NP],
        str: [CudaSlice<u16>; NP],
        prd: Option<[CudaSlice<i16>; NP]>,
        rsc: [CudaSlice<f32>; NP],
        ssc: [CudaSlice<f32>; NP],
        psc: Option<[CudaSlice<f32>; NP]>,
    },
}

/// What a solve in small numbers has besides the normal buffers. Its reaches
/// are packed in `Bufs::reach`, two to an f32.
struct Small {
    river: RiverMode,
    /// The river's regrets and strategy sums (none when `river` keeps them in
    /// 16 bits with the rest), in bytes.
    arenas: Option<[[CudaSlice<u8>; NP]; 2]>,
    split: SplitRiver,
}

impl Small {
    /// The kernels' arguments for the river arenas of `players`.
    fn args(&self, stream: &CudaStream, players: &[usize]) -> Vec<u64> {
        let mut v = vec![self.river.kernel_code() as u64];
        for which in 0..2 {
            let arena = |&p: &usize| {
                self.arenas
                    .as_ref()
                    .map_or(0, |a| ptr(&a[which][p], stream))
            };
            v.extend(players.iter().map(arena));
        }
        v
    }

    /// The river's part of a download, the average only where it is asked for:
    /// these are numbers to a scale that comes with the rest.
    fn download_river(
        &self,
        stream: &Arc<CudaStream>,
        s: &mut MwSolver,
        include_strat: bool,
    ) -> Result<(), String> {
        let Some(arenas) = &self.arenas else {
            return Ok(());
        };
        for p in 0..NP {
            let runs = &self.split.parts[1][p].runs;
            let stores = [&mut s.regrets[p], &mut s.strat[p]].into_iter();
            for (which, store) in stores.take(1 + include_strat as usize).enumerate() {
                let host = small::numbers_of(store);
                unpack_river(stream, self.river, &arenas[which][p], which, runs, host)?;
            }
        }
        Ok(())
    }
}

/// The decisions a solve holds fixed, as `MwSolver` has them.
#[derive(Default)]
struct Locks {
    plays: HashMap<u32, Vec<f32>>,
    labels: HashMap<u32, String>,
    /// No round has played them yet.
    moved: bool,
}

impl Locks {
    fn of(s: &MwSolver) -> Locks {
        Locks {
            plays: s.locks.clone(),
            labels: s.lock_labels.clone(),
            moved: s.locks_moved,
        }
    }

    fn bytes(&self) -> u64 {
        self.plays.values().map(|play| play.len() as u64 * 4).sum()
    }

    /// Tells the decisions among `acts` that are held fixed where to find their
    /// strategy, and gives these one after the other. `nodes`: the tree's number
    /// of each of the card's nodes (`Layout::nodes`).
    fn put_into(
        &self,
        acts: &mut [Act],
        nodes: &[u32],
        hands: &[Vec<HandInfo>; NP],
    ) -> Result<Vec<f32>, String> {
        let (mut all, mut held) = (Vec::new(), 0);
        if self.plays.is_empty() {
            return Ok(all);
        }
        for act in acts {
            let node = nodes[act.node as usize];
            let Some(play) = self.plays.get(&node) else {
                continue;
            };
            let (player, actions) = ((act.who & 255) as usize, (act.who >> 8) as usize);
            if play.len() != actions * hands[player].len() {
                return Err(format!("the lock at node {node} is of another game"));
            }
            let at = u32::try_from(all.len()).ok().filter(|&at| at != SENTINEL);
            act.lock = at.ok_or("too many locked decisions for the graphics card")?;
            all.extend_from_slice(play);
            held += 1;
        }
        match held == self.plays.len() {
            true => Ok(all),
            false => Err("a lock lies on a branch this solve does not visit".into()),
        }
    }
}

struct Bufs {
    acts: CudaSlice<Act>,
    ends: CudaSlice<End>,
    lists: CudaSlice<u32>,
    deals: CudaSlice<Deal>,
    cards: CudaSlice<Card>,
    edges: CudaSlice<Edge>,
    cfv: CudaSlice<f32>,
    reach: [CudaSlice<f32>; NP],
    weights: [CudaSlice<f32>; NP],
    mask: [CudaSlice<u64>; NP],
    /// Every player's hands under each suit permutation, one after the other
    /// (nothing without suit isomorphism).
    hand_perm: [CudaSlice<u32>; NP],
    coef: CudaSlice<f32>,
    ocoef: CudaSlice<f32>,
    boards: DevBoards,
    lock_sigma: CudaSlice<f32>,
    /// {pos, neg, strat, iteration bits}
    disc: CudaSlice<f32>,
    arenas: DevArenas,
}

/// Raw device pointer of a buffer. Event tracking is disabled (everything
/// runs on one stream), so the guard carries no synchronization.
fn ptr<T>(s: &CudaSlice<T>, stream: &CudaStream) -> u64 {
    s.device_ptr(stream).0
}

/// Uploads `v`, or `len` zeros when it is empty (kernels never read the
/// arena of a player without decisions, but allocations must be non-empty).
fn upload<T: DeviceRepr + ValidAsZeroBits>(
    stream: &Arc<CudaStream>,
    v: &[T],
    len: usize,
) -> Result<CudaSlice<T>, String> {
    if v.is_empty() {
        stream.alloc_zeros::<T>(len.max(1)).map_err(e)
    } else {
        stream.clone_htod(v).map_err(e)
    }
}

/// Captured CUDA graphs for fused best-response + average-strategy evaluation.
struct EvalGraphs {
    down: CudaGraph,
    parts: Vec<CudaGraph>,
}

/// Backing storage for `cfv_avg` during fused Both-mode exploitability.
enum AvgCfv {
    /// Dedicated buffer (when it fits inside `HEADROOM / 2`).
    Own(CudaSlice<f32>),
    /// Zero-VRAM aliasing: reuses `bufs.reach[p]` during player p's eval sweep
    /// and restores player p's reaches before p + 1.
    AliasReach,
}

/// The processor's part of a [`MwGpuSolver`] of a spot, worked out ahead.
pub struct MwGpuReady {
    layout: Layout,
    term: Terminals,
    boards: Boards,
    use_iso: bool,
    /// The solver has regrets by now but no sums.
    no_sums: bool,
}

impl MwGpuReady {
    /// For a solver of `spot` that solves every card.
    pub fn of(spot: &MwSpot, use_iso: bool) -> Result<MwGpuReady, String> {
        Self::build(spot, use_iso, None)
    }

    fn build(
        spot: &MwSpot,
        use_iso: bool,
        clusters: Option<Clusters>,
    ) -> Result<MwGpuReady, String> {
        let layout = Layout::build(spot, use_iso, clusters)?;
        let term = terminals(spot, &layout);
        Ok(MwGpuReady {
            boards: Boards::new(spot, &term.river_keys)?,
            term,
            layout,
            use_iso,
            no_sums: false,
        })
    }

    pub(crate) fn without_sums(mut self) -> MwGpuReady {
        self.no_sums = true;
        self
    }
}

/// What a device solver starts from. Arenas that hold nothing yet are not
/// read: the device's are zeroed instead.
#[derive(Clone, Copy)]
struct Start<'a> {
    solver: Option<&'a MwSolver>,
    no_sums: bool,
}

impl<'a> Start<'a> {
    fn regrets(&self, p: usize) -> Option<&'a Store> {
        self.solver.map(|s| &s.regrets[p])
    }

    fn sums(&self, p: usize) -> Option<&'a Store> {
        let solver = self.solver.filter(|_| !self.no_sums);
        solver.map(|s| &s.strat[p])
    }

    fn preds(&self, p: usize) -> Option<&'a Store> {
        self.solver?.preds.as_ref().map(|preds| &preds[p])
    }
}

pub struct MwGpuSolver {
    pub spot: Arc<MwSpot>,
    pub iteration: u32,
    /// As `MwSolver::regrets_ahead`.
    regrets_ahead: u32,
    pub algo: Algorithm,
    pub storage: Storage,
    _ctx: Arc<CudaContext>,
    stream: Arc<CudaStream>,
    _module: Arc<CudaModule>,
    f_copy_root: CudaFunction,
    f_down_action: CudaFunction,
    f_down_action_q: CudaFunction,
    f_down_chance: CudaFunction,
    ends: EndKernels,
    f_up_chance: CudaFunction,
    f_up_chance_both: CudaFunction,
    f_up_action: CudaFunction,
    f_up_action_both: CudaFunction,
    f_up_action_q: CudaFunction,
    f_up_action_q_both: CudaFunction,
    sweeps: Vec<Sweep>,
    nh: [i32; NP],
    nh_max: i32,
    /// Slots of the average's values, player p's of `nh[p]` floats each.
    avg_cfv_slots: usize,
    root_is_terminal: bool,
    bufs: Bufs,
    /// Lazily initialized backing for fused Both-mode exploitability.
    cfv_avg: Option<AvgCfv>,
    cfv_avg_tried: bool,
    locks: Locks,
    use_iso: bool,
    /// Whether branches are left out that a suit twin stands for.
    twins: bool,
    /// Where each player's arena lies in the full tree's.
    runs: [Vec<Run>; NP],
    /// The tree's number of each node of the card (`Layout::nodes`).
    nodes: Vec<u32>,
    /// Solve in small numbers (None for every spot that fits without).
    small: Option<Small>,
    bytes: GpuBytes,
    /// Reach buffers hold current-strategy reaches for every player.
    reach_current: bool,
    graphs: Option<Vec<CudaGraph>>,
    eval_graphs: Option<EvalGraphs>,
    eval_warmed: bool,
    /// Per-kernel wall time and launch count while profiling (no graphs).
    prof: Option<std::cell::RefCell<HashMap<&'static str, (f64, u64)>>>,
    /// What a solve with `clusters` leaves out.
    folded: Option<Folded>,
    /// Whole iterations run on this device solver: the first loads the kernels.
    ran: u32,
    /// Seconds the last round of `iterate_until` took (none yet: endless).
    round_secs: f64,
}

/// From this many seconds a round on, a solve that may be stopped waits for
/// the card between the parts of a round and asks whether to go on. A shorter
/// round is just played to its end.
const LONG_ROUND_SECS: f64 = 0.5;

impl MwGpuSolver {
    /// Fresh solver (zero regrets) for `spot`.
    pub fn new(spot: Arc<MwSpot>, algo: Algorithm) -> Result<MwGpuSolver, String> {
        Self::build(spot, algo, None, &MwGpuOptions::default(), None)
    }

    pub fn with_options(
        spot: Arc<MwSpot>,
        algo: Algorithm,
        opts: &MwGpuOptions,
    ) -> Result<MwGpuSolver, String> {
        Self::build(spot, algo, None, opts, None)
    }

    /// Continue from a CPU solver's state (any storage), its locks included.
    pub fn from_solver(s: &MwSolver) -> Result<MwGpuSolver, String> {
        Self::from_solver_with(s, &MwGpuOptions::default())
    }

    pub fn from_solver_with(s: &MwSolver, opts: &MwGpuOptions) -> Result<MwGpuSolver, String> {
        Self::from_solver_ready(s, opts, None)
    }

    /// The same with the processor's part already done ([`MwGpuReady::of`] of
    /// the same spot).
    pub fn from_solver_ready(
        s: &MwSolver,
        opts: &MwGpuOptions,
        ready: Option<MwGpuReady>,
    ) -> Result<MwGpuSolver, String> {
        let mut g = Self::build(s.spot.clone(), s.algo, Some(s), opts, ready)?;
        g.iteration = s.iteration;
        g.regrets_ahead = s.regrets_ahead;
        Ok(g)
    }

    fn build(
        spot: Arc<MwSpot>,
        algo: Algorithm,
        init: Option<&MwSolver>,
        opts: &MwGpuOptions,
        ready: Option<MwGpuReady>,
    ) -> Result<MwGpuSolver, String> {
        // an AMD card shows first that it computes what the CPU does
        #[cfg(feature = "rocm")]
        crate::hip::check::passed(crate::hip::check::Kernels::Three)?;
        let use_iso = !opts.no_isomorphism && init.is_none_or(|s| s.use_isomorphism);
        let locks = init.map(Locks::of).unwrap_or_default();
        if !locks.plays.is_empty()
            && (opts.clusters.is_some() || init.is_some_and(|s| s.use_isomorphism != use_iso))
        {
            // (a lock lies on one of the cards it is meant for)
            return Err("a solve with locks visits the cards the CPU visits".into());
        }
        let ready = ready.filter(|r| r.use_iso == use_iso && opts.clusters.is_none());
        let MwGpuReady {
            layout,
            term,
            boards,
            no_sums,
            ..
        } = match ready {
            Some(ready) => ready,
            None => MwGpuReady::build(&spot, use_iso, opts.clusters)?,
        };
        let start = Start {
            solver: init.filter(|s| s.iteration > 0),
            no_sums,
        };
        // (a branch left out may hold a copy of its twin's lock, for Browse)
        let blank = |s: &MwSolver| {
            let nodes = layout.nodes.iter();
            let nodes = nodes.map(|&n| (n, &spot.tree.nodes[n as usize]));
            let mut acts = nodes.filter(|(_, node)| node.kind == KIND_ACTION);
            acts.all(|(n, node)| {
                let p = node.player as usize;
                let mut own = vec![0f32; node.num_children as usize * spot.hands[p].len()];
                [&s.regrets[p], &s.strat[p]].into_iter().all(|store| {
                    // SAFETY: a node's own block, and nothing writes meanwhile.
                    unsafe { store.read_f32(n, node.data_offset, own.len(), &mut own) };
                    own.iter().all(|v| v.to_bits() == 0)
                })
            })
        };
        debug_assert!(
            start.solver.is_some() || init.is_none_or(blank),
            "a solver at iteration 0 holds a solve"
        );
        let ctx = crate::gpu::context()?;
        let stream = ctx.new_stream().map_err(e)?;
        // One stream: cross-stream event tracking is unnecessary and its
        // events would break graph capture.
        unsafe { ctx.disable_event_tracking() };
        let budget = match opts.budget_bytes {
            Some(b) => b,
            None => {
                let (free, total) = crate::device::memory(&ctx)
                    .ok_or("the graphics card's memory could not be read")?;
                device_budget(free, total)
            }
        };
        let mut opts = opts.clone();
        if opts.small == SmallNumbers::ToFit && init.is_some_and(|s| s.storage == Storage::F32) {
            opts.small = SmallNumbers::Never; // they start from 16-bit ones
        }
        let rivers = term.river_keys.len();
        let within = |bytes: u64| {
            let bytes = bytes.saturating_sub(locks.bytes());
            let mut chosen = choose(&spot, &layout, algo, bytes, &opts, rivers);
            if let Ok((.., need)) = &mut chosen {
                need.tables += locks.bytes();
            }
            chosen
        };
        let asked_for = opts.budget_bytes.or_else(budget_override).is_some();
        let left = crate::gpu::left_by_others(budget).filter(|_| !asked_for);
        let modest = left.and_then(|left| within(left).ok());
        // (beside other programs in small numbers only if the card gets those right)
        #[cfg(feature = "rocm")]
        let modest = modest.filter(|(_, small, ..)| {
            use crate::hip::check::{passed, Kernels};
            small.is_none() || passed(Kernels::ThreeSmall).is_ok()
        });
        let (storage, small, groups, bytes) = modest.map_or_else(|| within(budget), Ok)?;
        #[cfg(feature = "rocm")]
        {
            use crate::hip::check::{passed, Kernels};
            if small.is_some() {
                passed(Kernels::ThreeSmall)?;
            }
            match storage {
                _ if locks.plays.is_empty() => {}
                Storage::F32 => passed(Kernels::ThreeLocks)?,
                Storage::Compressed => passed(Kernels::ThreeSmallLocks)?,
            }
        }
        let mut plan = Plan::build(&spot, &layout, term, &groups)?;
        let mut runs = layout.runs(&spot);

        let program = match small {
            None => KERNELS,
            Some(_) => SMALL_KERNELS,
        };
        let module = crate::gpu::programs::module(&ctx, program)?;
        let func = |name: &str| module.load_function(name).map_err(e);
        let ends = EndKernels::load(&module, &boards, spot.icm.is_some())?;

        let up32 = |v: &[u32]| upload(&stream, v, 1);
        let up64 = |v: &[u64]| upload(&stream, v, 1);
        let upf = |v: &[f32]| upload(&stream, v, 1);

        let nh: [usize; NP] = std::array::from_fn(|p| spot.hands[p].len());
        let nh_max = *nh.iter().max().unwrap();
        let hands = &spot.hands;
        let mask: [Vec<u64>; NP] =
            std::array::from_fn(|k| hands[k].iter().map(|h| h.mask).collect());

        let (arenas, small) = match small {
            None => (
                upload_arenas(&stream, &spot, &layout, &runs, storage, algo, start)?,
                None,
            ),
            Some(river) => {
                let (arenas, small) = upload_small(&stream, &spot, &layout, &runs, river, start)?;
                if small.arenas.is_some() {
                    // the 16-bit arenas hold only the first streets
                    for act in &mut plan.acts {
                        act.off = small.split.offset[layout.nodes[act.node as usize] as usize];
                    }
                    runs = std::array::from_fn(|p| small.split.parts[0][p].runs.clone());
                }
                (arenas, Some(small))
            }
        };
        let reach_words = |p: usize| {
            let entries = plan.reach_slots[p] * nh[p];
            match small {
                None => entries,
                Some(_) => entries.div_ceil(2),
            }
        };
        let perms: [Vec<u32>; NP] = std::array::from_fn(|k| match layout.twins {
            Some(_) => (spot.hand_perm[k].iter().flatten())
                .map(|&j| j as u32)
                .collect(),
            None => Vec::new(),
        });
        let lock_sigma = locks.put_into(&mut plan.acts, &layout.nodes, &spot.hands)?;
        let bufs = Bufs {
            acts: upload(&stream, &plan.acts, 1)?,
            ends: upload(&stream, &plan.ends, 1)?,
            lists: up32(&plan.lists)?,
            deals: upload(&stream, &plan.deals, 1)?,
            cards: upload(&stream, &plan.cards, 1)?,
            edges: upload(&stream, &plan.edges, 1)?,
            cfv: stream
                .alloc_zeros::<f32>(plan.cfv_slots.max(1) * nh_max)
                .map_err(e)?,
            reach: [
                stream.alloc_zeros::<f32>(reach_words(0)).map_err(e)?,
                stream.alloc_zeros::<f32>(reach_words(1)).map_err(e)?,
                stream.alloc_zeros::<f32>(reach_words(2)).map_err(e)?,
            ],
            weights: [
                upf(&spot.weights[0])?,
                upf(&spot.weights[1])?,
                upf(&spot.weights[2])?,
            ],
            mask: [up64(&mask[0])?, up64(&mask[1])?, up64(&mask[2])?],
            hand_perm: [up32(&perms[0])?, up32(&perms[1])?, up32(&perms[2])?],
            coef: upf(&plan.coef)?,
            ocoef: upf(&plan.ocoef)?,
            boards: boards.upload(&stream)?,
            lock_sigma: upf(&lock_sigma)?,
            disc: stream.alloc_zeros::<f32>(4).map_err(e)?,
            arenas,
        };

        Ok(MwGpuSolver {
            iteration: 0,
            regrets_ahead: 0,
            algo,
            storage,
            f_copy_root: func("mw_copy_root")?,
            f_down_action: func("mw_down_action")?,
            f_down_action_q: func("mw_down_action_q")?,
            f_down_chance: func("mw_down_chance")?,
            ends,
            f_up_chance: func("mw_up_chance")?,
            f_up_chance_both: func("mw_up_chance_both")?,
            f_up_action: func("mw_up_action")?,
            f_up_action_both: func("mw_up_action_both")?,
            f_up_action_q: func("mw_up_action_q")?,
            f_up_action_q_both: func("mw_up_action_q_both")?,
            sweeps: plan.sweeps,
            nh: nh.map(|x| x as i32),
            nh_max: nh_max as i32,
            avg_cfv_slots: plan.avg_cfv_slots.max(1),
            root_is_terminal: !matches!(spot.tree.nodes[0].kind, KIND_ACTION | KIND_CHANCE),
            bufs,
            cfv_avg: None,
            cfv_avg_tried: false,
            locks,
            use_iso,
            twins: layout.twins.is_some(),
            runs,
            nodes: layout.nodes,
            small,
            bytes,
            reach_current: false,
            graphs: None,
            eval_graphs: None,
            eval_warmed: false,
            prof: None,
            folded: layout.folded,
            ran: 0,
            round_secs: f64::INFINITY,
            spot,
            _ctx: ctx,
            stream,
            _module: module,
        })
    }

    pub fn device_bytes(&self) -> u64 {
        self.bytes.total()
    }

    /// Groups the subtrees below the first chance layer are swept in.
    pub fn num_groups(&self) -> usize {
        self.sweeps.len() - 1
    }

    pub fn describe(&self) -> String {
        let s = match self.storage {
            Storage::F32 => "f32",
            Storage::Compressed => match self.small.as_ref().map(|s| s.river) {
                None => "16-bit",
                Some(RiverMode::Exact16) => "16-bit (reaches too)",
                Some(RiverMode::I8RegretU16Strat) => "16-bit (river 8/16)",
                Some(RiverMode::CompactU8Sqrt) => "16-bit (river 8)",
            },
        };
        let groups = match self.num_groups() {
            0 | 1 => String::new(),
            g => format!(", {g} card groups"),
        };
        format!(
            "{s} arenas, {:.2} GB on the GPU{groups}",
            self.device_bytes() as f64 / 1e9
        )
    }

    /// Time every kernel (synchronizing around each launch; CUDA graphs
    /// are dropped while on). For tuning only.
    pub fn set_profiling(&mut self, on: bool) {
        self.prof = on.then(Default::default);
        self.graphs = None;
        self.eval_graphs = None;
    }

    /// Kernel name, seconds and launches since profiling started, slowest
    /// first.
    pub fn profile(&self) -> Vec<(&'static str, f64, u64)> {
        let mut v: Vec<_> = match &self.prof {
            Some(p) => p.borrow().iter().map(|(&k, &(t, n))| (k, t, n)).collect(),
            None => Vec::new(),
        };
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }

    fn timed(
        &self,
        name: &'static str,
        f: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(prof) = &self.prof else { return f() };
        self.stream.synchronize().map_err(e)?;
        let t = std::time::Instant::now();
        f()?;
        self.stream.synchronize().map_err(e)?;
        let mut p = prof.borrow_mut();
        let x = p.entry(name).or_insert((0.0, 0));
        x.0 += t.elapsed().as_secs_f64();
        x.1 += 1;
        Ok(())
    }

    fn cfg(blocks: i32, threads: u32) -> LaunchConfig {
        LaunchConfig {
            grid_dim: (blocks as u32, 1, 1),
            block_dim: (threads, 1, 1),
            shared_mem_bytes: 0,
        }
    }

    /// Hands of player `only`, or of each of the three (-1).
    fn nh_of(&self, only: i32) -> &[i32] {
        match usize::try_from(only) {
            Ok(p) => &self.nh[p..=p],
            Err(_) => &self.nh,
        }
    }

    /// The river arenas of `players` for the kernels of a solve in small
    /// numbers (nothing otherwise).
    fn small_args(&self, players: &[usize]) -> Vec<u64> {
        let small = self.small.as_ref();
        small.map_or_else(Vec::new, |s| s.args(&self.stream, players))
    }

    fn p<T>(&self, s: &CudaSlice<T>) -> u64 {
        ptr(s, &self.stream)
    }

    fn copy_root(&self) -> Result<(), String> {
        let b = &self.bufs;
        let [nh0, nh1, nh2] = self.nh;
        self.timed("copy_root", || {
            launch!(
                self.stream,
                &self.f_copy_root,
                Self::cfg(8, BLOCK),
                [
                    self.p(&b.weights[0]),
                    self.p(&b.weights[1]),
                    self.p(&b.weights[2]),
                    self.p(&b.reach[0]),
                    self.p(&b.reach[1]),
                    self.p(&b.reach[2]),
                    nh0,
                    nh1,
                    nh2,
                ]
            )
        })
    }

    fn down_edges(&self, sp: Span, only: i32) -> Result<(), String> {
        if sp.count == 0 {
            return Ok(());
        }
        let b = &self.bufs;
        let [nh0, nh1, nh2] = self.nh;
        // (one player's hands after the other's)
        let threads = threads_for(&[self.nh_of(only).iter().sum()]);
        self.timed("down_chance", || {
            launch!(
                self.stream,
                &self.f_down_chance,
                Self::cfg(sp.count, threads),
                [
                    self.p(&b.edges),
                    sp.start,
                    sp.count,
                    only,
                    self.p(&b.mask[0]),
                    self.p(&b.mask[1]),
                    self.p(&b.mask[2]),
                    self.p(&b.reach[0]),
                    self.p(&b.reach[1]),
                    self.p(&b.reach[2]),
                    nh0,
                    nh1,
                    nh2,
                ]
            )
        })
    }

    /// Down sweep of one sweep. mode 0 uses current strategies, 1 average
    /// strategies. only >= 0 recomputes just that player's reach.
    fn down(&self, s: usize, mode: i32, only: i32) -> Result<(), String> {
        let b = &self.bufs;
        let [nh0, nh1, nh2] = self.nh;
        let reach = [
            self.p(&b.reach[0]),
            self.p(&b.reach[1]),
            self.p(&b.reach[2]),
        ];
        let null = 0u64;
        let threads = threads_for(self.nh_of(only));
        let sw = &self.sweeps[s];
        self.down_edges(sw.entry, only)?;
        for ls in &sw.levels {
            let sp = ls.acts(only);
            if sp.count > 0 {
                match &b.arenas {
                    DevArenas::F32 { reg, str, prd } => {
                        let pr = |k: usize| prd.as_ref().map(|x| self.p(&x[k])).unwrap_or(null);
                        self.timed("down_action", || {
                            launch!(
                                self.stream,
                                &self.f_down_action,
                                Self::cfg(sp.count, threads),
                                [
                                    self.p(&b.acts),
                                    sp.start,
                                    sp.count,
                                    mode,
                                    self.p(&reg[0]),
                                    self.p(&reg[1]),
                                    self.p(&reg[2]),
                                    pr(0),
                                    pr(1),
                                    pr(2),
                                    self.p(&str[0]),
                                    self.p(&str[1]),
                                    self.p(&str[2]),
                                    self.p(&b.lock_sigma),
                                    reach[0],
                                    reach[1],
                                    reach[2],
                                    nh0,
                                    nh1,
                                    nh2,
                                ]
                            )
                        })?;
                    }
                    DevArenas::Q {
                        reg,
                        str,
                        prd,
                        rsc,
                        psc,
                        ..
                    } => {
                        let pr = |k: usize| prd.as_ref().map(|x| self.p(&x[k])).unwrap_or(null);
                        let ps = |k: usize| psc.as_ref().map(|x| self.p(&x[k])).unwrap_or(null);
                        let more = self.small_args(&[0, 1, 2]);
                        self.timed("down_action_q", || {
                            launch!(
                                self.stream,
                                &self.f_down_action_q,
                                Self::cfg(sp.count, threads),
                                [
                                    self.p(&b.acts),
                                    sp.start,
                                    sp.count,
                                    mode,
                                    self.p(&reg[0]),
                                    self.p(&reg[1]),
                                    self.p(&reg[2]),
                                    pr(0),
                                    pr(1),
                                    pr(2),
                                    self.p(&str[0]),
                                    self.p(&str[1]),
                                    self.p(&str[2]),
                                    self.p(&rsc[0]),
                                    self.p(&rsc[1]),
                                    self.p(&rsc[2]),
                                    ps(0),
                                    ps(1),
                                    ps(2),
                                    self.p(&b.lock_sigma),
                                    reach[0],
                                    reach[1],
                                    reach[2],
                                    nh0,
                                    nh1,
                                    nh2,
                                ],
                                &more
                            )
                        })?;
                    }
                }
            }
            self.down_edges(ls.edges, only)?;
        }
        Ok(())
    }

    /// What the hands come to that end on a level, for player p: into
    /// `bufs.cfv`, with the kernels of ends.cu.
    fn up_ends(&self, ends: &Ends, p: usize) -> Result<(), String> {
        let b = &self.bufs;
        let (q, r) = others(p);
        let (nh_q, nh_r, nh_max) = (self.nh[q], self.nh[r], self.nh_max);
        let hands = (nh_q + nh_r) as u32;
        // A thread takes 4 hands of the opponents, or 8 (`gto_hands` in ends.cu).
        let (wide, each, least) = match hands {
            0..=256 => (0, 4, 64),
            257..=512 => (0, 4, 128),
            _ => (1, 8, 128),
        };
        let threads = (hands.div_ceil(each).next_multiple_of(32)).max(least);
        assert!(
            hands <= threads * each && threads <= if wide == 0 { 128 } else { 320 },
            "opponent hands {hands} exceed block capacity {threads}*{each}"
        );
        let row = |sp: Span| (sp.count / ENDS_FOR_EACH).clamp(1, ENDS_IN_A_ROW);
        let cfg = |sp: Span, kernel: usize| LaunchConfig {
            grid_dim: ((sp.count as u32).div_ceil(row(sp) as u32), 1, 1),
            block_dim: (threads, 1, 1),
            shared_mem_bytes: self.ends.shared[p][kernel] as u32,
        };
        let (mine, his, other) = (
            &b.boards.players[p],
            &b.boards.players[q],
            &b.boards.players[r],
        );
        if ends.fold.count > 0 {
            let sp = ends.fold;
            self.timed("up_fold", || {
                launch!(
                    self.stream,
                    &self.ends.fold[wide],
                    cfg(sp, 0),
                    [
                        self.p(&b.lists),
                        sp.start,
                        sp.count,
                        row(sp),
                        p as i32,
                        self.p(&b.ends),
                        self.p(&b.coef),
                        self.p(&b.reach[q]),
                        self.p(&b.reach[r]),
                        self.p(&mine.held),
                        self.p(&his.held),
                        self.p(&other.held),
                        b.boards.cards,
                        self.p(&b.boards.dealt),
                        self.p(&mine.first),
                        mine.fours,
                        self.p(&b.cfv),
                        nh_q,
                        nh_r,
                        nh_max,
                    ]
                )
            })?;
        }
        let [places, strengths, pairs, sums] = b.boards.sizes;
        let showdowns =
            |name, kernel: usize, f: &[CudaFunction; 2], coef: &CudaSlice<f32>, sp: Span| {
                if sp.count == 0 {
                    return Ok(());
                }
                self.timed(name, || {
                    launch!(
                        self.stream,
                        &f[wide],
                        cfg(sp, kernel),
                        [
                            self.p(&b.lists),
                            sp.start,
                            sp.count,
                            row(sp),
                            p as i32,
                            self.p(&b.ends),
                            self.p(coef),
                            self.p(&b.reach[q]),
                            self.p(&b.reach[r]),
                            self.p(&b.boards.rows),
                            self.p(&b.boards.tab),
                            self.p(&b.boards.below),
                            self.p(&b.boards.pair),
                            self.p(&his.cell),
                            self.p(&other.cell),
                            self.p(&mine.line),
                            self.p(&mine.four),
                            self.p(&mine.first),
                            places,
                            strengths,
                            pairs,
                            mine.lines,
                            mine.fours,
                            sums,
                            self.p(&b.cfv),
                            nh_q,
                            nh_r,
                            nh_max,
                        ]
                    )
                })
            };
        showdowns("up_show", 1, &self.ends.show, &b.coef, ends.show)?;
        if let Some(f) = &self.ends.order {
            // (they add to what the showdowns came to, and the second to the first)
            for sp in ends.order {
                showdowns("up_order", 2, f, &b.ocoef, sp)?;
            }
        }
        Ok(())
    }

    /// What player p's hands come to where a card is dealt.
    fn up_deals(&self, sp: Span, p: usize) -> Result<(), String> {
        if sp.count == 0 {
            return Ok(());
        }
        let b = &self.bufs;
        self.timed("up_chance", || {
            launch!(
                self.stream,
                &self.f_up_chance,
                Self::cfg(sp.count, threads_for(&[self.nh[p]])),
                [
                    self.p(&b.deals),
                    sp.start,
                    sp.count,
                    self.p(&b.cards),
                    self.p(&b.mask[p]),
                    self.p(&b.hand_perm[p]),
                    self.p(&b.cfv),
                    self.nh[p],
                    self.nh_max,
                ]
            )
        })
    }

    /// Up sweep of one sweep for traverser p. mode 0: CFR update, 1: best
    /// response, 2: average strategy. The root's values end in cfv slot 0.
    fn up(&self, s: usize, p: usize, mode: i32) -> Result<(), String> {
        let b = &self.bufs;
        let pi = p as i32;
        let (nh_p, nh_max) = (self.nh[p], self.nh_max);
        let threads = threads_for(&[nh_p]);
        let null = 0u64;
        for ls in self.sweeps[s].levels.iter().rev() {
            self.up_ends(&ls.ends[p], p)?;
            self.up_deals(ls.deals, p)?;
            let sp = ls.acts(-1);
            if sp.count > 0 {
                match &b.arenas {
                    DevArenas::F32 { reg, str, prd } => {
                        let prd = prd.as_ref().map(|x| self.p(&x[p])).unwrap_or(null);
                        self.timed("up_action", || {
                            launch!(
                                self.stream,
                                &self.f_up_action,
                                Self::cfg(sp.count, threads),
                                [
                                    self.p(&b.acts),
                                    sp.start,
                                    sp.count,
                                    pi,
                                    mode,
                                    self.p(&reg[p]),
                                    prd,
                                    self.p(&str[p]),
                                    self.p(&b.lock_sigma),
                                    self.p(&b.reach[p]),
                                    self.p(&b.disc),
                                    self.p(&b.cfv),
                                    nh_p,
                                    nh_max,
                                ]
                            )
                        })?;
                    }
                    DevArenas::Q {
                        reg,
                        str,
                        prd,
                        rsc,
                        ssc,
                        psc,
                    } => {
                        let prd = prd.as_ref().map(|x| self.p(&x[p])).unwrap_or(null);
                        let psc = psc.as_ref().map(|x| self.p(&x[p])).unwrap_or(null);
                        let more = self.small_args(&[p]);
                        self.timed("up_action_q", || {
                            launch!(
                                self.stream,
                                &self.f_up_action_q,
                                Self::cfg(sp.count, threads),
                                [
                                    self.p(&b.acts),
                                    sp.start,
                                    sp.count,
                                    pi,
                                    mode,
                                    self.p(&reg[p]),
                                    prd,
                                    self.p(&str[p]),
                                    self.p(&rsc[p]),
                                    psc,
                                    self.p(&ssc[p]),
                                    self.p(&b.lock_sigma),
                                    self.p(&b.reach[p]),
                                    self.p(&b.disc),
                                    self.p(&b.cfv),
                                    nh_p,
                                    nh_max,
                                ],
                                &more
                            )
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Fused best-response + average-strategy up sweep for traverser p.
    /// Writes best-response values into `bufs.cfv` and average-strategy values
    /// into `cfv_avg`, running terminal kernels only once.
    fn up_both(&self, s: usize, p: usize, cfv_avg: &CudaSlice<f32>) -> Result<(), String> {
        let b = &self.bufs;
        let pi = p as i32;
        let (nh_p, nh_max) = (self.nh[p], self.nh_max);
        let threads = threads_for(&[nh_p]);
        let cfv_avg_p = self.p(cfv_avg);
        for ls in self.sweeps[s].levels.iter().rev() {
            self.up_ends(&ls.ends[p], p)?;
            let sp = ls.deals;
            if sp.count > 0 {
                self.timed("up_chance_both", || {
                    launch!(
                        self.stream,
                        &self.f_up_chance_both,
                        Self::cfg(sp.count, threads),
                        [
                            self.p(&b.deals),
                            sp.start,
                            sp.count,
                            self.p(&b.cards),
                            self.p(&b.mask[p]),
                            self.p(&b.hand_perm[p]),
                            self.p(&b.cfv),
                            cfv_avg_p,
                            nh_p,
                            nh_max,
                        ]
                    )
                })?;
            }
            let sp = ls.acts(-1);
            if sp.count > 0 {
                match &b.arenas {
                    DevArenas::F32 { str, .. } => {
                        self.timed("up_action_both", || {
                            launch!(
                                self.stream,
                                &self.f_up_action_both,
                                Self::cfg(sp.count, threads),
                                [
                                    self.p(&b.acts),
                                    sp.start,
                                    sp.count,
                                    pi,
                                    self.p(&str[p]),
                                    self.p(&b.lock_sigma),
                                    self.p(&b.cfv),
                                    cfv_avg_p,
                                    nh_p,
                                    nh_max,
                                ]
                            )
                        })?;
                    }
                    DevArenas::Q { str, .. } => {
                        let more = self.small_args(&[p]);
                        self.timed("up_action_q_both", || {
                            launch!(
                                self.stream,
                                &self.f_up_action_q_both,
                                Self::cfg(sp.count, threads),
                                [
                                    self.p(&b.acts),
                                    sp.start,
                                    sp.count,
                                    pi,
                                    self.p(&str[p]),
                                    self.p(&b.lock_sigma),
                                    self.p(&b.cfv),
                                    cfv_avg_p,
                                    nh_p,
                                    nh_max,
                                ],
                                &more
                            )
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Group reaches persist between traversals only with a single group.
    fn groups_resident(&self) -> bool {
        self.sweeps.len() <= 2
    }

    /// Whole-tree down sweep for every player.
    fn down_all(&self, mode: i32) -> Result<(), String> {
        self.copy_root()?;
        for s in 0..self.sweeps.len() {
            self.down(s, mode, -1)?;
        }
        Ok(())
    }

    /// Parts a traversal is played in: one for each card group.
    fn parts(&self) -> usize {
        self.num_groups().max(1)
    }

    /// The players who are in where this tree begins: a branch (`resize`) can
    /// begin after a fold, and who folded decides nothing in it.
    fn who(&self) -> impl DoubleEndedIterator<Item = usize> {
        let live = self.spot.tree.nodes[0].live;
        (0..NP).filter(move |p| live & (1 << p) != 0)
    }

    /// What a round or a check goes through: every one of them, and for each the
    /// parts of the tree.
    fn turns(&self) -> Vec<(usize, usize)> {
        let each = |p| (0..self.parts()).map(move |part| (p, part));
        self.who().flat_map(each).collect()
    }

    /// Part `k` of traversal p of one iteration. The whole traversal: refresh
    /// the reach of the player updated last, then the CFR up sweep (groups
    /// first, then the root part).
    fn traversal(&self, p: usize, k: usize) -> Result<(), String> {
        let last = self.who().rfind(|&q| q < p).or(self.who().next_back());
        let refresh = last.map_or(-1, |q| q as i32);
        if k == 0 {
            self.down(0, 0, refresh)?;
        }
        let group_only = if self.groups_resident() { refresh } else { -1 };
        let s = k + 1;
        if s < self.sweeps.len() {
            self.down(s, 0, group_only)?;
            self.up(s, p, 0)?;
        }
        if s == self.parts() {
            self.up(0, p, 0)?;
        }
        Ok(())
    }

    /// One round. The card is only given the work: `synchronize` waits for it.
    pub fn iterate(&mut self) -> Result<(), String> {
        self.round(None).map(|_| ())
    }

    /// One round, waited for, that a long round leaves early once `quit` says
    /// so: false then. What it had updated stays updated, without counting as
    /// a round: the next one plays all of it again.
    pub fn iterate_until(&mut self, quit: &dyn Fn() -> bool) -> Result<bool, String> {
        let started = std::time::Instant::now();
        let whole = self.round(Some(quit))?;
        self.synchronize()?;
        if whole {
            self.round_secs = started.elapsed().as_secs_f64();
        }
        Ok(whole)
    }

    /// Whether to leave what is being worked out, asked between its parts.
    fn leave(&self, quit: Option<&dyn Fn() -> bool>) -> Result<bool, String> {
        let Some(quit) = quit.filter(|_| self.round_secs >= LONG_ROUND_SECS) else {
            return Ok(false);
        };
        self.synchronize()?;
        Ok(quit())
    }

    /// What a round starts with: its number and its discounts are on the card,
    /// and so is everybody's reach.
    fn begin_round(&mut self) -> Result<(), String> {
        self.iteration += 1;
        self.ran += 1;
        let d = Discounts::for_solve(self.algo, self.spot.board.len(), self.iteration)
            .regrets_ahead(self.algo, self.iteration, self.regrets_ahead);
        self.stream
            .memcpy_htod(
                &[d.pos, d.neg, d.strat, f32::from_bits(self.iteration)],
                &mut self.bufs.disc,
            )
            .map_err(e)?;
        if !self.reach_current {
            self.down_all(0)?;
            self.reach_current = true;
        }
        Ok(())
    }

    /// The part of a round in which player p learns, and nobody else.
    #[cfg(test)]
    fn learn(&mut self, p: usize) -> Result<(), String> {
        self.begin_round()?;
        self.reach_current = false;
        (0..self.parts()).try_for_each(|part| self.traversal(p, part))?;
        self.synchronize()
    }

    /// What `work` starts on the card, kept as one graph instead of run.
    fn record(&self, work: impl FnOnce() -> Result<(), String>) -> Result<CudaGraph, String> {
        self.stream
            .begin_capture(sys::CUstreamCaptureMode::CU_STREAM_CAPTURE_MODE_THREAD_LOCAL)
            .map_err(e)?;
        let res = work();
        let graph = self
            .stream
            .end_capture(
                sys::CUgraphInstantiate_flags::CUDA_GRAPH_INSTANTIATE_FLAG_AUTO_FREE_ON_LAUNCH,
            )
            .map_err(e)?;
        res?;
        graph.ok_or_else(|| "graph capture failed".into())
    }

    fn round(&mut self, quit: Option<&dyn Fn() -> bool>) -> Result<bool, String> {
        self.begin_round()?;
        let turns = self.turns();
        if self.graphs.is_none() && self.ran > 1 && self.prof.is_none() {
            // The first iteration ran eagerly (module JIT, lazy loading);
            // capture the parts of the players' traversals. Kernels read the
            // discounts and the iteration from device memory, so the graphs
            // stay valid.
            let graph = |&(p, part): &(usize, usize)| self.record(|| self.traversal(p, part));
            self.graphs = Some(turns.iter().map(graph).collect::<Result<_, _>>()?);
        }
        for (at, &(p, part)) in turns.iter().enumerate() {
            if self.leave(quit)? {
                self.iteration -= 1;
                self.ran -= 1;
                self.reach_current = false;
                return Ok(false);
            }
            match &self.graphs {
                Some(graphs) => graphs[at].launch().map_err(e)?,
                None => self.traversal(p, part)?,
            }
        }
        Ok(true)
    }

    /// Waits for queued work.
    pub fn synchronize(&self) -> Result<(), String> {
        self.stream.synchronize().map_err(e)
    }

    fn root_values_from(&self, buf: &CudaSlice<f32>, p: usize) -> Result<Vec<f32>, String> {
        let nh = self.nh[p] as usize;
        // The root is level 0, slot 0.
        let view = buf.slice(0..nh);
        let mut out = vec![0f32; nh];
        self.stream.memcpy_dtoh(&view, &mut out).map_err(e)?;
        Ok(out)
    }

    fn root_values(&self, p: usize) -> Result<Vec<f32>, String> {
        self.root_values_from(&self.bufs.cfv, p)
    }

    fn eval_down(&self) -> Result<(), String> {
        self.copy_root()?;
        self.down(0, 1, -1)?;
        if self.groups_resident() {
            for s in 1..self.sweeps.len() {
                self.down(s, 1, -1)?;
            }
        }
        Ok(())
    }

    fn eval_both_part(&self, p: usize, part: usize, backing: &AvgCfv) -> Result<(), String> {
        let (cfv_avg, alias) = match backing {
            AvgCfv::Own(buf) => (buf, false),
            AvgCfv::AliasReach => (&self.bufs.reach[p], true),
        };
        if self.groups_resident() {
            for s in 1..self.sweeps.len() {
                self.up_both(s, p, cfv_avg)?;
            }
            self.up_both(0, p, cfv_avg)?;
        } else {
            let s = part + 1;
            if alias {
                let (q, r) = others(p);
                self.down(s, 1, q as i32)?;
                self.down(s, 1, r as i32)?;
            } else {
                self.down(s, 1, -1)?;
            }
            self.up_both(s, p, cfv_avg)?;
            if s == self.parts() {
                self.up_both(0, p, cfv_avg)?;
            }
        }
        Ok(())
    }

    /// Restore player `p`'s average-strategy reaches after `reach[p]` was used
    /// as `cfv_avg` scratch during player `p`'s eval sweep.
    fn eval_restore_reach(&self, p: usize) -> Result<(), String> {
        self.copy_root()?;
        self.down(0, 1, p as i32)?;
        if self.groups_resident() {
            for s in 1..self.sweeps.len() {
                self.down(s, 1, p as i32)?;
            }
        }
        Ok(())
    }

    /// Diagnostic label for which exploitability path is active (after at least
    /// one `exploitability` call).
    pub fn eval_mode_label(&self) -> &'static str {
        match &self.cfv_avg {
            Some(AvgCfv::Own(_)) => "fused (own)",
            Some(AvgCfv::AliasReach) => "fused (reach-alias)",
            None => "2-pass",
        }
    }

    /// Root values for traverser p under the average strategies (mode 1: p
    /// best responds, 2: p plays its average).
    /// None when `quit` ended it.
    fn eval_values(
        &self,
        p: usize,
        mode: i32,
        quit: Option<&dyn Fn() -> bool>,
    ) -> Result<Option<Vec<f32>>, String> {
        for s in 1..self.sweeps.len() {
            if self.leave(quit)? {
                return Ok(None);
            }
            if !self.groups_resident() {
                self.down(s, 1, -1)?;
            }
            self.up(s, p, mode)?;
        }
        self.up(0, p, mode)?;
        self.root_values(p).map(Some)
    }

    /// Root EVs and best-response gaps (chips) under the average strategy,
    /// computed on the device. Matches `MwSolver::exploitability`.
    pub fn exploitability(&mut self) -> Result<([f64; NP], [f64; NP]), String> {
        let values = self.root_values_all()?;
        Ok(self.evs_and_gaps(&values))
    }

    fn evs_and_gaps(&self, (best, avg): &RootValues) -> ([f64; NP], [f64; NP]) {
        let denom = self.spot.root_triple_mass();
        let mut evs = [0f64; NP];
        let mut gaps = [0f64; NP];
        for p in 0..NP {
            let w = &self.spot.weights[p];
            let dot = |v: &[f32]| {
                w.iter()
                    .zip(v)
                    .map(|(&a, &b)| a as f64 * b as f64)
                    .sum::<f64>()
                    / denom
            };
            let br = dot(&best[p]);
            let ev = dot(&avg[p]);
            evs[p] = ev;
            gaps[p] = (br - ev).max(0.0);
        }
        (evs, gaps)
    }

    /// Every player's counterfactual value per hand at the root under the
    /// average strategies: (when that player best responds, when it plays
    /// its own average). The same numbers as `MwSolver::node_values(0, ..)`
    /// with the range weights as reaches, without downloading the arenas; none
    /// for a player who has folded before this tree begins.
    pub fn root_values_all(&mut self) -> Result<RootValues, String> {
        let values = self.root_values_until(None)?;
        Ok(values.expect("nothing ends it early"))
    }

    fn root_values_until(
        &mut self,
        quit: Option<&dyn Fn() -> bool>,
    ) -> Result<Option<RootValues>, String> {
        self.reach_current = false;
        if !self.cfv_avg_tried {
            self.cfv_avg_tried = true;
            // The values of a player's average lie in his own reaches (no
            // memory, and `down` skips him with card groups). A spot of few
            // nodes has too few reaches for that and gets a small buffer.
            let in_reach =
                |p: usize| self.avg_cfv_slots * self.nh[p] as usize <= self.bufs.reach[p].len();
            let own = if self.who().all(in_reach) {
                0
            } else {
                self.avg_cfv_slots * self.nh_max as usize
            };
            // (the plan has no place for this: it comes out of the spare room)
            let fits = own as u64 * 4 <= HEADROOM / 2;
            if fits && max_actions(&self.spot) <= MAX_ACTIONS_BOTH {
                self.cfv_avg = match own {
                    0 => Some(AvgCfv::AliasReach),
                    _ => self.stream.alloc_zeros::<f32>(own).ok().map(AvgCfv::Own),
                };
            }
        }
        if let Some(backing) = &self.cfv_avg {
            let turns = self.turns();
            if self.eval_graphs.is_none() && self.eval_warmed && self.prof.is_none() {
                let part = |&(p, part): &(usize, usize)| {
                    self.record(|| self.eval_both_part(p, part, backing))
                };
                let graphs = self.record(|| self.eval_down()).and_then(|down| {
                    let parts = turns.iter().map(part).collect::<Result<_, _>>()?;
                    Ok(EvalGraphs { down, parts })
                });
                // (without them a check only takes a little longer)
                self.eval_graphs = graphs.ok();
            }
            match &self.eval_graphs {
                Some(eg) => eg.down.launch().map_err(e)?,
                None => self.eval_down()?,
            }
            let mut best: [Vec<f32>; NP] = Default::default();
            let mut avg: [Vec<f32>; NP] = Default::default();
            for (at, &(p, part)) in turns.iter().enumerate() {
                if self.leave(quit)? {
                    return Ok(None);
                }
                match &self.eval_graphs {
                    Some(eg) => eg.parts[at].launch().map_err(e)?,
                    None => self.eval_both_part(p, part, backing)?,
                }
                if part + 1 < self.parts() {
                    continue;
                }
                best[p] = self.root_values(p)?;
                avg[p] = match backing {
                    _ if self.root_is_terminal => best[p].clone(),
                    AvgCfv::Own(buf) => self.root_values_from(buf, p)?,
                    AvgCfv::AliasReach => self.root_values_from(&self.bufs.reach[p], p)?,
                };
                // (those after p meet p's own play again)
                if matches!(backing, AvgCfv::AliasReach) && at + 1 < turns.len() {
                    self.eval_restore_reach(p)?;
                }
            }
            self.eval_warmed = true;
            return Ok(Some((best, avg)));
        }
        self.eval_down()?;
        let mut best: [Vec<f32>; NP] = Default::default();
        let mut avg: [Vec<f32>; NP] = Default::default();
        for p in self.who() {
            for (values, mode) in [(&mut best, 1), (&mut avg, 2)] {
                let Some(of_p) = self.eval_values(p, mode, quit)? else {
                    return Ok(None);
                };
                values[p] = of_p;
            }
        }
        Ok(Some((best, avg)))
    }

    pub fn progress(&mut self, elapsed: f64) -> Result<MwProgress, String> {
        let progress = self.progress_until(elapsed, None)?;
        Ok(progress.expect("nothing ends it early"))
    }

    /// `progress`, which a solve with long rounds leaves early once `quit`
    /// says so: None then.
    pub fn progress_until(
        &mut self,
        elapsed: f64,
        quit: Option<&dyn Fn() -> bool>,
    ) -> Result<Option<MwProgress>, String> {
        let Some(values) = self.root_values_until(quit)? else {
            return Ok(None);
        };
        let (evs, gaps) = self.evs_and_gaps(&values);
        let mean = gaps.iter().sum::<f64>() / NP as f64;
        Ok(Some(MwProgress {
            iteration: self.iteration,
            gaps,
            evs,
            exploit_chips: mean,
            exploit_pct_pot: mean / self.spot.tree.config.starting_pot * 100.0,
            elapsed_secs: elapsed,
        }))
    }

    /// Downloads the arenas into a CPU solver (same storage as the device)
    /// for queries, saves or further CPU iterations. Under suit isomorphism
    /// the branches not swept stay empty until `ensure_symmetric`.
    pub fn to_cpu(&self) -> Result<MwSolver, String> {
        self.download_cpu(true)
    }

    /// Downloads what the solve learned without its average, which stays
    /// empty; after a first pass the branches it left out are filled too.
    pub fn to_cpu_regrets(&self) -> Result<MwSolver, String> {
        self.download_cpu(false)
    }

    fn download_cpu(&self, include_strat: bool) -> Result<MwSolver, String> {
        let mut s = MwSolver::new(self.spot.clone(), self.storage);
        s.algo = self.algo;
        s.iteration = self.iteration;
        s.regrets_ahead = self.regrets_ahead;
        s.use_isomorphism = self.use_iso;
        s.locks = self.locks.plays.clone();
        s.lock_labels = self.locks.labels.clone();
        s.locks_moved = self.locks.moved && self.ran == 0;
        if self.twins || self.folded.is_some() {
            s.mark_sym_dirty();
        }
        let ds = self.spot.tree.data_size;
        let nn = self.spot.tree.nodes.len();
        let st = &self.stream;
        let mut preds: Option<[Store; NP]> = None;
        match &self.bufs.arenas {
            DevArenas::F32 { reg, str, prd } => {
                let get = |dev: &CudaSlice<f32>, store: &mut Store, p: usize| {
                    let Store::F32(buf) = store else {
                        unreachable!()
                    };
                    download(st, dev, &self.runs[p], buf.as_mut_slice())
                };
                for p in 0..NP {
                    get(&reg[p], &mut s.regrets[p], p)?;
                    if include_strat {
                        get(&str[p], &mut s.strat[p], p)?;
                    }
                }
                if let Some(pr) = prd {
                    let mut host: [Store; NP] = std::array::from_fn(|p| Store::f32(ds[p]));
                    for p in 0..NP {
                        get(&pr[p], &mut host[p], p)?;
                    }
                    preds = Some(host);
                }
            }
            DevArenas::Q {
                reg,
                str,
                prd,
                rsc,
                ssc,
                psc,
            } => {
                let gpu_nn = self.nodes.len();
                let mut sc_buf = vec![0f32; gpu_nn];
                let mut unpack_scale =
                    |dev: &CudaSlice<f32>, dst: &mut [f32]| -> Result<(), String> {
                        st.memcpy_dtoh(&dev.slice(0..gpu_nn), &mut sc_buf)
                            .map_err(e)?;
                        for (d, &orig_n) in self.nodes.iter().enumerate() {
                            dst[orig_n as usize] = sc_buf[d];
                        }
                        Ok(())
                    };
                for p in 0..NP {
                    let Store::I16 { q, scale } = &mut s.regrets[p] else {
                        unreachable!()
                    };
                    download(st, &reg[p], &self.runs[p], q.as_mut_slice())?;
                    unpack_scale(&rsc[p], scale.as_mut_slice())?;
                    if include_strat {
                        let Store::U16 { q, scale } = &mut s.strat[p] else {
                            unreachable!()
                        };
                        download(st, &str[p], &self.runs[p], q.as_mut_slice())?;
                        unpack_scale(&ssc[p], scale.as_mut_slice())?;
                    }
                }
                if let Some(small) = &self.small {
                    small.download_river(st, &mut s, include_strat)?;
                }
                if let (Some(pr), Some(ps)) = (prd, psc) {
                    let mut host: [Store; NP] = std::array::from_fn(|p| Store::i16(ds[p], nn));
                    for p in 0..NP {
                        let Store::I16 { q, scale } = &mut host[p] else {
                            unreachable!()
                        };
                        download(st, &pr[p], &self.runs[p], q.as_mut_slice())?;
                        unpack_scale(&ps[p], scale.as_mut_slice())?;
                    }
                    preds = Some(host);
                }
            }
        }
        s.preds = preds.map(Box::new);
        if let Some(f) = &self.folded {
            clusters::hand_over(&s, &f.rivers, &f.turns, f.rivers_cache.as_ref());
        }
        Ok(s)
    }
}

/// Entries moved at once between a device arena and the scattered parts of
/// the host's.
const STAGE: usize = 16 << 20;

/// Copies one player's device arena to its places in the full tree's arena.
fn download<T: DeviceRepr + Copy + Default>(
    stream: &Arc<CudaStream>,
    dev: &CudaSlice<T>,
    runs: &[Run],
    host: &mut [T],
) -> Result<(), String> {
    if let [r] = runs {
        // One piece (always so without suit isomorphism): straight across.
        return stream
            .memcpy_dtoh(
                &dev.slice(r.dev..r.dev + r.len),
                &mut host[r.host..r.host + r.len],
            )
            .map_err(e);
    }
    let total = runs.last().map_or(0, |r| r.dev + r.len);
    let mut stage = vec![T::default(); STAGE.min(total)];
    let mut at = 0;
    for from in (0..total).step_by(STAGE) {
        let to = (from + STAGE).min(total);
        stream
            .memcpy_dtoh(&dev.slice(from..to), &mut stage[..to - from])
            .map_err(e)?;
        while let Some(r) = runs.get(at).filter(|r| r.dev < to) {
            let (a, b) = (r.dev.max(from), (r.dev + r.len).min(to));
            host[r.host + a - r.dev..r.host + b - r.dev]
                .copy_from_slice(&stage[a - from..b - from]);
            if r.dev + r.len > to {
                break; // the rest of this run comes with the next piece
            }
            at += 1;
        }
    }
    Ok(())
}

/// The parts of a full arena that the device holds, in device order.
fn gather<T: Copy>(runs: &[Run], host: &[T]) -> Vec<T> {
    let mut v = Vec::with_capacity(runs.iter().map(|r| r.len).sum());
    for r in runs {
        v.extend_from_slice(&host[r.host..r.host + r.len]);
    }
    v
}

/// Uploads one player's arena, held in the full tree's layout.
fn upload_runs<T: DeviceRepr + ValidAsZeroBits + Copy>(
    stream: &Arc<CudaStream>,
    runs: &[Run],
    host: &[T],
) -> Result<CudaSlice<T>, String> {
    match runs {
        [r] => upload(stream, &host[r.host..r.host + r.len], 1),
        _ => upload(stream, &gather(runs, host), 1),
    }
}

/// A scale for each node of the card, from one for each of the tree's.
fn pack_scale(nodes: &[u32], src: &[f32]) -> Vec<f32> {
    nodes.iter().map(|&n| src[n as usize]).collect()
}

/// Device arenas: zeros, or uploaded from a CPU solver (converted to the
/// device storage when the modes differ).
fn upload_arenas(
    stream: &Arc<CudaStream>,
    spot: &MwSpot,
    layout: &Layout,
    runs: &[Vec<Run>; NP],
    storage: Storage,
    algo: Algorithm,
    start: Start,
) -> Result<DevArenas, String> {
    let ds = layout.data_size;
    let gpu_nn = layout.order.len();
    let pcfr = algo == Algorithm::PcfrPlus;
    // which: 0 regrets, 1 strategy sums, 2 predictions
    let source = |p: usize, which: usize| match which {
        0 => start.regrets(p),
        1 => start.sums(p),
        _ => start.preds(p),
    };
    match storage {
        Storage::F32 => {
            let arena = |p: usize, which: usize| -> Result<CudaSlice<f32>, String> {
                match source(p, which) {
                    None => upload::<f32>(stream, &[], ds[p] as usize),
                    Some(Store::F32(b)) => upload_runs(stream, &runs[p], b.as_slice()),
                    Some(store) => upload(stream, &decode(spot, layout, p, store), 1),
                }
            };
            let three = |which: usize| -> Result<[CudaSlice<f32>; NP], String> {
                Ok([arena(0, which)?, arena(1, which)?, arena(2, which)?])
            };
            Ok(DevArenas::F32 {
                reg: three(0)?,
                str: three(1)?,
                prd: if pcfr { Some(three(2)?) } else { None },
            })
        }
        Storage::Compressed => {
            let signed =
                |p: usize, which: usize| -> Result<(CudaSlice<i16>, CudaSlice<f32>), String> {
                    match source(p, which) {
                        None => Ok((
                            upload::<i16>(stream, &[], ds[p] as usize)?,
                            upload::<f32>(stream, &[], gpu_nn)?,
                        )),
                        Some(Store::I16 { q, scale }) => Ok((
                            upload_runs(stream, &runs[p], q.as_slice())?,
                            upload(stream, &pack_scale(&layout.nodes, scale.as_slice()), gpu_nn)?,
                        )),
                        Some(store) => {
                            let (q, sc) =
                                encode(spot, layout, p, store, 0i16, crate::store::encode_i16);
                            Ok((
                                upload(stream, &q, 1)?,
                                upload(stream, &pack_scale(&layout.nodes, &sc), gpu_nn)?,
                            ))
                        }
                    }
                };
            let unsigned = |p: usize| -> Result<(CudaSlice<u16>, CudaSlice<f32>), String> {
                match source(p, 1) {
                    None => Ok((
                        upload::<u16>(stream, &[], ds[p] as usize)?,
                        upload::<f32>(stream, &[], gpu_nn)?,
                    )),
                    Some(Store::U16 { q, scale }) => Ok((
                        upload_runs(stream, &runs[p], q.as_slice())?,
                        upload(stream, &pack_scale(&layout.nodes, scale.as_slice()), gpu_nn)?,
                    )),
                    Some(store) => {
                        let (q, sc) =
                            encode(spot, layout, p, store, 0u16, crate::store::encode_u16);
                        Ok((
                            upload(stream, &q, 1)?,
                            upload(stream, &pack_scale(&layout.nodes, &sc), gpu_nn)?,
                        ))
                    }
                }
            };
            let [r0, r1, r2] = [signed(0, 0)?, signed(1, 0)?, signed(2, 0)?];
            let [s0, s1, s2] = [unsigned(0)?, unsigned(1)?, unsigned(2)?];
            let (prd, psc) = if pcfr {
                let [p0, p1, p2] = [signed(0, 2)?, signed(1, 2)?, signed(2, 2)?];
                (Some([p0.0, p1.0, p2.0]), Some([p0.1, p1.1, p2.1]))
            } else {
                (None, None)
            };
            Ok(DevArenas::Q {
                reg: [r0.0, r1.0, r2.0],
                rsc: [r0.1, r1.1, r2.1],
                str: [s0.0, s1.0, s2.0],
                ssc: [s0.1, s1.1, s2.1],
                prd,
                psc,
            })
        }
    }
}

/// Device arenas of a solve in small numbers: zeros, or a CPU solver's
/// 16-bit ones.
fn upload_small(
    stream: &Arc<CudaStream>,
    spot: &MwSpot,
    layout: &Layout,
    runs: &[Vec<Run>; NP],
    river: RiverMode,
    start: Start,
) -> Result<(DevArenas, Small), String> {
    if start
        .solver
        .is_some_and(|s| s.storage != Storage::Compressed)
    {
        return Err("small numbers start from a 16-bit solve".into());
    }
    if !river.is_compact() {
        let algo = Algorithm::Dcfr;
        let arenas = upload_arenas(stream, spot, layout, runs, Storage::Compressed, algo, start)?;
        let small = Small {
            river,
            arenas: None,
            split: SplitRiver::default(),
        };
        return Ok((arenas, small));
    }
    let split = layout.split_river(spot);
    let gpu_nn = layout.order.len();
    let scale = |store: Option<&Store>| match store {
        Some(Store::I16 { scale, .. } | Store::U16 { scale, .. }) => {
            upload(stream, &pack_scale(&layout.nodes, scale.as_slice()), gpu_nn)
        }
        _ => upload(stream, &[], gpu_nn),
    };
    let early = |p: usize| &split.parts[0][p];
    let regrets = |p: usize| match start.regrets(p) {
        Some(Store::I16 { q, .. }) => upload_runs(stream, &early(p).runs, q.as_slice()),
        _ => upload::<i16>(stream, &[], early(p).len),
    };
    let sums = |p: usize| match start.sums(p) {
        Some(Store::U16 { q, .. }) => upload_runs(stream, &early(p).runs, q.as_slice()),
        _ => upload::<u16>(stream, &[], early(p).len),
    };
    let last = |which: usize, p: usize| -> Result<CudaSlice<u8>, String> {
        let part = &split.parts[1][p];
        let store = if which == 0 {
            start.regrets(p)
        } else {
            start.sums(p)
        };
        match store {
            None => upload::<u8>(stream, &[], part.len * river.river_bytes(which)),
            Some(store) => upload(stream, &pack_river(river, store, which, &part.runs)?, 1),
        }
    };
    let reg = |p: usize| scale(start.regrets(p));
    let strat = |p: usize| scale(start.sums(p));
    let arenas = DevArenas::Q {
        reg: [regrets(0)?, regrets(1)?, regrets(2)?],
        str: [sums(0)?, sums(1)?, sums(2)?],
        prd: None,
        rsc: [reg(0)?, reg(1)?, reg(2)?],
        ssc: [strat(0)?, strat(1)?, strat(2)?],
        psc: None,
    };
    let rivers = [
        [last(0, 0)?, last(0, 1)?, last(0, 2)?],
        [last(1, 0)?, last(1, 1)?, last(1, 2)?],
    ];
    let small = Small {
        river,
        arenas: Some(rivers),
        split,
    };
    Ok((arenas, small))
}

/// One player's river numbers of a 16-bit arena, as the device's river arena.
fn pack_river(
    river: RiverMode,
    store: &Store,
    which: usize,
    runs: &[Run],
) -> Result<Vec<u8>, String> {
    let (host, _) = small::numbers(store)?;
    let width = river.river_bytes(which);
    let mut out = vec![0u8; runs.iter().map(|r| r.len).sum::<usize>() * width];
    let mut rest = out.as_mut_slice();
    let mut pieces = Vec::with_capacity(runs.len());
    for r in runs {
        let (to, after) = rest.split_at_mut(r.len * width);
        pieces.push((&host[r.host..r.host + r.len], to));
        rest = after;
    }
    pieces
        .into_par_iter()
        .for_each(|(from, to)| river.encode(from, which, to));
    Ok(out)
}

/// `download` for a river arena.
fn unpack_river(
    stream: &Arc<CudaStream>,
    river: RiverMode,
    dev: &CudaSlice<u8>,
    which: usize,
    runs: &[Run],
    mut host: &mut [u16],
) -> Result<(), String> {
    let width = river.river_bytes(which);
    let total = runs.last().map_or(0, |r| r.dev + r.len);
    let mut stage = vec![0u8; STAGE.min(total * width)];
    // `host` is what lies past `done` in the full arena: runs come in order
    let (mut at, mut done) = (0, 0);
    for from in (0..total).step_by(STAGE / width) {
        let to = (from + STAGE / width).min(total);
        let bytes = &mut stage[..(to - from) * width];
        let view = dev.slice(from * width..to * width);
        stream.memcpy_dtoh(&view, bytes).map_err(e)?;
        let mut pieces = Vec::new();
        while let Some(r) = runs.get(at).filter(|r| r.dev < to) {
            let (a, b) = (r.dev.max(from), (r.dev + r.len).min(to));
            let start = r.host + a - r.dev;
            let (_, rest) = std::mem::take(&mut host).split_at_mut(start - done);
            let (piece, rest) = rest.split_at_mut(b - a);
            pieces.push((&bytes[(a - from) * width..(b - from) * width], piece));
            (host, done) = (rest, start + b - a);
            if r.dev + r.len > to {
                break; // the rest of this run comes with the next piece
            }
            at += 1;
        }
        pieces
            .into_par_iter()
            .for_each(|(from, to)| river.decode(from, which, to));
    }
    Ok(())
}

/// Every swept action node of player p: (node, offset in the full arena,
/// offset on the device, entries).
fn for_nodes(spot: &MwSpot, layout: &Layout, p: usize, mut f: impl FnMut(u32, u64, usize, usize)) {
    let nh = spot.hands[p].len();
    for (i, n) in spot.tree.nodes.iter().enumerate() {
        if n.kind == KIND_ACTION && n.player as usize == p && layout.swept(i) {
            f(
                i as u32,
                n.data_offset,
                layout.data_offset[i] as usize,
                n.num_children as usize * nh,
            );
        }
    }
}

/// One player's swept nodes as f32, in device order.
fn decode(spot: &MwSpot, layout: &Layout, p: usize, store: &Store) -> Vec<f32> {
    let total = layout.data_size[p] as usize;
    let mut out = vec![0f32; total];
    let mut rest = out.as_mut_slice();
    let mut pieces = Vec::new();
    for_nodes(spot, layout, p, |i, host, dev, k| {
        debug_assert_eq!(total - rest.len(), dev);
        let (dst, after) = std::mem::take(&mut rest).split_at_mut(k);
        pieces.push((i, host, dst));
        rest = after;
    });
    pieces
        .into_par_iter()
        .for_each(|(i, host, dst)| unsafe { store.read_f32(i, host, dst.len(), dst) });
    out
}

/// One player's swept nodes as 16-bit entries in device order, with the
/// scales by node.
fn encode<T: Copy>(
    spot: &MwSpot,
    layout: &Layout,
    p: usize,
    store: &Store,
    zero: T,
    enc: impl Fn(&[f32], &mut [T]) -> f32,
) -> (Vec<T>, Vec<f32>) {
    let mut q = vec![zero; layout.data_size[p] as usize];
    let mut sc = vec![0f32; spot.tree.nodes.len()];
    let mut buf = Vec::new();
    for_nodes(spot, layout, p, |i, host, dev, k| {
        buf.resize(k, 0f32);
        unsafe { store.read_f32(i, host, k, &mut buf) };
        sc[i as usize] = enc(&buf, &mut q[dev..dev + k]);
    });
    (q, sc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        multiway::{eval::basis_coeffs, MwSpotConfig, MwTreeConfig},
        query::{LockMode, PathStep},
        tree::parse_sizes,
    };

    /// PTX compiles (needs libnvrtc, not a device).
    #[cfg(feature = "gpu")]
    #[test]
    fn kernels_compile() {
        for source in [KERNELS, SMALL_KERNELS] {
            cudarc::nvrtc::compile_ptx_with_opts(
                source,
                cudarc::nvrtc::CompileOptions {
                    arch: Some("compute_86"),
                    ..Default::default()
                },
            )
            .expect("multiway kernels compile");
        }
    }

    const R0: &str = "AA,KK,QQ,JJ,TT,99,AK,AQ,KQ,QJ,JT,T9s,98s,87s,A5s";
    const R1: &str = "QQ-77,AQ,AJ,KQ,KJs,QJs,JTs,T9s,98s,A4s,A3s";
    const R2: &str = "AA-88,AK,AQ,AJs,KQs,KJs,QJs,JTs,65s,54s";

    fn spot(board: &str, stacks: [f64; 3], bets: &str, raises: &str, rake: f64) -> Arc<MwSpot> {
        let mut t = MwTreeConfig::uniform(
            30.0,
            stacks[0],
            &parse_sizes(bets).unwrap(),
            &parse_sizes(raises).unwrap(),
        );
        t.stacks = stacks;
        t.rake_pct = rake;
        t.rake_cap = if rake > 0.0 { 3.0 } else { 0.0 };
        let c = MwSpotConfig {
            board: board.into(),
            ranges: [R0, R1, R2].map(String::from),
            tree: t,
            seats: None,
        };
        Arc::new(MwSpot::new(c).unwrap())
    }

    /// A tournament spot: payouts and the stacks of players outside the hand.
    fn icm_spot(
        board: &str,
        stacks: [f64; 3],
        bets: &str,
        raises: &str,
        payouts: &[f64],
        others: &[f64],
    ) -> Arc<MwSpot> {
        let mut t = MwTreeConfig::uniform(
            30.0,
            stacks[0],
            &parse_sizes(bets).unwrap(),
            &parse_sizes(raises).unwrap(),
        );
        t.stacks = stacks;
        t.icm = Some(crate::icm::postflop::PostflopIcm {
            payouts: payouts.to_vec(),
            behind: None,
            others: others.to_vec(),
            field_groups: vec![],
            bounties: None,
        });
        let c = MwSpotConfig {
            board: board.into(),
            ranges: [R0, R1, R2].map(String::from),
            tree: t,
            seats: None,
        };
        Arc::new(MwSpot::new(c).unwrap())
    }

    /// The same spot in a progressive knockout: `heads` on the three players
    /// and the same on everyone else together.
    fn with_bounties(spot: &MwSpot, heads: [f64; 3]) -> Arc<MwSpot> {
        let mut c = spot.config.clone();
        c.tree.icm.as_mut().unwrap().bounties = Some(crate::icm::bounty::Bounties {
            start: 0.0,
            seats: heads.to_vec(),
            elsewhere: heads.iter().sum(),
            paid: 0.5,
        });
        Arc::new(MwSpot::new(c).unwrap())
    }

    /// `spot` with rake and a side game that is worth something else to each
    /// player: (winner's row, player) in bb.
    fn side_game_spot(board: &str, stacks: [f64; 3], bets: &str, raises: &str) -> Arc<MwSpot> {
        let mut c = spot(board, stacks, bets, raises, 0.05).config.clone();
        c.tree.side_gains = Some(vec![
            vec![12.0, -8.0, -4.0],
            vec![-2.0, 3.0, -1.0],
            vec![-10.0, 4.0, 20.0],
        ]);
        Arc::new(MwSpot::new(c).unwrap())
    }

    fn opts(storage: Storage, group: Option<usize>) -> MwGpuOptions {
        MwGpuOptions {
            storage: Some(storage),
            budget_bytes: None,
            max_cards_per_group: group,
            ..Default::default()
        }
    }

    /// Device exploitability equals the CPU's on the downloaded arenas.
    fn assert_eval_matches(g: &mut MwGpuSolver, label: &str) {
        let tol = 2e-4 * g.spot.tree.config.starting_pot;
        let (ev_g, gap_g) = g.exploitability().unwrap();
        let (ev_c, gap_c) = g.to_cpu().unwrap().exploitability();
        for p in 0..NP {
            assert!(
                (ev_g[p] - ev_c[p]).abs() < tol,
                "{label} ev p{p}: gpu {} cpu {}",
                ev_g[p],
                ev_c[p]
            );
            assert!(
                (gap_g[p] - gap_c[p]).abs() < tol,
                "{label} gap p{p}: gpu {} cpu {}",
                gap_g[p],
                gap_c[p]
            );
        }
    }

    /// A CPU solver with random strategy sums (regrets zero).
    fn random_strategies(sp: &Arc<MwSpot>, seed: u64) -> MwSolver {
        let mut c = MwSolver::new(sp.clone(), Storage::F32);
        c.use_isomorphism = false;
        let mut x = 0x9E37_79B9_7F4A_7C15u64 ^ seed;
        for p in 0..NP {
            let Store::F32(b) = &mut c.strat[p] else {
                unreachable!()
            };
            for v in b.as_mut_slice() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *v = (x >> 40) as f32 / (1u64 << 24) as f32;
            }
        }
        c.iteration = 1; // (at 0 the card takes the arenas for empty)
        c
    }

    /// Player p learns, and nobody else, on the CPU.
    fn one_learns(s: &mut MwSolver, p: usize) {
        assert!(s.learn(std::array::from_fn(|k| k == p), &|| false));
    }

    /// `spot` with other ranges.
    fn with_ranges(spot: &MwSpot, ranges: [&str; 3]) -> Arc<MwSpot> {
        let mut c = spot.config.clone();
        c.ranges = ranges.map(String::from);
        Arc::new(MwSpot::new(c).unwrap())
    }

    /// The spots both engines have to agree on: rake, all-ins, side pots, tournaments,
    /// bounties, side games, paired boards and boards of one suit, ranges for every
    /// form of the kernels (`up_ends`), and decisions with 5 and with 10 actions.
    fn eval_cases() -> Vec<Arc<MwSpot>> {
        let some = "22+,A2s+,A8o+,K9s+,KTo+,Q9s+,QTo+,J9s+,T9s,98s";
        let many = "22+,A2s+,A2o+,K2s+,K6o+,Q2s+,Q8o+,J6s+,T6s+,96s+";
        let most = "22+,A2s+,A2o+,K2s+,K2o+,Q2s+,Q2o+,J2s+,J2o+,T2s+,T2o+,92s+,82s+,72s+,62s+";
        let cash = spot("Ks9d4c7h", [20.0, 60.0, 40.0], "50 a", "a", 0.05);
        let prizes = icm_spot(
            "Ks9s4s7s2h",
            [25.0, 140.0, 60.0],
            "50 a",
            "a",
            &[50.0, 30.0, 20.0],
            &[],
        );
        let final_table = icm_spot(
            "9h9d8c8s",
            [20.0, 60.0, 45.0],
            "75 a",
            "a",
            &[40.0, 25.0, 15.0, 10.0, 10.0],
            &[30.0, 50.0],
        );
        let bounties = with_bounties(&final_table, [12.0, 3.0, 6.0]);
        vec![
            spot("9h9d8c8s", [60.0; 3], "75", "100", 0.0),
            spot("Ks9d4c7h", [20.0, 120.0, 60.0], "50 a", "a", 0.05),
            spot("Ks9d4c7h2s", [100.0; 3], "50 100", "100", 0.0),
            spot("QsQd3c3h", [100.0; 3], "33 a", "a", 0.05),
            // ICM: the opponents' order matters (busts, side pots, folds).
            icm_spot(
                "Ks9d4c7h2s",
                [25.0, 140.0, 60.0],
                "50 a",
                "a",
                &[50.0, 30.0, 20.0],
                &[],
            ),
            final_table,
            bounties,
            side_game_spot("Ks9d4c7h2s", [25.0, 140.0, 60.0], "50 a", "a"),
            side_game_spot("9h9d8c8s", [60.0; 3], "75", "100"),
            with_ranges(&cash, [many, most, R1]),
            with_ranges(&prizes, [some, many, R1]),
            with_ranges(&prizes, ["AsKs,QQ", "77,A2s", "KQo,55"]),
            spot(
                "Ts6s5h2c2d",
                [150.0; 3],
                "10 25 40 60 80 100 130 160 a",
                "40 70 120 a",
                0.0,
            ),
        ]
    }

    /// Terminal and traversal math alone: random strategy sums, then BR and
    /// EV values on both engines (no CFR dynamics involved), for every
    /// storage and with the river cards swept in groups.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_eval_matches_cpu_random_strategies() {
        for (ci, sp) in eval_cases().into_iter().enumerate() {
            let c = random_strategies(&sp, ci as u64);
            let (ev_c, gap_c) = c.exploitability();
            let tol = 2e-4 * sp.tree.config.starting_pot;
            let mut g = MwGpuSolver::from_solver_with(&c, &opts(Storage::F32, None)).unwrap();
            let (ev_g, gap_g) = g.exploitability().unwrap();
            for p in 0..NP {
                assert!(
                    (ev_g[p] - ev_c[p]).abs() < tol,
                    "case {ci} ev p{p}: gpu {} cpu {}",
                    ev_g[p],
                    ev_c[p]
                );
                assert!(
                    (gap_g[p] - gap_c[p]).abs() < tol,
                    "case {ci} gap p{p}: gpu {} cpu {}",
                    gap_g[p],
                    gap_c[p]
                );
            }
            for (storage, group) in [
                (Storage::F32, Some(5)),
                (Storage::Compressed, None),
                (Storage::Compressed, Some(3)),
            ] {
                let mut g = MwGpuSolver::from_solver_with(&c, &opts(storage, group)).unwrap();
                let label = format!("case {ci} {storage:?} groups {}", g.num_groups());
                assert_eval_matches(&mut g, &label);
            }
        }
    }

    /// Two runs of a spot got about as far, in percent of the pot. Different
    /// rounding has them drift apart where regrets are exactly zero, so no more
    /// than that can be asked: a hundred CPU runs of `gpu_matches_cpu_icm_turn`
    /// with weights that differ by a hundred thousandth end between 0.68 and
    /// 1.17%.
    fn assert_as_far(a: f64, b: f64, what: &str) {
        assert!(
            a < 2.5 * b + 0.05 && b < 2.5 * a + 0.05,
            "{what}: {a}% and {b}% of the pot"
        );
    }

    /// Every decision of a spot: its place in the tree, the node, and the cards
    /// that come on the way to it.
    fn decisions(sp: &MwSpot) -> Vec<(u32, &MwNode, u64)> {
        let (mut found, mut open) = (Vec::new(), vec![(0u32, 0u64)]);
        while let Some((i, dealt)) = open.pop() {
            let n = &sp.tree.nodes[i as usize];
            if n.kind == KIND_ACTION {
                found.push((i, n, dealt));
                open.extend((0..n.num_children as usize).map(|a| (sp.tree.child(n, a), dealt)));
            } else if n.kind == KIND_CHANCE {
                let next = (0..52).filter(|&c| sp.tree.child(n, c) != SENTINEL);
                open.extend(next.map(|c| (sp.tree.child(n, c), dealt | 1 << c)));
            }
        }
        found
    }

    /// What each player learns in a round: from the same regrets and strategy
    /// sums the device ends where the CPU does, in every way it holds them. One
    /// player learns at a time: what he learned may come out a hair above zero
    /// on one and a hair below on the other, and those after him would then
    /// meet another play.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_rounds_match_the_cpu() {
        let cases = eval_cases().into_iter().chain([menu_per_seat()]);
        for (ci, sp) in cases.enumerate() {
            let mut start = random_strategies(&sp, 100 + ci as u64);
            let mut x = 0x2545_F491_4F6C_DD1Du64 ^ ci as u64;
            for p in 0..NP {
                let Store::F32(b) = &mut start.regrets[p] else {
                    unreachable!()
                };
                for v in b.as_mut_slice() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    // (far from zero, and small beside what a round adds)
                    let size = 15.0 + 15.0 * (x >> 40) as f32 / (1u64 << 24) as f32;
                    *v = if x & 1 == 0 { size } else { -size };
                }
            }
            start.iteration = 20;
            let in_bits_16 = small_opts(RiverMode::Exact16, None);
            for (storage, options) in [
                (Storage::F32, opts(Storage::F32, None)),
                (Storage::F32, opts(Storage::F32, Some(4))),
                (Storage::Compressed, opts(Storage::Compressed, None)),
                (Storage::Compressed, in_bits_16),
            ] {
                let options = MwGpuOptions {
                    no_isomorphism: true,
                    ..options
                };
                let start = held_in(&start, storage);
                let mut far = [[0.0f32; 2]; NP];
                let mut label = String::new();
                for p in 0..NP {
                    let mut g = MwGpuSolver::from_solver_with(&start, &options).unwrap();
                    g.learn(p).unwrap();
                    let there = g.to_cpu().unwrap();
                    label = format!("case {ci}: {}", g.describe());
                    drop(g);
                    let mut here = held_in(&start, storage);
                    one_learns(&mut here, p);
                    far[p] = apart_by(&here, &there, p, 1e-3, &label);
                }
                println!("{label}: regrets and sums of each player apart by {far:?}");
            }
        }
    }

    /// Hold a decision of every player fixed, and one on the river.
    fn with_locks(mut s: MwSolver) -> MwSolver {
        (0..5).for_each(|_| s.iterate());
        let [passive, bet] = [0, 1].map(|index| PathStep::Action { index });
        let river = PathStep::Card { card: "2s".into() };
        let shares = |freqs: &[f32]| LockMode::Range {
            freqs: freqs.to_vec(),
        };
        for (path, mode) in [
            (vec![], shares(&[0.3, 0.7])),
            (vec![bet], shares(&[0.5, 0.4, 0.1])),
            (vec![passive.clone(); 2], LockMode::Freeze),
            (
                [vec![passive; 3], vec![river]].concat(),
                shares(&[0.8, 0.2]),
            ),
        ] {
            s.lock_node(&path, mode, format!("after {}", path.len()))
                .unwrap();
        }
        s
    }

    /// The same all through a solve, with locks too: what a player learns on the
    /// card, in the smallest layouts too, is what he learns on the CPU from where
    /// the card is. `SOLVER_SOAK=N` plays N rounds instead of 12.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_solves_stay_with_the_cpu() {
        let rounds = std::env::var("SOLVER_SOAK").map_or(12, |n| n.parse().unwrap());
        let sp = spot("Ks9d4c7h", [90.0; 3], "66", "a", 0.0);
        // 8-bit numbers go up or down by chance, and a step of them is up to 1.6%.
        // The CPU goes on from a copy in 16 bits, where the smallest ones, 4 and 3
        // of 127 for example, are up to 1% apart from what the card plays.
        let limit = |river: RiverMode| if river.is_compact() { 0.03 } else { 1e-3 };
        let small = RiverMode::ALL.map(|river| (small_opts(river, Some(5)), limit(river)));
        let whole = [Storage::F32, Storage::Compressed].map(|s| (opts(s, None), 1e-3));
        let ways = small.into_iter().chain(whole);
        for (locks, (options, limit)) in ways.flat_map(|way| [(false, way.clone()), (true, way)]) {
            let storage = options.storage.unwrap_or(Storage::Compressed);
            let mut start = MwSolver::new(sp.clone(), storage);
            if locks {
                start = with_locks(start);
            }
            let mut g = MwGpuSolver::from_solver_with(&start, &options).unwrap();
            let untouched = g.to_cpu().unwrap();
            assert_eq!(untouched.locks, start.locks);
            assert_eq!(untouched.lock_labels, start.lock_labels);
            assert_eq!(untouched.locks_moved(), locks);
            let mut far = [0.0f32; 2];
            for turn in 0..rounds * NP {
                let mut here = g.to_cpu().unwrap();
                let p = turn % NP;
                g.learn(p).unwrap();
                let there = g.to_cpu().unwrap();
                one_learns(&mut here, p);
                let label = format!("{}, turn {turn}", g.describe());
                let apart = apart_by(&here, &there, p, limit, &label);
                far = std::array::from_fn(|i| far[i].max(apart[i]));
                assert!(!there.locks_moved() && there.locks == start.locks);
            }
            let label = format!("{}, {} locks", g.describe(), start.locks.len());
            assert_eval_matches(&mut g, &label);
            println!("{label}: regrets and sums apart by {far:?}");
        }
    }

    /// The same solve once more, with its numbers held in `storage`.
    fn held_in(from: &MwSolver, storage: Storage) -> MwSolver {
        let mut to = MwSolver::new(from.spot.clone(), storage);
        to.use_isomorphism = from.use_isomorphism;
        to.iteration = from.iteration;
        for (at, n, _) in decisions(&from.spot) {
            let p = n.player as usize;
            let mut v = vec![0.0; n.num_children as usize * from.spot.hands[p].len()];
            let (len, off) = (v.len(), n.data_offset);
            let regrets = (&from.regrets[p], &to.regrets[p]);
            for (from, to) in [regrets, (&from.strat[p], &to.strat[p])] {
                // SAFETY: nobody else has these two solvers.
                unsafe {
                    from.read_f32(at, off, len, &mut v);
                    to.write_f32(at, off, len, &v);
                }
            }
        }
        to
    }

    /// How far the regrets and the sums of player p are apart in two solves,
    /// each at most and as a share of its decision's largest. Only rounding may
    /// part them (`limit`): 16-bit numbers and small differences of large values
    /// leave some 1e-4, and what computes something else 0.1 and more. (A
    /// decision that is hardly ever reached is measured by the others: the 16-bit
    /// reach of a hand that comes there once in a million times is right to 3%.)
    fn apart_by(x: &MwSolver, y: &MwSolver, p: usize, limit: f32, label: &str) -> [f32; 2] {
        let hands = &x.spot.hands[p];
        let mut far = [0.0f32; 2];
        let nodes = decisions(&x.spot);
        let nodes = nodes.iter().filter(|(_, n, _)| n.player as usize == p);
        let mut least = [0.0f32; 2];
        for (at, n, _) in nodes.clone() {
            let mut u = vec![0.0; n.num_children as usize * hands.len()];
            for (least, x) in least.iter_mut().zip([&x.regrets[p], &x.strat[p]]) {
                // SAFETY: nobody else has this solver.
                unsafe { x.read_f32(*at, n.data_offset, u.len(), &mut u) };
                *least = u.iter().fold(*least, |m, v| m.max(v.abs() * 1e-5));
            }
        }
        for &(at, n, dealt) in nodes {
            let len = n.num_children as usize * hands.len();
            let (mut u, mut v) = (vec![0.0; len], vec![0.0; len]);
            let regrets = (&x.regrets[p], &y.regrets[p]);
            let both = [regrets, (&x.strat[p], &y.strat[p])].into_iter().zip(least);
            for (far, ((x, y), least)) in far.iter_mut().zip(both) {
                // SAFETY: nobody else has these two solvers.
                unsafe {
                    x.read_f32(at, n.data_offset, len, &mut u);
                    y.read_f32(at, n.data_offset, len, &mut v);
                }
                // (what a hand with a card of the board learns is never used, but
                // the device rounds to a share of the largest number of all)
                let used = |i: usize| hands[i % hands.len()].mask & dealt == 0;
                let pairs = u.iter().zip(&v).enumerate().filter(|(i, _)| used(*i));
                let scale = v.iter().fold(least, |m, t| m.max(t.abs()));
                let most = pairs.clone().fold(scale, |m, (_, (s, _))| m.max(s.abs()));
                for (i, (s, t)) in pairs {
                    let apart = (s - t).abs() / most;
                    assert!(
                        apart <= limit,
                        "{label}: p{p} has {t} for {s} at {i} of node {at}, where {most} is the most"
                    );
                    *far = far.max(apart);
                }
            }
        }
        far
    }

    /// Iterations: for each storage and grouping, the device's
    /// exploitability matches the CPU's on its arenas, before and after
    /// further iterations (reach refresh after an evaluation), and the run
    /// tracks the CPU solver's convergence.
    fn check(sp: Arc<MwSpot>, algo: Algorithm, iters: u32) {
        let mut c = MwSolver::new(sp.clone(), Storage::F32);
        c.algo = algo;
        c.use_isomorphism = false;
        for _ in 0..iters {
            c.iterate();
        }
        let e_c = c.progress(0.0).exploit_pct_pot;
        for (storage, group) in [
            (Storage::F32, None),
            (Storage::F32, Some(4)),
            (Storage::Compressed, None),
            (Storage::Compressed, Some(4)),
        ] {
            let mut g = MwGpuSolver::with_options(sp.clone(), algo, &opts(storage, group)).unwrap();
            let label = format!("{algo:?} {storage:?} groups {}", g.num_groups());
            for _ in 0..iters {
                g.iterate().unwrap();
            }
            assert_eval_matches(&mut g, &label);
            let e_g = g.progress(0.0).unwrap().exploit_pct_pot;
            println!("{label}: gpu {e_g:.4}% cpu {e_c:.4}% after {iters}");
            assert_as_far(e_g, e_c, &format!("{label}: gpu and cpu"));
            g.iterate().unwrap();
            assert_eval_matches(&mut g, &format!("{label} after eval"));
        }
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_river() {
        check(
            spot("Ks9d4c7h2s", [100.0; 3], "50 100", "100", 0.0),
            Algorithm::Dcfr,
            30,
        );
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_turn_side_pots_rake() {
        check(
            spot("Ks9d4c7h", [20.0, 120.0, 60.0], "50 a", "a", 0.05),
            Algorithm::Dcfr,
            30,
        );
    }

    /// The players have different sizes, one of them no bets at all.
    fn menu_per_seat() -> Arc<MwSpot> {
        let mut c = spot("Ks9d4c7h", [60.0; 3], "50", "a", 0.0).config.clone();
        for street in &mut c.tree.sizing[1] {
            street.bet = parse_sizes("33 100").unwrap();
            street.raise = parse_sizes("3x").unwrap();
        }
        for street in &mut c.tree.sizing[2] {
            street.bet = Vec::new();
        }
        assert!(c.tree.shared_sizing().is_none());
        Arc::new(MwSpot::new(c).unwrap())
    }

    #[test]
    #[ignore = "needs a CUDA device"]
    fn gpu_matches_cpu_menu_per_seat() {
        check(menu_per_seat(), Algorithm::Dcfr, 8);
    }

    /// Solving on from a decision after a fold: who folded still holds cards,
    /// decides nothing and is worth nothing.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_after_a_fold() {
        let turn = spot("Ks9d4c7h", [40.0, 60.0, 50.0], "75", "a", 0.0);
        let mut whole = MwSolver::new(turn, Storage::F32);
        (0..20).for_each(|_| whole.iterate());
        let act = |index| PathStep::Action { index };
        for path in [vec![act(1), act(0)], vec![act(0), act(1), act(0)]] {
            let after = whole.branch_at(&path).unwrap().spot(None, None).unwrap();
            check(Arc::new(after), Algorithm::Dcfr, 30);
        }
    }

    /// The memory figures follow each player's own sizes (no card needed).
    #[test]
    fn estimates_follow_the_sizes_of_each_seat() {
        let of = |sp: &MwSpot| estimate_with_small(sp, Algorithm::Dcfr);
        let apart = menu_per_seat();
        let mut c = apart.config.clone();
        c.tree.sizing[1][2].bet.pop();
        let fewer = MwSpot::new(c).unwrap();
        let (a, b) = (of(&apart), of(&fewer));
        assert!(b.0 > 0 && b.2 > 0);
        assert!(b.0 < a.0, "{b:?} against {a:?}");
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_icm_turn() {
        check(
            icm_spot(
                "Ks9d4c7h",
                [20.0, 120.0, 60.0],
                "50 a",
                "a",
                &[50.0, 30.0, 20.0],
                &[35.0],
            ),
            Algorithm::Dcfr,
            30,
        );
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_side_game_turn() {
        check(
            side_game_spot("Ks9d4c7h", [20.0, 120.0, 60.0], "50 a", "a"),
            Algorithm::Dcfr,
            30,
        );
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_turn_pcfr() {
        check(
            spot("Ks9d4c7h", [90.0; 3], "66", "a", 0.0),
            Algorithm::PcfrPlus,
            30,
        );
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_matches_cpu_paired_turn() {
        check(
            spot("9h9d8c8s", [60.0; 3], "75", "100", 0.0),
            Algorithm::Dcfr,
            30,
        );
    }

    /// How far the regrets of two f32 solvers are apart at most, as a share of
    /// the decision's largest regret, or of `floor` where that is larger. And where.
    fn regrets_apart(x: &MwSolver, y: &MwSolver, floor: f32) -> (f32, String) {
        let mut worst = (0.0, String::new());
        for p in 0..NP {
            let (Store::F32(u), Store::F32(v)) = (&x.regrets[p], &y.regrets[p]) else {
                unreachable!()
            };
            let nh = x.spot.hands[p].len();
            let nodes = x.spot.tree.nodes.iter();
            for n in nodes.filter(|n| n.kind == KIND_ACTION && n.player as usize == p) {
                let from = n.data_offset as usize;
                let r = from..from + n.num_children as usize * nh;
                let (u, v) = (&u.as_slice()[r.clone()], &v.as_slice()[r]);
                let scale = u.iter().fold(floor, |m, x| m.max(x.abs()));
                for (s, t) in u.iter().zip(v) {
                    let apart = (s - t).abs() / scale;
                    if apart > worst.0 || apart.is_nan() {
                        let at = format!("p{p} regret {s} vs {t} (node scale {scale})");
                        worst = (apart, at);
                    }
                    if apart.is_nan() {
                        return worst;
                    }
                }
            }
        }
        worst
    }

    /// Every regret of two f32 solvers agrees to rounding.
    fn assert_regrets_match(x: &MwSolver, y: &MwSolver, floor: f32, label: &str) {
        let (apart, at) = regrets_apart(x, y, floor);
        assert!(apart <= 1e-4, "{label}: {at}");
    }

    /// Boards whose suits can be swapped: two suits off the board, a pair's
    /// two suits, two pairs, trips, one-suit boards, and a flop.
    const TWIN_BOARDS: [(&str, usize); 6] = [
        ("Ks9s4s7s", 6),
        ("Ks9s4c7s", 2),
        ("9h9d8c8s", 4),
        ("9h9d4c4s2h", 2),
        ("9h9d9c4s", 6),
        ("Ks9s4c", 2),
    ];

    /// Suit isomorphism is only a shortcut: what each player learns first
    /// equals the full tree's, on the branches swept and on the twins,
    /// and the accuracy the device reports is the one a sweep of every
    /// branch finds, for every storage and grouping.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_isomorphism_matches_full_tree() {
        // Early on a solve's accuracy hangs on rounding: with nothing but its
        // suits swapped, Ks9s4c7s is at 0.6 to 1.7% after 40 rounds on the CPU.
        const ROUNDS: usize = 100;
        for (board, swaps) in TWIN_BOARDS {
            let sp = spot(board, [60.0; 3], "50", "a", 0.05);
            assert_eq!(sp.suit_perms.len(), swaps, "{board}");
            let full = MwGpuOptions {
                no_isomorphism: true,
                ..opts(Storage::F32, None)
            };
            let new = |o: &MwGpuOptions| {
                MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, o).unwrap()
            };
            // One player at a time, as in `gpu_rounds_match_the_cpu`: with weights
            // that differ by a hundred thousandth, whole rounds of the flop leave
            // the third player's regrets up to 4% apart.
            for p in 0..NP {
                let mut a = new(&full);
                a.learn(p).unwrap();
                // The full tree with every twin branch replaced by a copy of the
                // one that stands for it: what the merged sweep must reproduce.
                let every = a.to_cpu().unwrap();
                let mut copied = a.to_cpu().unwrap();
                copied.use_isomorphism = true;
                copied.mark_sym_dirty();
                copied.ensure_symmetric();
                // The full tree itself treats twins alike only to rounding: the
                // two branches add the same numbers in another order, and at
                // decisions hardly ever reached little else is left of a regret.
                assert_regrets_match(&every, &copied, 1e-2, board);
                for group in [None, Some(4)] {
                    let mut b = new(&opts(Storage::F32, group));
                    assert!(b.device_bytes() <= a.device_bytes());
                    b.learn(p).unwrap();
                    let mut y = b.to_cpu().unwrap();
                    y.ensure_symmetric();
                    assert_regrets_match(&copied, &y, 1e-3, board);
                }
            }
            let mut a = new(&full);
            for _ in 0..ROUNDS {
                a.iterate().unwrap();
            }
            let ea = a.progress(0.0).unwrap().exploit_pct_pot;
            for (storage, group) in [(Storage::F32, None), (Storage::Compressed, Some(4))] {
                let mut b = new(&opts(storage, group));
                for _ in 0..ROUNDS {
                    b.iterate().unwrap();
                }
                let label = format!("{board} {storage:?} groups {}", b.num_groups());
                let (ev, gap) = b.exploitability().unwrap();
                let mut c = b.to_cpu().unwrap();
                c.ensure_symmetric();
                c.use_isomorphism = false;
                let mut c = MwGpuSolver::from_solver_with(&c, &opts(storage, None)).unwrap();
                assert!(!c.twins);
                let (ev_c, gap_c) = c.exploitability().unwrap();
                for p in 0..NP {
                    let tol = 2e-4 * sp.tree.config.starting_pot;
                    assert!((ev[p] - ev_c[p]).abs() < tol, "{label} ev p{p}");
                    assert!((gap[p] - gap_c[p]).abs() < tol, "{label} gap p{p}");
                }
                let eb = b.progress(0.0).unwrap().exploit_pct_pot;
                println!("{label}: {eb:.4}% pot, full tree {ea:.4}%");
                // How far a run got by now is chance: a hundred on the CPU with
                // weights that differ by a hundred thousandth end between 0.10
                // and 0.39% on the first of these boards.
                assert!(eb < 1.5, "{label}: {eb}% vs full tree {ea}%");
            }
        }
    }

    /// Without a device: a block finds room for its tables in the 64 KB a card has for
    /// it, whatever the ranges are. (By a run over all 1755 flops with every turn and
    /// river, no boards need more places, strengths, rows of sums or lines than these.)
    #[test]
    fn plan_blocks_fit_the_shared_memory() {
        let all = "22+,A2s+,A2o+,K2s+,K2o+,Q2s+,Q2o+,J2s+,J2o+,T2s+,T2o+,92s+,92o+,\
                   82s+,82o+,72s+,72o+,62s+,62o+,52s+,52o+,42s+,42o+,32s,32o";
        for board in ["2h2d2c2s3c", "4c3c2c7c8d", "2h2d2c3c4c", "3c2d2c4c7c"] {
            let sp = with_ranges(&spot(board, [20.0; 3], "a", "a", 0.0), [all; 3]);
            assert!(sp.hands.iter().all(|h| h.len() == 47 * 46 / 2), "{board}");
            let boards = Boards::new(&sp, &[0]).unwrap();
            let shared: Vec<_> = (0..NP).map(|p| boards.shared(p)).collect();
            println!("{board}: {shared:?}");
            assert!(shared.iter().flatten().all(|&x| x <= 64 << 10), "{board}");
        }
        // Multi-board flop path (cards = 49, independent maxima across runouts).
        let sp_flop = with_ranges(&spot("2h2d3c", [20.0; 3], "a", "a", 0.0), [all; 3]);
        let keys: Vec<usize> = (0..sp_flop.river.entries.len())
            .filter(|&k| sp_flop.river.entries[k].is_some())
            .take(64)
            .collect();
        assert!(!keys.is_empty());
        let boards_flop = Boards::new(&sp_flop, &keys).unwrap();
        let shared_flop: Vec<_> = (0..NP).map(|p| boards_flop.shared(p)).collect();
        assert!(
            shared_flop.iter().flatten().all(|&x| x <= 64 << 10),
            "flop shared: {shared_flop:?}"
        );
    }

    /// Without a device: what is swept, and where it lies in the full arena.
    #[test]
    fn plan_leaves_out_suit_twins() {
        for (board, swaps) in TWIN_BOARDS.into_iter().chain([("Ks9d4c", 1)]) {
            let sp = spot(board, [60.0; 3], "50", "a", 0.0);
            assert_eq!(sp.suit_perms.len(), swaps, "{board}");
            let full = Layout::build(&sp, false, None).unwrap();
            let layout = Layout::build(&sp, true, None).unwrap();
            assert_eq!(full.data_size, sp.tree.data_size);
            assert_eq!(full.order.len(), sp.tree.nodes.len());
            assert_eq!(full.runs(&sp).map(|r| r.len()), [1; NP]);
            let whole = swaps == 1 || sp.board.len() == 5;
            assert_eq!(layout.twins.is_none(), whole);
            assert_eq!(layout.order.len() == sp.tree.nodes.len(), whole);
            for (n, node) in sp.tree.nodes.iter().enumerate() {
                assert!(!full.twins.is_some() && full.data_offset[n] == node.data_offset);
                if node.kind != KIND_CHANCE || !layout.swept(n) {
                    continue;
                }
                for c in 0..52usize {
                    let at = node.children_start as usize + c;
                    let own = sp.tree.children[at];
                    let read = layout.children(&sp)[at];
                    assert_eq!(own == SENTINEL, read == SENTINEL);
                    if own == SENTINEL {
                        continue;
                    }
                    assert!(layout.swept(read as usize), "{board}: {c} reads a gap");
                    let k = layout.twins.as_ref().map_or(0, |t| t.perm[at] as usize);
                    let twin = crate::cards::permute_card(c as u8, &sp.suit_perms[k]);
                    let path = |n: u32| full.dealt[n as usize].cards;
                    let last = layout.dealt[n].len as usize;
                    assert_eq!(path(read)[last], twin);
                    assert_eq!(path(read)[..last], path(own)[..last]);
                    assert_eq!(k == 0, own == read);
                }
            }
            // Host arenas squeeze onto the device and back into place.
            let runs = layout.runs(&sp);
            for p in 0..NP {
                let host: Vec<u32> = (0..sp.tree.data_size[p] as u32).collect();
                let dev = gather(&runs[p], &host);
                assert_eq!(dev.len() as u64, layout.data_size[p]);
                for_nodes(&sp, &layout, p, |_, h, d, k| {
                    assert_eq!(dev[d..d + k], host[h as usize..h as usize + k]);
                });
            }
            let (all, swept) = (sp.tree.nodes.len(), layout.order.len());
            println!("{board}: {swept} of {all} nodes, {} runs", runs[0].len());
        }
    }

    /// Without a device: the records and lists, played the way the kernels do.
    /// A slot holds the node that something was last written there for, so every
    /// node shows whether it finds its own reaches and its children's values.
    #[test]
    fn plan_leads_every_node_to_its_own() {
        let similar = Some(Clusters {
            turns: 8,
            rivers: 6,
        });
        for (board, clusters, icm) in [
            ("Ks9s4c7s", None, false),
            ("Ks9d4c7h", None, true),
            ("9h9d4c4s2h", None, false),
            ("Ks9s4c", None, false),
            ("Ks9s4c", similar, false),
        ] {
            // (a flop has so many boards that its betting is kept short)
            let (stacks, bets) = match board.len() {
                6 => ([20.0, 15.0, 20.0], "a"),
                _ => ([60.0, 45.0, 60.0], "50"),
            };
            let sp = match icm {
                true => icm_spot(board, stacks, bets, "a", &[50.0, 30.0, 20.0], &[60.0]),
                false => spot(board, stacks, bets, "a", 0.05),
            };
            let tree = &sp.tree;
            let layout = Layout::build(&sp, true, clusters).unwrap();
            assert!(layout.nodes.iter().all(|&n| layout.swept(n as usize)));
            assert_eq!(layout.nodes.len(), layout.order.len());
            let term = terminals(&sp, &layout);
            let (class, river) = (term.node_class.clone(), term.node_river.clone());
            let keys = term.river_keys.clone();
            let groups: Vec<Vec<u8>> = (layout.cards_present().chunks(9))
                .map(|c| c.to_vec())
                .collect();
            let plan = Plan::build(&sp, &layout, term, &groups).unwrap();
            let made = [plan.acts.len(), plan.ends.len(), plan.deals.len()];
            let made = made.map(|n| n as u64);
            let n = &layout.records;
            assert_eq!(made, [n.acts, n.ends, n.deals], "{board}");
            assert_eq!(
                [plan.cards.len() as u64, plan.edges.len() as u64],
                [n.cards, n.edges]
            );

            // the node above each, and the one where a player's reach became what it is
            let mut above = vec![0u32; tree.nodes.len()];
            let mut since = vec![[0u32; NP]; tree.nodes.len()];
            let cards =
                |node: &MwNode| node.children_start as usize..node.children_start as usize + 52;
            for &n in &layout.order {
                let node = &tree.nodes[n as usize];
                let next: Vec<u32> = match node.kind {
                    KIND_ACTION => (0..node.num_children as usize)
                        .map(|a| tree.child(node, a))
                        .collect(),
                    KIND_CHANCE => tree.children[cards(node)].to_vec(),
                    _ => Vec::new(),
                };
                for c in next.into_iter().filter(|&c| c != SENTINEL) {
                    let moved = |k| node.kind == KIND_CHANCE || node.player as usize == k;
                    above[c as usize] = n;
                    since[c as usize] =
                        std::array::from_fn(|k| if moved(k) { c } else { since[n as usize][k] });
                }
            }
            fn of<T>(list: &[T], x: Span) -> &[T] {
                &list[x.start as usize..][..x.count as usize]
            }
            let mut reach: [Vec<u32>; NP] =
                std::array::from_fn(|k| vec![SENTINEL; plan.reach_slots[k]]);
            for p in 0..NP {
                reach.iter_mut().for_each(|r| r[0] = 0);
                let mut value = vec![SENTINEL; plan.cfv_slots];
                let mut avg = vec![SENTINEL; plan.avg_cfv_slots];
                let mut seen: Vec<u32> = Vec::new();
                let deal = |edges: &[Edge], reach: &mut [Vec<u32>; NP]| {
                    for x in edges {
                        let from: [u32; NP] = std::array::from_fn(|k| reach[k][x.from[k] as usize]);
                        // (whoever moved last moved to the deal itself)
                        let node = *from.iter().max().unwrap() as usize;
                        assert_eq!(from, since[node]);
                        let to = tree.children[cards(&tree.nodes[node])][x.card as usize];
                        (0..NP).for_each(|k| reach[k][x.to[k] as usize] = to);
                    }
                };
                let down = |sweep: &Sweep, reach: &mut [Vec<u32>; NP]| {
                    deal(of(&plan.edges, sweep.entry), reach);
                    for level in &sweep.levels {
                        for k in 0..NP {
                            for x in of(&plan.acts, level.acts(k as i32)) {
                                let n = layout.nodes[x.node as usize];
                                let node = &tree.nodes[n as usize];
                                assert_eq!(
                                    (x.who & 255, x.who >> 8),
                                    (k as u32, node.num_children as u32)
                                );
                                assert_eq!(
                                    (k, x.off),
                                    (node.player as usize, layout.data_offset[n as usize])
                                );
                                assert_eq!(reach[k][x.reach[0] as usize], since[n as usize][k]);
                                for a in 0..node.num_children as usize {
                                    reach[k][x.reach[1] as usize + a] = tree.child(node, a);
                                }
                            }
                        }
                        deal(of(&plan.edges, level.edges), reach);
                    }
                };
                down(&plan.sweeps[0], &mut reach);
                for (s, sweep) in plan
                    .sweeps
                    .iter()
                    .enumerate()
                    .skip(1)
                    .chain([(0, &plan.sweeps[0])])
                {
                    if s > 0 {
                        down(sweep, &mut reach);
                    }
                    for level in sweep.levels.iter().rev() {
                        let ends = &level.ends[p];
                        let mut orders = HashMap::new();
                        for (list, x) in [ends.fold, ends.show, ends.order[0], ends.order[1]]
                            .iter()
                            .enumerate()
                        {
                            let mut boards = Vec::new();
                            for &i in of(&plan.lists, *x) {
                                let (x, kind) = (&plan.ends[(i & 0x3fff_ffff) as usize], i >> 30);
                                let at: [u32; NP] =
                                    std::array::from_fn(|k| reach[k][x.reach[k] as usize]);
                                let n = *at.iter().max().unwrap();
                                assert_eq!(at, since[n as usize]);
                                assert_eq!(
                                    (x.class as i32, x.board as i32),
                                    (class[n as usize], river[n as usize])
                                );
                                boards.push(x.board);
                                if list > 1 {
                                    assert_eq!(kind == 1, list == 3);
                                    *orders.entry(n).or_insert(0) |= 1 << kind;
                                    continue;
                                }
                                // the money of this end, and a kernel that adds up all of it
                                let node = &tree.nodes[n as usize];
                                let own = basis_coeffs(&sp.payoff_table(node, p));
                                let own = own.as_flattened().iter().map(|&c| c as f32);
                                let coef = &plan.coef[(x.class as usize * NP + p) * 9..][..9];
                                assert!(own.eq(coef.iter().copied()), "{board}");
                                let left_out: &[usize] = match (list, kind) {
                                    (0, _) => &[0, 1, 2, 3, 4, 5, 6, 7],
                                    (_, 0) => &[0, 1, 3, 4, 6, 7],
                                    (_, 1) => &[0, 1, 2, 3, 4, 5],
                                    (_, 2) => &[2, 5, 6, 7],
                                    _ => &[],
                                };
                                assert!(left_out.iter().all(|&k| coef[k] == 0.0), "{board}");
                                if node.kind == KIND_TERM_SHOWDOWN {
                                    let dealt = layout.dealt[n as usize];
                                    let key = sp.river.key(dealt.as_slice());
                                    assert_eq!(keys[x.board as usize], key, "{board}");
                                }
                                value[x.value as usize] = n;
                                seen.push(n);
                            }
                            // one board's come together
                            boards.dedup();
                            let stretches = boards.len();
                            boards.sort_unstable();
                            boards.dedup();
                            assert!(list == 0 || boards.len() == stretches, "{board}");
                        }
                        // where the opponents' order counts, each part of it is worked out
                        for list in [ends.fold, ends.show] {
                            for &i in of(&plan.lists, list) {
                                let x = &plan.ends[(i & 0x3fff_ffff) as usize];
                                let n = value[x.value as usize];
                                let own = &plan.ocoef[(x.class as usize * NP + p) * 6..][..6];
                                let due = (own.chunks(2).enumerate())
                                    .fold(0, |all, (k, c)| all | u8::from(c != [0.0; 2]) << k);
                                assert_eq!(orders.get(&n).copied().unwrap_or(0), due, "{board}");
                            }
                        }
                        for x in of(&plan.deals, level.deals) {
                            let own = &plan.cards[x.first as usize..][..x.count as usize];
                            let n = above[value[own[0].value as usize] as usize];
                            let mut all = 0;
                            let mut rest = own.iter();
                            for (c, at) in cards(&tree.nodes[n as usize]).enumerate() {
                                let to = layout.children(&sp)[at];
                                if to == SENTINEL {
                                    continue;
                                }
                                let card = rest.next().unwrap();
                                assert_eq!(value[card.value as usize], to);
                                if class[to as usize] < 0 {
                                    assert_eq!(avg[card.avg as usize], to);
                                } else {
                                    assert_eq!(card.avg, SENTINEL);
                                }
                                let swap = layout.twins.as_ref().map_or(0, |t| t.perm[at]) as u32;
                                let count =
                                    layout.folded.as_ref().map_or(1, |f| f.count[at]) as u32;
                                assert_eq!(card.how, c as u32 | swap << 8 | count << 16);
                                all += count;
                            }
                            assert!(rest.next().is_none() && all == x.all);
                            value[x.value as usize] = n;
                            avg[x.avg as usize] = n;
                            seen.push(n);
                        }
                        for x in of(&plan.acts, level.acts(-1)) {
                            let n = layout.nodes[x.node as usize];
                            let node = &tree.nodes[n as usize];
                            let mut to = x.avg[1] as usize;
                            for a in 0..node.num_children as usize {
                                let child = tree.child(node, a);
                                assert_eq!(value[x.value[1] as usize + a], child, "{board}");
                                assert_eq!(x.ends >> a & 1 == 1, class[child as usize] >= 0);
                                if class[child as usize] < 0 {
                                    assert_eq!(avg[to], child, "{board}");
                                    to += 1;
                                }
                            }
                            value[x.value[0] as usize] = n;
                            avg[x.avg[0] as usize] = n;
                            seen.push(n);
                        }
                    }
                }
                // every node is worked out once
                seen.sort_unstable();
                let mut nodes = layout.order.clone();
                nodes.sort_unstable();
                assert_eq!(seen, nodes, "{board}");
                assert_eq!((value[0], avg[0]), (0, 0));
            }
        }
    }

    /// Grouped sweeps do the same arithmetic as resident ones: first-iteration
    /// regrets agree to rounding (later iterations drift apart chaotically,
    /// like GPU and CPU runs, where regrets sit at exactly zero), and both
    /// runs converge alike.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_groups_match_resident() {
        let sp = spot("Ks9d4c7h", [90.0; 3], "66", "a", 0.0);
        let mut a =
            MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, &opts(Storage::F32, None))
                .unwrap();
        let mut b =
            MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, &opts(Storage::F32, Some(3)))
                .unwrap();
        assert!(a.num_groups() == 1 && b.num_groups() > 1);
        a.iterate().unwrap();
        b.iterate().unwrap();
        assert_regrets_match(&a.to_cpu().unwrap(), &b.to_cpu().unwrap(), 1e-3, "groups");
        for _ in 1..150 {
            a.iterate().unwrap();
            b.iterate().unwrap();
        }
        let ea = a.progress(0.0).unwrap().exploit_pct_pot;
        let eb = b.progress(0.0).unwrap().exploit_pct_pot;
        assert_as_far(ea, eb, "resident and grouped");
    }

    /// STOP leaves a long round at the next card group, and an accuracy check
    /// too. The solve can go on after either as if nothing had happened.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_long_rounds_can_be_left() {
        let sp = spot("Ks9d4c7h", [90.0; 3], "66", "a", 0.0);
        for (storage, group) in [(Storage::F32, None), (Storage::Compressed, Some(3))] {
            let options = opts(storage, group);
            let new = || MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, &options).unwrap();
            let (mut plain, mut left) = (new(), new());
            let parts = NP * left.parts();
            assert_eq!(parts > NP, group.is_some());
            for round in 0..150 {
                plain.iterate().unwrap();
                // these rounds are over in no time: have them count as long
                left.round_secs = f64::INFINITY;
                if round % 10 == 1 {
                    let (after, asked) = (round / 10 % parts, std::cell::Cell::new(0));
                    let quit = || asked.replace(asked.get() + 1) == after;
                    assert!(!left.iterate_until(&quit).unwrap());
                    assert_eq!((asked.get(), left.iteration), (after + 1, round as u32));
                    assert!(left.progress_until(0.0, Some(&|| true)).unwrap().is_none());
                }
                assert!(left.iterate_until(&|| false).unwrap());
            }
            assert_eq!(left.iteration, plain.iteration);
            let a = plain.progress(0.0).unwrap().exploit_pct_pot;
            let b = left.progress(0.0).unwrap().exploit_pct_pot;
            assert_as_far(a, b, "plain and left at times");
            // a short round is played to its end
            left.round_secs = 0.0;
            assert!(left.iterate_until(&|| true).unwrap());
        }
    }

    /// Compressed arenas move between host and device unchanged.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_compressed_round_trip() {
        // The second board is held without the twins' branches.
        for board in ["Ks9d4c7h", "Ks9s4c7s"] {
            let sp = spot(board, [90.0; 3], "66", "a", 0.0);
            let mut c = MwSolver::new(sp.clone(), Storage::Compressed);
            c.algo = Algorithm::PcfrPlus;
            for _ in 0..5 {
                c.iterate();
            }
            c.ensure_symmetric();
            let g = MwGpuSolver::from_solver_with(&c, &opts(Storage::Compressed, Some(6))).unwrap();
            let mut d = g.to_cpu().unwrap();
            d.ensure_symmetric();
            let same = |x: &Store, y: &Store| match (x, y) {
                (Store::I16 { q: a, scale: s }, Store::I16 { q: b, scale: t }) => {
                    a.as_slice() == b.as_slice() && s.as_slice() == t.as_slice()
                }
                (Store::U16 { q: a, scale: s }, Store::U16 { q: b, scale: t }) => {
                    a.as_slice() == b.as_slice() && s.as_slice() == t.as_slice()
                }
                _ => false,
            };
            for p in 0..NP {
                assert!(same(&c.regrets[p], &d.regrets[p]), "{board} regrets p{p}");
                assert!(same(&c.strat[p], &d.strat[p]), "{board} strat p{p}");
                assert!(
                    same(&c.preds.as_ref().unwrap()[p], &d.preds.as_ref().unwrap()[p]),
                    "{board} preds p{p}"
                );
            }
        }
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_turn_converges() {
        let s = spot("Ks9d4c7h", [90.0; 3], "66", "a", 0.0);
        for (storage, group) in [(Storage::F32, None), (Storage::Compressed, Some(5))] {
            let mut g =
                MwGpuSolver::with_options(s.clone(), Algorithm::Dcfr, &opts(storage, group))
                    .unwrap();
            for _ in 0..150 {
                g.iterate().unwrap();
            }
            let e = g.progress(0.0).unwrap().exploit_pct_pot;
            assert!(e < 1.0, "{storage:?}: gpu turn exploitability {e}% pot");
        }
    }

    /// A small flop: turn cards swept in groups on compressed arenas, the
    /// layout big trees use.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_flop_grouped_compressed() {
        let sp = spot("Ks9d4c", [60.0; 3], "50", "a", 0.0);
        let mut g = MwGpuSolver::with_options(
            sp.clone(),
            Algorithm::Dcfr,
            &opts(Storage::Compressed, Some(8)),
        )
        .unwrap();
        println!("{}", g.describe());
        assert!(g.num_groups() > 1);
        for _ in 0..40 {
            g.iterate().unwrap();
        }
        assert_eval_matches(&mut g, "flop");
        let e = g.progress(0.0).unwrap().exploit_pct_pot;
        println!("flop after 40: {e:.3}% pot");
        assert!(e < 5.0, "flop exploitability {e}% pot");
    }

    /// Planning alone (no device): grouping kicks in under a small budget
    /// and fails cleanly under a tiny one.
    #[test]
    fn plan_groups_under_budget() {
        let sp = spot("Ks9d4c", [60.0; 3], "50", "a", 0.0);
        let layout = Layout::build(&sp, true, None).unwrap();
        let rivers = terminals(&sp, &layout).river_keys.len();
        let o = MwGpuOptions::default();
        let (full, min) = estimate_device_bytes(&sp, Algorithm::Dcfr);
        assert!(min < full);
        let (s, _, g, b) = choose(&sp, &layout, Algorithm::Dcfr, full, &o, rivers).unwrap();
        assert_eq!((s, g.len()), (Storage::F32, 1));
        assert!(b.total() <= full);
        let (s, _, g, b) = choose(&sp, &layout, Algorithm::Dcfr, min, &o, rivers).unwrap();
        println!("full {full}, min {min}: {s:?}, {} groups, {b:?}", g.len());
        assert!(
            g.len() > 1 && b.total() <= min,
            "{} groups, {} > {}",
            g.len(),
            b.total(),
            min
        );
        let plan = Plan::build(&sp, &layout, terminals(&sp, &layout), &g).unwrap();
        assert_eq!(plan.sweeps.len(), g.len() + 1);
        let c = MwGpuOptions {
            storage: Some(Storage::Compressed),
            ..Default::default()
        };
        let (_, _, g, b) = choose(&sp, &layout, Algorithm::Dcfr, min, &c, rivers).unwrap();
        assert!(b.total() <= min && g.len() <= 49);
        assert!(choose(&sp, &layout, Algorithm::Dcfr, min / 4, &o, rivers).is_err());
    }

    fn small_opts(river: RiverMode, group: Option<usize>) -> MwGpuOptions {
        MwGpuOptions {
            max_cards_per_group: group,
            small: SmallNumbers::Always(river),
            ..Default::default()
        }
    }

    /// Small numbers change nothing for a spot that fits without them, and
    /// go on where today's smallest layout stops (planning alone, no device).
    #[test]
    fn small_numbers_only_when_nothing_else_fits() {
        let sp = spot("Ks9d4c7h", [60.0; 3], "50 100", "a", 0.0);
        let algo = Algorithm::Dcfr;
        let layout = Layout::build(&sp, true, None).unwrap();
        let rivers = terminals(&sp, &layout).river_keys.len();
        let never = MwGpuOptions::default();
        let to_fit = MwGpuOptions {
            small: SmallNumbers::ToFit,
            ..Default::default()
        };
        let (full, min, small) = estimate_with_small(&sp, algo);
        assert_eq!(estimate_device_bytes(&sp, algo), (full, min));
        assert!(small < min, "{small} against {min}");
        let (min, small) = (min - HEADROOM, small - HEADROOM);
        let mut seen = Vec::new();
        for step in 0..=40 {
            let budget = small + (full - small) / 40 * step;
            let (a, b) = (
                choose(&sp, &layout, algo, budget, &never, rivers),
                choose(&sp, &layout, algo, budget, &to_fit, rivers),
            );
            let (storage, river, groups, bytes) = b.unwrap();
            assert!(bytes.total() <= budget);
            match a {
                Ok(a) => {
                    assert!(river.is_none());
                    assert_eq!((a.0, a.2), (storage, groups));
                }
                Err(_) => {
                    assert!(budget < min);
                    seen.push(river.unwrap());
                }
            }
        }
        // the least memory takes the smallest numbers, more of it better ones
        assert_eq!(seen[0], RiverMode::CompactU8Sqrt);
        let rank = |m: &RiverMode| RiverMode::ALL.iter().position(|x| x == m);
        assert!(seen.windows(2).all(|w| rank(&w[1]) <= rank(&w[0])));
        assert!(choose(&sp, &layout, algo, small - 1, &to_fit, rivers).is_err());
        // PCFR+ has predictions, which small numbers do not hold
        let pcfr = Algorithm::PcfrPlus;
        assert!(choose(&sp, &layout, pcfr, small, &to_fit, rivers).is_err());
    }

    /// The arenas sent to the card in f32 are the host's numbers, node by node.
    #[test]
    fn decode_reads_every_swept_node() {
        let sp = spot("9h9d8c8s", [60.0; 3], "50", "a", 0.0);
        let layout = Layout::build(&sp, true, None).unwrap();
        let mut s = MwSolver::new(sp.clone(), Storage::Compressed);
        (0..3).for_each(|_| s.iterate());
        for p in 0..NP {
            for store in [&s.regrets[p], &s.strat[p]] {
                let all = decode(&sp, &layout, p, store);
                assert!(all.iter().any(|&x| x != 0.0));
                let mut seen = 0;
                for_nodes(&sp, &layout, p, |i, host, dev, k| {
                    let mut one = vec![0f32; k];
                    unsafe { store.read_f32(i, host, k, &mut one) };
                    assert_eq!(one, all[dev..dev + k], "node {i}");
                    seen += k;
                });
                assert_eq!(seen, all.len());
            }
        }
    }

    /// The river's own arenas and the 16-bit ones hold every swept node once,
    /// and the plan counts exactly their bytes.
    #[test]
    fn split_river_covers_every_node_once() {
        for (board, iso) in [("Ks9d4c", true), ("9h9d8c", true), ("9h9d8c", false)] {
            let sp = spot(board, [40.0; 3], "50", "a", 0.0);
            let layout = Layout::build(&sp, iso, None).unwrap();
            let split = layout.split_river(&sp);
            let whole = layout.runs(&sp);
            let mut entries = [0u64; 2];
            for p in 0..NP {
                let mut hosts: Vec<Run> = Vec::new();
                for (part, total) in split.parts.iter().zip(&mut entries) {
                    let mut at = 0;
                    for r in &part[p].runs {
                        assert_eq!(r.dev, at);
                        at += r.len;
                    }
                    assert_eq!(at, part[p].len);
                    *total += at as u64;
                    hosts.extend(&part[p].runs);
                }
                hosts.sort_by_key(|r| r.host);
                assert!(hosts.windows(2).all(|w| w[0].host + w[0].len <= w[1].host));
                let sum = |runs: &[Run]| runs.iter().map(|r| r.len).sum::<usize>();
                assert_eq!(sum(&hosts), sum(&whole[p]));
            }
            let scales = layout.order.len() as u64 * 24;
            for (river, bytes) in RiverMode::ALL.into_iter().zip([4, 3, 2]) {
                assert_eq!(
                    small_arena_bytes(&sp, &layout, river),
                    entries[0] * 4 + entries[1] * bytes + scales
                );
            }
        }
    }

    /// The device's values in small numbers are the CPU's on the downloaded
    /// arenas, whole and in card groups, before and after more iterations,
    /// and a solve taken up again from the download goes on from there.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_small_numbers_match_the_cpu() {
        for (ci, sp) in eval_cases().into_iter().enumerate() {
            for river in RiverMode::ALL {
                for group in [None, Some(4)] {
                    let o = small_opts(river, group);
                    let algo = Algorithm::Dcfr;
                    let mut g = MwGpuSolver::with_options(sp.clone(), algo, &o).unwrap();
                    let label = format!("case {ci} {}", g.describe());
                    for _ in 0..12 {
                        g.iterate().unwrap();
                    }
                    assert_eval_matches(&mut g, &label);
                    g.iterate().unwrap();
                    assert_eval_matches(&mut g, &format!("{label} after eval"));
                    let mut cpu = g.to_cpu().unwrap();
                    let before = g.exploitability().unwrap();
                    let mut back = MwGpuSolver::from_solver_with(&cpu, &o).unwrap();
                    // the kernels add up in any order: not to the last bit
                    let after = back.exploitability().unwrap();
                    let tol = 1e-5 * sp.tree.config.starting_pot;
                    for p in 0..NP {
                        assert!((before.0[p] - after.0[p]).abs() < tol, "{label} again");
                        assert!((before.1[p] - after.1[p]).abs() < tol, "{label} again");
                    }
                    cpu.ensure_symmetric();
                    back.iterate().unwrap();
                    assert_eval_matches(&mut back, &format!("{label} taken up again"));
                }
            }
        }
    }

    /// Asked for all, a card gives what it plays. Asked for what was learned
    /// alone, it gives no number of the average, also where the river's numbers
    /// come from an arena of their own.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_regrets_alone_leave_the_average_empty() {
        let sp = spot("Ks9d4c7h", [60.0; 3], "50", "a", 0.0);
        let bits_16 = MwGpuOptions {
            storage: Some(Storage::Compressed),
            ..Default::default()
        };
        let small = RiverMode::ALL.map(|river| small_opts(river, None));
        for o in small.into_iter().chain([bits_16]) {
            let mut g = MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, &o).unwrap();
            for _ in 0..3 {
                g.iterate().unwrap();
            }
            let plan = g.describe();
            assert_eval_matches(&mut g, &plan);
            let (mut all, mut learned) = (g.to_cpu().unwrap(), g.to_cpu_regrets().unwrap());
            for p in 0..NP {
                let label = format!("player {p}, {plan}");
                let [a, b] = [&mut all, &mut learned].map(|s| small::numbers_of(&mut s.regrets[p]));
                assert!(a == b && b.iter().any(|&x| x != 0), "{label}");
                let [a, b] = [&mut all, &mut learned].map(|s| small::numbers_of(&mut s.strat[p]));
                assert!(a.iter().any(|&x| x != 0), "{label}");
                assert!(b.iter().all(|&x| x == 0), "{label}");
            }
        }
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_small_numbers_converge() {
        let sp = spot("Ks9d4c7h", [90.0; 3], "66", "a", 0.0);
        let run = |o: &MwGpuOptions| {
            let mut g = MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, o).unwrap();
            for _ in 0..200 {
                g.iterate().unwrap();
            }
            let e = g.progress(0.0).unwrap().exploit_pct_pot;
            println!("{}: {e:.4}% pot", g.describe());
            e
        };
        let today = run(&MwGpuOptions::default());
        for (river, slack) in RiverMode::ALL.into_iter().zip([1.1, 1.15, 1.6]) {
            let e = run(&small_opts(river, Some(5)));
            assert!(e < today * slack + 0.02, "{river:?}: {e}% against {today}%");
        }
    }

    /// Through the whole ladder: today's layouts while they fit, bit for bit
    /// the same solve, then small numbers.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_small_numbers_only_to_fit() {
        let sp = spot("Ks9d4c", [60.0; 3], "50", "a", 0.0);
        let algo = Algorithm::Dcfr;
        let (full, min, small) = estimate_with_small(&sp, algo);
        let host = MwSolver::new(sp.clone(), Storage::Compressed);
        for (budget, fits) in [(full, true), (min, true), (small - HEADROOM, false)] {
            let o = |small| MwGpuOptions {
                budget_bytes: Some(budget),
                small,
                ..Default::default()
            };
            let mut g = MwGpuSolver::from_solver_with(&host, &o(SmallNumbers::ToFit)).unwrap();
            println!("{budget}: {}", g.describe());
            assert_eq!(g.small.is_none(), fits);
            assert!(g.device_bytes() <= budget);
            let never = MwGpuSolver::from_solver_with(&host, &o(SmallNumbers::Never));
            assert_eq!(never.is_ok(), fits);
            for _ in 0..8 {
                g.iterate().unwrap();
            }
            assert_eval_matches(&mut g, "ladder");
            if let Ok(mut never) = never {
                assert_eq!(never.describe(), g.describe());
                for _ in 0..8 {
                    never.iterate().unwrap();
                }
            }
        }
    }

    /// Locks in every storage, whole and in groups: at the root and at a river
    /// decision that was named by a suit twin, and for two players in a
    /// tournament. They come back as they went in, and card and CPU stay
    /// together with them over whole rounds.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_locks_match_the_cpu_in_every_storage() {
        let act = |index| PathStep::Action { index };
        let card = |card: &str| PathStep::Card { card: card.into() };
        let shares = |freqs: [f32; 2]| LockMode::Range {
            freqs: freqs.to_vec(),
        };
        let f32s = opts(Storage::F32, None);

        // diamonds and clubs are alike, so the lock lies on the 3c
        let turn = spot("Ks7s2s9h", [40.0; 3], "50", "a", 0.0);
        assert_eq!(turn.suit_perms.len(), 2);
        let river = [vec![act(0); 3], vec![card("3d")], vec![act(0); 2]].concat();
        let locked = |storage| {
            let mut s = MwSolver::new(turn.clone(), storage);
            s.lock_node(&[], shares([0.7, 0.3]), "root".into()).unwrap();
            s.lock_node(&river, shares([0.25, 0.75]), "river".into())
                .unwrap();
            assert_eq!(s.locks.len(), 2);
            s
        };
        let mut host = locked(Storage::Compressed);
        host.ensure_symmetric(); // (as Browse does)
        let small = RiverMode::ALL.map(|river| small_opts(river, Some(4)));
        let ways = [f32s.clone(), opts(Storage::Compressed, Some(4))];
        for options in ways.into_iter().chain(small) {
            let mut g = MwGpuSolver::from_solver_with(&host, &options).unwrap();
            (0..15).for_each(|_| g.iterate().unwrap());
            let label = format!("turn with locks, {}", g.describe());
            assert_eval_matches(&mut g, &label);
            let back = g.to_cpu().unwrap();
            assert_eq!(back.locks, host.locks, "{label}");
            assert_eq!(back.lock_labels, host.lock_labels, "{label}");
            for (&node, play) in &back.locks {
                assert_eq!(back.average_strategy(node), *play, "{label}");
            }
        }

        // their strategies are counted
        let device = |s: &MwSolver| {
            let g = MwGpuSolver::from_solver_with(s, &f32s).unwrap();
            g.device_bytes()
        };
        let held: usize = host.locks.values().map(Vec::len).sum();
        let plain = MwSolver::new(turn.clone(), Storage::Compressed);
        assert_eq!(device(&host) - device(&plain), 4 * held as u64);

        // a lock holds for the branch it lies on
        let every = MwGpuOptions {
            no_isomorphism: true,
            ..f32s.clone()
        };
        assert!(MwGpuSolver::from_solver_with(&host, &every).is_err());
        let twin = super::super::query::walk(&host, &river).unwrap().0;
        assert!(!host.locks.contains_key(&twin));
        let node = &turn.tree.nodes[twin as usize];
        let hands = turn.hands[node.player as usize].len();
        let mut astray = MwSolver::new(turn.clone(), Storage::F32);
        let even = vec![0.5; node.num_children as usize * hands];
        astray.put_lock(twin, even.clone(), "on the twin".into());
        assert!(MwGpuSolver::from_solver(&astray).is_err());
        let mut short = MwSolver::new(turn.clone(), Storage::F32);
        short.put_lock(0, even[1..].to_vec(), "a number short".into());
        assert!(MwGpuSolver::from_solver(&short).is_err());

        // whole rounds of both, from the start
        let prizes = icm_spot(
            "Ks7s2s9h",
            [15.0, 40.0, 100.0],
            "50",
            "a",
            &[50.0, 30.0, 20.0],
            &[50.0],
        );
        let prizes = with_ranges(&prizes, ["AA,KK,QQ", "JJ,TT,99", "AKs,AQs,KQs"]);
        let mut finals = MwSolver::new(prizes.clone(), Storage::F32);
        let edits = prizes.hands[0].iter().map(|h| crate::query::HandEdit {
            combo: crate::cards::combo_to_string(h.c1, h.c2),
            freqs: vec![0.8, 0.2],
        });
        let edits = edits.collect();
        finals
            .lock_node(&[], LockMode::Hands { edits }, "hand by hand".into())
            .unwrap();
        finals
            .lock_node(&[act(0), act(0)], shares([0.1, 0.9]), "third".into())
            .unwrap();
        for (mut cpu, rounds) in [(locked(Storage::F32), 20), (finals, 40)] {
            let mut g = MwGpuSolver::from_solver_with(&cpu, &f32s).unwrap();
            for _ in 0..rounds {
                cpu.iterate();
                g.iterate().unwrap();
            }
            assert_eval_matches(&mut g, "locks over whole rounds");
            let (cpu, card) = (cpu.exploitability(), g.exploitability().unwrap());
            let near = 5e-3 * g.spot.tree.config.starting_pot;
            for p in 0..NP {
                for (cpu, card) in [(cpu.0, card.0), (cpu.1, card.1)] {
                    assert!((cpu[p] - card[p]).abs() < near, "{p}: {cpu:?} and {card:?}");
                }
            }
        }
    }

    /// A hand that holds a card of every hand an opponent may have meets nobody. It gets
    /// the same, zero, from whatever it does, and not what rounding leaves of the sums.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_hands_that_meet_nobody_win_nothing() {
        let nines = "A9s:0.37,K9s:0.81,Q9s:0.53,T9s:0.97,98s:0.71,97s:0.29";
        let wide = "99,AA:0.93,AKs:0.41,KQs:0.77,QJs:0.3,JTs:0.61,T8s:0.83,87s:0.57,55:0.7";
        let cash = spot("9h9d4c7h", [20.0, 60.0, 40.0], "50 a", "a", 0.05);
        let prizes = icm_spot(
            "9h9d4c7h2s",
            [25.0, 140.0, 60.0],
            "50 a",
            "a",
            &[50.0, 30.0, 20.0],
            &[],
        );
        for (sp, p) in [(&cash, 0), (&cash, 2), (&prizes, 0), (&prizes, 2)] {
            let sp = with_ranges(sp, [wide, nines, wide]);
            let options = opts(Storage::F32, None);
            let mut g = MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, &options).unwrap();
            g.learn(p).unwrap();
            let Store::F32(regrets) = &g.to_cpu().unwrap().regrets[p] else {
                unreachable!()
            };
            let nh = sp.hands[p].len();
            let mut alone = 0;
            for (i, hand) in sp.hands[p].iter().enumerate() {
                let meets_nobody = sp.hands[1].iter().all(|h| h.mask & hand.mask != 0);
                let nodes = sp.tree.nodes.iter();
                let zeros = nodes
                    .filter(|n| n.kind == KIND_ACTION && n.player as usize == p)
                    .flat_map(|n| (0..n.num_children as usize).map(|a| (n.data_offset, a)))
                    .all(|(at, a)| regrets.as_slice()[at as usize + a * nh + i] == 0.0);
                assert_eq!(zeros, meets_nobody, "player {p}, hand {i}");
                alone += u32::from(meets_nobody);
            }
            assert_eq!(alone, 1); // (the nines that the board leaves)
        }
    }

    /// Where a card is dealt a hand gets the average over the cards it does not hold:
    /// when every branch is solved, when suit twins read each other's, and when one card
    /// stands for a group of similar ones.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_deals_average_over_the_cards() {
        let sp = spot("Ks7s2s9h", [40.0; 3], "50", "a", 0.0);
        let every = MwGpuOptions {
            no_isomorphism: true,
            ..opts(Storage::F32, None)
        };
        let grouped = MwGpuOptions {
            clusters: Some(Clusters {
                turns: 3,
                rivers: 4,
            }),
            ..opts(Storage::F32, None)
        };
        for (options, swaps, groups) in [
            (every, false, false),
            (opts(Storage::F32, None), true, false),
            (grouped, false, true),
        ] {
            let mut g = MwGpuSolver::with_options(sp.clone(), Algorithm::Dcfr, &options).unwrap();
            let deals = g.stream.clone_dtoh(&g.bufs.deals).unwrap();
            let cards = g.stream.clone_dtoh(&g.bufs.cards).unwrap();
            assert_eq!(cards.iter().any(|c| c.how >> 8 & 255 > 0), swaps);
            assert_eq!(cards.iter().any(|c| c.how >> 16 > 1), groups);
            let mut x = 0x2545_F491_4F6C_DD1Du64;
            let mut number = || {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 40) as f32 / (1u64 << 23) as f32 - 1.0
            };
            let below: Vec<f32> = (0..g.bufs.cfv.len()).map(|_| number()).collect();
            let levels: Vec<Span> = (g.sweeps.iter().flat_map(|s| &s.levels))
                .map(|level| level.deals)
                .collect();
            for (level, p) in levels.iter().flat_map(|&level| [(level, 0), (level, 2)]) {
                g.stream.memcpy_htod(&below, &mut g.bufs.cfv).unwrap();
                g.up_deals(level, p).unwrap();
                let made = g.stream.clone_dtoh(&g.bufs.cfv).unwrap();
                for d in &deals[level.start as usize..][..level.count as usize] {
                    for (i, h) in sp.hands[p].iter().enumerate() {
                        let (mut sum, mut seen) = (0.0, 0);
                        for c in &cards[d.first as usize..][..d.count as usize] {
                            let count = c.how >> 16;
                            if h.mask >> (c.how & 255) & 1 == 0 {
                                let own = sp.hand_perm[p][(c.how >> 8 & 255) as usize][i] as usize;
                                let at = c.value as usize * g.nh_max as usize + own;
                                sum += f64::from(count) * f64::from(below[at]);
                                seen += count;
                            }
                        }
                        // (two of the cards are the hand's)
                        let all = f64::from(d.all - 2) * f64::from(d.part) * sum / f64::from(seen);
                        let got = f64::from(made[d.value as usize * g.nh_max as usize + i]);
                        assert!(
                            (got - all).abs() < 1e-5,
                            "{swaps} {groups}: {got}, not {all}"
                        );
                    }
                }
            }
        }
    }

    /// An accuracy check prices a player's best answer and his own play in one
    /// walk, his own play in his reach buffer or in a buffer of its own. That
    /// gives what a walk for each gives, launched one by one or as graphs, and
    /// also after a check that was left half way.
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_one_walk_checks_like_two() {
        let turn = spot("Ks7s2s9h", [40.0; 3], "50", "a", 0.0);
        let mut locked = random_strategies(&turn, 1);
        let root = &turn.tree.nodes[0];
        let (hands, na) = (turn.hands[root.player as usize].len(), root.num_children);
        let even = vec![1.0 / na as f32; hands * na as usize];
        locked.put_lock(0, even, "even".into());
        let river = random_strategies(&eval_cases()[4], 2);
        let from = |s: &MwSolver, o: &MwGpuOptions| MwGpuSolver::from_solver_with(s, o).unwrap();
        let new = |o: &MwGpuOptions| {
            let mut g = MwGpuSolver::with_options(turn.clone(), Algorithm::Dcfr, o).unwrap();
            (0..3).for_each(|_| g.iterate().unwrap());
            g
        };
        let clusters = Some(Clusters {
            turns: 3,
            rivers: 4,
        });
        let grouped = MwGpuOptions {
            clusters,
            ..opts(Storage::F32, None)
        };
        let twins = new(&opts(Storage::Compressed, None));
        let folded = new(&grouped);
        assert!(twins.twins && folded.folded.is_some());
        let mut solves = vec![
            from(&river, &opts(Storage::F32, None)),
            from(&locked, &opts(Storage::F32, None)),
            from(&locked, &opts(Storage::F32, Some(5))),
            from(&locked, &opts(Storage::Compressed, Some(3))),
            twins,
            folded,
        ];
        for river in RiverMode::ALL {
            solves.push(new(&small_opts(river, Some(4))));
        }
        for g in &mut solves {
            for own in [false, true] {
                let len = |p: usize| g.avg_cfv_slots * g.nh[p] as usize;
                if !own && (0..NP).any(|p| g.bufs.reach[p].len() < len(p)) {
                    continue;
                }
                let one_walk = Some(if own {
                    let most = (0..NP).map(len).max().unwrap();
                    AvgCfv::Own(g.stream.alloc_zeros::<f32>(most).unwrap())
                } else {
                    AvgCfv::AliasReach
                });
                g.cfv_avg_tried = true;
                (g.eval_graphs, g.eval_warmed) = (None, false);
                let mut kept = one_walk;
                for check in 0..3 {
                    g.cfv_avg = None;
                    let two = g.root_values_all().unwrap();
                    g.cfv_avg = kept.take();
                    if check == 2 {
                        g.round_secs = f64::INFINITY;
                        assert!(g.root_values_until(Some(&|| true)).unwrap().is_none());
                        let (asked, parts) = (std::cell::Cell::new(0), g.parts());
                        let late = || asked.replace(asked.get() + 1) == parts;
                        assert!(g.root_values_until(Some(&late)).unwrap().is_none());
                        g.round_secs = 0.0;
                    }
                    let one = g.root_values_all().unwrap();
                    let what = format!("{} {} {check}", g.describe(), g.eval_mode_label());
                    assert_eq!(g.eval_graphs.is_some(), check > 0, "{what}");
                    // (kernels add up in any order: not to the last bit)
                    for (one, two) in [(&one.0, &two.0), (&one.1, &two.1)] {
                        for p in 0..NP {
                            let most = two[p].iter().fold(0f32, |m, v| m.max(v.abs()));
                            for (a, b) in one[p].iter().zip(&two[p]) {
                                assert!((a - b).abs() <= 1e-6 * most, "{what}: {p}, {a} and {b}");
                            }
                        }
                    }
                    kept = g.cfv_avg.take();
                    g.iterate().unwrap();
                }
            }
        }
    }

    /// Exact support detection (no floating-point magnitude cutoff):
    /// 1) Asymmetric fold-vs-showdown low-mass fixture must match CPU and fold (not call).
    /// 2) Exact 6-combo `1/1024` weights must preserve `AsAd`'s full legitimate CFV.
    /// 3) Wide-range ICM near-nuts order corrections at unit weights must not be dropped.
    /// 4) Fold serial-vs-warp cancellation (`eps` and `40*eps`) must stay positive and exact.
    /// 5) Tiny-scale quantized updates must remain finite (no reciprocal overflow).
    #[test]
    #[ignore = "needs a graphics card"]
    fn gpu_exact_support_small_mass_and_quantizer_edge_cases() {
        // 1. Asymmetric fold vs showdown (on AhQhTh4s3c, P0 Ks2c has AK-high and loses 100% to
        // QdJd (pair of Qs) and Td9d (pair of Ts), while blocking AsKs/KsQs -> must fold facing bet).
        let sp_asym = Arc::new(
            MwSpot::new(MwSpotConfig {
                board: "AhQhTh4s3c".into(),
                ranges: [
                    "Ks2c:1".into(),
                    "AsKs:1,QdJd:0.0015".into(),
                    "KsQs:1,Td9d:0.0015".into(),
                ],
                tree: MwTreeConfig::uniform(30.0, 60.0, &parse_sizes("166.6667").unwrap(), &[]),
                seats: None,
            })
            .unwrap(),
        );
        for p in 0..NP {
            let mut cpu1 = MwSolver::new(sp_asym.clone(), Storage::F32);
            cpu1.use_isomorphism = false;
            one_learns(&mut cpu1, p);
            let mut gpu1 = MwGpuSolver::with_options(
                sp_asym.clone(),
                Algorithm::Dcfr,
                &opts(Storage::F32, None),
            )
            .unwrap();
            gpu1.learn(p).unwrap();
            assert_regrets_match(&cpu1, &gpu1.to_cpu().unwrap(), 1e-2, "asym learn");
        }
        let mut cpu1 = MwSolver::new(sp_asym.clone(), Storage::F32);
        cpu1.use_isomorphism = false;
        let mut gpu1 =
            MwGpuSolver::with_options(sp_asym.clone(), Algorithm::Dcfr, &opts(Storage::F32, None))
                .unwrap();
        for _ in 0..5 {
            cpu1.iterate();
            gpu1.iterate().unwrap();
        }
        let (ev_g1, gap_g1) = gpu1.exploitability().unwrap();
        let (ev_c1, gap_c1) = cpu1.exploitability();
        let gpu1_cpu = gpu1.to_cpu().unwrap();
        let (ev_same, gap_same) = gpu1_cpu.exploitability();
        // Verify P0 folds facing a bet (check -> bet -> P0 fold action 0).
        let mut saw_p0_fold_node = false;
        for (ni, node) in sp_asym.tree.nodes.iter().enumerate() {
            if node.kind == KIND_ACTION
                && node.player == 0
                && sp_asym.tree.node_actions(node).first() == Some(&crate::tree::Action::Fold)
            {
                let strat = gpu1_cpu.average_strategy(ni as u32);
                let cpu_strat = cpu1.average_strategy(ni as u32);
                assert!(
                    strat[0] > 0.98 && (strat[0] - cpu_strat[0]).abs() < 1e-4,
                    "asym P0 Ks2c should fold facing bet at node {ni}, got gpu={strat:?} cpu={cpu_strat:?}"
                );
                saw_p0_fold_node = true;
            }
        }
        assert!(saw_p0_fold_node, "expected at least one P0 facing-bet node");
        for p in 0..NP {
            assert!(
                (ev_g1[p] - ev_same[p]).abs() < 0.25 && (ev_g1[p] - ev_c1[p]).abs() < 0.25,
                "asym ev p{p}: gpu {} same {} cpu {}",
                ev_g1[p],
                ev_same[p],
                ev_c1[p]
            );
            assert!(
                (gap_g1[p] - gap_same[p]).abs() < 0.25 && (gap_g1[p] - gap_c1[p]).abs() < 0.25,
                "asym gap p{p}: gpu {} same {} cpu {}",
                gap_g1[p],
                gap_same[p],
                gap_c1[p]
            );
        }

        // 2. Exact 6-combo `1/1024` weights: `AsAd` legal mass `2^-20 < 1e-6` must not zero.
        let sp_six = Arc::new(
            MwSpot::new(MwSpotConfig {
                board: "2c3d7h9sJc".into(),
                ranges: [
                    "AsAd:1,AhAc:0.000244140625".into(),
                    "AsQh:0.9990234375,6c6h:0.0009765625".into(),
                    "AsKh:0.9990234375,5d5s:0.0009765625".into(),
                ],
                tree: MwTreeConfig::uniform(64.0, 64.0, &parse_sizes("50").unwrap(), &[]),
                seats: None,
            })
            .unwrap(),
        );
        let mut cpu2 = MwSolver::new(sp_six.clone(), Storage::F32);
        cpu2.use_isomorphism = false;
        let mut gpu2 =
            MwGpuSolver::with_options(sp_six.clone(), Algorithm::Dcfr, &opts(Storage::F32, None))
                .unwrap();
        let (ev_g2, _) = gpu2.exploitability().unwrap();
        let (ev_c2, _) = cpu2.exploitability();
        // With GTO_NOTHING = 1e-6, AsAd (66.7% of legal weight) was wiped to 0 (~18.5 vs ~55.7).
        // Residual ~0.9 chip diff is pure 1-ULP FP32 cancellation at mass 2^-20 (1e-6 relative).
        assert!(
            (ev_g2[0] - ev_c2[0]).abs() < 2.0,
            "six-combo AsAd EV dropped: gpu {} vs cpu {}",
            ev_g2[0],
            ev_c2[0]
        );
        one_learns(&mut cpu2, 0);
        gpu2.learn(0).unwrap();
        assert_regrets_match(&cpu2, &gpu2.to_cpu().unwrap(), 2e-2, "six-combo 1/1024");

        // 3. Wide-range ICM near-nuts at unit `1.0` weights (order correction must not drop).
        let any_two = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";
        let sp_wide_icm = with_ranges(
            &icm_spot(
                "Ks9d4c7h2s",
                [25.0, 140.0, 60.0],
                "50",
                "",
                &[50.0, 30.0, 20.0],
                &[],
            ),
            ["KK,QQ,JJ,AA,99,AKs,KQs", any_two, any_two],
        );
        let mut cpu3 = MwSolver::new(sp_wide_icm.clone(), Storage::F32);
        cpu3.use_isomorphism = false;
        one_learns(&mut cpu3, 0);
        let mut gpu3 = MwGpuSolver::with_options(
            sp_wide_icm.clone(),
            Algorithm::Dcfr,
            &opts(Storage::F32, None),
        )
        .unwrap();
        gpu3.learn(0).unwrap();
        assert_regrets_match(&cpu3, &gpu3.to_cpu().unwrap(), 1e-4, "wide near-nuts ICM");

        // 4. Serial-vs-warp fold cancellation (`eps = 2^-24` and `40 * eps`).
        for mult in [1.0f64, 40.0f64] {
            let eps = 2.0f64.powi(-24);
            let t = (1.0 + 2.0f64.powi(-10)) * eps;
            let deck = [
                "2c", "2d", "2h", "2s", "3c", "3d", "3h", "3s", "4c", "4d", "4h", "4s", "5c", "5d",
                "5h", "5s", "6c", "6d", "6h", "6s", "7c", "7d", "7h", "7s", "8c", "8d", "8h", "8s",
                "9c", "9d", "9h", "9s", "Tc", "Td", "Th", "Ts", "Jc", "Jd", "Jh", "Js", "Qc", "Qd",
                "Qh", "Qs", "Kc", "Kd", "Kh", "Ks", "Ac", "Ad", "Ah", "As",
            ];
            // Board uses deck[47..52] (Ks, Ac, Ad, Ah, As), leaving deck[0..47] live:
            // P0 holds (2c, Kh), P1 holds (2c,2d):1, 42 combos (2c, deck[i]):t for i=3..45,
            // and (3s,4c):(mult*eps); P2 holds (2h, Kd):1.
            let mut q_parts = vec![format!("{}{}:1", deck[0], deck[1])];
            for c in &deck[3..45] {
                q_parts.push(format!("{}{}:{:.17e}", deck[0], c, t));
            }
            q_parts.push(format!("{}{}:{:.17e}", deck[7], deck[8], mult * eps));
            let sp_m3 = Arc::new(
                MwSpot::new(MwSpotConfig {
                    board: "KsAcAdAhAs".into(),
                    ranges: [
                        format!("{}{}:1", deck[0], deck[46]),
                        q_parts.join(","),
                        format!("{}{}:1", deck[2], deck[45]),
                    ],
                    tree: MwTreeConfig::uniform(100.0, 100.0, &parse_sizes("50").unwrap(), &[]),
                    seats: None,
                })
                .unwrap(),
            );
            // Lock P0 to Bet (action 1) and P1/P2 to Fold (action 0) so the active path
            // hits ONLY `gto_fold` (pure M3 serial-vs-warp cancellation check).
            let mut cpu4 = MwSolver::new(sp_m3.clone(), Storage::F32);
            cpu4.use_isomorphism = false;
            for (ni, node) in sp_m3.tree.nodes.iter().enumerate() {
                if node.kind == KIND_ACTION {
                    let na = node.num_children as usize;
                    let nh = sp_m3.hands[node.player as usize].len();
                    let mut sig = vec![0.0f32; na * nh];
                    let act = if ni == 0 { 1 } else { 0 };
                    for i in 0..nh {
                        sig[act * nh + i] = 1.0;
                    }
                    cpu4.put_lock(ni as u32, sig, "m3".into());
                }
            }
            let mut gpu4 = MwGpuSolver::from_solver_with(&cpu4, &opts(Storage::F32, None)).unwrap();
            let (ev_g4, _) = gpu4.exploitability().unwrap();
            let (ev_c4, _) = cpu4.exploitability();
            // Pure fold path: exact mass `mult * 2^-24` -> P0 nets +2/3 of the 100 pot (+66.67).
            assert!(
                ev_g4[0] > 66.0,
                "M3 pure fold mult={mult}: gpu {} vs cpu {}",
                ev_g4[0],
                ev_c4[0]
            );
            for p in 0..NP {
                assert!(
                    (ev_g4[p] - ev_c4[p]).abs() < 1e-4,
                    "M3 pure fold mult={mult} p{p}: gpu {} vs cpu {}",
                    ev_g4[p],
                    ev_c4[p]
                );
            }
        }

        // 5. Tiny-scale quantized updates (`~1e-36` payoffs with unit `1.0` reaches so SmallNumbers
        // u16 reaches stay nonzero): both `32767 / m.reg` (overflow < 9.63e-35) and `16129 / m.reg`
        // (overflow < 4.74e-35) would overflow FP32 without `scale_boost`; verify finite EV/gap AND
        // at least one node with `0 < scale < 4e-35` holding a strictly interior quantized regret
        // (`0 < |q| < 32767`, proving the reciprocal itself stayed finite, not just max saturation).
        let tiny_spot = Arc::new(
            MwSpot::new(MwSpotConfig {
                board: "Ks9d4c7h2s".into(),
                ranges: ["AA,KK", "QQ,JJ", "TT,99"].map(String::from),
                tree: MwTreeConfig::uniform(1.0, 1.0, &parse_sizes("50").unwrap(), &[]),
                seats: None,
            })
            .unwrap(),
        );
        for small in [
            SmallNumbers::Never,
            SmallNumbers::Always(RiverMode::Exact16),
            SmallNumbers::Always(RiverMode::I8RegretU16Strat),
            SmallNumbers::Always(RiverMode::CompactU8Sqrt),
        ] {
            let mut g = MwGpuSolver::with_options(
                tiny_spot.clone(),
                Algorithm::Dcfr,
                &MwGpuOptions {
                    storage: Some(Storage::Compressed),
                    small,
                    ..Default::default()
                },
            )
            .unwrap();
            let tiny_coef: Vec<f32> = g
                .stream
                .clone_dtoh(&g.bufs.coef)
                .unwrap()
                .into_iter()
                .map(|c| c * 1e-36f32)
                .collect();
            g.stream.memcpy_htod(&tiny_coef, &mut g.bufs.coef).unwrap();
            for _ in 0..3 {
                g.iterate().unwrap();
            }
            let (ev, gap) = g.exploitability().unwrap();
            for p in 0..NP {
                assert!(
                    ev[p].is_finite() && gap[p].is_finite(),
                    "{small:?} p{p}: {ev:?} {gap:?}"
                );
            }
            let cpu = g.to_cpu().unwrap();
            let mut interior_tiny_node = false;
            for p in 0..NP {
                let nh = tiny_spot.hands[p].len();
                if let Store::I16 { q, scale } = &cpu.regrets[p] {
                    assert!(scale.as_slice().iter().all(|s| s.is_finite()));
                    let qs = q.as_slice();
                    let ss = scale.as_slice();
                    for (ni, node) in tiny_spot.tree.nodes.iter().enumerate() {
                        if node.kind == KIND_ACTION && node.player as usize == p {
                            let s = ss[ni];
                            if s > 0.0 && s < 4e-35 {
                                let off = node.data_offset as usize;
                                let len = node.num_children as usize * nh;
                                if qs[off..off + len]
                                    .iter()
                                    .any(|&v| v != 0 && v.unsigned_abs() < 32767)
                                {
                                    interior_tiny_node = true;
                                }
                            }
                        }
                    }
                }
            }
            assert!(
                interior_tiny_node,
                "{small:?}: no node with 0 < scale < 4e-35 had an interior nonzero quantized regret"
            );
        }
    }
}
