//! Blockers (card removal) on the GPU: three kernels around the ordinary
//! terminal pass (removal.cu). The CPU reference is
//! `removal_terminal_value` in preflop/removal.rs.
use super::*;

pub(super) struct RemovalGpu {
    pub(super) f_rank_mass: CudaFunction,
    pub(super) f_heads_up: CudaFunction,
    pub(super) f_scale: CudaFunction,
    /// 13 per-rank masses per reach block.
    pub(super) d_rank_mass: CudaSlice<f32>,
    /// The equity tables (as `d_eq`), each entry times its removal weight.
    pub(super) d_eq_w: CudaSlice<f32>,
    /// Heads-up single-pot pot-share terminals.
    pub(super) d_hu_terms: CudaSlice<u32>,
    pub(super) hu_count: u32,
    /// The game's `folded_cards`, as the kernel takes it: 2 where `d_fit_at` says
    /// at which node.
    pub(super) folded_cards: i32,
    /// [`fit_nodes`]
    pub(super) d_fit_at: CudaSlice<u32>,
}

/// Heads-up pot-share terminals without side pots, the ones the CPU prices
/// with the opponent's range conditioned on the hero's cards.
fn heads_up_terminals(s: &PreflopSolver) -> Vec<u32> {
    s.nodes
        .iter()
        .enumerate()
        .filter(|(_, nd)| {
            nd.kind == KIND_POT_SHARE && nd.live.count_ones() == 2 && nd.side_pots.is_empty()
        })
        .map(|(i, _)| i as u32)
        .collect()
}

/// With folded cards: for every terminal and seat, the node whose ranges say how
/// well the other seats' hands go together. That is the terminal. For a seat that
/// has folded it is where it did, because there the CPU writes its result down
/// (`settled`): the terminals behind it then add up to just that. Empty where a
/// seat that has folded can still win or lose, and the CPU plays the hand out too.
pub(super) fn fit_nodes(s: &PreflopSolver) -> Vec<u32> {
    if fit_nodes_len(s) == 0 {
        return Vec::new();
    }
    // (a seat's last range is the one it folded with, and has that node's block)
    let sources = reach_sources(s);
    let terminals = (s.nodes.iter().zip(sources.chunks(s.n)).enumerate())
        .filter(|(_, (nd, _))| nd.kind != KIND_ACTION);
    let of = |i: usize, live: u32, sources: &[u32]| {
        let seat = |(p, &block): (usize, &u32)| match live >> p & 1 {
            0 => block + 1 - sources.len() as u32,
            _ => i as u32,
        };
        sources.iter().enumerate().map(seat).collect::<Vec<_>>()
    };
    terminals
        .flat_map(|(i, (nd, sources))| of(i, nd.live, sources))
        .collect()
}

pub(super) fn fit_nodes_len(s: &PreflopSolver) -> usize {
    if !s.cfg.folded_cards || !s.cfg.folding_ends_it() {
        return 0;
    }
    s.n * s.nodes.iter().filter(|nd| nd.kind != KIND_ACTION).count()
}

impl RemovalGpu {
    /// Device bytes, for the VRAM estimate.
    pub(super) fn bytes(s: &PreflopSolver, reach_blocks: usize, eq_len: usize) -> usize {
        if !s.cfg.card_removal {
            return 0;
        }
        (reach_blocks * 13 + eq_len + heads_up_terminals(s).len() + fit_nodes_len(s)) * 4
    }

    /// `eq` is the host copy of the equity tables as uploaded to `d_eq`
    /// (channels x 169 x 169, opponent class major).
    pub(super) fn new(
        ctx: &Arc<CudaContext>,
        stream: &Arc<CudaStream>,
        s: &PreflopSolver,
        reach_blocks: usize,
        eq: &[f32],
    ) -> Result<Option<Self>, String> {
        if !s.cfg.card_removal {
            return Ok(None);
        }
        let module = crate::gpu::programs::module(ctx, include_str!("removal.cu"))?;
        let w = crate::preflop::removal::weights();
        let mut eq_w = eq.to_vec();
        for (k, value) in eq_w.iter_mut().enumerate() {
            let (j, h) = ((k / NUM_CLASSES) % NUM_CLASSES, k % NUM_CLASSES);
            *value *= w[h * NUM_CLASSES + j];
        }
        let mut hu = heads_up_terminals(s);
        let hu_count = hu.len() as u32;
        if hu.is_empty() {
            hu.push(0);
        }
        let mut fit_at = fit_nodes(s);
        let folded_cards = s.cfg.folded_cards as i32 * if fit_at.is_empty() { 1 } else { 2 };
        if fit_at.is_empty() {
            fit_at.push(0);
        }
        Ok(Some(Self {
            f_rank_mass: module.load_function("pf_removal_rank_mass").map_err(e)?,
            f_heads_up: module.load_function("pf_removal_heads_up").map_err(e)?,
            f_scale: module.load_function("pf_removal_scale").map_err(e)?,
            d_rank_mass: stream.alloc_zeros::<f32>(reach_blocks * 13).map_err(e)?,
            d_eq_w: stream.clone_htod(&eq_w).map_err(e)?,
            d_hu_terms: stream.clone_htod(&hu).map_err(e)?,
            hu_count,
            folded_cards,
            d_fit_at: stream.clone_htod(&fit_at).map_err(e)?,
        }))
    }
}

