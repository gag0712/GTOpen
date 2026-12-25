//! The part of `cudarc::nvrtc` the engines use, by hipRTC: the same kernel
//! text, with prelude.h in front, compiled for the AMD card.

use std::{
    ffi::{c_char, c_int, CStr, CString},
    fmt,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::Arc,
};

use super::{card, library::Compiler};
use crate::gpu::programs;

/// What the kernels lack on AMD.
const PRELUDE: &str = include_str!("prelude.h");

/// A compiled program (cudarc's name for one).
#[derive(Clone)]
pub struct Ptx {
    pub(super) code: Arc<Vec<u8>>,
    /// What the compiler said although it succeeded.
    pub log: String,
    /// It was not compiled here ([`ready`]).
    pub ready: bool,
}

/// Has the fields the engines set. They name an NVIDIA architecture, so
/// nothing in here is for hipRTC: the card itself says what to compile for.
#[derive(Clone, Debug, Default)]
pub struct CompileOptions {
    pub arch: Option<&'static str>,
    pub options: Vec<String>,
}

/// In words, with the compiler's own log.
#[derive(Clone)]
pub struct CompileError(String);

impl fmt::Debug for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // (some reasons name it themselves)
        if self.0.starts_with("AMD") {
            return f.write_str(&self.0);
        }
        write!(f, "AMD kernel compiler: {}", self.0)
    }
}

/// The text hipRTC gets. Line numbers in its messages are the kernel file's.
fn program_text(source: &str) -> String {
    format!("{PRELUDE}\n#line 1 \"kernels.cu\"\n{source}")
}

/// Options for a card of `arch`. Waves of 32 are the compiler's default from
/// gfx10 on (check.rs asks the compiled code), and so is `-O3`.
fn options(arch: &str) -> Vec<String> {
    if arch.is_empty() {
        // hipRTC then asks the runtime for the thread's current card
        Vec::new()
    } else {
        vec![format!("--offload-arch={arch}")]
    }
}

/// The file of a program compiled beforehand, for a card of `arch`. `text` is
/// all the compiler got, with prelude.h.
fn ready_name(text: &str, arch: &str) -> String {
    format!("{arch}-{:016x}.bin", programs::number(text))
}

/// Where that file lies in an installed GTOpen, if it brought one. What is in
/// there needs no compiler on this computer.
fn ready_file(text: &str, arch: &str) -> Option<PathBuf> {
    if arch.is_empty() || std::env::var("SOLVER_HIP_READY").is_ok_and(|v| v == "0") {
        return None;
    }
    let folder = crate::assets::shipped(programs::FOLDER);
    Some(folder.join(ready_name(text, arch))).filter(|file| file.is_file())
}

/// Whether `source` can be had for this computer's card: compiled beforehand,
/// or by AMD's compiler. In words if not.
pub(super) fn available(source: &str) -> Result<(), String> {
    let card = card::card()?;
    if ready_file(&program_text(source), &card.arch).is_some() {
        return Ok(());
    }
    card::compiler().map(drop)
}

/// `source` compiled for cards of `arch` here, and the name of its file in an
/// installed GTOpen.
pub(crate) fn file(source: &str, arch: &str) -> Result<(String, Vec<u8>), String> {
    let text = program_text(source);
    let made = compile_with(card::compiler()?, &text, &options(arch))?;
    Ok((ready_name(&text, arch), made.code.to_vec()))
}

pub fn compile_ptx_with_opts<S: AsRef<str>>(
    source: S,
    _options: CompileOptions,
) -> Result<Ptx, CompileError> {
    compile(source.as_ref()).map_err(CompileError)
}

fn compile(source: &str) -> Result<Ptx, String> {
    let card = card::card()?;
    card::bind(card)?;
    let text = program_text(source);
    if let Some(code) = ready_file(&text, &card.arch).and_then(|file| std::fs::read(file).ok()) {
        return Ok(Ptx {
            code: Arc::new(code),
            log: String::new(),
            ready: true,
        });
    }
    let compiler = card::compiler()?;
    compile_with(compiler, &text, &options(&card.arch))
}

/// Once more with less optimization if it fails: for RX 5000 and 6000 cards
/// AMD's optimizer (ROCm 7.2) makes an instruction out of gpu/kernels_q.cu that
/// it then refuses itself.
fn compile_with(compiler: &Compiler, source: &str, options: &[String]) -> Result<Ptx, String> {
    compile_once(compiler, source, options).or_else(|why| {
        let less = [options, &["-O1".into()]].concat();
        let made = compile_once(compiler, source, &less).map_err(|_| why.clone())?;
        let log = format!("this is with -O1. Without it:\n{why}");
        Ok(Ptx { log, ..made })
    })
}

