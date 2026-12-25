//! The Preflop Lab's solver on an Apple silicon GPU.
//!
//! The same rounds as `PreflopSolver::try_iterate`: the seats learn in turn,
//! each against what the ones before it have just changed, then everything is
//! discounted. `plan.rs` lays the game out, `kernels.metal` does the sums. What
//! this engine leaves out (`MetalPreflop::unsupported`) is refused when it is
//! made, so that the caller solves on the CPU; nothing is approximated.
//!
//! After a seat has learned only its own reaches have moved, so a round goes
//! down the tree once in all. The flop corrections of the leaf nets are worked
//! out on the CPU (`PreflopSolver::refresh_leaf_values`) and handed over by
//! `upload_leaf_corr`: they are due every 50 rounds and take less than one.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use rayon::prelude::*;

use super::{
    device::{Buf, Device, Encoder, Kernel, Pending},
    GONE,
};
use crate::preflop::{
    equity::{class_prob, NUM_CLASSES},
    metal_plan::{self, Blocks, DeckTables, Equities, Plan, Price, Span},
    PreflopSolver,
};

const SOURCE: &str = include_str!("kernels.metal");

/// Threads that share the entries of a work list.
const GROUP: usize = 256;

/// Threads that share a pot of the coupled deck, and those that share a prize:
/// six simdgroups and one, as the kernels expect.
const DECK_GROUP: usize = 192;
const PRIZE_GROUP: usize = 32;

/// Work in one command buffer, in nanoseconds of an M1 Max (`Which::cost`).
/// The smallest Apple GPU takes four to five times as long.
const BUFFER_WORK: u64 = 40_000_000;

/// Command buffers in flight before the caller waits for the oldest: enough
/// to keep the GPU busy, few enough for STOP to act at once.
const MAX_PENDING: usize = 3;

/// Field for field `Tables` in kernels.metal: GPU addresses, then numbers.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Tables {
    nodes: u64,
    sources: u64,
    kid_slots: u64,
    lists: u64,
    items: u64,
    leaves: u64,
    terms: u64,
    prizes: u64,
    prize_items: u64,
    masks: u64,
    winners: u64,
    changes: u64,
    forced: u64,
    model: u64,
    plain: u64,
    even: u64,
    ties: u64,
    deals: u64,
    base: u64,
    order: u64,
    places: u64,
    corrections: u64,
    reach: u64,
    mass: u64,
    ranks: u64,
    matchups: u64,
    regrets: u64,
    sums: u64,
    values: u64,
    roots: u64,
    low: f32,
    high: f32,
    seats: u32,
    blockers: u32,
    blocks: u32,
    bounties: u32,
}

/// `Args` in kernels.metal.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct Args {
    first: u32,
    count: u32,
    p: u32,
    mode: u32,
    add: u32,
    pos: f32,
    neg: f32,
    sums: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Down,
    Masses,
    Ranks,
    Matchups,
    Prizes,
    HeadsUp,
    Product,
    Split,
    /// By the number of opponents.
    Deck(u8),
    Leaves,
    Sum,
    Own,
    Discount,
    Root,
}

impl Which {
    const ALL: [Which; 20] = [
        Which::Down,
        Which::Masses,
        Which::Ranks,
        Which::Matchups,
        Which::Prizes,
        Which::HeadsUp,
        Which::Product,
        Which::Split,
        Which::Leaves,
        Which::Sum,
        Which::Own,
        Which::Discount,
        Which::Root,
        Which::Deck(2),
        Which::Deck(3),
        Which::Deck(4),
        Which::Deck(5),
        Which::Deck(6),
        Which::Deck(7),
        Which::Deck(8),
    ];

    fn index(self) -> usize {
        Which::ALL.iter().position(|&w| w == self).unwrap()
    }

