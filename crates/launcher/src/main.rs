//! Starts an installed GTOpen: the macOS app or the Windows setup.
//!
//! It starts the server in the background, with the user's own data folder as
//! its working directory and the program's read-only files in `GTOPEN_ASSETS`
//! (see `crates/solver/src/assets.rs`), opens the browser and ends. When
//! GTOpen already runs it only opens the page. It ends right away on purpose:
//! macOS sends a second click on an app that is still open to the running
//! program, and only a new launcher can open the page again. The page's QUIT
//! button ends the server.
//!
//! For tests: `GTOPEN_DATA` names another data folder, `PORT` another port,
//! and `GTOPEN_NO_BROWSER=1` prints what would be opened or shown.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::fs::File;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn main() {
    if let Err(message) = launch() {
        tell(&message);
        std::process::exit(1);
    }
}

/// True when the launcher runs under a test: no browser, no dialog.
fn quiet() -> bool {
    std::env::var("GTOPEN_NO_BROWSER").as_deref() == Ok("1")
}

fn launch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("GTOpen cannot find itself: {e}"))?;
    if exe.to_string_lossy().contains("/AppTranslocation/") {
        // macOS runs a downloaded app from a temporary place until it is moved.
        return Err(
            "Drag GTOpen into your Applications folder first, then open it from there.".into(),
        );
    }
    let programs = exe.parent().ok_or("GTOpen has no program folder")?;
    let assets = assets_dir(programs);
    if !assets.join("web/index.html").is_file() {
        return Err(format!(
            "Files of GTOpen are missing in {}. Install it again.",
            assets.display()
        ));
    }
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3737);
    let url = format!("http://127.0.0.1:{port}");
    if already_there(port)? {
        return open_page(&url);
    }

    let data = data_dir().ok_or("GTOpen cannot find your user folder.")?;
    let logs = data.join("logs");
    let not_writable = |e| format!("GTOpen cannot write to {}: {e}", data.display());
    std::fs::create_dir_all(&logs).map_err(not_writable)?;
    // Two quick clicks: the second one waits here, then finds the server.
    let turn = File::create(data.join("launcher.lock")).map_err(not_writable)?;
    turn.lock().map_err(|e| e.to_string())?;
    if already_there(port)? {
        return open_page(&url);
    }

    let log = logs.join("server.log");
    // Keep the log of the run before this one: it may say why it ended.
    let _ = std::fs::rename(&log, logs.join("server-before.log"));
    let mut server = start_server(programs, &assets, &data, port, &log)?;
    if quiet() {
        println!("server {}", server.id());
    }
    let started = Instant::now();
    // Someone on the port who does not answer as GTOpen is our own server on a
    // busy computer, not ready yet: without the port it would have ended.
    while probe(port) != Found::GTOpen {
        if let Ok(Some(_)) = server.try_wait() {
            // (the port may have been taken since the look above)
            if already_there(port)? {
                break;
            }
            return Err(format!(
                "GTOpen could not start. The reason is at the end of {}",
                log.display()
            ));
        }
        if started.elapsed() > Duration::from_secs(60) {
            let _ = server.kill();
            return Err(format!(
                "GTOpen did not start within a minute. See {}",
                log.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    open_page(&url)
}

/// The package's read-only files, beside the programs.
fn assets_dir(programs: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        // GTOpen.app/Contents/MacOS -> GTOpen.app/Contents/Resources/app
        programs.join("../Resources/app")
    } else {
        programs.join("app")
    }
}

/// Everything GTOpen writes goes in here; an update never touches it.
fn data_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = var("GTOPEN_DATA") {
        return Some(dir);
    }
    if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library/Application Support/GTOpen"))
    } else if cfg!(windows) {
        Some(var("LOCALAPPDATA")?.join("GTOpen"))
    } else {
        Some(var("HOME")?.join(".local/share/GTOpen"))
    }
}

/// The server for this processor. The Windows setup holds two: one for
/// processors with AVX2 (nearly every PC since 2013), which is faster, and
/// one for every 64-bit PC. They give the same results.
fn server_name() -> &'static str {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if !has_x86_64_v3() {
        return "gto-server-older-pc.exe";
    }
    if cfg!(windows) {
        "gto-server.exe"
    } else {
        "gto-server"
    }
}

/// Every instruction set `-C target-cpu=x86-64-v3` lets the compiler use.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(windows), allow(dead_code))]
fn has_x86_64_v3() -> bool {
    use std::is_x86_feature_detected as has;
    has!("avx")
        && has!("avx2")
        && has!("bmi1")
        && has!("bmi2")
        && has!("f16c")
        && has!("fma")
        && has!("lzcnt")
        && has!("movbe")
        && has!("popcnt")
        && has!("sse4.2")
        && has!("xsave")
}