fn compile_once(compiler: &Compiler, source: &str, options: &[String]) -> Result<Ptx, String> {
    let source = CString::new(source).map_err(|_| "a zero byte in the kernels")?;
    let options: Vec<CString> = options
        .iter()
        .map(|o| CString::new(o.as_str()).expect("options are plain text"))
        .collect();
    let pointers: Vec<*const c_char> = options.iter().map(|o| o.as_ptr()).collect();
    let mut program = null_mut();
    // SAFETY: strings live until the end of the function; no headers.
    compiler.check("hiprtcCreateProgram", unsafe {
        (compiler.hiprtcCreateProgram)(
            &mut program,
            source.as_ptr(),
            c"gtopen.cu".as_ptr(),
            0,
            null(),
            null(),
        )
    })?;
    // SAFETY: a live program, buffers of the sizes it names.
    let result = unsafe {
        let done = compiler.check(
            "hiprtcCompileProgram",
            (compiler.hiprtcCompileProgram)(program, pointers.len() as c_int, pointers.as_ptr()),
        );
        let mut size = 0usize;
        let mut log = String::new();
        if (compiler.hiprtcGetProgramLogSize)(program, &mut size) == 0 && size > 1 {
            let mut text = vec![0u8; size + 1];
            if (compiler.hiprtcGetProgramLog)(program, text.as_mut_ptr() as *mut c_char) == 0 {
                log = CStr::from_bytes_until_nul(&text)
                    .map(|t| t.to_string_lossy().trim().to_string())
                    .unwrap_or_default();
            }
        }
        done.map_err(|e| {
            let with: Vec<_> = options.iter().map(|o| o.to_string_lossy()).collect();
            format!("{e}\noptions: {}\ncompiler log:\n{log}", with.join(" "))
        })
        .and_then(|()| {
            let mut size = 0usize;
            compiler.check(
                "hiprtcGetCodeSize",
                (compiler.hiprtcGetCodeSize)(program, &mut size),
            )?;
            let mut code = vec![0u8; size];
            compiler.check(
                "hiprtcGetCode",
                (compiler.hiprtcGetCode)(program, code.as_mut_ptr() as *mut c_char),
            )?;
            Ok(Ptx {
                code: Arc::new(code),
                log,
                ready: false,
            })
        })
    };
    // SAFETY: as above; the program is not used again.
    unsafe { (compiler.hiprtcDestroyProgram)(&mut program) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_reach_the_compiler_as_they_are() {
        let kernels = include_str!("../gpu/kernels.cu");
        let text = program_text(kernels);
        assert!(text.ends_with(kernels));
        assert_eq!(text.matches("#line 1 ").count(), 1);
        assert!(!text.contains('\0'));
    }

    /// AMD's own compiler takes every kernel, for every card it may meet, and
    /// makes waves of 32 of them. Needs its libraries, but no card.
    #[test]
    #[ignore = "needs AMD's compiler (hipRTC)"]
    fn amds_compiler_takes_every_kernel() {
        let compiler = card::compiler()
            .unwrap_or_else(|e| panic!("{e}\n{:#?}", crate::hip::library::libraries().tried));
        for arch in ["gfx1100", "gfx1101", "gfx1102", "gfx1200", "gfx1201"] {
            for (name, source) in programs::texts_for(arch).unwrap() {
                let start = std::time::Instant::now();
                let made = compile_with(compiler, &program_text(&source), &options(arch))
                    .unwrap_or_else(|e| panic!("{name} for {arch}: {e}"));
                // the code object's notes: a key, then 32 as one byte
                let key = b".wavefront_size";
                let waves: Vec<u8> = made
                    .code
                    .windows(key.len() + 1)
                    .filter(|w| w.starts_with(key))
                    .map(|w| w[key.len()])
                    .collect();
                let kernels = source.matches("extern \"C\" __global__ ").count();
                println!(
                    "{arch} {name}: {} KB, {} kernels ({kernels} in the text), {:.1} s{}",
                    made.code.len() / 1024,
                    waves.len(),
                    start.elapsed().as_secs_f64(),
                    if made.log.is_empty() {
                        String::new()
                    } else {
                        format!("; it said:\n{}", made.log)
                    }
                );
                assert!(
                    !waves.is_empty() && waves.iter().all(|&w| w == 32),
                    "{waves:?}"
                );
            }
        }
    }

    #[test]
    fn a_program_compiled_beforehand_is_found_by_its_text() {
        assert_eq!(ready_name("", "gfx1201"), "gfx1201-cbf29ce484222325.bin");
        assert_eq!(ready_name("a", "gfx1100"), "gfx1100-af63dc4c8601ec8c.bin");
        assert_eq!(
            ready_name("a\r\nb", "gfx1201"),
            ready_name("a\nb", "gfx1201")
        );
        assert_ne!(ready_name("a\nb", "gfx1201"), ready_name("a\nc", "gfx1201"));
    }

    #[test]
    fn options_name_the_card_and_never_wide_waves() {
        assert_eq!(options("gfx1201"), ["--offload-arch=gfx1201"]);
        assert!(options("").is_empty());
        assert!(!options("gfx1201").iter().any(|o| o.contains("wavefront")));
    }
}
