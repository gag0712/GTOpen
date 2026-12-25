//! AMD's HIP runtime and its compiler (hipRTC), found and loaded while the
//! program runs: building GTOpen needs nothing from AMD, and a computer
//! without the libraries just has no AMD card.
//!
//! On Windows the runtime (`amdhip64_7.dll`) comes with the graphics driver
//! and lies in System32. The compiler is a library of its own, named after its
//! version (`hiprtc0702.dll`), and comes only with the HIP SDK: AMD documents
//! that the runtime lacks its functions on Windows, and a driver of 2026 (a
//! Radeon RX 9070 XT's) had no such file (docs/rocm-windows-test.md).

use std::{
    ffi::{c_char, c_int, c_uint, c_void, CStr},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use libloading::Library;

/// Major versions of the runtime whose calls are the ones declared here, the
/// one to try first in front.
const MAJORS: [u32; 2] = [7, 6];

macro_rules! api {
    ($name:ident { $($call:ident: fn($($arg:ty),*) -> $ret:ty;)* }) => {
        #[allow(non_snake_case)]
        pub struct $name {
            $(pub $call: unsafe extern "C" fn($($arg),*) -> $ret,)*
        }

        impl $name {
            fn of(library: &Library) -> Result<$name, String> {
                Ok($name {
                    $($call: {
                        let name = concat!(stringify!($call), "\0");
                        // SAFETY: the signature is the one in AMD's header
                        // (hip_runtime_api.h, hiprtc.h) of the majors above.
                        *unsafe { library.get(name.as_bytes()) }
                            .map_err(|e| format!("{} is missing: {e}", stringify!($call)))?
                    },)*
                })
            }
        }
    };
}

pub type Handle = *mut c_void;

api!(Runtime {
    hipInit: fn(c_uint) -> c_int;
    hipRuntimeGetVersion: fn(*mut c_int) -> c_int;
    hipDriverGetVersion: fn(*mut c_int) -> c_int;
    hipGetErrorName: fn(c_int) -> *const c_char;
    hipGetErrorString: fn(c_int) -> *const c_char;
    hipGetDeviceCount: fn(*mut c_int) -> c_int;
    hipSetDevice: fn(c_int) -> c_int;
    hipDeviceGetName: fn(*mut c_char, c_int, c_int) -> c_int;
    hipDeviceGetAttribute: fn(*mut c_int, c_int, c_int) -> c_int;
    hipDeviceTotalMem: fn(*mut usize, c_int) -> c_int;
    hipGetDevicePropertiesR0600: fn(*mut c_void, c_int) -> c_int;
    hipMemGetInfo: fn(*mut usize, *mut usize) -> c_int;
    hipMalloc: fn(*mut *mut c_void, usize) -> c_int;
    hipFree: fn(*mut c_void) -> c_int;
    hipHostMalloc: fn(*mut *mut c_void, usize, c_uint) -> c_int;
    hipHostFree: fn(*mut c_void) -> c_int;
    hipMemcpy: fn(*mut c_void, *const c_void, usize, c_int) -> c_int;
    hipMemset: fn(*mut c_void, c_int, usize) -> c_int;
    hipDeviceSynchronize: fn() -> c_int;
    hipModuleLoadData: fn(*mut Handle, *const c_void) -> c_int;
    hipModuleUnload: fn(Handle) -> c_int;
    hipModuleGetFunction: fn(*mut Handle, Handle, *const c_char) -> c_int;
    hipFuncGetAttribute: fn(*mut c_int, c_int, Handle) -> c_int;
    hipModuleLaunchKernel: fn(
        Handle, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint,
        Handle, *mut *mut c_void, *mut *mut c_void
    ) -> c_int;
});

api!(Compiler {
    hiprtcVersion: fn(*mut c_int, *mut c_int) -> c_int;
    hiprtcGetErrorString: fn(c_int) -> *const c_char;
    hiprtcCreateProgram: fn(
        *mut Handle, *const c_char, *const c_char, c_int,
        *const *const c_char, *const *const c_char
    ) -> c_int;
    hiprtcCompileProgram: fn(Handle, c_int, *const *const c_char) -> c_int;
    hiprtcGetProgramLogSize: fn(Handle, *mut usize) -> c_int;
    hiprtcGetProgramLog: fn(Handle, *mut c_char) -> c_int;
    hiprtcGetCodeSize: fn(Handle, *mut usize) -> c_int;
    hiprtcGetCode: fn(Handle, *mut c_char) -> c_int;
    hiprtcDestroyProgram: fn(*mut Handle) -> c_int;
});

/// Text of a C string the library owns.
pub fn text(p: *const c_char) -> String {
    if p.is_null() {
        return "?".into();
    }
    // SAFETY: the libraries return static, terminated strings here.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

impl Runtime {
    /// `call` answered `code`: an error in words unless it is 0.
    pub fn check(&self, call: &str, code: c_int) -> Result<(), String> {
        if code == 0 {
            return Ok(());
        }
        // SAFETY: takes any code.
        let (name, what) = unsafe {
            (
                text((self.hipGetErrorName)(code)),
                text((self.hipGetErrorString)(code)),
            )
        };
        Err(format!("{call} failed: {name} ({code}), {what}"))
    }
}

impl Compiler {
    pub fn check(&self, call: &str, code: c_int) -> Result<(), String> {
        if code == 0 {
            return Ok(());
        }
        // SAFETY: takes any code.
        let what = text(unsafe { (self.hiprtcGetErrorString)(code) });
        Err(format!("{call} failed: {what} ({code})"))
    }
}

/// The libraries as they were found.
pub struct Libraries {
    pub runtime: Result<Runtime, String>,
    pub compiler: Result<Compiler, String>,
    /// What was tried and what came of it, for hip-check.
    pub tried: Vec<String>,
}

/// Loaded once and kept until the program ends: a HIP library that is
/// unloaded while its threads run takes the program with it.
pub fn libraries() -> &'static Libraries {
    static LIBRARIES: OnceLock<Libraries> = OnceLock::new();
    LIBRARIES.get_or_init(|| {
        let mut tried = Vec::new();
        let sdk = sdk_folders();
        let (runtime, major) = match load_runtime(&sdk, &mut tried) {
            Ok((runtime, major)) => (Ok(runtime), major),
            Err(e) => (Err(e), 0),
        };
        let compiler = match &runtime {
            Ok(_) => load_compiler(&sdk, major, &mut tried),
            Err(_) => Err("not looked for: there is no HIP runtime".into()),
        };
        Libraries {
            runtime,
            compiler,
            tried,
        }
    })
}

fn load(path: &Path) -> Result<Library, String> {
    #[cfg(windows)]
    {
        use libloading::os::windows::{Library as WinLibrary, LOAD_WITH_ALTERED_SEARCH_PATH};
        // A full path: look for what the library needs beside it.
        let flags = if path.is_absolute() {
            LOAD_WITH_ALTERED_SEARCH_PATH
        } else {
            0
        };
        // SAFETY: AMD's own libraries, by their published names.
        unsafe { WinLibrary::load_with_flags(path, flags) }
            .map(Library::from)
            .map_err(|e| said(&e))
    }
    #[cfg(not(windows))]
    // SAFETY: as above.
    unsafe { Library::new(path) }.map_err(|e| said(&e))
}

/// An error with what lies behind it (the Windows error text is there).
fn said(e: &dyn std::error::Error) -> String {
    match e.source() {
        Some(why) => format!("{e} ({why})"),
        None => e.to_string(),
    }
}

/// Where a HIP SDK keeps its libraries: `HIP_PATH`, which its installer sets,
/// then its usual places, the newest version first.
fn sdk_folders() -> Vec<PathBuf> {
    let sub = if cfg!(windows) { "bin" } else { "lib" };
    let mut folders = Vec::new();
    let mut add = |folder: PathBuf| {
        if folder.is_dir() && !folders.contains(&folder) {
            folders.push(folder);
        }
    };
    if let Some(path) = std::env::var_os("HIP_PATH").filter(|p| !p.is_empty()) {
        add(Path::new(&path).join(sub));
    }
    let home = if cfg!(windows) {
        std::env::var_os("ProgramFiles").map(|p| Path::new(&p).join("AMD").join("ROCm"))
    } else {
        Some(PathBuf::from("/opt"))
    };
    let mut versions: Vec<(Vec<u32>, PathBuf)> = home
        .and_then(|home| std::fs::read_dir(home).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let number = match name.strip_prefix("rocm") {
                Some(rest) => rest.trim_start_matches('-').to_string(),
                None if cfg!(windows) => name,
                None => return None,
            };
            let version = number.split('.').filter_map(|n| n.parse().ok()).collect();
            Some((version, entry.path().join(sub)))
        })
        .collect();
    versions.sort_by(|a, b| b.cmp(a));
    versions.into_iter().for_each(|(_, folder)| add(folder));
    folders
}

