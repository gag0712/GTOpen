//! The launcher itself, in a program folder made for the test: a stand-in
//! server, no browser, and a data folder of its own.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Installed {
    folder: PathBuf,
    port: u16,
}

impl Installed {
    /// An installed GTOpen whose server is this shell script.
    fn new(name: &str, server: &str) -> Installed {
        let folder =
            std::env::temp_dir().join(format!("gtopen launcher {name} {}", std::process::id()));
        let programs = folder.join("GTOpen.app/Contents/MacOS");
        let assets = programs.join(if cfg!(target_os = "macos") {
            "../Resources/app/web"
        } else {
            "app/web"
        });
        std::fs::create_dir_all(&programs).unwrap();
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("index.html"), "the page").unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_GTOpen"), programs.join("GTOpen")).unwrap();
        let program = programs.join("gto-server");
        std::fs::write(&program, format!("#!/bin/sh\n{server}\n")).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        // a port nobody has: taken by the system, then given back
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|l| l.local_addr())
            .unwrap()
            .port();
        Installed { folder, port }
    }

    fn data(&self) -> PathBuf {
        self.folder.join("data")
    }

    fn open(&self) -> Output {
        Command::new(self.folder.join("GTOpen.app/Contents/MacOS/GTOpen"))
            .env("GTOPEN_DATA", self.data())
            .env("GTOPEN_NO_BROWSER", "1")
            .env("PORT", self.port.to_string())
            .output()
            .unwrap()
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn wait_for(file: &Path) {
    while !file.exists() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_server_that_is_not_ready_yet_is_waited_for() {
    // It has the port before it can answer: the test answers in its place,
    // the first time with nothing.
    let app = Installed::new("busy", "touch started; exec sleep 20");
    let (started, port) = (app.data().join("started"), app.port);
    let server = std::thread::spawn(move || {
        wait_for(&started);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
        let mut ready = false;
        loop {
            let (mut asked, _) = listener.accept().unwrap();
            // The whole question: closing with a part of it unread would take
            // the answer back.
            let (mut question, mut part) = (Vec::new(), [0; 512]);
            while !question.ends_with(b"\r\n\r\n") {
                match asked.read(&mut part) {
                    Ok(n) if n > 0 => question.extend_from_slice(&part[..n]),
                    _ => return, // the launcher is done
                }
            }
            if ready {
                let _ = asked.write_all(
                    b"HTTP/1.0 200 OK\r\n\r\n{\"state\":\"idle\",\"iteration\":0,\"history\":[],\
                      \"tree\":null,\"spot_request\":null}",
                );
            }
            ready = true;
        }
    });
    let opened = app.open();
    // someone who asks nothing: the end for the stand-in
    let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
    let words = String::from_utf8_lossy(&opened.stderr);
    assert!(opened.status.success(), "{words}");
    assert!(
        String::from_utf8_lossy(&opened.stdout).contains(&format!("open http://127.0.0.1:{port}"))
    );
    server.join().unwrap();
}
