//! The part of `cudarc::nvrtc` the engines use, by AMD's compiler: the same
//! kernel text, with prelude.h in front, compiled for the AMD card.
//!
//! The two steps are the ones AMD's hipRTC 7.2 takes (it says so with
//! `AMD_COMGR_EMIT_VERBOSE_LOGS=1`), with its options. The compiler keeps what
//! it made in a folder of its own and is fast the next time.

use std::{
    ffi::{c_char, c_int, CStr, CString},
    fmt,
    path::PathBuf,
    ptr::null_mut,
    sync::Arc,
};

use super::{
    card,
    library::{Compiler, Item},
};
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
/// nothing in here is for AMD: the card itself says what to compile for.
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

/// The text the compiler gets. Line numbers in its messages are the kernel file's.
fn program_text(source: &str) -> String {
    format!("{PRELUDE}\n#line 1 \"kernels.cu\"\n{source}")
}

/// Options for a card of `arch`. Waves of 32 are the compiler's default from
/// gfx10 on (check.rs asks the compiled code). HIP's headers are not there, and
/// prelude.h does without them.
fn options(arch: &str) -> Vec<String> {
    vec![
        "-O3".into(),
        "-nogpuinc".into(),
        format!("--offload-arch={arch}"),
    ]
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
    let made = compile_with(card::compiler()?, &text, arch)?;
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
    if card.arch.is_empty() {
        return Err(format!(
            "AMD's driver does not say which kind of card the {} is",
            card.name
        ));
    }
    compile_with(card::compiler()?, &text, &card.arch)
}

/// Once more with less optimization if it fails: for RX 5000 and 6000 cards
/// AMD's optimizer (ROCm 7.2) makes an instruction out of gpu/kernels_q.cu that
/// it then refuses itself.
fn compile_with(compiler: &Compiler, source: &str, arch: &str) -> Result<Ptx, String> {
    let options = options(arch);
    compile_once(compiler, source, arch, &options).or_else(|why| {
        let less = [&options[..], &["-O1".into()]].concat();
        let made = compile_once(compiler, source, arch, &less).map_err(|_| why.clone())?;
        let log = format!("this is with -O1. Without it:\n{why}");
        Ok(Ptx { log, ..made })
    })
}

/// Numbers of amd_comgr.h, version 3: kinds of data, what to do, the language.
const SOURCE: c_int = 1;
const LOG: c_int = 5;
const OBJECT: c_int = 7; // RELOCATABLE
const PROGRAM: c_int = 8; // EXECUTABLE
const LINK: c_int = 0x7; // LINK_RELOCATABLE_TO_EXECUTABLE
const COMPILE: c_int = 0xD; // COMPILE_SOURCE_TO_RELOCATABLE
const HIP: c_int = 3;

fn compile_once(
    compiler: &Compiler,
    source: &str,
    arch: &str,
    options: &[String],
) -> Result<Ptx, String> {
    let given = (SOURCE, c"gtopen.cu", source.as_bytes());
    let (object, log) = step(compiler, COMPILE, given, OBJECT, arch, options)?;
    let given = (OBJECT, c"gtopen.o", &object[..]);
    let (code, _) = step(compiler, LINK, given, PROGRAM, arch, &[])?;
    Ok(Ptx {
        code: Arc::new(code),
        log,
        ready: false,
    })
}

/// Something the compiler made, given back when it is no longer needed.
struct Held(Item, unsafe extern "C" fn(Item) -> c_int);

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: the call that belongs to the one that made it. It takes 0, for
        // when that failed.
        unsafe { (self.1)(self.0) };
    }
}

/// One step of the compiler: `given`, a kind of data with a name, becomes one of
/// the kind `wanted`. With what it said.
fn step(
    c: &Compiler,
    what: c_int,
    (kind, name, bytes): (c_int, &CStr, &[u8]),
    wanted: c_int,
    arch: &str,
    options: &[String],
) -> Result<(Vec<u8>, String), String> {
    macro_rules! ask {
        ($call:ident, $($argument:expr),*) => {
            c.check(stringify!($call), (c.$call)($($argument),*))
        };
    }
    let plain = |text: String| CString::new(text).expect("plain text");
    let isa = plain(format!("amdgcn-amd-amdhsa--{arch}"));
    let kept: Vec<CString> = options.iter().cloned().map(plain).collect();
    let words: Vec<*const c_char> = kept.iter().map(|o| o.as_ptr()).collect();
    let nothing = Item::default;
    // SAFETY: what is made here and what the pointers point to live until the
    // end of the function; buffers have the sizes named.
    unsafe {
        let mut data = Held(nothing(), c.amd_comgr_release_data);
        ask!(amd_comgr_create_data, kind, &mut data.0)?;
        ask!(
            amd_comgr_set_data,
            data.0,
            bytes.len(),
            bytes.as_ptr().cast()
        )?;
        ask!(amd_comgr_set_data_name, data.0, name.as_ptr())?;
        let mut from = Held(nothing(), c.amd_comgr_destroy_data_set);
        ask!(amd_comgr_create_data_set, &mut from.0)?;
        ask!(amd_comgr_data_set_add, from.0, data.0)?;
        let mut to = Held(nothing(), c.amd_comgr_destroy_data_set);
        ask!(amd_comgr_create_data_set, &mut to.0)?;

        let mut how = Held(nothing(), c.amd_comgr_destroy_action_info);
        ask!(amd_comgr_create_action_info, &mut how.0)?;
        ask!(amd_comgr_action_info_set_isa_name, how.0, isa.as_ptr())?;
        ask!(amd_comgr_action_info_set_language, how.0, HIP)?;
        ask!(
            amd_comgr_action_info_set_option_list,
            how.0,
            words.as_ptr(),
            words.len()
        )?;
        ask!(amd_comgr_action_info_set_logging, how.0, true)?;
        let done = ask!(amd_comgr_do_action, what, how.0, from.0, to.0);

        let first = |kind: c_int| {
            let mut data = Held(nothing(), c.amd_comgr_release_data);
            ask!(amd_comgr_action_data_get_data, to.0, kind, 0, &mut data.0)?;
            let mut size = 0usize;
            ask!(amd_comgr_get_data, data.0, &mut size, null_mut())?;
            let mut bytes = vec![0u8; size];
            ask!(
                amd_comgr_get_data,
                data.0,
                &mut size,
                bytes.as_mut_ptr().cast()
            )?;
            Ok::<_, String>(bytes)
        };
        let log = first(LOG).unwrap_or_default();
        let log = String::from_utf8_lossy(&log);
        let log = log.trim_matches(['\0', '\n', ' ']).to_string();
        match done.and_then(|()| first(wanted)) {
            Ok(made) => Ok((made, log)),
            Err(e) => Err(format!(
                "{e}\noptions: {}\ncompiler log:\n{log}",
                options.join(" ")
            )),
        }
    }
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
    #[ignore = "needs AMD's compiler"]
    fn amds_compiler_takes_every_kernel() {
        let compiler = card::compiler()
            .unwrap_or_else(|e| panic!("{e}\n{:#?}", crate::hip::library::libraries().tried));
        for arch in ["gfx1100", "gfx1101", "gfx1102", "gfx1200", "gfx1201"] {
            for (name, source) in programs::texts_for(arch).unwrap() {
                let start = std::time::Instant::now();
                let made = compile_with(compiler, &program_text(&source), arch)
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
}
