//! The programs the graphics card runs (the `.cu` files), compiled for it.
//!
//! Each of them is compiled the first time it is needed, with the compiler of
//! the card's maker. AMD's comes with the driver (`hip/nvrtc.rs`). NVIDIA's,
//! nvrtc, the user has to install, so an installed GTOpen (`crate::assets`)
//! brings the programs along compiled, and the driver is all a player needs.
//!
//! Those files hold PTX: the driver turns it into the card's own code, whatever
//! card it is, as long as it is not older than the family the file was made
//! for. That is also what happens to the text nvrtc makes here, so both ways
//! end in the same code.
//!
//! [`write`] makes the files when a package is built (tools/package/build.py)
//! and [`texts`] lists what all of them are made from. A program that is missing
//! in that list still works in a checkout, but an installed GTOpen has to solve
//! on the processor whatever needs it.

#[cfg(any(feature = "gpu", test))]
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::device::{
    driver::{CudaContext, CudaModule, DriverError},
    nvrtc::Ptx,
};

use super::e;

/// Where the files are in a package.
#[cfg(feature = "gpu")]
pub const FOLDER: &str = "cache/card-programs";

/// `source` compiled and loaded into the card's memory.
pub(crate) fn module(
    ctx: &Arc<CudaContext>,
    source: impl AsRef<str>,
) -> Result<Arc<CudaModule>, String> {
    ctx.load_module(compiled(ctx, source)?).map_err(load_error)
}

/// `source` compiled for the card of `ctx`: once per program run, however
/// many solves need it. A failure is not kept.
pub(crate) fn compiled(ctx: &Arc<CudaContext>, source: impl AsRef<str>) -> Result<Ptx, String> {
    static DONE: Mutex<Vec<(u64, Ptx)>> = Mutex::new(Vec::new());
    let source = source.as_ref();
    let number = number(source);
    let mut done = DONE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, program)) = done.iter().find(|(n, _)| *n == number) {
        return Ok(program.clone());
    }
    let program = make(ctx, source)?;
    done.push((number, program.clone()));
    Ok(program)
}

fn make(ctx: &Arc<CudaContext>, source: &str) -> Result<Ptx, String> {
    #[cfg(feature = "gpu")]
    if !crate::device::is_amd() {
        let (major, minor) = ctx.compute_capability().map_err(e)?;
        let ptx = nvidia::program(source, (major * 10 + minor) as u32)?;
        return Ok(crate::device::nvidia_program(ptx));
    }
    let _ = ctx; // AMD's side knows its card itself
    crate::device::nvrtc::compile_ptx_with_opts(source, Default::default()).map_err(e)
}

/// The driver's answer to a program it does not take, for the player where
/// there is something to do about it.
fn load_error(err: DriverError) -> String {
    if crate::device::driver_too_old(&err) {
        return "the NVIDIA driver is too old for this version of GTOpen; update it to solve on the card"
            .into();
    }
    e(err)
}

/// A number made of a program's text (FNV-1a), which the files have in their
/// names: a file whose text has changed since is not found. A checkout on
/// Windows may end its lines with CR and LF, which means the same.
pub(crate) fn number(text: &str) -> u64 {
    text.bytes()
        .filter(|&b| b != b'\r')
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
}

/// Whether the card can have its programs. An NVIDIA card gets them from
/// files that came with this copy of GTOpen ([`FOLDER`]) or from NVIDIA's
/// compiler (nvrtc), which a user of a checkout installs. The error says how.
pub fn ensure_nvrtc() -> Result<(), String> {
    #[cfg(feature = "gpu")]
    if !crate::device::is_amd() && !nvidia::has_programs() {
        return Err(nvidia::NVRTC_MISSING.into());
    }
    Ok(())
}

/// Whether the card cannot be used only because nvrtc is not installed: NVIDIA's
/// driver is there. The app then tells the user to install it.
pub fn only_nvrtc_missing() -> bool {
    ensure_nvrtc().is_err() && super::driver_installed()
}