impl PreflopGpu {
    /// Per-rank masses of the current reach (`d_reach`). Runs once right after
    /// `pf_reach_mass` in `down()`, so evaluation shares one pass across all seats.
    pub(super) fn removal_rank_mass(&mut self) -> Result<(), String> {
        let Some(r) = &mut self.removal else {
            return Ok(());
        };
        let blocks = self.d_reach_mass.len() as u32;
        if blocks == 0 {
            return Ok(());
        }
        unsafe {
            self.stream
                .launch_builder(&r.f_rank_mass)
                .arg(&self.d_reach)
                .arg(&blocks)
                .arg(&mut r.d_rank_mass)
                .launch(LaunchConfig {
                    grid_dim: (blocks.div_ceil(4), 1, 1),
                    block_dim: (128, 1, 1),
                    shared_mem_bytes: 0,
                })
                .map_err(e)?;
        }
        Ok(())
    }

    /// Reprice heads-up showdowns against the conditioned opponent range.
    /// Runs right after `pf_terminal`, before the kernels that add to its values.
    pub(super) fn removal_heads_up(&mut self, p: i32) -> Result<(), String> {
        let Some(r) = &mut self.removal else {
            return Ok(());
        };
        unsafe {
            if r.hu_count > 0 {
                let count = r.hu_count as i32;
                self.stream
                    .launch_builder(&r.f_heads_up)
                    .arg(&r.d_hu_terms)
                    .arg(&count)
                    .arg(&p)
                    .arg(&self.np)
                    .arg(&self.d_live)
                    .arg(&self.d_pots)
                    .arg(&self.d_inv)
                    .arg(&self.d_rw)
                    .arg(&self.d_potg)
                    .arg(&self.d_calib)
                    .arg(&self.d_cbase)
                    .arg(&self.clip_lo)
                    .arg(&self.clip_hi)
                    .arg(&r.d_eq_w)
                    .arg(&self.d_reach_src)
                    .arg(&self.d_reach)
                    .arg(&self.d_reach_mass)
                    .arg(&r.d_rank_mass)
                    .arg(&self.d_eq_slots)
                    .arg(&self.d_eq_cache)
                    .arg(&self.use_eq_cache)
                    .arg(&self.eq_cache_stride)
                    .arg(&self.d_val_slot)
                    .arg(&mut self.d_val)
                    .launch(LaunchConfig {
                        grid_dim: (r.hu_count, 1, 1),
                        block_dim: (192, 1, 1),
                        shared_mem_bytes: 0,
                    })
                    .map_err(e)?;
            }
        }
        Ok(())
    }

    /// Rescale every terminal from the plain reach product to each class's
    /// own conditioned one (`reach_chances` on the CPU). Runs after every other
    /// terminal kernel.
    pub(super) fn removal_scale(&mut self, p: i32) -> Result<(), String> {
        let Some(r) = &self.removal else {
            return Ok(());
        };
        let count = self.nterms as i32;
        unsafe {
            self.stream
                .launch_builder(&r.f_scale)
                .arg(&self.d_terms)
                .arg(&count)
                .arg(&p)
                .arg(&self.np)
                .arg(&self.d_reach_src)
                .arg(&self.d_reach)
                .arg(&self.d_reach_mass)
                .arg(&r.d_rank_mass)
                .arg(&r.folded_cards)
                .arg(&r.d_fit_at)
                .arg(&self.d_val_slot)
                .arg(&mut self.d_val)
                .launch(LaunchConfig {
                    grid_dim: (self.nterms, 1, 1),
                    block_dim: (192, 1, 1),
                    shared_mem_bytes: 0,
                })
                .map_err(e)?;
        }
        Ok(())
    }
}