fn start_server(
    programs: &Path,
    assets: &Path,
    data: &Path,
    port: u16,
    log: &Path,
) -> Result<Child, String> {
    let program = programs.join(server_name());
    let out = File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new(&program);
    command
        .current_dir(data)
        .env("GTOPEN_ASSETS", assets)
        .env("PORT", port.to_string())
        // an installed GTOpen answers this computer only
        .env_remove("GTOPEN_HOST")
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    // On its own, so it stays when the launcher ends.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW,
        );
    }
    command
        .spawn()
        .map_err(|e| format!("{} did not start: {e}", program.display()))
}

#[derive(Debug, PartialEq)]
enum Found {
    Nothing,
    GTOpen,
    Other,
}

fn occupied(port: u16) -> String {
    format!(
        "Another program is using port {port}, which GTOpen needs (or GTOpen itself is not \
         answering). Nothing was stopped. Close that program, or restart the computer, and open \
         GTOpen again."
    )
}

/// True when GTOpen runs on the port; an error when something else does. A
/// busy GTOpen can be slow to answer, so it gets a few tries.
fn already_there(port: u16) -> Result<bool, String> {
    for _ in 0..3 {
        match probe(port) {
            Found::GTOpen => return Ok(true),
            Found::Nothing => return Ok(false),
            Found::Other => std::thread::sleep(Duration::from_millis(500)),
        }
    }
    Err(occupied(port))
}

/// Who answers on the port, asked as tools/server-status.ps1 asks.
fn probe(port: u16) -> Found {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_secs(1)) else {
        return Found::Nothing;
    };
    let ask = || -> std::io::Result<Vec<u8>> {
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        write!(
            stream,
            "GET /api/status HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )?;
        let mut reply = Vec::new();
        stream.take(16 << 20).read_to_end(&mut reply)?;
        Ok(reply)
    };
    match ask() {
        Ok(reply) if is_gtopen(&reply) => Found::GTOpen,
        _ => Found::Other,
    }
}

fn is_gtopen(reply: &[u8]) -> bool {
    let Some(at) = reply.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&reply[at + 4..]).is_ok_and(|status| {
        ["state", "iteration", "history", "tree", "spot_request"]
            .iter()
            .all(|key| status.get(key).is_some())
    })
}

fn open_page(url: &str) -> Result<(), String> {
    if quiet() {
        println!("open {url}");
        return Ok(());
    }
    let opened = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open").arg(url).status()
    } else if cfg!(windows) {
        Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .status()
    } else {
        Command::new("xdg-open").arg(url).status()
    };
    match opened {
        Ok(status) if status.success() => Ok(()),
        _ => Err(format!("GTOpen is running. Open {url} in your browser.")),
    }
}

/// Show a message: there is no console to print it on.
fn tell(message: &str) {
    eprintln!("{message}");
    if !quiet() {
        dialog(message);
    }
}

#[cfg_attr(not(any(target_os = "macos", windows)), allow(unused_variables))]
fn dialog(message: &str) {
    #[cfg(target_os = "macos")]
    {
        // The text goes in as an argument, never as part of the script.
        let _ = Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "display alert \"GTOpen\" message (item 1 of argv)",
                "-e",
                "end run",
                message,
            ])
            .stdout(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(
                owner: *mut std::ffi::c_void,
                text: *const u16,
                caption: *const u16,
                kind: u32,
            ) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, caption) = (wide(message), wide("GTOpen"));
        const MB_ICONWARNING: u32 = 0x30;
        // SAFETY: both strings end in a zero and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_ICONWARNING,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gtopen_is_taken_for_gtopen() {
        let head = "HTTP/1.0 200 OK\r\ncontent-type: application/json\r\n\r\n";
        let ours = r#"{"state":"idle","iteration":0,"history":[],"tree":null,"spot_request":null}"#;
        assert!(is_gtopen(format!("{head}{ours}").as_bytes()));
        assert!(!is_gtopen(
            format!("{head}{{\"state\":\"idle\"}}").as_bytes()
        ));
        assert!(!is_gtopen(format!("{head}<html></html>").as_bytes()));
        assert!(!is_gtopen(ours.as_bytes()));
        assert!(!is_gtopen(b""));
    }

    #[test]
    fn a_free_port_and_another_program_are_told_apart() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let other = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0; 512];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.0 200 OK\r\n\r\nhello");
        });
        assert_eq!(probe(port), Found::Other);
        other.join().unwrap();
        assert_eq!(probe(port), Found::Nothing);
    }
}
