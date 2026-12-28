//! The seven-deuce prize on the card (seven_deuce.cu): one more kernel after
//! the ones that price folds and showdowns. A spot without the prize has no
//! [`PrizeGpu`]: nothing is compiled or launched for it.

use super::{plan::LevelSpan, *};

/// The kernel, for solves in f32 or in small numbers (gpu/small.rs).
pub(super) fn kernels(small: bool) -> &'static str {
    if small {
        concat!("#define SMALL_REACH\n", include_str!("seven_deuce.cu"))
    } else {
        include_str!("seven_deuce.cu")
    }
}

pub(super) struct PrizeGpu {
    kernel: CudaFunction,
    gain: f32,
    pay: f32,
    suited: i32,
}

impl PrizeGpu {
    /// `small`: the solve's reaches are small numbers (gpu/small.rs).
    pub(super) fn new(
        ctx: &Arc<CudaContext>,
        spot: &crate::game::Spot,
        small: bool,
    ) -> Result<Option<Self>, String> {
        let Some(prize) = spot.prize.as_ref().filter(|z| z.in_play()) else {
            return Ok(None);
        };
        #[cfg(feature = "rocm")]
        crate::hip::check::passed(match small {
            false => crate::hip::check::Kernels::SevenDeuce,
            true => crate::hip::check::Kernels::SevenDeuceSmall,
        })?;
        let module = programs::module(ctx, kernels(small))?;
        Ok(Some(PrizeGpu {
            kernel: module.load_function("seven_deuce_terminals").map_err(e)?,
            gain: prize.gain as f32,
            pay: prize.pay as f32,
            suited: prize.suited as i32,
        }))
    }
}

impl GpuSolver {
    /// Add the prize to the values of the terminals in `sp`, which `up_fold`
    /// or (`showdown`) `up_show` has just written.
    pub(super) fn add_prize(
        &self,
        a: &UpArgs,
        sp: LevelSpan,
        showdown: bool,
    ) -> Result<(), String> {
        let Some(prize) = &self.prize else {
            return Ok(());
        };
        let (p, o) = (a.p, 1 - a.p);
        let nodes = if showdown {
            &self.d_show_nodes
        } else {
            &self.d_fold_nodes
        };
        let (start, count) = (sp.start as i32, sp.count as i32);
        let (pi, showdown) = (p as i32, showdown as i32);
        let cfv = dptr(&self.d_cfv, &self.stream);
        unsafe {
            self.stream
                .launch_builder(&prize.kernel)
                .arg(nodes)
                .arg(&start)
                .arg(&count)
                .arg(&pi)
                .arg(&showdown)
                .arg(&self.d_node_player)
                .arg(&self.d_node_river_slot)
                .arg(&self.d_rsrc[o])
                .arg(&a.opp_reach)
                .arg(&self.d_riv_off[p])
                .arg(&self.d_riv_cnt[p])
                .arg(&self.d_riv_idx[p])
                .arg(&self.d_riv_rank_bounds[p])
                .arg(&self.d_riv_off[o])
                .arg(&self.d_riv_cnt[o])
                .arg(&self.d_riv_idx[o])
                .arg(&self.d_hand_c1[p])
                .arg(&self.d_hand_c2[p])
                .arg(&self.d_hand_c1[o])
                .arg(&self.d_hand_c2[o])
                .arg(&self.d_cfv_slot)
                .arg(&cfv)
                .arg(&self.nh[p])
                .arg(&self.nh[o])
                .arg(&self.nh_max)
                .arg(&prize.gain)
                .arg(&prize.pay)
                .arg(&prize.suited)
                .launch(Self::cfg(sp.count, 0))
                .map_err(e)?;
        }
        Ok(())
    }
}
