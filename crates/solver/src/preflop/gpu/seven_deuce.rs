//! The seven-deuce prize on the GPU: one kernel after the ones that price
//! chips (seven_deuce.cu). The CPU reference is `add_seven_deuce` in
//! preflop/seven_deuce.rs. A game without the prize has no `SevenDeuceGpu`:
//! nothing is compiled, allocated or launched.
use super::{super::seven_deuce::SevenDeuce, *};

pub(super) struct SevenDeuceGpu {
    f_prize: CudaFunction,
    count: u32,
    amount: f32,
    classes: i32,
    d_classes: CudaSlice<i32>,
    d_beats: CudaSlice<f32>,
    /// The blockers' weight of each pair of hands (1 without blockers).
    d_weight: CudaSlice<f32>,
    d_nodes: CudaSlice<u32>,
    d_decided: CudaSlice<i32>,
    d_live: CudaSlice<u32>,
    d_payers: CudaSlice<u32>,
    /// Where each seat's learned flop correction starts, per terminal.
    d_corr_at: CudaSlice<u32>,
    d_gain: CudaSlice<f32>,
    d_pot: CudaSlice<f32>,
    d_play: CudaSlice<f32>,
}

impl SevenDeuceGpu {
    /// Device bytes, for the VRAM estimate.
    pub(super) fn bytes(s: &PreflopSolver) -> usize {
        s.seven_deuce.as_ref().map_or(0, |g: &Arc<SevenDeuce>| {
            Self::bytes_of(s.n, g.stakes.len(), g.classes.len())
        })
    }

    pub(super) fn bytes_of(n: usize, stakes: usize, classes: usize) -> usize {
        stakes * (40 + 4 * n) + classes * (4 + 2 * NUM_CLASSES * 4)
    }

    pub(super) fn new(
        ctx: &Arc<CudaContext>,
        stream: &Arc<CudaStream>,
        s: &PreflopSolver,
    ) -> Result<Option<Self>, String> {
        let Some(game) = s.seven_deuce.as_ref().filter(|g| !g.stakes.is_empty()) else {
            return Ok(None);
        };
        let module = crate::gpu::programs::module(ctx, include_str!("seven_deuce.cu"))?;
        let classes: Vec<i32> = game.classes.iter().map(|&k| k as i32).collect();
        let weight: Vec<f32> = if s.cfg.card_removal {
            let w = crate::preflop::removal::weights();
            let row = |k: &usize| w[k * NUM_CLASSES..(k + 1) * NUM_CLASSES].to_vec();
            game.classes.iter().flat_map(row).collect()
        } else {
            vec![1.0; classes.len() * NUM_CLASSES]
        };
        let stakes = &game.stakes;
        let corr_at = stakes
            .iter()
            .flat_map(|x| (0..s.n).map(|q| corr_start(s, x.node as usize, q)))
            .collect();
        let u32s = |v: Vec<u32>| stream.clone_htod(&v).map_err(e);
        let f32s = |v: Vec<f32>| stream.clone_htod(&v).map_err(e);
        Ok(Some(Self {
            f_prize: module.load_function("pf_seven_deuce").map_err(e)?,
            count: stakes.len() as u32,
            amount: game.amount,
            classes: classes.len() as i32,
            d_classes: stream.clone_htod(&classes).map_err(e)?,
            d_beats: f32s(game.beats.clone())?,
            d_weight: f32s(weight)?,
            d_nodes: u32s(stakes.iter().map(|x| x.node).collect())?,
            d_decided: stream
                .clone_htod(&stakes.iter().map(|x| x.decided as i32).collect::<Vec<_>>())
                .map_err(e)?,
            d_live: u32s(stakes.iter().map(|x| x.live).collect())?,
            d_payers: u32s(stakes.iter().map(|x| x.payers).collect())?,
            d_corr_at: u32s(corr_at)?,
            d_gain: f32s(stakes.iter().map(|x| x.gain).collect())?,
            d_pot: f32s(
                stakes
                    .iter()
                    .map(|x| s.nodes[x.node as usize].pot as f32)
                    .collect(),
            )?,
            d_play: f32s(
                stakes
                    .iter()
                    .flat_map(|x| [x.flop.lift, x.flop.learned, x.flop.extra, x.flop.slope])
                    .collect(),
            )?,
        }))
    }
}

