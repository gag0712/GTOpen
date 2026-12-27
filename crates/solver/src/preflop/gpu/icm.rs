//! ICM payoffs on the GPU. Before each traverser's terminal pass,
//! `pf_icm_prepare` (icm.cu) rewrites that traverser's pot amounts and
//! investments so the chip-EV terminal kernels return ICM values; see
//! `IcmTables` in preflop/icm.rs for the model and the CPU reference. How the
//! other seats' ranges do against each other goes into that: `pf_icm_rows` works
//! out before it what each range does against every hand. Then
//! `pf_icm_split` adds what split pots of two all-in players are worth beyond
//! half a win and half a loss; a game where that is nothing never runs it.
use super::*;
use crate::preflop::icm::IcmTables;

/// The ranges that others meet, by reach block: a row of 169 numbers for each.
struct Rows {
    /// The blocks that have a row, those for wins first, then those for splits.
    blocks: Vec<u32>,
    wins: usize,
    /// The row of a block, for wins and for splits (none: 0, which nobody reads).
    of: Vec<u32>,
    ties_of: Vec<u32>,
}

impl Rows {
    fn new(s: &PreflopSolver, tables: &IcmTables, reach_src: &[u32]) -> Rows {
        let reach_blocks = s.nodes.len() + s.n - 1;
        let mut rows = Rows {
            blocks: Vec::new(),
            wins: 0,
            of: vec![0; reach_blocks],
            ties_of: Vec::new(),
        };
        // Of two seats that somebody else looks at the first has the row.
        let first_of = |splits: bool| {
            let mut has = vec![false; reach_blocks];
            for (node, nd) in s.nodes.iter().enumerate() {
                // the seats that look
                let looks = match (nd.kind == KIND_POT_SHARE, splits) {
                    (true, false) => tables.needs_odds(node),
                    (true, true) if tables.splits(node) => !nd.live,
                    _ => 0,
                };
                for p in (0..s.n).filter(|p| looks >> p & 1 == 1) {
                    let others = nd.live & !(1 << p);
                    for q in (0..s.n).filter(|q| others >> q & 1 == 1 && others >> q != 1) {
                        has[reach_src[node * s.n + q] as usize] = true;
                    }
                }
            }
            has
        };
        let mut add = |has: Vec<bool>, of: &mut [u32]| {
            for block in (0..reach_blocks).filter(|&b| has[b]) {
                of[block] = rows.blocks.len() as u32;
                rows.blocks.push(block as u32);
            }
            rows.blocks.len()
        };
        rows.wins = add(first_of(false), &mut rows.of);
        if tables.has_splits() {
            rows.ties_of = vec![0; reach_blocks];
            add(first_of(true), &mut rows.ties_of);
        }
        rows
    }

    fn bytes(&self) -> usize {
        let words = self.blocks.len() * (NUM_CLASSES + 1) + self.of.len() + self.ties_of.len();
        words * 4
    }
}

pub(super) struct IcmGpu {
    f_rows: CudaFunction,
    f_prepare: CudaFunction,
    f_split: CudaFunction,
    count: u32,
    d_nodes: CudaSlice<u32>,
    d_kinds: CudaSlice<i32>,
    d_pot_start: CudaSlice<u32>,
    d_masks: CudaSlice<u32>,
    d_sp_base: CudaSlice<u32>,
    d_out_start: CudaSlice<u32>,
    d_winners: CudaSlice<u32>,
    d_values: CudaSlice<f32>,
    /// The two parts of `Rows::blocks`: how many of each.
    rows: [u32; 2],
    d_row_blocks: CudaSlice<u32>,
    d_row_of: CudaSlice<u32>,
    d_tie_row_of: CudaSlice<u32>,
    d_rows: CudaSlice<f32>,
    /// `IcmFlat::bal`, by the hand that wins.
    d_bal: CudaSlice<f32>,
    d_a_pot_start: CudaSlice<u32>,
    d_a_masks: CudaSlice<u32>,
    d_a_out_start: CudaSlice<u32>,
    d_a_winners: CudaSlice<u32>,
    d_a_values: CudaSlice<f32>,
    d_weight: CudaSlice<f32>,
    d_pot: CudaSlice<f32>,
    d_commit: CudaSlice<f32>,
    d_wins: CudaSlice<f32>,
    d_needs_odds: CudaSlice<u32>,
    /// All-ins between two players whose split pots count apart.
    split_count: u32,
    d_split_terms: CudaSlice<u32>,
    d_split: CudaSlice<f32>,
    /// Chance of a split per pair of classes, the blockers' weights and the
    /// two multiplied, opponent class major.
    d_ties: CudaSlice<f32>,
    d_deals: CudaSlice<f32>,
    d_tied: CudaSlice<f32>,
}

