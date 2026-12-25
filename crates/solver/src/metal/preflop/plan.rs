//! A preflop game laid out for the Metal engine: its nodes, reach and value
//! blocks, and for every seat the work of one pass over the tree.
//!
//! This file belongs to the module `preflop`, whose private tables it reads;
//! it holds nothing of Metal.
//!
//! - A reach block is one seat's weights on the 169 classes. The seats' at the
//!   root come first, then one per edge of the tree: the range of the seat
//!   that acts, after that action. `sources` says which block a seat has at a
//!   node.
//! - A value block is the traverser's value of a node, per class. Terminals
//!   keep theirs, action nodes share two scratch areas by the parity of their
//!   depth.
//! - In a game for chips a seat that has folded has lost what it put in,
//!   whatever the others do. A seat's lists therefore end where it folds. With
//!   payouts it matters who wins, and every seat sees the whole tree.

use super::{
    balanced_family,
    equity::NUM_CLASSES,
    multiway::{CoupledDeck, SAMPLES},
    PreflopSolver, KIND_ACTION, KIND_FOLD_WIN, KIND_POT_SHARE,
};

pub(crate) const NONE: u32 = u32::MAX;
/// Set in `kid_slots` where the seat that acts folds.
pub(crate) const FOLDED: u32 = 1 << 31;

/// Entries of a work list: (first, count).
pub(crate) type Span = (u32, u32);

/// `Node` in kernels.metal.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Node {
    /// Where its regrets and sums start.
    pub off: u32,
    /// Its first edge.
    pub kids: u32,
    /// Where the strategy it is forced to play starts.
    pub forced: u32,
    pub slot: u32,
    /// Terminals: the first of its pots.
    pub pots: u32,
    pub live: u16,
    pub actor: u8,
    pub actions: u8,
    pub kind: u8,
    /// Where its strategy comes from: `LEARNS`, `SUMS` or `FORCED`.
    pub source: u8,
    /// Its seat is frozen: the sums are its play and stay as they are.
    pub frozen: u8,
    pub pot_count: u8,
    /// Terminals: the pot. Action nodes: what the actor has put in.
    pub chips: f32,
}

pub(crate) const LEARNS: u8 = 0;
pub(crate) const SUMS: u8 = 1;
pub(crate) const FORCED: u8 = 2;

/// One pot a seat can win: `Item` in kernels.metal.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Item {
    pub node: u32,
    pub pot: u32,
    /// How much of its equity the seat realizes.
    pub weight: f32,
}

/// A terminal as a seat sees it: `Leaf` in kernels.metal.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Leaf {
    pub node: u32,
    /// Its block of flop corrections, or `NONE`.
    pub corr: u32,
    /// What the seat has put in.
    pub cost: f32,
}

/// How a pot is priced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Price {
    /// The only pot of two players.
    HeadsUp(Realization),
    /// The chances against each opponent multiplied: side pots of one or two
    /// players, and pots of more in games from before the coupled deck.
    Product,
    /// The coupled deck, by the number of opponents (2 to 8).
    Deck(u8),
}

/// How a pot of two turns equity into a share: `g.mode` in the kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Realization {
    /// The seat's weight times its equity, never more than the pot.
    Weighted,
    /// The calibrated fit, of the pot before rake.
    Calibrated,
    /// Between the raw equity and the share for the seat's position.
    Balanced,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Group {
    pub price: Price,
    /// Which of its terminal's pots this is, counting those the seat can win.
    /// The first writes the value, the others add to it.
    pub rank: u8,
    pub span: Span,
}

/// One level of the tree, for one traverser.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Level {
    /// Where the traverser acts, and where another seat does.
    pub own: Span,
    pub sum: Span,
}