fn runtime_name(major: u32) -> String {
    if cfg!(windows) {
        format!("amdhip64_{major}.dll")
    } else if cfg!(target_os = "macos") {
        // there is none: the name of the stand-in in tools/hip
        format!("libamdhip64.{major}.dylib")
    } else {
        format!("libamdhip64.so.{major}")
    }
}

/// Windows' own folder of libraries, where a driver puts its.
fn system_folder() -> Option<PathBuf> {
    let windows = std::env::var_os("SystemRoot").filter(|_| cfg!(windows))?;
    Some(Path::new(&windows).join("System32"))
}

/// The driver's own runtime first, since it is the one that fits the driver,
/// then the SDK's.
fn load_runtime(sdk: &[PathBuf], tried: &mut Vec<String>) -> Result<(Runtime, u32), String> {
    for major in MAJORS {
        let name = runtime_name(major);
        let places = system_folder()
            .map(|f| f.join(&name))
            .into_iter()
            .chain([PathBuf::from(&name)])
            .chain(sdk.iter().map(|f| f.join(&name)));
        for path in places {
            match load(&path).and_then(|library| {
                let runtime = Runtime::of(&library)?;
                std::mem::forget(library); // see `libraries`
                Ok(runtime)
            }) {
                Ok(runtime) => {
                    tried.push(format!("{}: loaded", path.display()));
                    return Ok((runtime, major));
                }
                Err(e) => tried.push(format!("{}: {e}", path.display())),
            }
        }
    }
    Err(format!(
        "AMD's HIP runtime ({}) was not found: it comes with the AMD graphics driver",
        runtime_name(MAJORS[0])
    ))
}

