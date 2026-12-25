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

/// Whether the solves of this program run on an AMD card (or would, if there
/// were one).
pub fn is_amd() -> bool {
    #[cfg(all(feature = "gpu", feature = "rocm"))]
    return !either::nvidia();
    #[cfg(not(all(feature = "gpu", feature = "rocm")))]
    return cfg!(feature = "rocm");
}

/// Free and total bytes of the card. Windows moves what does not fit to the
/// computer's own memory, where a solve crawls, and its drivers call free what
/// other programs hold: `gpu/wddm.rs` takes that off for NVIDIA's cards. How
/// much it is on an AMD card nothing here knows, so an eighth of it stays free,
/// as on an NVIDIA card that cannot be asked either.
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
        let (free, total) = (free as u64, total as u64);
        #[cfg(windows)]
        let free = crate::gpu::wddm::fallback_free_bytes(free, total);
        Some((free, total))
    }
}

/// Whether there may be a card for the Preflop Lab, whose engine runs on
/// NVIDIA only.
pub fn has_nvidia() -> bool {
    !is_amd()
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
/// out: an AMD card that computes something else than the CPU.
pub fn refused() -> Option<String> {
    #[cfg(feature = "rocm")]
    return crate::hip::check::passed(crate::hip::check::Kernels::Normal).err();
    #[cfg(not(feature = "rocm"))]
    None
}

/// The same for solves of three players.
pub fn refused_three() -> Option<String> {
    #[cfg(feature = "rocm")]
    return crate::hip::check::passed(crate::hip::check::Kernels::Three).err();
    #[cfg(not(feature = "rocm"))]
    None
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

/// A context the shared helpers (`gpu::PinnedBuf`) take. An engine still
/// written for cudarc has cudarc's, which is another type once both makes are
/// built in.
#[cfg(feature = "gpu")]
pub(crate) trait Context {
    fn shared(&self) -> Arc<driver::CudaContext>;
}

#[cfg(feature = "gpu")]
impl Context for Arc<driver::CudaContext> {
    fn shared(&self) -> Arc<driver::CudaContext> {
        self.clone()
    }
}

#[cfg(all(feature = "gpu", feature = "rocm"))]
impl Context for Arc<cudarc::driver::CudaContext> {
    fn shared(&self) -> Arc<driver::CudaContext> {
        Arc::new(driver::CudaContext::Nvidia(self.clone()))
    }
}

/// The same for a stream (`gpu::SyncStreamOnDrop`).
#[cfg(feature = "gpu")]
pub(crate) trait Stream {
    fn shared(&self) -> Arc<driver::CudaStream>;
}

#[cfg(feature = "gpu")]
impl Stream for Arc<driver::CudaStream> {
    fn shared(&self) -> Arc<driver::CudaStream> {
        self.clone()
    }
}

#[cfg(all(feature = "gpu", feature = "rocm"))]
impl Stream for Arc<cudarc::driver::CudaStream> {
    fn shared(&self) -> Arc<driver::CudaStream> {
        Arc::new(driver::CudaStream::Nvidia(self.clone()))
    }
}