#[derive(Default)]
pub(crate) struct SeatPlan {
    /// By rank: the pots of one rank belong to different terminals.
    pub groups: Vec<Group>,
    pub leaves: Span,
    /// The deepest first.
    pub levels: Vec<Level>,
    /// The seat's own reach blocks, but for the root's.
    pub blocks: Span,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub seats: usize,
    pub nodes: Vec<Node>,
    /// Reach block of seat q at node i: `sources[i * seats + q]`.
    pub sources: Vec<u32>,
    pub reach_blocks: usize,
    pub value_blocks: usize,
    /// Value block of the node each edge leads to.
    pub kid_slots: Vec<u32>,
    pub pot_amounts: Vec<f32>,
    /// The seats that can win each pot.
    pub pot_masks: Vec<u32>,
    pub forced: Vec<f32>,
    /// Lists of nodes and reach blocks, which the spans point into.
    pub lists: Vec<u32>,
    pub items: Vec<Item>,
    pub leaves: Vec<Leaf>,
    /// All action nodes.
    pub actions: Span,
    /// The seats' reach blocks at the root.
    pub roots: Span,
    /// Action nodes by how often their seat has acted before, then by seat.
    pub down: Vec<Vec<Span>>,
    pub by_seat: Vec<SeatPlan>,
    /// Blocks of flop corrections: the heads-up net's, then the other's.
    pub corrections: usize,
}

impl Plan {
    pub fn new(s: &PreflopSolver) -> Result<Plan, String> {
        let (n, seats) = (s.nodes.len(), s.n);
        let edges = s.children.len();
        // Everything is addressed in 32 bits, and the top bit of a value
        // block's number is taken.
        if s.arena_len > u32::MAX as usize
            || (edges + seats).max(n) * NUM_CLASSES > u32::MAX as usize
        {
            return Err("the game is too big for the GPU engine's 32-bit addresses".into());
        }
        let chips = s.icm.is_none();
        let mut plan = Plan {
            seats,
            sources: vec![0; n * seats],
            reach_blocks: seats + edges,
            kid_slots: vec![0; edges],
            ..Plan::default()
        };
        for (q, block) in plan.sources[..seats].iter_mut().enumerate() {
            *block = q as u32;
        }

        // Parents come before their children in the tree's order.
        let mut depth = vec![0u32; n];
        let mut turn = vec![0u8; n]; // how often the actor has acted before
        let mut turn_of_block = vec![0u8; plan.reach_blocks];
        for (i, nd) in s.nodes.iter().enumerate() {
            if nd.kind != KIND_ACTION {
                continue;
            }
            let actor = nd.actor as usize;
            turn[i] = turn_of_block[plan.sources[i * seats + actor] as usize];
            for a in 0..nd.actions.len() {
                let edge = nd.child_start as usize + a;
                let child = s.children[edge] as usize;
                depth[child] = depth[i] + 1;
                plan.sources
                    .copy_within(i * seats..(i + 1) * seats, child * seats);
                plan.sources[child * seats + actor] = (seats + edge) as u32;
                turn_of_block[seats + edge] = turn[i] + 1;
            }
        }

        // value blocks: the root, the terminals, two scratch areas
        let deepest = depth.iter().copied().max().unwrap_or(0) as usize;
        let mut widths = vec![0u32; deepest + 1];
        let mut slots = vec![0u32; n];
        let mut next = 1u32;
        for (i, nd) in s.nodes.iter().enumerate().skip(1) {
            if nd.kind == KIND_ACTION {
                slots[i] = widths[depth[i] as usize];
                widths[depth[i] as usize] += 1;
            } else {
                slots[i] = next;
                next += 1;
            }
        }
        let widest = |parity: usize| widths.iter().skip(parity).step_by(2).copied().max();
        let area = [next, next + widest(0).unwrap_or(0)];
        plan.value_blocks = (area[1] + widest(1).unwrap_or(0)) as usize;
        for (i, nd) in s.nodes.iter().enumerate().skip(1) {
            if nd.kind == KIND_ACTION {
                slots[i] += area[depth[i] as usize % 2];
            }
        }

        plan.add_nodes(s, &slots, chips);
        let mut acting: Vec<u32> = (0..n as u32)
            .filter(|&i| s.nodes[i as usize].kind == KIND_ACTION)
            .collect();
        plan.add_down(s, &mut acting, &turn);
        plan.roots = plan.list(0..seats as u32);
        plan.add_seats(s, &mut acting, &depth, deepest, chips);
        Ok(plan)
    }