/// Three-player corrections are told apart by this bit (seven_deuce.cu).
const THREE: u32 = 1 << 31;

/// Where the learned correction of seat `q` starts at terminal `node`: in the
/// two-player nets' buffer, or in the three-player one with `THREE` added.
fn corr_start(s: &PreflopSolver, node: usize, q: usize) -> u32 {
    let two = s.leaf_correction_start(node, q).map(|x| x as u32);
    let three = || s.leaf3_correction_start(node, q).map(|x| x as u32 | THREE);
    two.or_else(three).unwrap_or(u32::MAX)
}

impl PreflopGpu {
    /// Add what the prize is worth to traverser p at every terminal. Runs
    /// after the kernels that price chips, before blockers rescale.
    pub(super) fn seven_deuce_terminals(&mut self, p: i32) -> Result<(), String> {
        let count = self.seven_deuce.as_ref().map_or(0, |g| g.count as usize);
        self.seven_deuce_terminals_in(p, 0, count)
    }

    /// The same at the stakes `first..first + count`, one part's on the
    /// large-game plan (`SevenDeuce::stakes` is in tree order).
    pub(super) fn seven_deuce_terminals_in(
        &mut self,
        p: i32,
        first: usize,
        count: usize,
    ) -> Result<(), String> {
        let Some(g) = self.seven_deuce.as_ref().filter(|_| count > 0) else {
            return Ok(());
        };
        let (each, np) = (first..first + count, self.np as usize);
        let nodes = g.d_nodes.slice(each.clone());
        let decided = g.d_decided.slice(each.clone());
        let live = g.d_live.slice(each.clone());
        let payers = g.d_payers.slice(each.clone());
        let corr_at = g.d_corr_at.slice(each.start * np..each.end * np);
        let gain = g.d_gain.slice(each.clone());
        let play = g.d_play.slice(each.start * 4..each.end * 4);
        let pot = g.d_pot.slice(each);
        let count = count as u32;
        let blockers = self.removal.is_some() as i32;
        // without blockers nothing reads the masses per rank: any buffer will do
        let rank_mass = match &self.removal {
            Some(r) => &r.d_rank_mass,
            None => &self.d_reach_mass,
        };
        // no three-player net: no terminal points into its buffer
        let corr3 = match &self.leaf3 {
            Some(l) => &l.d_corr,
            None => &self.d_leaf_corr,
        };
        unsafe {
            self.stream
                .launch_builder(&g.f_prize)
                .arg(&count)
                .arg(&p)
                .arg(&self.np)
                .arg(&g.amount)
                .arg(&g.classes)
                .arg(&blockers)
                .arg(&g.d_classes)
                .arg(&g.d_beats)
                .arg(&g.d_weight)
                .arg(&nodes)
                .arg(&decided)
                .arg(&live)
                .arg(&payers)
                .arg(&corr_at)
                .arg(&self.d_leaf_corr)
                .arg(corr3)
                .arg(&gain)
                .arg(&pot)
                .arg(&play)
                .arg(&self.d_inv)
                .arg(&self.d_reach_src)
                .arg(&self.d_reach)
                .arg(&self.d_reach_mass)
                .arg(rank_mass)
                .arg(&self.d_val_slot)
                .arg(&mut self.d_val)
                .launch(LaunchConfig {
                    grid_dim: (count, 1, 1),
                    block_dim: (192, 1, 1),
                    shared_mem_bytes: 0,
                })
                .map_err(e)?;
        }
        Ok(())
    }
}