impl IcmGpu {
    /// Device bytes the tables need, for the VRAM estimate.
    pub(super) fn bytes(s: &PreflopSolver) -> usize {
        let Some(t) = s.icm.as_ref() else { return 0 };
        let summary = s.icm_summary().map_or(0, |x| x.outcomes);
        let terms = t.terminal_count();
        terms * (40 + 8 * s.n)
            + summary * (4 + 4 * s.n)
            + terms * 16 * 4
            + NUM_CLASSES * NUM_CLASSES * 4
            + Rows::new(s, t, &reach_sources(s)).bytes()
            + if t.has_splits() {
                terms * 4 * (s.n + 1) + 3 * NUM_CLASSES * NUM_CLASSES * 4
            } else {
                0
            }
    }

    /// `sp_terms`/`sp_start` are the side-pot list as uploaded, so each
    /// side-pot terminal knows where its amounts start.
    pub(super) fn new(
        ctx: &Arc<CudaContext>,
        stream: &Arc<CudaStream>,
        s: &PreflopSolver,
        reach_src: &[u32],
        sp_terms: &[u32],
        sp_start: &[u32],
        sp_count: usize,
    ) -> Result<Option<Self>, String> {
        let Some(tables) = s.icm.as_ref() else {
            return Ok(None);
        };
        let flat = tables
            .flat(s)
            .ok_or("an ICM terminal has more than eight pots")?;
        let mut sp_pos = std::collections::HashMap::new();
        for i in 0..sp_count {
            sp_pos.insert(sp_terms[i], sp_start[i]);
        }
        let mut sp_base = Vec::with_capacity(flat.nodes.len());
        for (t, &node) in flat.nodes.iter().enumerate() {
            sp_base.push(if flat.kinds[t] == 2 {
                *sp_pos
                    .get(&node)
                    .ok_or("side-pot terminal missing from the GPU side-pot list")?
            } else {
                0
            });
        }
        let module = crate::gpu::programs::module(ctx, include_str!("icm.cu"))?;
        let nonempty = |v: &[u32]| if v.is_empty() { vec![0u32] } else { v.to_vec() };
        let nonempty_f = |v: &[f32]| if v.is_empty() { vec![0f32] } else { v.to_vec() };
        // Tables of 169 x 169 only a game with split pots that count reads.
        let (mut ties, mut deals, mut tied) = (vec![0f32], vec![0f32], vec![0f32]);
        if !flat.split_terms.is_empty() {
            ties = crate::preflop::equity::TieTable::standard().t.clone();
            deals = if s.cfg.card_removal {
                crate::preflop::removal::weights_by_opponent().to_vec()
            } else {
                vec![1.0; ties.len()]
            };
            tied = ties.iter().zip(&deals).map(|(t, d)| t * d).collect();
        }
        let rows = Rows::new(s, tables, reach_src);
        let by_winner: Vec<f32> = (0..flat.bal.len())
            .map(|i| flat.bal[i % NUM_CLASSES * NUM_CLASSES + i / NUM_CLASSES])
            .collect();
        Ok(Some(Self {
            f_rows: module.load_function("pf_icm_rows").map_err(e)?,
            rows: [rows.wins, rows.blocks.len() - rows.wins].map(|n| n as u32),
            d_row_blocks: stream.clone_htod(&nonempty(&rows.blocks)).map_err(e)?,
            d_row_of: stream.clone_htod(&rows.of).map_err(e)?,
            d_tie_row_of: stream.clone_htod(&nonempty(&rows.ties_of)).map_err(e)?,
            d_rows: stream
                .alloc_zeros::<f32>(rows.blocks.len().max(1) * NUM_CLASSES)
                .map_err(e)?,
            f_split: module.load_function("pf_icm_split").map_err(e)?,
            split_count: flat.split_terms.len() as u32,
            d_split_terms: stream.clone_htod(&nonempty(&flat.split_terms)).map_err(e)?,
            d_split: stream.clone_htod(&nonempty_f(&flat.split)).map_err(e)?,
            d_ties: stream.clone_htod(&ties).map_err(e)?,
            d_deals: stream.clone_htod(&deals).map_err(e)?,
            d_tied: stream.clone_htod(&tied).map_err(e)?,
            f_prepare: module.load_function("pf_icm_prepare").map_err(e)?,
            count: flat.nodes.len() as u32,
            d_nodes: stream.clone_htod(&nonempty(&flat.nodes)).map_err(e)?,
            d_kinds: stream
                .clone_htod(if flat.kinds.is_empty() {
                    &[0i32][..]
                } else {
                    &flat.kinds
                })
                .map_err(e)?,
            d_pot_start: stream.clone_htod(&flat.pot_start).map_err(e)?,
            d_masks: stream.clone_htod(&nonempty(&flat.masks)).map_err(e)?,
            d_sp_base: stream.clone_htod(&nonempty(&sp_base)).map_err(e)?,
            d_out_start: stream.clone_htod(&flat.out_start).map_err(e)?,
            d_winners: stream.clone_htod(&nonempty(&flat.winners)).map_err(e)?,
            d_values: stream
                .clone_htod(if flat.values.is_empty() {
                    &[0f32][..]
                } else {
                    &flat.values
                })
                .map_err(e)?,
            d_bal: stream.clone_htod(&by_winner).map_err(e)?,
            d_a_pot_start: stream.clone_htod(&flat.a_pot_start).map_err(e)?,
            d_a_masks: stream.clone_htod(&nonempty(&flat.a_masks)).map_err(e)?,
            d_a_out_start: stream.clone_htod(&flat.a_out_start).map_err(e)?,
            d_a_winners: stream.clone_htod(&nonempty(&flat.a_winners)).map_err(e)?,
            d_a_values: stream.clone_htod(&nonempty_f(&flat.a_values)).map_err(e)?,
            d_weight: stream.clone_htod(&nonempty_f(&flat.weight)).map_err(e)?,
            d_pot: stream.clone_htod(&nonempty_f(&flat.pot)).map_err(e)?,
            d_commit: stream.clone_htod(&nonempty_f(&flat.commit)).map_err(e)?,
            d_wins: stream.clone_htod(&nonempty_f(&flat.wins)).map_err(e)?,
            d_needs_odds: stream.clone_htod(&nonempty(&flat.needs_odds)).map_err(e)?,
        }))
    }
}