    fn list(&mut self, entries: impl IntoIterator<Item = u32>) -> Span {
        let from = self.lists.len();
        self.lists.extend(entries);
        (from as u32, (self.lists.len() - from) as u32)
    }

    fn add_nodes(&mut self, s: &PreflopSolver, slots: &[u32], chips: bool) {
        self.nodes = Vec::with_capacity(s.nodes.len());
        for (i, nd) in s.nodes.iter().enumerate() {
            let mut node = Node {
                slot: slots[i],
                kids: nd.child_start,
                live: nd.live as u16,
                kind: nd.kind,
                chips: nd.pot as f32,
                pots: self.pot_amounts.len() as u32,
                ..Node::default()
            };
            if nd.kind == KIND_ACTION {
                let actor = nd.actor as usize;
                node.off = nd.data_off as u32;
                node.actor = nd.actor;
                node.actions = nd.actions.len() as u8;
                node.chips = nd.invested[actor] as f32;
                node.frozen = s.seat_frozen[actor] as u8;
                node.source = if s.seat_frozen[actor] { SUMS } else { LEARNS };
                if let Some(sigma) = s.forced_sigma(i) {
                    node.source = FORCED;
                    node.forced = self.forced.len() as u32;
                    self.forced.extend_from_slice(&sigma);
                }
                for a in 0..nd.actions.len() {
                    let edge = nd.child_start as usize + a;
                    let child = s.children[edge] as usize;
                    let folds = chips && s.nodes[child].live & (1 << actor) == 0;
                    self.kid_slots[edge] = slots[child] | if folds { FOLDED } else { 0 };
                }
            } else {
                // what each pot pays, net of rake
                if nd.kind == KIND_FOLD_WIN {
                    self.pot_amounts.push((nd.pot - s.fold_win_rake(nd)) as f32);
                    self.pot_masks.push(1 << nd.winner);
                } else if nd.side_pots.is_empty() {
                    self.pot_amounts.push((nd.pot - s.rake_of(nd.pot)) as f32);
                    self.pot_masks.push(nd.live);
                } else {
                    let kept = if nd.pot > 0.0 {
                        (nd.pot - s.rake_of(nd.pot)) / nd.pot
                    } else {
                        0.0
                    };
                    for &(amount, mask) in &nd.side_pots {
                        self.pot_amounts.push((amount * kept) as f32);
                        self.pot_masks.push(mask);
                    }
                }
                node.pot_count = (self.pot_amounts.len() - node.pots as usize) as u8;
            }
            self.nodes.push(node);
        }
    }

    fn add_down(&mut self, s: &PreflopSolver, acting: &mut [u32], turn: &[u8]) {
        let key = |&i: &u32| (turn[i as usize], s.nodes[i as usize].actor);
        acting.sort_by_key(key);
        self.actions = self.list(acting.iter().copied());
        for part in acting.chunk_by(|a, b| key(a).0 == key(b).0) {
            let before = self.down.last().and_then(|level| level.last());
            let mut at = before.map_or(self.actions.0, |&(first, count)| first + count);
            self.down.push(
                (0..s.n as u8)
                    .map(|q| {
                        let count = part.iter().filter(|i| key(i).1 == q).count() as u32;
                        at += count;
                        (at - count, count)
                    })
                    .collect(),
            );
        }
    }

