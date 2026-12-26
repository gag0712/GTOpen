//! The programs the NVIDIA card runs (the `.cu` files), compiled for it.
//!
//! A checkout compiles each of them the first time it is needed, with
//! NVIDIA's runtime compiler (nvrtc), which the user installs. An installed
//! GTOpen (`crate::assets`) brings them along compiled, so the card's driver
//! is all a player needs. The files hold PTX: the driver turns it into the
//! card's own code, whatever card it is, as long as it is not older than the
//! family the file was made for. That is also what happens to the text nvrtc
//! makes here, so both ways end in the same code.
//!
//! [`write`] makes the files when a package is built (tools/package/build.py)
//! and [`texts`] lists what they are made from. A program that is missing in
//! that list still works in a checkout, but an installed GTOpen has to solve
//! on the processor whatever needs it.

use std::path::Path;
use std::sync::{Arc, Mutex};

use cudarc::driver::{sys::CUresult, CudaContext, CudaModule, DriverError};
use cudarc::nvrtc::{CompileOptions, Ptx};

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
    static DONE: Mutex<Vec<(String, Ptx)>> = Mutex::new(Vec::new());
    let source = source.as_ref();
    let (major, minor) = ctx.compute_capability().map_err(e)?;
    let family = (major * 10 + minor) as u32;
    let name = file_name(source, family);
    let mut done = DONE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, ptx)) = done.iter().find(|(n, _)| *n == name) {
        return Ok(ptx.clone());
    }
    let ptx = match shipped(source, family) {
        Some(ptx) => ptx,
        None => compile(source, family)?,
    };
    done.push((name, ptx.clone()));
    Ok(ptx)
}

/// The driver's answer to a program it does not take, for the player where
/// there is something to do about it.
fn load_error(err: DriverError) -> String {
    match err.0 {
        CUresult::CUDA_ERROR_UNSUPPORTED_PTX_VERSION => {
            "the NVIDIA driver is too old for this version of GTOpen; update it to solve on the card"
                .into()
        }
        _ => e(err),
    }
}

/// `source` compiled here, for `family` (86 for compute_86). The family is
/// the card's own: a fixed one is refused by older cards and leaves newer
/// ones with code that was made for others.
fn compile(source: &str, family: u32) -> Result<Ptx, String> {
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

/// The file with `source` compiled for `family`. The name has a number made
/// of the text (FNV-1a), so a file whose text has changed since is not found.
/// A checkout on Windows may end its lines with CR and LF, which means the
/// same.
fn file_name(source: &str, family: u32) -> String {
    let number = source
        .bytes()
        .filter(|&b| b != b'\r')
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
    format!("compute_{family}-{number:016x}.ptx")
}

/// The file made for the newest family that is not newer than the card's.
fn shipped(source: &str, family: u32) -> Option<Ptx> {
    find(&crate::assets::shipped(FOLDER), source, family).map(Ptx::from_src)
}

fn find(folder: &Path, source: &str, family: u32) -> Option<String> {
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

/// Compiles all of [`texts`] into `folder`, for cards of each of `families`
/// and the ones after it. Needs nvrtc, but no card.
pub fn write(folder: &Path, families: &[u32]) -> Result<usize, String> {
    std::fs::create_dir_all(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let texts = texts()?;
    for &family in families {
        for (name, text) in &texts {
            let ptx = compile(text, family)
                .map_err(|err| format!("{name}, for compute_{family}: {err}"))?
                .to_src();
            let file = folder.join(file_name(text, family));
            std::fs::write(&file, ptx).map_err(|err| format!("{}: {err}", file.display()))?;
        }
    }
    Ok(families.len() * texts.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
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
    fn a_file_is_found_by_its_text_whatever_ends_its_lines() {
        assert_eq!(file_name("a\nb\n", 86), file_name("a\r\nb\r\n", 86));
        assert_ne!(file_name("a\nb\n", 86), file_name("a\nc\n", 86));
        assert_ne!(file_name("a\nb\n", 86), file_name("a\nb\n", 89));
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
            let text = std::fs::read_to_string(&path).unwrap();
            let listed = texts.iter().any(|(_, t)| t.contains(&text));
            assert_ne!(
                listed,
                RESEARCH.contains(&name),
                "{}: put it into texts(), or into this list if only research needs it",
                path.display()
            );
        }
        let mut names: Vec<_> = texts.iter().map(|(_, t)| file_name(t, 0)).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), texts.len(), "a program is listed twice");
    }

    /// NVIDIA's compiler takes every program, for every family a package has.
    #[test]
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