/// Version in a compiler library's name: `hiprtc0702.dll` is (7, 2). On Linux
/// only the major is there (`libhiprtc.so.7`).
fn compiler_version(name: &str) -> Option<(u32, u32)> {
    let name = name.to_ascii_lowercase();
    if let Some(digits) = name
        .strip_prefix("hiprtc")
        .and_then(|n| n.strip_suffix(".dll"))
    {
        let good = digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit());
        return good.then(|| {
            let part = |s: &str| s.parse().unwrap_or(0);
            (part(&digits[..2]), part(&digits[2..]))
        });
    }
    let major = name
        .strip_prefix("libhiprtc.so.")
        .or_else(|| name.strip_prefix("libhiprtc.")?.strip_suffix(".dylib"))?;
    Some((major.parse().ok()?, 0))
}

/// Compiler libraries among `names`, the best for a runtime of version `major`
/// first: the same major, then the newest.
fn compilers_in_order(names: Vec<PathBuf>, major: u32) -> Vec<PathBuf> {
    let mut found: Vec<((u32, u32), PathBuf)> = names
        .into_iter()
        .filter_map(|path| {
            let version = compiler_version(&path.file_name()?.to_string_lossy())?;
            Some((version, path))
        })
        .collect();
    // (stable: what was found first stays first among equals)
    found.sort_by_key(|(version, _)| (version.0 != major, std::cmp::Reverse(*version)));
    found.into_iter().map(|(_, path)| path).collect()
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries.flatten().map(|entry| entry.path()).collect()
}