    fn add_seats(
        &mut self,
        s: &PreflopSolver,
        acting: &mut [u32],
        depth: &[u32],
        deepest: usize,
        chips: bool,
    ) {
        let actor = |i: u32| s.nodes[i as usize].actor;
        acting.sort_by_key(|&i| (depth[i as usize], actor(i)));
        // where each level starts
        let from: Vec<usize> = (0..=deepest + 1)
            .map(|d| acting.partition_point(|&i| (depth[i as usize] as usize) < d))
            .collect();
        let base = self.list(acting.iter().copied()).0;
        let sees = |i: u32, p: usize| !chips || s.nodes[i as usize].live & (1 << p) != 0;
        let two = s.leaf_terminals().map_or(0, |(nodes, _, _)| nodes.len());
        let three = s.leaf3.as_ref().map_or(0, |l| l.nodes.len());
        self.corrections = 2 * two + 3 * three;
        for p in 0..self.seats {
            let mut seat = SeatPlan::default();
            for d in (0..=deepest).rev() {
                let level = &acting[from[d]..from[d + 1]];
                let first = level.partition_point(|&i| (actor(i) as usize) < p);
                let after = level.partition_point(|&i| (actor(i) as usize) <= p);
                let others = level[..first].iter().chain(&level[after..]).copied();
                let sum = self.list(others.filter(|&i| sees(i, p)));
                let own = (base + (from[d] + first) as u32, (after - first) as u32);
                if own.1 + sum.1 > 0 {
                    seat.levels.push(Level { own, sum });
                }
            }
            let blocks = acting.iter().filter(|&&i| actor(i) as usize == p);
            let blocks: Vec<u32> = blocks
                .flat_map(|&i| {
                    let node = &self.nodes[i as usize];
                    let first = self.seats as u32 + node.kids;
                    first..first + node.actions as u32
                })
                .collect();
            seat.blocks = self.list(blocks);
            self.add_leaves(s, p, chips, &mut seat, two);
            self.by_seat.push(seat);
        }
    }

    fn add_leaves(
        &mut self,
        s: &PreflopSolver,
        p: usize,
        chips: bool,
        seat: &mut SeatPlan,
        two: usize,
    ) {
        let me = 1u32 << p;
        let mut items: Vec<((u8, Price), Item)> = Vec::new();
        let first = self.leaves.len();
        for (i, nd) in s.nodes.iter().enumerate() {
            if nd.kind == KIND_ACTION || (chips && nd.live & me == 0) {
                continue;
            }
            self.leaves.push(Leaf {
                node: i as u32,
                corr: correction_block(s, i, p, two).unwrap_or(NONE),
                cost: nd.invested[p] as f32,
            });
            if nd.kind != KIND_POT_SHARE || nd.live & me == 0 {
                continue;
            }
            let node = self.nodes[i];
            let mut rank = 0;
            for k in node.pots..node.pots + node.pot_count as u32 {
                let mask = self.pot_masks[k as usize];
                if mask & me == 0 {
                    continue;
                }
                let (price, weight) = price_of(s, i, p, mask);
                let item = Item {
                    node: i as u32,
                    pot: k,
                    weight,
                };
                items.push(((rank, price), item));
                rank += 1;
            }
        }
        seat.leaves = (first as u32, (self.leaves.len() - first) as u32);
        items.sort_by_key(|x| x.0); // (stable: the tree's order within a group)
        for group in items.chunk_by(|a, b| a.0 == b.0) {
            let (rank, price) = group[0].0;
            seat.groups.push(Group {
                price,
                rank,
                span: (self.items.len() as u32, group.len() as u32),
            });
            self.items.extend(group.iter().map(|x| x.1));
        }
    }
}

/// How seat `p`'s chance of one pot of terminal `i` is worked out, and the
/// share of it the seat realizes, as `plain_terminal_value` does.
fn price_of(s: &PreflopSolver, i: usize, p: usize, mask: u32) -> (Price, f32) {
    let nd = &s.nodes[i];
    let opponents = mask.count_ones() - 1;
    if opponents >= 2 && s.multiway.is_some() {
        return (Price::Deck(opponents as u8), 1.0);
    }
    if !nd.side_pots.is_empty() {
        return (Price::Product, 1.0);
    }
    let weight = nd.r.get(p).copied().unwrap_or(1.0);
    if opponents >= 2 {
        return (Price::Product, weight);
    }
    let behind = (0..s.n)
        .filter(|&q| nd.live & (1 << q) != 0)
        .map(|q| s.cfg.left(q, nd.invested[q]))
        .fold(f64::MAX, f64::min);
    let model = if balanced_family(&s.cfg.realization) {
        Realization::Balanced
    } else if s.fit.is_some() && behind / nd.pot > 1e-9 {
        Realization::Calibrated
    } else {
        Realization::Weighted
    };
    (Price::HeadsUp(model), weight)
}