    fn name(self) -> &'static str {
        match self {
            Which::Down => "down",
            Which::Masses => "masses",
            Which::Ranks => "ranks",
            Which::Matchups => "matchups",
            Which::Prizes => "prizes",
            Which::HeadsUp => "heads_up",
            Which::Product => "product",
            Which::Split => "split",
            Which::Leaves => "leaves",
            Which::Sum => "up_sum",
            Which::Own => "up_own",
            Which::Discount => "discount",
            Which::Root => "root",
            Which::Deck(n) => [
                "deck_2", "deck_3", "deck_4", "deck_5", "deck_6", "deck_7", "deck_8",
            ][n as usize - 2],
        }
    }

    fn group(self) -> usize {
        match self {
            Which::Deck(_) => DECK_GROUP,
            Which::Prizes => PRIZE_GROUP,
            _ => GROUP,
        }
    }

    /// Threads for each entry of the work list.
    fn threads(self) -> usize {
        match self {
            Which::Masses => 1,
            Which::Ranks => 13,
            Which::Deck(_) => DECK_GROUP,
            Which::Prizes => PRIZE_GROUP,
            _ => NUM_CLASSES,
        }
    }

    /// Nanoseconds an entry takes on an M1 Max, to cut command buffers.
    fn cost(self) -> u64 {
        match self {
            Which::Deck(n) => [2000, 3500, 4500, 7500, 9000, 12000, 15000][n as usize - 2],
            Which::HeadsUp | Which::Product | Which::Split | Which::Matchups => 300,
            Which::Leaves | Which::Own => 60,
            _ => 30,
        }
    }

    /// Bytes of threadgroup memory, by index.
    fn shared(self, rooms: usize) -> Vec<usize> {
        let each = match self {
            Which::Deck(2) => 8,
            Which::Deck(3 | 4) => 16,
            Which::Deck(_) => 32,
            // how often each of nine seats beats each, and the seat's values
            Which::Prizes => return vec![81 * 4, 12 * 4],
            _ => return Vec::new(),
        };
        let parts = DECK_GROUP * each;
        vec![(NUM_CLASSES + 1) * each, rooms * 4, parts, parts]
    }
}

/// One dispatch over a span of a work list.
#[derive(Clone, Copy, Debug)]
struct Op {
    which: Which,
    args: Args,
    /// What comes after may read what this one (and those before) wrote.
    barrier: bool,
}

/// A seat's pass, in the order of its phases.
struct Pass {
    /// Pots and leaves: they read reaches and write the leaves' values, and
    /// nothing else that lasts.
    price: Vec<Op>,
    /// The values up to the root, and the seat's update.
    learn: Vec<Op>,
    /// The seat's new reaches.
    down: Vec<Op>,
}

/// Which strategies the reaches in GPU memory belong to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reaches {
    None,
    Current,
    Average,
}

pub struct MetalPreflop {
    device: Device,
    kernels: Vec<Kernel>,
    /// The tables, kept alive for the addresses in `tables`.
    fixed: Vec<Buf>,
    regrets: Buf,
    sums: Buf,
    corrections: Buf,
    roots: Buf,
    work: Vec<Buf>,
    tables: Tables,
    /// Places in a `deck` kernel's table of shares.
    rooms: usize,
    arena_len: usize,
    /// None for a seat that learns nothing.
    passes: Vec<Option<Pass>>,
    /// Everybody's reaches, for the current strategies.
    all_down: Vec<Op>,
    discount: Op,
    evaluation: Vec<Op>,
    reaches: Reaches,
    corrections_version: (u32, u32),
    /// The command buffer being filled and the work it still has room for.
    open: Option<(Encoder, u64)>,
    pending: Vec<Pending>,
    /// A command buffer failed: what the arenas hold is not a solve any more.
    failed: Option<String>,
    bytes: u64,
}

