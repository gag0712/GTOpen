//! AMD's HIP runtime and its compiler (comgr, the "code object manager"),
//! found and loaded while the program runs: building GTOpen needs nothing from
//! AMD, and a computer without the libraries just has no AMD card.
//!
//! On Windows both come with the graphics driver and lie in System32
//! (`amdhip64_7.dll`, `amd_comgr_3.dll`). hipRTC, which compiles for programs
//! that follow AMD's documentation, does not: it is part of the HIP SDK. All it
//! does is what `nvrtc` here asks comgr itself (docs/amd-cards.md).

use std::{
    ffi::{c_char, c_int, c_uint, c_void, CStr},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use libloading::Library;

/// Major versions of the runtime whose calls are the ones declared here, the
/// one to try first in front.
const MAJORS: [u32; 2] = [7, 6];

/// The compiler's. 2 has other numbers for what it can be asked.
const COMPILER_MAJOR: usize = 3;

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
                        // (hip_runtime_api.h, amd_comgr.h) of the majors above.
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

/// Something of the compiler's own: data, a set of data, what to do with them.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Item(u64);

api!(Compiler {
    amd_comgr_get_version: fn(*mut usize, *mut usize) -> ();
    amd_comgr_status_string: fn(c_int, *mut *const c_char) -> c_int;
    amd_comgr_create_data: fn(c_int, *mut Item) -> c_int;
    amd_comgr_release_data: fn(Item) -> c_int;
    amd_comgr_set_data: fn(Item, usize, *const c_char) -> c_int;
    amd_comgr_set_data_name: fn(Item, *const c_char) -> c_int;
    amd_comgr_get_data: fn(Item, *mut usize, *mut c_char) -> c_int;
    amd_comgr_create_data_set: fn(*mut Item) -> c_int;
    amd_comgr_destroy_data_set: fn(Item) -> c_int;
    amd_comgr_data_set_add: fn(Item, Item) -> c_int;
    amd_comgr_action_data_get_data: fn(Item, c_int, usize, *mut Item) -> c_int;
    amd_comgr_create_action_info: fn(*mut Item) -> c_int;
    amd_comgr_destroy_action_info: fn(Item) -> c_int;
    amd_comgr_action_info_set_isa_name: fn(Item, *const c_char) -> c_int;
    amd_comgr_action_info_set_language: fn(Item, c_int) -> c_int;
    amd_comgr_action_info_set_option_list: fn(Item, *const *const c_char, usize) -> c_int;
    amd_comgr_action_info_set_logging: fn(Item, bool) -> c_int;
    amd_comgr_do_action: fn(c_int, Item, Item, Item) -> c_int;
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
        let mut what = std::ptr::null();
        // SAFETY: takes any code, and an out-pointer to a local.
        unsafe { (self.amd_comgr_status_string)(code, &mut what) };
        Err(format!("{call} failed: {} ({code})", text(what)))
    }

    pub fn version(&self) -> (usize, usize) {
        let (mut major, mut minor) = (0, 0);
        // SAFETY: out-pointers to locals.
        unsafe { (self.amd_comgr_get_version)(&mut major, &mut minor) };
        (major, minor)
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
        let runtime = load_runtime(&sdk, &mut tried);
        let compiler = match &runtime {
            Ok(_) => load_compiler(&sdk, &mut tried),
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
fn load_runtime(sdk: &[PathBuf], tried: &mut Vec<String>) -> Result<Runtime, String> {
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
                    return Ok(runtime);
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

/// Where the compiler can be, the driver's own first. In an SDK for Windows it
/// is named after the SDK's version.
fn compiler_places(sdk: &[PathBuf]) -> Vec<PathBuf> {
    let name = if cfg!(windows) {
        format!("amd_comgr_{COMPILER_MAJOR}.dll")
    } else if cfg!(target_os = "macos") {
        format!("libamd_comgr.{COMPILER_MAJOR}.dylib") // the stand-in's
    } else {
        format!("libamd_comgr.so.{COMPILER_MAJOR}")
    };
    let mut places: Vec<PathBuf> = system_folder().map(|f| f.join(&name)).into_iter().collect();
    places.push(PathBuf::from(&name));
    for folder in sdk {
        places.push(folder.join(&name));
        if cfg!(windows) {
            let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
            places.extend(files.map(|file| file.path()).filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let name = name.to_ascii_lowercase();
                name.starts_with("amd_comgr") && name.ends_with(".dll")
            }));
        }
    }
    places
}

fn load_compiler(sdk: &[PathBuf], tried: &mut Vec<String>) -> Result<Compiler, String> {
    for path in compiler_places(sdk) {
        let loaded = load(&path).and_then(|library| {
            let compiler = Compiler::of(&library)?;
            let (major, minor) = compiler.version();
            if major != COMPILER_MAJOR {
                return Err(format!("version {major}.{minor}, not {COMPILER_MAJOR}"));
            }
            std::mem::forget(library); // see `libraries`
            Ok((compiler, minor))
        });
        match loaded {
            Ok((compiler, minor)) => {
                let version = format!("version {COMPILER_MAJOR}.{minor}");
                tried.push(format!("{}: loaded, {version}", path.display()));
                return Ok(compiler);
            }
            Err(e) => tried.push(format!("{}: {e}", path.display())),
        }
    }
    Err(NO_COMPILER.into())
}

/// Shown to players.
const NO_COMPILER: &str = "AMD's compiler for the card's programs (amd_comgr_3) is not on this \
    computer. It comes with AMD's graphics driver: install the newest one from AMD's website \
    and start GTOpen again";