/// Which block of flop corrections prices seat `p` at terminal `i`.
fn correction_block(s: &PreflopSolver, i: usize, p: usize, two: usize) -> Option<u32> {
    if let Some(leaf) = &s.leaf {
        let k = leaf.slot[i];
        if k != NONE {
            let side = leaf.seats[k as usize]
                .iter()
                .position(|&q| q as usize == p)?;
            return Some(2 * k + side as u32);
        }
    }
    let leaf = s.leaf3.as_ref()?;
    let k = leaf.slot[i];
    if k == NONE {
        return None;
    }
    let side = leaf.seats[k as usize]
        .iter()
        .position(|&q| q as usize == p)?;
    Some(2 * two as u32 + 3 * k + side as u32)
}

/// Both arenas: regrets and strategy sums.
pub(crate) fn arenas(s: &PreflopSolver) -> (&[f32], &[f32]) {
    // SAFETY: nobody else writes while the caller holds the solver.
    unsafe { (s.regrets.slice(), s.strat_sum.slice()) }
}

pub(crate) fn arenas_mut(s: &mut PreflopSolver) -> (&mut [f32], &mut [f32]) {
    // SAFETY: `&mut` means that no pass is running.
    unsafe { (s.regrets.slice_mut(), s.strat_sum.slice_mut()) }
}

/// The corrections as the plan numbers them; zeros before the first refresh.
pub(crate) fn corrections(s: &PreflopSolver, out: &mut [f32]) {
    out.fill(0.0);
    let two = s
        .leaf
        .as_ref()
        .map_or(0, |l| 2 * l.nodes.len() * NUM_CLASSES);
    let (first, second) = out.split_at_mut(two);
    if let Some(l) = s.leaf.as_ref().filter(|l| !l.corr.is_empty()) {
        first.copy_from_slice(&l.corr);
    }
    if let Some(l) = s.leaf3.as_ref().filter(|l| !l.corr.is_empty()) {
        second[..l.corr.len()].copy_from_slice(&l.corr);
    }
}

/// Changes whenever the corrections do.
pub(crate) fn corrections_version(s: &PreflopSolver) -> (u32, u32) {
    let three = s.leaf3.as_ref().map_or(0, |l| l.refreshes);
    (s.leaf_version(), three)
}

/// The chances of one class against another, by the opponent's class
/// (`[j * 169 + h]`), one table after another.
pub(crate) struct Equities {
    /// The realization model's: its raw equity, and the shares out of and in
    /// position.
    pub model: Vec<f32>,
    /// The equity table as it is, for pots of more (`Price::Product`).
    pub plain: Vec<f32>,
    /// The mean of both ways to read it, for side pots of two.
    pub even: Vec<f32>,
    /// With blockers: how likely class j still is once the seat holds h.
    pub deals: Vec<f32>,
    /// The calibrated realization: a factor per class, and its limits.
    pub base: Vec<f32>,
    pub clip: (f32, f32),
}

impl Equities {
    pub fn new(s: &PreflopSolver) -> Equities {
        const NC: usize = NUM_CLASSES;
        let table = |of: &dyn Fn(usize, usize) -> f32| -> Vec<f32> {
            (0..NC * NC).map(|k| of(k % NC, k / NC)).collect()
        };
        let plain = table(&|h, j| s.eq.eq(h, j));
        let even = table(&|h, j| s.balanced_raw_equity(h, j));
        let model = if balanced_family(&s.cfg.realization) {
            let t = s.balanced_tables();
            [&t.raw_t[..], &t.rel_t[0], &t.rel_t[1]].concat()
        } else {
            plain.repeat(3)
        };
        let (base, clip) = match s.fit.as_ref() {
            Some(fit) => (fit.class_base().to_vec(), fit.clip()),
            None => (vec![1.0; NC], (0.0, f32::MAX)),
        };
        Equities {
            model,
            plain,
            even,
            deals: super::removal::weights_by_opponent().to_vec(),
            base,
            clip,
        }
    }
}

/// Particles of the coupled deck a kernel goes through at once, one per lane
/// of a simdgroup.
pub(crate) const LANES: usize = 32;
const BATCHES: usize = SAMPLES / LANES;
/// A particle's 169 places after three empty ones, in fours.
const FOURS: usize = NUM_CLASSES.div_ceil(4);
/// Simdgroups of a threadgroup: each takes a part of the places (as many fours
/// as the others, the last one the rest), then a row of the classes.
const PARTS: usize = NUM_CLASSES.div_ceil(LANES);

