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

pub mod apart;
pub(crate) mod card;
pub mod check;
pub mod driver;
mod library;
pub mod nvrtc;
mod pieces;
#[cfg(windows)]
mod windows;

/// What a card has to pass before its first solve (`check`).
pub(crate) const SELF_TEST: &str = include_str!("selftest.cu");

/// Every program an AMD card can need, by name.
pub(crate) fn texts() -> Result<Vec<(&'static str, String)>, String> {
    let mut texts = vec![("self-test", SELF_TEST.to_string())];
    texts.extend(crate::gpu::programs::texts()?);
    // (four players have an NVIDIA card or the processor)
    texts.retain(|(name, _)| *name != "four players");
    Ok(texts)
}

/// Whether AMD's driver is installed (the library solves call comes with it),
/// and for more than a processor's small graphics unit. One that crashed before
/// it showed its cards counts: a solve then asks for the card and says why not.
pub(crate) fn driver_installed() -> bool {
    crashed().is_some() || library::libraries().runtime.is_ok() && !card::only_small()
}

/// Why AMD's libraries are left alone, if they crashed where they were tried
/// first (`apart`).
pub(crate) fn crashed() -> Option<&'static str> {
    library::libraries().crashed.as_deref()
}

/// Whether the card stopped doing anything while this program ran: there is
/// nothing more to try on it.
pub(crate) fn lost() -> bool {
    card::LOST.load(std::sync::atomic::Ordering::Relaxed)
}

/// Bytes of the card that other programs use now, where its driver calls them
/// free: on Windows.
pub(crate) fn others_now() -> Option<u64> {
    #[cfg(windows)]
    return windows::others(card::card().ok()?);
    #[cfg(not(windows))]
    None
}

/// Bytes of the card that a solve can have now, where its driver does not say:
/// what no program uses, less a sixteenth for the gaps that are too small for a
/// piece (pieces.rs).
pub(crate) fn left_now() -> Option<u64> {
    let others = others_now()?;
    let (not_ours, _) = card::memory(card::card().ok()?).ok()?;
    let left = (not_ours as u64).saturating_sub(others);
    Some(left - left / 16)
}

pub(crate) fn card_name() -> Option<&'static str> {
    card::card().ok().map(|c| c.name.as_str())
}
