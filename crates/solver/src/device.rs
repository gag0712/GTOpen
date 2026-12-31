//! The graphics card as the engines see it: the part of cudarc they use,
//! whatever make the card is.
//!
//! - Feature `gpu` alone: cudarc itself, re-exported. The engines are compiled
//!   against the very types they always were.
//! - Feature `rocm` alone: the same names on AMD's HIP runtime (`hip/`).
//! - Both: one program for either card. Every name holds one of the two, and
//!   the card that is there decides once (an NVIDIA card first).
//!
//! An engine moves onto this by writing `crate::device::` for `cudarc::`.

#[cfg(all(feature = "gpu", feature = "rocm"))]
#[path = "device_either.rs"]
mod either;

#[cfg(all(feature = "rocm", not(feature = "gpu")))]
pub use crate::hip::{driver, nvrtc};
#[cfg(all(feature = "gpu", not(feature = "rocm")))]
pub use cudarc::{driver, nvrtc};
#[cfg(all(feature = "gpu", feature = "rocm"))]
pub use either::{driver, nvrtc};

#[cfg(feature = "gpu")]
use std::sync::Arc;

/// What a solve hears on a computer without a card this program can use.
pub(crate) const NO_CARD: &str = if cfg!(feature = "rocm") {
    if cfg!(feature = "gpu") {
        "no NVIDIA or AMD graphics card found"
    } else {
        "no AMD graphics card found"
    }
} else {
    "no NVIDIA GPU found"
};

/// A program NVIDIA's compiler made, as the engines take it.
#[cfg(all(feature = "gpu", not(feature = "rocm")))]
pub(crate) fn nvidia_program(ptx: cudarc::nvrtc::Ptx) -> nvrtc::Ptx {
    ptx
}
#[cfg(all(feature = "gpu", feature = "rocm"))]
pub(crate) fn nvidia_program(ptx: cudarc::nvrtc::Ptx) -> nvrtc::Ptx {
    nvrtc::Ptx::Nvidia(ptx)
}

/// Whether this is how NVIDIA's driver says that it is older than the programs
/// it was given.
pub(crate) fn driver_too_old(err: &driver::DriverError) -> bool {
    #[cfg(all(feature = "gpu", feature = "rocm"))]
    let err = match err {
        driver::DriverError::Nvidia(err) => err,
        driver::DriverError::Amd(_) => return false,
    };
    #[cfg(feature = "gpu")]
    return err.0 == cudarc::driver::sys::CUresult::CUDA_ERROR_UNSUPPORTED_PTX_VERSION;
    #[cfg(not(feature = "gpu"))]
    {
        let _ = err;
        false
    }
}

/// Whether the solves of this program run on an AMD card (or would, if there
/// were one).
pub fn is_amd() -> bool {
    #[cfg(all(feature = "gpu", feature = "rocm"))]
    return !either::nvidia();
    #[cfg(not(all(feature = "gpu", feature = "rocm")))]
    return cfg!(feature = "rocm");
}

/// Free and total bytes of the card. On Windows NVIDIA's driver calls free what
/// other programs hold too, and `gpu/wddm.rs` takes that off; for AMD's see
/// `left_now`.
pub(crate) fn memory(ctx: &driver::CudaContext) -> Option<(u64, u64)> {
    #[cfg(all(feature = "gpu", not(feature = "rocm")))]
    return crate::gpu::wddm::vram_info_bytes_for(ctx);
    #[cfg(feature = "rocm")]
    {
        #[cfg(feature = "gpu")]
        if let driver::CudaContext::Nvidia(ctx) = ctx {
            return crate::gpu::wddm::vram_info_bytes_for(ctx);
        }
        let (free, total) = ctx.mem_get_info().ok()?;
        Some((free as u64, total as u64))
    }
}

/// Bytes of the card that no program uses now, where `memory` says something
/// else: on Windows AMD's driver counts everybody else's share as free. In tests
/// `SOLVER_GPU_LEFT_GB` says it.
pub(crate) fn left_now() -> Option<u64> {
    let told = left_as_told();
    #[cfg(feature = "rocm")]
    if is_amd() {
        return told.or_else(crate::hip::left_now);
    }
    told
}

/// Bytes of the card that other programs use now, in the same places.
pub(crate) fn others_now() -> Option<u64> {
    if let Some(left) = left_as_told() {
        let (_, total) = crate::gpu::vram_info_mb()?;
        return Some((total * 1_000_000).saturating_sub(left));
    }
    #[cfg(feature = "rocm")]
    if is_amd() {
        return crate::hip::others_now();
    }
    None
}