/// The coupled deck (multiway.rs) laid out for `deck` in kernels.metal.
///
/// The classes that tie in a particle are one group, and `share` is worked
/// out once per group. A batch keeps the groups of its 32 particles in one
/// table of `rooms` places; the particles are dealt out so that every batch
/// needs about as many.
pub(crate) struct DeckTables {
    /// `[batch][four][lane][4]`: the class at each place from the weakest up,
    /// bit 8 where a group ends, and the group's place in the high half.
    pub order: Vec<u32>,
    /// `[batch][part][particle / 4][lane][4]`: the place of each class's group.
    pub places: Vec<u16>,
    pub rooms: usize,
}

impl DeckTables {
    pub fn new(deck: &CoupledDeck) -> DeckTables {
        const NC: usize = NUM_CLASSES;
        let ends = |s: usize, i: usize| {
            let h = deck.order[s * NC + i] as usize;
            deck.upper[s * NC + h] as usize == i + 1
        };
        let groups: Vec<usize> = (0..SAMPLES)
            .map(|s| (0..NC).filter(|&i| ends(s, i)).count())
            .collect();
        let mut by_size: Vec<usize> = (0..SAMPLES).collect();
        by_size.sort_by_key(|&s| groups[s]);
        // dealt out like cards, back and forth
        let mut batches = vec![Vec::new(); BATCHES];
        for (i, &s) in by_size.iter().enumerate() {
            let (round, at) = (i / BATCHES, i % BATCHES);
            let batch = if round % 2 == 0 { at } else { BATCHES - 1 - at };
            batches[batch].push(s);
        }
        let most = batches
            .iter()
            .map(|b| b.iter().map(|&s| groups[s]).sum::<usize>());
        // A particle's groups run down a column, so that neighbouring lanes
        // write to neighbouring places.
        let rows = most.max().unwrap_or(0).div_ceil(LANES);
        let place = |g: usize| ((g % rows) * LANES + g / rows) as u32;
        let part = |i: usize| (i / 4 / (FOURS / PARTS)).min(PARTS - 1);
        let empty = NC as u32; // a class without weight
        let mut order = vec![empty; BATCHES * FOURS * LANES * 4];
        let mut places = vec![0u16; BATCHES * PARTS * (LANES / 4) * LANES * 4];
        for (b, batch) in batches.iter().enumerate() {
            let mut start = 0;
            let mut group_of = vec![0u16; LANES * NC];
            for (lane, &s) in batch.iter().enumerate() {
                // backwards, from the group that comes after the particle's last
                let mut g = start + groups[s];
                start = g;
                let mut end = 0; // where its group ends
                for i in (0..NC + 3).rev() {
                    let mut entry = empty;
                    if i >= 3 {
                        let h = deck.order[s * NC + i - 3];
                        let ends = ends(s, i - 3);
                        if ends {
                            (g, end) = (g - 1, i);
                        }
                        entry = h | (ends as u32) << 8;
                        group_of[lane * NC + h as usize] = place(g) as u16;
                    }
                    // Every entry stores a share. Where the group ends in
                    // another part it goes to a row that nobody reads.
                    let here = part(i) == part(end);
                    let to = if here {
                        place(g)
                    } else {
                        (rows * LANES + lane) as u32
                    };
                    let at = ((b * FOURS + i / 4) * LANES + lane) * 4 + i % 4;
                    order[at] = entry | to << 16;
                }
            }
            for h in 0..NC {
                for k in 0..LANES {
                    // each class starts with another particle: the lanes read
                    // from different places at a time
                    let particle = (k + h) % LANES;
                    let at = ((b * PARTS + h / LANES) * (LANES / 4) + k / 4) * LANES + h % LANES;
                    places[at * 4 + k % 4] = group_of[particle * NC + h];
                }
            }
        }
        DeckTables {
            order,
            places,
            rooms: (rows + 1) * LANES,
        }
    }
}