impl MetalPreflop {
    /// Why this game needs the CPU engine, if it does.
    pub fn unsupported(s: &PreflopSolver) -> Option<&'static str> {
        if s.three_way.is_some() {
            Some("the exact table for three players runs on the CPU only")
        } else if s.rnr_active().is_some() {
            Some("trust in the read below 100% runs on the CPU")
        } else {
            None
        }
    }

    pub fn new(s: &PreflopSolver) -> Result<MetalPreflop, String> {
        MetalPreflop::with_budget(s, u64::MAX)
    }

    /// Refuses a game that needs more than `budget` bytes of GPU buffers, or
    /// more than macOS recommends for this machine.
    pub fn with_budget(s: &PreflopSolver, budget: u64) -> Result<MetalPreflop, String> {
        MetalPreflop::within(s, |_| Some(budget))
    }

    /// `room`: how many bytes the solve may take, given how many it needs.
    fn within(
        s: &PreflopSolver,
        room: impl FnOnce(u64) -> Option<u64>,
    ) -> Result<MetalPreflop, String> {
        if let Some(why) = MetalPreflop::unsupported(s) {
            return Err(why.into());
        }
        let device = Device::open_with(SOURCE)?;
        let plan = Plan::new(s)?;
        let (regrets, sums) = metal_plan::arenas(s);
        let bytes = bytes_of(s, &plan);
        let room = room(bytes)
            .ok_or("no Apple silicon GPU")?
            .min(device.working_set());
        if bytes > room {
            return Err(format!(
                "the game needs {} MB of GPU memory, {} MB may be used",
                bytes / 1_000_000,
                room / 1_000_000
            ));
        }
        let kernels = Which::ALL
            .iter()
            .map(|w| device.kernel(w.name(), w.group()))
            .collect::<Result<Vec<_>, _>>()?;
        let shares = |w: &&Which| matches!(w, Which::Deck(_) | Which::Prizes);
        let whole = |w: &Which| kernels[w.index()].threads() == w.group();
        if !Which::ALL.iter().filter(shares).all(whole) {
            return Err("this GPU runs too few threads side by side".into());
        }

        let mut fixed: Vec<Buf> = Vec::new();
        let mut put = |b: Result<Buf, String>| -> Result<u64, String> {
            fixed.push(b?);
            Ok(fixed.last().unwrap().address())
        };
        let eq = Equities::new(s);
        let deck = s.multiway.as_ref().map(|d| DeckTables::new(d));
        let deck = deck.unwrap_or_else(|| DeckTables {
            order: Vec::new(),
            places: Vec::new(),
            rooms: 0,
        });
        let regrets = device.upload(regrets)?;
        let sums = device.upload(sums)?;
        let corrections = device.zeroed::<f32>(plan.corrections * NUM_CLASSES)?;
        let roots = device.zeroed::<f32>(2 * plan.seats * NUM_CLASSES)?;
        let reach = device.zeroed::<f32>(plan.reach_blocks * NUM_CLASSES)?;
        // SAFETY: the buffer is new.
        for block in
            unsafe { reach.part::<f32>(0, plan.seats * NUM_CLASSES) }.chunks_mut(NUM_CLASSES)
        {
            for (h, x) in block.iter_mut().enumerate() {
                *x = class_prob(h);
            }
        }
        let mass = device.zeroed::<f32>(plan.reach_blocks)?;
        let ranks = device.zeroed::<f32>(if s.cfg.card_removal {
            plan.reach_blocks * 13
        } else {
            0
        })?;
        let matchups = device.zeroed::<f32>(matchups_of(s, &plan) * NUM_CLASSES)?;
        let values = device.zeroed::<f32>(plan.value_blocks * NUM_CLASSES)?;
        let items = device.upload(&plan.items)?;
        let leaves = device.upload(&plan.leaves)?;
        let tables = Tables {
            nodes: put(device.upload(&plan.nodes))?,
            sources: put(device.upload(&plan.sources))?,
            kid_slots: put(device.upload(&plan.kid_slots))?,
            lists: put(device.upload(&plan.lists))?,
            items: items.address(),
            leaves: leaves.address(),
            terms: put(device.upload(&plan.terms))?,
            prizes: put(device.upload(&plan.prizes))?,
            prize_items: put(device.upload(&plan.prize_items))?,
            masks: put(device.upload(&plan.masks))?,
            winners: put(device.upload(&plan.winners))?,
            changes: put(device.upload(&plan.changes))?,
            forced: put(device.upload(&plan.forced))?,
            model: put(device.upload(&eq.model))?,
            plain: put(device.upload(&eq.plain))?,
            even: put(device.upload(&eq.even))?,
            ties: put(device.upload(&eq.ties))?,
            deals: put(device.upload(&eq.deals))?,
            base: put(device.upload(&eq.base))?,
            order: put(device.upload(&deck.order))?,
            places: put(device.upload(&deck.places))?,
            corrections: corrections.address(),
            reach: reach.address(),
            mass: mass.address(),
            ranks: ranks.address(),
            matchups: matchups.address(),
            regrets: regrets.address(),
            sums: sums.address(),
            values: values.address(),
            roots: roots.address(),
            low: eq.clip.0,
            high: eq.clip.1,
            seats: plan.seats as u32,
            blockers: s.cfg.card_removal as u32,
            blocks: plan.reach_blocks as u32,
            bounties: s.cfg.has_bounties() as u32,
        };

        let schedule = Schedule {
            plan: &plan,
            blockers: s.cfg.card_removal,
        };
        let passes = (0..plan.seats)
            .map(|p| (!s.seat_static(p)).then(|| schedule.pass(p)))
            .collect();
        let mut evaluation = schedule.all_down(1);
        for p in 0..plan.seats {
            let best = if s.constrained_br(p) { 3 } else { 2 };
            schedule.price(p, &mut evaluation);
            for (k, mode) in [best, 1].into_iter().enumerate() {
                schedule.up(p, mode, &mut evaluation);
                evaluation.push(op(Which::Root, ((2 * p + k) as u32, 1), p, 0));
                end(&mut evaluation);
            }
        }
        let mut gpu = MetalPreflop {
            kernels,
            fixed,
            regrets,
            sums,
            corrections,
            roots,
            work: vec![reach, mass, ranks, matchups, values, items, leaves],
            tables,
            rooms: deck.rooms,
            arena_len: metal_plan::arenas(s).0.len(),
            passes,
            all_down: schedule.all_down(0),
            discount: op(Which::Discount, plan.actions, 0, 0),
            evaluation,
            reaches: Reaches::None,
            corrections_version: (u32::MAX, u32::MAX),
            open: None,
            pending: Vec::new(),
            failed: None,
            bytes,
            device,
        };
        gpu.upload_leaf_corr(s)?;
        gpu.run(&schedule.settled(), None)?;
        Ok(gpu)
    }

    /// Bytes of GPU buffers the solve holds.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// One round on `s`'s count, with what `PreflopSolver::try_iterate` does
    /// after it: where the leaf nets are due, they see the averages as they
    /// are now (`s` gets them) and price the rounds from here on.
    pub fn iterate(
        &mut self,
        s: &mut PreflopSolver,
        stop: Option<&AtomicBool>,
    ) -> Result<bool, String> {
        let done = self.try_iterate(&mut s.iteration, stop)?;
        let two = s.leaf_refresh_due(s.iteration);
        let three = s.leaf3_refresh_due(s.iteration);
        if done && (two || three) {
            self.sync_to_cpu(s)?;
            if two {
                s.refresh_leaf_values();
            }
            if three {
                s.refresh_leaf3_values();
            }
            self.upload_leaf_corr(s)?;
        }
        Ok(done)
    }

    /// One round, as `PreflopSolver::try_iterate`; `iteration` counts the
    /// rounds and is the caller's. False when `stop` was raised on the way: the
    /// count and the discounts are as before, and the seats that were done
    /// keep their updates. The round may still be under way when this returns.
    pub fn try_iterate(
        &mut self,
        iteration: &mut u32,
        stop: Option<&AtomicBool>,
    ) -> Result<bool, String> {
        let stopped = || stop.is_some_and(|f| f.load(Ordering::Relaxed));
        if self.reaches != Reaches::Current {
            let down = std::mem::take(&mut self.all_down);
            let done = self.run(&down, None);
            self.all_down = down;
            done?;
            self.reaches = Reaches::Current;
        }
        let passes = std::mem::take(&mut self.passes);
        let mut whole = Ok(true);
        for pass in passes.iter().flatten() {
            if stopped() {
                whole = Ok(false);
                break;
            }
            whole = self.run(&pass.price, stop);
            if !matches!(whole, Ok(true)) {
                break;
            }
            whole = self
                .run(&pass.learn, None)
                .and_then(|_| self.run(&pass.down, None));
            if whole.is_err() {
                break;
            }
        }
        self.passes = passes;
        if !whole? || stopped() {
            self.synchronize()?;
            return Ok(false);
        }
        *iteration += 1;
        let t = *iteration as f64;
        let mut discount = self.discount;
        discount.args.pos = (t.powf(1.5) / (t.powf(1.5) + 1.0)) as f32;
        discount.args.neg = 0.5;
        discount.args.sums = (t / (t + 1.0)).powi(2) as f32;
        self.run(&[discount], None)?;
        self.flush()?;
        Ok(true)
    }

    /// Each seat's best-response gap and value under the average strategies.
    pub fn gaps_and_evs(&mut self) -> Result<(Vec<f64>, Vec<f64>), String> {
        self.reaches = Reaches::Average;
        let ops = std::mem::take(&mut self.evaluation);
        let done = self.run(&ops, None);
        self.evaluation = ops;
        done?;
        self.synchronize()?;
        // SAFETY: nothing is queued any more.
        let roots = unsafe { self.roots.slice::<f32>() };
        Ok(roots
            .chunks(2 * NUM_CLASSES)
            .map(|seat| {
                let (best, average) = seat.split_at(NUM_CLASSES);
                (0..NUM_CLASSES).fold((0.0, 0.0), |(gap, ev), h| {
                    let weight = class_prob(h) as f64;
                    let more = (best[h] - average[h]) as f64;
                    (gap + weight * more, ev + weight * average[h] as f64)
                })
            })
            .unzip())
    }

    /// Copy regrets and sums into the CPU's solver; its count of rounds is
    /// the caller's to set.
    pub fn sync_to_cpu(&mut self, s: &mut PreflopSolver) -> Result<(), String> {
        self.synchronize()?;
        let (regrets, sums) = metal_plan::arenas_mut(s);
        if regrets.len() != self.arena_len {
            return Err("the game changed under the GPU engine".into());
        }
        for (to, from) in [(regrets, &self.regrets), (sums, &self.sums)] {
            // SAFETY: nothing is queued any more.
            let from = unsafe { from.slice::<f32>() };
            to.par_chunks_mut(1 << 18)
                .zip(from.par_chunks(1 << 18))
                .for_each(|(to, from)| to.copy_from_slice(&from[..to.len()]));
        }
        Ok(())
    }

    /// Take over the leaf nets' corrections if they have changed since the
    /// last time (`refresh_leaf_values`, `leaf_measure_begin` and the like).
    pub fn upload_leaf_corr(&mut self, s: &PreflopSolver) -> Result<(), String> {
        let version = metal_plan::corrections_version(s);
        if version == self.corrections_version {
            return Ok(());
        }
        self.synchronize()?;
        // SAFETY: nothing is queued any more.
        let to = unsafe {
            self.corrections
                .part::<f32>(0, self.corrections.len::<f32>())
        };
        metal_plan::corrections(s, to);
        self.corrections_version = version;
        Ok(())
    }

    /// Wait for everything queued.
    pub fn synchronize(&mut self) -> Result<(), String> {
        self.flush()?;
        self.wait_for(0)
    }

    /// Wait until `left` command buffers are in flight. After a failure every
    /// later call fails too, so no half round ever reaches the CPU's solver.
    fn wait_for(&mut self, left: usize) -> Result<(), String> {
        while self.pending.len() > left {
            if let Err(e) = self.pending.remove(0).wait() {
                self.failed.get_or_insert(e);
            }
        }
        self.failed.clone().map_or(Ok(()), Err)
    }

    /// Send what has been put together so far.
    fn flush(&mut self) -> Result<(), String> {
        if let Some((enc, _)) = self.open.take() {
            self.pending.push(enc.commit());
        }
        self.wait_for(MAX_PENDING)
    }

    /// Queue `ops`, in as many command buffers as they need. `stop` is looked
    /// at between them; false when it was raised and the rest left out.
    fn run(&mut self, ops: &[Op], stop: Option<&AtomicBool>) -> Result<bool, String> {
        for op in ops {
            let kernel = op.which.index();
            let shared = op.which.shared(self.rooms);
            let each = op.which.cost();
            let mut args = op.args;
            let mut left = op.args.count;
            while left > 0 {
                let (mut enc, room) = match self.open.take() {
                    Some(open) => open,
                    None => {
                        if stop.is_some_and(|f| f.load(Ordering::Relaxed)) {
                            return Ok(false);
                        }
                        (self.encoder()?, BUFFER_WORK)
                    }
                };
                let fit = (room / each).clamp(1, u32::MAX as u64) as u32;
                args.count = left.min(fit);
                let threads = args.count as usize * op.which.threads();
                let kernel = &self.kernels[kernel];
                enc.dispatch(kernel, &args, threads.div_ceil(kernel.threads()), &shared);
                args.first += args.count;
                left -= args.count;
                if left == 0 && op.barrier {
                    enc.barrier();
                }
                let room = room.saturating_sub(args.count as u64 * each);
                self.open = Some((enc, room));
                if room == 0 {
                    self.flush()?;
                }
            }
        }
        Ok(true)
    }

    fn encoder(&self) -> Result<Encoder, String> {
        let fixed: Vec<&Buf> = self.fixed.iter().chain([&self.corrections]).collect();
        let written: Vec<&Buf> = [&self.regrets, &self.sums, &self.roots]
            .into_iter()
            .chain(&self.work)
            .collect();
        self.device.encoder(&self.tables, &fixed, &written)
    }
}

