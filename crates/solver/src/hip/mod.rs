//! Solving on AMD cards through HIP, AMD's twin of CUDA.
//!
//! The engines are the CUDA ones: their host code runs on `driver` and
//! `nvrtc` here, which have the names of cudarc's (see device.rs), and their
//! kernels are compiled by AMD's compiler from the same text (prelude.h). AMD's
//! libraries are opened while the program runs, so nothing of AMD's is needed
//! to build it, and only the graphics driver to run it.
//!
//! Only one kind of card has run it so far (docs/amd-cards.md). That is why
//! every process first has the card prove itself (`check`), and why
//! `solve-cli hip-check` exists.

mod card;
pub mod check;
pub mod driver;
mod library;
pub mod nvrtc;

/// What a card has to pass before its first solve (`check`).
pub(crate) const SELF_TEST: &str = include_str!("selftest.cu");

/// Every program an AMD card can need, by name.
pub(crate) fn texts() -> Result<Vec<(&'static str, String)>, String> {
    let mut texts = vec![("self-test", SELF_TEST.to_string())];
    texts.extend(crate::gpu::programs::texts()?);
    Ok(texts)
}

/// Whether AMD's driver is installed: the library solves call comes with it.
pub(crate) fn driver_installed() -> bool {
    library::libraries().runtime.is_ok()
}

pub(crate) fn card_name() -> Option<&'static str> {
    card::card().ok().map(|c| c.name.as_str())
}