impl PreflopGpu {
    /// Point traverser p's terminal money at its ICM coefficients.
    pub(super) fn icm_prepare(&mut self, p: i32) -> Result<(), String> {
        let Some(icm) = &mut self.icm else {
            return Ok(());
        };
        if icm.count == 0 {
            return Ok(());
        }
        let mut first = 0u32;
        for (count, table) in icm.rows.into_iter().zip([&icm.d_bal, &icm.d_ties]) {
            if count > 0 {
                unsafe {
                    self.stream
                        .launch_builder(&icm.f_rows)
                        .arg(&icm.d_row_blocks)
                        .arg(&first)
                        .arg(table)
                        .arg(&self.d_reach)
                        .arg(&self.d_reach_mass)
                        .arg(&mut icm.d_rows)
                        .launch(Self::cfg(count))
                        .map_err(e)?;
                }
            }
            first += count;
        }
        let has_split = (icm.split_count > 0) as i32;
        unsafe {
            self.stream
                .launch_builder(&icm.f_prepare)
                .arg(&icm.count)
                .arg(&p)
                .arg(&self.np)
                .arg(&icm.d_nodes)
                .arg(&icm.d_kinds)
                .arg(&icm.d_pot_start)
                .arg(&icm.d_masks)
                .arg(&icm.d_sp_base)
                .arg(&icm.d_out_start)
                .arg(&icm.d_winners)
                .arg(&icm.d_values)
                .arg(&icm.d_row_of)
                .arg(&icm.d_rows)
                .arg(&self.d_live)
                .arg(&self.d_reach_src)
                .arg(&self.d_reach)
                .arg(&self.d_reach_mass)
                .arg(&icm.d_a_pot_start)
                .arg(&icm.d_a_masks)
                .arg(&icm.d_a_out_start)
                .arg(&icm.d_a_winners)
                .arg(&icm.d_a_values)
                .arg(&icm.d_weight)
                .arg(&icm.d_pot)
                .arg(&icm.d_commit)
                .arg(&icm.d_wins)
                .arg(&has_split)
                .arg(&icm.d_split)
                .arg(&icm.d_tie_row_of)
                .arg(&icm.d_needs_odds)
                .arg(&mut self.d_pots)
                .arg(&mut self.d_potg)
                .arg(&mut self.d_inv)
                .arg(&mut self.d_sp_amount)
                .launch(LaunchConfig {
                    grid_dim: (icm.count, 1, 1),
                    block_dim: (64, 1, 1),
                    shared_mem_bytes: 0,
                })
                .map_err(e)?;
        }
        Ok(())
    }

    /// Add what split pots of all-ins are worth to traverser p beyond half a
    /// win and half a loss. After the showdown kernels, before blockers rescale.
    pub(super) fn icm_split(&mut self, p: i32) -> Result<(), String> {
        let Some(icm) = &self.icm else { return Ok(()) };
        if icm.split_count == 0 {
            return Ok(());
        }
        let count = icm.split_count as i32;
        unsafe {
            self.stream
                .launch_builder(&icm.f_split)
                .arg(&icm.d_split_terms)
                .arg(&count)
                .arg(&p)
                .arg(&self.np)
                .arg(&icm.d_nodes)
                .arg(&icm.d_split)
                .arg(&self.d_live)
                .arg(&icm.d_deals)
                .arg(&icm.d_tied)
                .arg(&self.d_reach_src)
                .arg(&self.d_reach)
                .arg(&self.d_reach_mass)
                .arg(&self.d_val_slot)
                .arg(&mut self.d_val)
                .launch(LaunchConfig {
                    grid_dim: (icm.split_count, 1, 1),
                    block_dim: (192, 1, 1),
                    shared_mem_bytes: 0,
                })
                .map_err(e)?;
        }
        Ok(())
    }
}