impl Drop for MetalPreflop {
    fn drop(&mut self) {
        *GONE.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
    }
}

/// Blocks of matchups: one table for payouts, two with bounties.
fn matchups_of(s: &PreflopSolver, plan: &Plan) -> usize {
    match (&s.cfg.icm, s.cfg.has_bounties()) {
        (None, _) => 0,
        (_, false) => plan.reach_blocks,
        (_, true) => 2 * plan.reach_blocks,
    }
}

/// Bytes of GPU buffers for a planned game.
fn bytes_of(s: &PreflopSolver, plan: &Plan) -> u64 {
    let per_block = NUM_CLASSES + 1 + if s.cfg.card_removal { 13 } else { 0 };
    let floats = 2 * metal_plan::arenas(s).0.len()
        + plan.reach_blocks * per_block
        + (plan.value_blocks + plan.corrections + matchups_of(s, plan)) * NUM_CLASSES
        + plan.forced.len()
        + plan.sources.len()
        + plan.kid_slots.len()
        + plan.lists.len()
        + plan.prize_items.len()
        + plan.masks.len()
        + plan.winners.len()
        + plan.changes.len();
    let tables = size_of_val(&plan.nodes[..])
        + size_of_val(&plan.items[..])
        + size_of_val(&plan.leaves[..])
        + size_of_val(&plan.terms[..])
        + size_of_val(&plan.prizes[..]);
    // the equity tables and the deck
    (floats * 4 + tables + 2_000_000) as u64
}