fn load_compiler(sdk: &[PathBuf], major: u32, tried: &mut Vec<String>) -> Result<Compiler, String> {
    let mut folders = sdk.to_vec();
    folders.extend(system_folder());
    if let Some(path) = std::env::var_os("PATH").filter(|_| cfg!(windows)) {
        folders.extend(std::env::split_paths(&path).filter(|p| p.is_absolute()));
    }
    let mut names: Vec<PathBuf> = folders.iter().flat_map(|f| files_in(f)).collect();
    if cfg!(target_os = "linux") {
        names.extend(MAJORS.map(|m| PathBuf::from(format!("libhiprtc.so.{m}"))));
    }
    let mut broken = None;
    for path in compilers_in_order(names, major) {
        let loaded = (|| {
            // hipRTC loads the compiler proper (amd_comgr) by its bare name when
            // it is first used, and Windows would not look beside hipRTC for it.
            // One that is loaded already is found by name wherever it lies.
            if let Some(folder) = path.parent().filter(|_| cfg!(windows)) {
                for file in files_in(folder) {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    let name = name.to_ascii_lowercase();
                    if name.starts_with("amd_comgr") && name.ends_with(".dll") {
                        match load(&file) {
                            Ok(library) => {
                                tried.push(format!("{}: loaded", file.display()));
                                std::mem::forget(library);
                            }
                            Err(e) => tried.push(format!("{}: {e}", file.display())),
                        }
                    }
                }
            }
            let library = load(&path)?;
            let compiler = Compiler::of(&library)?;
            std::mem::forget(library);
            Ok::<_, String>(compiler)
        })();
        match loaded {
            Ok(compiler) => {
                tried.push(format!("{}: loaded", path.display()));
                return Ok(compiler);
            }
            Err(e) => {
                let what = format!("{}: {e}", path.display());
                broken.get_or_insert_with(|| what.clone());
                tried.push(what);
            }
        }
    }
    // in the runtime itself: true of Linux until HIP 7, never of Windows by
    // AMD's documentation. Asked so that hip-check shows it.
    for major in MAJORS {
        let names = system_folder().map(|f| f.join(runtime_name(major)));
        for path in names.into_iter().chain([runtime_name(major).into()]) {
            if let Ok(library) = load(&path) {
                match Compiler::of(&library) {
                    Ok(compiler) => {
                        tried.push(format!("{}: has hipRTC inside", path.display()));
                        std::mem::forget(library);
                        return Ok(compiler);
                    }
                    Err(_) => tried.push(format!("{}: no hipRTC inside", path.display())),
                }
                std::mem::forget(library); // see `libraries`
            }
        }
    }
    Err(match broken {
        Some(what) => format!(
            "AMD's kernel compiler (hipRTC) is on this computer but could not be opened ({what}). \
             Installing the AMD HIP SDK again may help"
        ),
        None => NO_COMPILER.into(),
    })
}

/// Shown to players.
const NO_COMPILER: &str = "AMD's kernel compiler (hipRTC) is not on this computer, and the \
    graphics driver does not bring it. To solve on the AMD card install the \"AMD HIP SDK\" for \
    Windows from AMD's website (its parts \"HIP SDK Core\" and \"HIP Runtime Compiler\") and \
    start GTOpen again";

/// AMD's compiler libraries (`amd_comgr*`) in the folders that are searched,
/// for hip-check: hipRTC needs one, and a driver may bring one without hipRTC.
pub fn code_managers() -> Vec<PathBuf> {
    let mut folders = sdk_folders();
    folders.extend(system_folder());
    folders
        .iter()
        .flat_map(|f| files_in(f))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let name = name.to_ascii_lowercase();
            name.starts_with("amd_comgr") || name.starts_with("libamd_comgr")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiler_names_tell_their_version() {
        assert_eq!(compiler_version("hiprtc0702.dll"), Some((7, 2)));
        assert_eq!(compiler_version("HIPRTC0604.DLL"), Some((6, 4)));
        assert_eq!(compiler_version("hiprtc1012.dll"), Some((10, 12)));
        assert_eq!(compiler_version("libhiprtc.so.7"), Some((7, 0)));
        for other in [
            "hiprtc-builtins0702.dll",
            "hiprtc.dll",
            "hiprtc07x2.dll",
            "amdhip64_7.dll",
            "libhiprtc.so",
        ] {
            assert_eq!(compiler_version(other), None, "{other}");
        }
    }

    #[test]
    fn the_runtimes_own_major_comes_first_then_the_newest() {
        let names = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        let found = names(&[
            "a/hiprtc0604.dll",
            "a/hiprtc-builtins0702.dll",
            "a/hiprtc0701.dll",
            "b/hiprtc0702.dll",
            "a/readme.txt",
            "c/hiprtc0702.dll",
        ]);
        assert_eq!(
            compilers_in_order(found.clone(), 7),
            names(&[
                "b/hiprtc0702.dll",
                "c/hiprtc0702.dll",
                "a/hiprtc0701.dll",
                "a/hiprtc0604.dll"
            ])
        );
        assert_eq!(
            compilers_in_order(found, 6)[0],
            Path::new("a/hiprtc0604.dll")
        );
    }
}
