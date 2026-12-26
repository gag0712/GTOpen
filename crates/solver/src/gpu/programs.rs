//! The programs the graphics card runs (the `.cu` files), compiled for it.
//!
//! A checkout compiles each of them the first time it is needed, with the
//! compiler of the card's maker: NVIDIA's nvrtc, which the user installs, or
//! AMD's, which comes with the driver. An installed GTOpen (`crate::assets`)
//! brings them along compiled for NVIDIA's cards, so the card's driver is all a
//! player needs.
//!
//! For an NVIDIA card the files hold PTX: the driver turns it into the card's
//! own code, whatever card it is, as long as it is not older than the family
//! the file was made for. That is also what happens to the text nvrtc makes
//! here, so both ways end in the same code. For an AMD card they hold the
//! card's own code, one file for each kind of card (`hip/nvrtc.rs`).
//!
//! [`write`] makes the files of both when a package is built
//! (tools/package/build.py) and [`texts`] lists what all of them are made
//! from. A program that is missing in that list still works in a checkout,
//! but an installed GTOpen has to solve on the processor whatever needs it.

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use crate::device::{
    driver::{CudaContext, CudaModule, DriverError},
    nvrtc::Ptx,
};

use super::e;

/// Where the files are in a package.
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

/// Every program GTOpen can need, by name.
pub fn texts() -> Result<Vec<(&'static str, String)>, String> {
    let mut texts: Vec<(&'static str, String)> = [
        ("two players", include_str!("kernels.cu")),
        ("two players, small numbers", include_str!("kernels_q.cu")),
        ("three players", crate::multiway::gpu::KERNELS),
        (
            "three players, small numbers",
            crate::multiway::gpu::SMALL_KERNELS,
        ),
    ]
    .map(|(name, text)| (name, text.into()))
    .into();
    texts.extend(crate::preflop::gpu::kernel_texts()?);
    Ok(texts)
}

/// Compiles every program into `folder` for each of `cards`, for an installed
/// GTOpen: `75` is NVIDIA's compute_75 and what came after it, `gfx1201` one
/// kind of AMD card. Needs the maker's compiler, but no card. Says how many
/// files it made.
pub fn write(folder: &Path, cards: &[String]) -> Result<usize, String> {
    std::fs::create_dir_all(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let mut files = 0;
    for card in cards {
        for (name, text) in texts_for(card)? {
            let (file, program) =
                compile_for(card, &text).map_err(|err| format!("{name}, for {card}: {err}"))?;
            let file = folder.join(file);
            std::fs::write(&file, program).map_err(|err| format!("{}: {err}", file.display()))?;
            files += 1;
        }
    }
    Ok(files)
}

/// [`texts`], and what an AMD card has to pass before its first solve.
pub(crate) fn texts_for(card: &str) -> Result<Vec<(&'static str, String)>, String> {
    #[cfg(feature = "rocm")]
    if card.starts_with("gfx") {
        let mut texts = texts()?;
        texts.insert(0, ("self-test", crate::hip::SELF_TEST.into()));
        return Ok(texts);
    }
    let _ = card;
    texts()
}

/// `text` compiled for `card` here, and the name of its file.
fn compile_for(card: &str, text: &str) -> Result<(String, Vec<u8>), String> {
    #[cfg(feature = "rocm")]
    if card.starts_with("gfx") {
        return crate::hip::nvrtc::file(text, card);
    }
    #[cfg(feature = "gpu")]
    if let Ok(family) = card.parse() {
        let ptx = nvidia::compile(text, family)?.to_src();
        return Ok((nvidia::file_name(text, family), ptx.into_bytes()));
    }
    let _ = text;
    Err(format!("this GTOpen makes no programs for \"{card}\""))
}

/// What only NVIDIA's cards need.
#[cfg(feature = "gpu")]
mod nvidia {
    use std::path::Path;

    use cudarc::nvrtc::{CompileOptions, Ptx};

    use super::{e, number, FOLDER};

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
        // SAFETY: it only opens the library by its name and closes it again.
        if !unsafe { cudarc::nvrtc::sys::is_culib_present() } {
            return Err(match crate::assets::package_dir() {
                // a package has a file for every newer card
                Some(_) => "GTOpen solves on NVIDIA cards from the GTX 10 series on".into(),
                None => "NVIDIA's runtime compiler (nvrtc) is not installed".into(),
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
        // the scripts that make AMD's files work the number out by themselves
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
        // (a build for AMD cards has their self-test as well)
        let texts = texts_for("gfx").unwrap();
        let mut all = Vec::new();
        files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        assert!(all.len() > 12, "{all:?}");
        for path in all {
            let name = path.file_stem().unwrap().to_str().unwrap();
            if name == "selftest" && !cfg!(feature = "rocm") {
                continue;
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

    #[test]
    fn a_kind_of_card_nobody_makes_gets_no_files() {
        let folder = std::env::temp_dir().join(format!("gtopen-no-card-{}", std::process::id()));
        for card in ["", "rtx", "75a"] {
            let said = write(&folder, &[card.into()]).unwrap_err();
            assert!(
                said.ends_with(&format!("no programs for \"{card}\"")),
                "{said}"
            );
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// NVIDIA's compiler takes every program, for every family a package has.
    #[test]
    #[cfg(feature = "gpu")]
    #[ignore = "needs nvrtc (no card)"]
    fn nvidias_compiler_takes_every_program() {
        let folder = std::env::temp_dir().join(format!("gtopen-ptx-{}", std::process::id()));
        let made = write(&folder, &["61", "75"].map(String::from)).unwrap();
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