fn op(which: Which, span: Span, p: usize, mode: u32) -> Op {
    Op {
        which,
        args: Args {
            first: span.0,
            count: span.1,
            p: p as u32,
            mode,
            ..Args::default()
        },
        barrier: false,
    }
}

/// What follows may read what was written so far.
fn end(ops: &mut [Op]) {
    if let Some(last) = ops.last_mut() {
        last.barrier = true;
    }
}

/// The dispatches of a plan.
struct Schedule<'a> {
    plan: &'a Plan,
    blockers: bool,
}

impl Schedule<'_> {
    fn pass(&self, p: usize) -> Pass {
        let (mut price, mut learn, mut down) = (Vec::new(), Vec::new(), Vec::new());
        self.price(p, &mut price);
        self.up(p, 0, &mut learn);
        for level in &self.plan.down {
            push(&mut down, op(Which::Down, level[p], p, 0));
            end(&mut down);
        }
        self.weigh(&[self.plan.by_seat[p].blocks], &mut down);
        Pass { price, learn, down }
    }

    /// Everybody's reaches; `mode` 1 for the average strategies.
    fn all_down(&self, mode: u32) -> Vec<Op> {
        let mut ops = Vec::new();
        for level in &self.plan.down {
            let count = level.iter().map(|s| s.1).sum();
            push(&mut ops, op(Which::Down, (level[0].0, count), 0, mode));
            end(&mut ops);
        }
        let seats = self.plan.by_seat.iter().map(|s| s.blocks);
        let blocks: Vec<Blocks> = seats.chain([self.plan.roots]).collect();
        self.weigh(&blocks, &mut ops);
        ops
    }

    /// What the pots need to know of new reaches.
    fn weigh(&self, blocks: &[Blocks], ops: &mut Vec<Op>) {
        for b in blocks {
            push(ops, op(Which::Masses, b.list, 0, 0));
            if self.blockers {
                push(ops, op(Which::Ranks, b.list, 0, 0));
            }
        }
        end(ops);
        for b in blocks {
            push(ops, op(Which::Matchups, b.fours, 0, 0));
        }
        end(ops);
    }

    /// The money that depends on nobody's range, once for the whole solve.
    fn settled(&self) -> Vec<Op> {
        let mut ops = Vec::new();
        for (p, seat) in self.plan.by_seat.iter().enumerate() {
            push(&mut ops, op(Which::Prizes, seat.settled, p, 0));
        }
        end(&mut ops);
        ops
    }

    /// The values of seat `p`'s leaves.
    fn price(&self, p: usize, ops: &mut Vec<Op>) {
        let seat = &self.plan.by_seat[p];
        push(ops, op(Which::Prizes, seat.prizes, p, 0));
        end(ops);
        for rank in seat.groups.chunk_by(|a, b| a.rank == b.rank) {
            for group in rank {
                let (which, mode) = match group.price {
                    Price::HeadsUp(model) => (Which::HeadsUp, model as u32),
                    Price::Product => (Which::Product, 0),
                    Price::Deck(n) => (Which::Deck(n), 0),
                    Price::Split => (Which::Split, 0),
                };
                let mut op = op(which, group.span, p, mode);
                op.args.add = (group.rank > 0) as u32;
                push(ops, op);
            }
            end(ops);
        }
        push(ops, op(Which::Leaves, seat.leaves, p, 0));
        end(ops);
    }

    /// Seat `p`'s values from the leaves to the root (`up_own` for `mode`).
    fn up(&self, p: usize, mode: u32, ops: &mut Vec<Op>) {
        for level in &self.plan.by_seat[p].levels {
            push(ops, op(Which::Sum, level.sum, p, 0));
            push(ops, op(Which::Own, level.own, p, mode));
            end(ops);
        }
    }
}

fn push(ops: &mut Vec<Op>, op: Op) {
    if op.args.count > 0 {
        ops.push(op);
    }
}