/// Every program GTOpen can need, by name.
pub fn texts() -> Result<Vec<(&'static str, String)>, String> {
    let mut texts: Vec<(&'static str, String)> = [
        ("two players", include_str!("kernels.cu")),
        ("two players, small numbers", include_str!("kernels_q.cu")),
        (
            "two players, seven-deuce",
            super::seven_deuce::kernels(false),
        ),
        (
            "two players, seven-deuce in small numbers",
            super::seven_deuce::kernels(true),
        ),
        ("three players", crate::multiway::gpu::KERNELS),
        (
            "three players, small numbers",
            crate::multiway::gpu::SMALL_KERNELS,
        ),
        (
            "three players, 16 bits with locks",
            crate::multiway::gpu::LOCKED_KERNELS,
        ),
        (
            "three players, small numbers with locks",
            crate::multiway::gpu::SMALL_LOCKED_KERNELS,
        ),
    ]
    .map(|(name, text)| (name, text.into()))
    .into();
    texts.extend(crate::preflop::gpu::kernel_texts()?);
    Ok(texts)
}

/// Compiles every program into `folder` for each of the `families` of NVIDIA
/// cards, for an installed GTOpen: 75 is compute_75 and what came after it.
/// Needs nvrtc, but no card. Says how many files it made.
#[cfg(feature = "gpu")]
pub fn write(folder: &Path, families: &[u32]) -> Result<usize, String> {
    std::fs::create_dir_all(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let mut files = 0;
    for &family in families {
        for (name, text) in texts()? {
            let ptx = nvidia::compile(&text, family)
                .map_err(|err| format!("{name}, for compute_{family}: {err}"))?;
            let file = folder.join(nvidia::file_name(&text, family));
            std::fs::write(&file, ptx.to_src())
                .map_err(|err| format!("{}: {err}", file.display()))?;
            files += 1;
        }
    }
    Ok(files)
}

/// What only NVIDIA's cards need.
#[cfg(feature = "gpu")]
mod nvidia {
    use std::{
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
    };

    use cudarc::nvrtc::{CompileOptions, Ptx};

    use super::{e, number, FOLDER};

    #[cfg(windows)]
    pub(super) const NVRTC_MISSING: &str = "CUDA NVRTC library (nvrtc64_120_0.dll) not found; \
                                            install nvidia-cuda-nvrtc-cu12 into .cuda-nvrtc";
    #[cfg(not(windows))]
    pub(super) const NVRTC_MISSING: &str = "CUDA NVRTC library (libnvrtc.so.12) not found; \
                                            install nvidia-cuda-nvrtc-cu12 into ~/.local/cuda-nvrtc";

    /// Whether nvrtc can be opened, or files are there in its place. "Yes" is
    /// kept; "no" is asked again, for it can be installed while GTOpen runs.
    pub(super) fn has_programs() -> bool {
        static SEEN: AtomicBool = AtomicBool::new(false);
        let seen = SEEN.load(Ordering::Relaxed)
            || crate::assets::shipped(FOLDER).is_dir()
            || has_compiler();
        SEEN.store(seen, Ordering::Relaxed);
        seen
    }

    fn has_compiler() -> bool {
        // SAFETY: it only opens the library by its name and closes it again.
        unsafe { cudarc::nvrtc::sys::is_culib_present() }
    }

    /// `source` for a card of `family` (86 for compute_86): the file that
    /// came with GTOpen, or else compiled here.
    pub(super) fn program(source: &str, family: u32) -> Result<Ptx, String> {
        match find(&crate::assets::shipped(FOLDER), source, family) {
            Some(ptx) => Ok(Ptx::from_src(ptx)),
            None => compile(source, family),
        }
    }

    /// `source` compiled here. The family is the card's own: a fixed one is
    /// refused by older cards and leaves newer ones with code that was made
    /// for others.
    pub(super) fn compile(source: &str, family: u32) -> Result<Ptx, String> {
        // Only for tests: nothing but the shipped files.
        if std::env::var("SOLVER_NVRTC").is_ok_and(|v| v == "0") {
            return Err("no compiled program for this card (SOLVER_NVRTC=0)".into());
        }
        // cudarc panics without the library.
        if !has_compiler() {
            return Err(match crate::assets::package_dir() {
                // a package has a file for every newer card
                Some(_) => "GTOpen solves on NVIDIA cards from the GTX 10 series on".into(),
                None => NVRTC_MISSING.into(),
            });
        }
        // (cudarc wants the name for ever; one small leak per program)
        let arch: &'static str = Box::leak(format!("compute_{family}").into_boxed_str());
        cudarc::nvrtc::compile_ptx_with_opts(
            source,
            CompileOptions {
                arch: Some(arch),
                ..Default::default()
            },
        )
        .map_err(e)
    }

    /// The file with `source` compiled for `family`.
    pub(super) fn file_name(source: &str, family: u32) -> String {
        format!("compute_{family}-{:016x}.ptx", number(source))
    }

    /// The file made for the newest family that is not newer than the card's.
    pub(super) fn find(folder: &Path, source: &str, family: u32) -> Option<String> {
        let any = file_name(source, 0);
        let ending = any.strip_prefix("compute_0")?;
        let newest = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .filter_map(|file| {
                let name = file.file_name();
                let made_for = name.to_str()?.strip_prefix("compute_")?;
                made_for.strip_suffix(ending)?.parse().ok()
            })
            .filter(|&made_for: &u32| made_for <= family)
            .max()?;
        std::fs::read_to_string(folder.join(file_name(source, newest))).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "gpu")]
    use nvidia::{file_name, find};

    #[test]
    #[cfg(feature = "gpu")]
    fn a_card_gets_the_newest_file_that_is_not_newer_than_itself() {
        let folder = std::env::temp_dir().join(format!("gtopen-programs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for family in [61, 75, 120] {
            std::fs::write(folder.join(file_name("a", family)), family.to_string()).unwrap();
        }
        std::fs::write(folder.join(file_name("b", 61)), "b").unwrap();
        std::fs::write(folder.join("compute_80.ptx"), "not ours").unwrap();
        let found = |text: &str, family| find(&folder, text, family);
        assert_eq!(found("a", 52), None);
        assert_eq!(found("a", 61).as_deref(), Some("61"));
        assert_eq!(found("a", 70).as_deref(), Some("61"));
        assert_eq!(found("a", 80).as_deref(), Some("75"));
        assert_eq!(found("a", 90).as_deref(), Some("75"));
        assert_eq!(found("a", 121).as_deref(), Some("120"));
        assert_eq!(found("b", 120).as_deref(), Some("b"));
        assert_eq!(found("c", 120), None);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found("a", 80), None);
    }

    #[test]
    fn a_program_has_one_number_whatever_ends_its_lines() {
        // (the files of a package have it in their names)
        assert_eq!(number(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(number("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(number("a\nb\n"), number("a\r\nb\r\n"));
        assert_ne!(number("a\nb\n"), number("a\nc\n"));
    }

    /// Every `.cu` file is in [`texts`], or belongs to research builds only.
    /// A new one must be put into one of the two.
    #[test]
    fn no_program_is_forgotten() {
        const RESEARCH: [&str; 13] = [
            "average_opponents",
            "behavioral",
            "continuation_projection",
            "continuation_storage_copy",
            "cv_research",
            "cv_shared",
            "exploration",
            "fixed_history_units",
            "normalized_regret",
            "pair_control",
            "predictive",
            "rank_pipeline",
            "rm_plus",
        ];
        fn files(folder: &Path, into: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    files(&path, into);
                } else if path.extension().is_some_and(|x| x == "cu") {
                    into.push(path);
                }
            }
        }
        let texts = texts().unwrap();
        let mut all = Vec::new();
        files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        assert!(all.len() > 12, "{all:?}");
        for path in all {
            let name = path.file_stem().unwrap().to_str().unwrap();
            if ["selftest", "three"].contains(&name) {
                continue; // for AMD cards alone (crate::hip)
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let listed = texts.iter().any(|(_, t)| t.contains(&text));
            assert_ne!(
                listed,
                RESEARCH.contains(&name),
                "{}: put it into texts(), or into this list if only research needs it",
                path.display()
            );
        }
        let mut numbers: Vec<_> = texts.iter().map(|(_, t)| number(t)).collect();
        numbers.sort();
        numbers.dedup();
        assert_eq!(numbers.len(), texts.len(), "a program is listed twice");
    }

    /// NVIDIA's compiler takes every program, for every family a package has.
    #[test]
    #[cfg(feature = "gpu")]
    #[ignore = "needs nvrtc (no card)"]
    fn nvidias_compiler_takes_every_program() {
        let folder = std::env::temp_dir().join(format!("gtopen-ptx-{}", std::process::id()));
        let made = write(&folder, &[61, 75]).unwrap();
        assert_eq!(made, 2 * texts().unwrap().len());
        for (name, text) in texts().unwrap() {
            let ptx = find(&folder, &text, 89).unwrap();
            assert!(ptx.contains(".target sm_75"), "{name}: {}", &ptx[..300]);
            let kernels = text.matches("extern \"C\" __global__ ").count();
            assert_eq!(ptx.matches(".visible .entry ").count(), kernels, "{name}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