fn left_as_told() -> Option<u64> {
    let gb = std::env::var("SOLVER_GPU_LEFT_GB").ok()?;
    Some((gb.parse::<f64>().ok()? * 1e9) as u64)
}

/// The AMD card solves run on, by name; `None` without one.
pub fn amd_card() -> Option<&'static str> {
    #[cfg(feature = "rocm")]
    if is_amd() {
        return crate::hip::card_name();
    }
    None
}

/// Why the card may not be used at all, when that is known or can be found
/// out: an NVIDIA card whose compiler is not installed, or an AMD card that
/// computes something else than the CPU.
pub fn refused() -> Option<String> {
    #[cfg(feature = "rocm")]
    if is_amd() {
        return crate::hip::check::passed(crate::hip::check::Kernels::Normal).err();
    }
    compiler_missing()
}

/// The same for solves of three players.
pub fn refused_three() -> Option<String> {
    #[cfg(feature = "rocm")]
    if is_amd() {
        return crate::hip::check::passed(crate::hip::check::Kernels::Three).err();
    }
    compiler_missing()
}

/// What to install where only NVIDIA's compiler is missing.
fn compiler_missing() -> Option<String> {
    let missing = crate::gpu::only_nvrtc_missing();
    missing.then(crate::gpu::ensure_nvrtc)?.err()
}

/// What an AMD card says to host paging, which is written for cudarc's streams
/// and events.
#[cfg(feature = "rocm")]
pub(crate) const NVIDIA_ONLY: &str =
    "keeping a part of the tree in the computer's own memory needs an NVIDIA card";

/// cudarc's own context and stream behind these, for what is written for it
/// alone (`gpu/paging.rs`). An error in words on an AMD card.
#[cfg(all(feature = "gpu", not(feature = "rocm")))]
#[allow(clippy::type_complexity)]
pub(crate) fn cuda(
    context: &Arc<driver::CudaContext>,
    stream: &Arc<driver::CudaStream>,
) -> Result<
    (
        Arc<cudarc::driver::CudaContext>,
        Arc<cudarc::driver::CudaStream>,
    ),
    String,
> {
    Ok((context.clone(), stream.clone()))
}
#[cfg(all(feature = "gpu", feature = "rocm"))]
pub(crate) use either::cuda;

/// cudarc's own context as the shared helpers (`gpu::PinnedBuf`) take it.
#[cfg(all(feature = "gpu", not(feature = "rocm")))]
pub(crate) fn from_cuda(context: &Arc<cudarc::driver::CudaContext>) -> Arc<driver::CudaContext> {
    context.clone()
}
#[cfg(all(feature = "gpu", feature = "rocm"))]
pub(crate) fn from_cuda(context: &Arc<cudarc::driver::CudaContext>) -> Arc<driver::CudaContext> {
    Arc::new(driver::CudaContext::Nvidia(context.clone()))
}

/// Why the card that is there is not used, as far as that is known without
/// trying it: for what the page says before a solve. An NVIDIA card without its
/// compiler, or an AMD card that did not pass its test.
pub fn trouble() -> Option<String> {
    #[cfg(feature = "rocm")]
    if card_or_crash() {
        return crate::hip::check::trouble();
    }
    compiler_missing()
}

/// The same for the Preflop Lab.
pub fn lab_refused() -> Option<String> {
    #[cfg(feature = "rocm")]
    if card_or_crash() {
        return crate::hip::check::lab_refused();
    }
    None
}

/// The same for three players in small numbers.
pub fn small_three_refused() -> Option<String> {
    #[cfg(feature = "rocm")]
    if card_or_crash() {
        return crate::hip::check::small_three_refused();
    }
    None
}

/// The same for four players.
pub fn four_refused() -> Option<String> {
    #[cfg(feature = "rocm")]
    if card_or_crash() {
        return crate::hip::check::four_refused();
    }
    None
}

/// Whether nothing is left to find out before four players solve on the card: an
/// AMD card has shown that it computes what the CPU does.
pub(crate) fn four_checked() -> bool {
    #[cfg(feature = "rocm")]
    return !is_amd() || crate::hip::check::has_passed(crate::hip::check::Kernels::Four);
    #[cfg(not(feature = "rocm"))]
    true
}

/// Whether there is an AMD card, or a driver for one that crashed before it
/// showed any.
#[cfg(feature = "rocm")]
fn card_or_crash() -> bool {
    amd_card().is_some() || is_amd() && crate::hip::crashed().is_some()
}

/// A failed call of the card in words.
pub(crate) fn said(err: impl std::fmt::Debug) -> String {
    // the AMD side's errors name their maker themselves
    if cfg!(feature = "rocm") {
        format!("{err:?}")
    } else {
        format!("cuda: {err:?}")
    }
}
