# The Mac app and the Windows setup

How the installable GTOpen is built, what is in it and where it keeps things. For installing it, see the [README](../README.md#install-the-app).

## How it differs from a checkout

A checkout keeps everything in one folder and the server runs in it. An installed GTOpen keeps two folders apart:

| | Mac | Windows |
| --- | --- | --- |
| The program, only read | `GTOpen.app` | `%LOCALAPPDATA%\Programs\GTOpen` |
| The user's data, all that is written | `~/Library/Application Support/GTOpen` | `%LOCALAPPDATA%\GTOpen` |

- `crates/launcher` is the program the icon starts. It starts the server with the data folder as its working directory and `GTOPEN_ASSETS` set to the program's read-only files, waits until it answers, opens the browser and ends.
- `GTOPEN_ASSETS` is the only signal for "installed" (`crates/solver/src/assets.rs`). Nothing is guessed from where the program is. Without it every path is what it always was.
- **A file that ships with GTOpen** is read through `solver::assets::shipped("cache/...")`. **A file GTOpen writes** keeps its plain relative path (`saves/...`, `cache/...`), which is the data folder. A new shipped file needs both `shipped()` where it is read and a line in `ASSETS` in `tools/package/build.py`.
- The data folder also holds `logs/server.log` (this run) and `logs/server-before.log` (the run before), and tables GTOpen works out itself, such as the exact 3-way equity table, in `cache/`. A user's own charts go in `cache/rangelab/` there.
- The server listens on 127.0.0.1 only; the launcher drops `GTOPEN_HOST`.

When the port is taken, the launcher asks `/api/status` whether it is GTOpen, as `tools/server-status.ps1` does. If it is, also one started from a checkout, only the page opens. If it is something else, the launcher says so and stops nothing.

**Quitting.** The server has no window. The page shows a QUIT button when `/api/version` says `packaged` (`web/js/quit.js`, `crates/server/src/quit.rs`). `POST /api/quit` answers 409 with what is running unless `force` is true, and the page then asks a second time. A save being written is finished first. A Mac lets the user move or remove the app while it runs, and the page goes with it: `/` then answers with a small page out of the program itself that holds QUIT, because opening the app again only leads back to the running server. A checkout's server refuses `/api/quit`.

**Updating.** The Windows setup and uninstaller look for a mark the running server holds and ask the user to quit GTOpen; they never end it. On a Mac, replacing the app while it runs leaves the old server running until QUIT. Its page and its version number are those of the new files, so `/api/version` says `replaced` and the header asks for a restart, also when the server level is the same.

## What is in a package

The server, the launcher, the page (`web/` without `web/research/`), `CHANGELOG.md`, the guides in `docs/*.md`, all shipped nets, the equity table, the realization fit and the archetypes, `LICENSE.txt` and the notices of the software compiled in. The Mac image is about 100 MB, nearly all of it the nets.

`build.py` copies only files that are in Git, so the ready-made charts (`cache/rangelab/`) and `saves/` cannot get in, and it stops if a finished package holds a folder of that name or the path of a folder on the building computer. `research/` stays out, so the research pages under `/research/` answer 404 in an installed GTOpen.

## Processors

A checkout is built for the processor it is built on (`.cargo/config.toml`). A package replaces that:

| | Built for | Runs on |
| --- | --- | --- |
| Mac | `apple-m1` | every Apple silicon Mac |
| Windows, `gto-server.exe` | `x86-64-v3` (AVX2, FMA, BMI2) | Intel from 2013, AMD from 2015; some low-cost Pentium and Celeron chips do not have it |
| Windows, `gto-server-older-pc.exe` | `x86-64` | every 64-bit PC |

The Windows launcher is itself built for every 64-bit PC. It asks the processor for each instruction set of `x86-64-v3` and starts the server that fits, so no PC ends with an illegal instruction.

What that costs: on an M1 Max nothing. The server built for `apple-m1` and the one built with `target-cpu=native` have the same machine code, byte for byte (Rust 1.100.1, December 2026). Newer Apple chips have not been measured. On Windows only the baseline has a number: [AGENTS.md](../AGENTS.md#build--run--test) gives the bench flop on a 5950X at 37.0 s built for every 64-bit PC and 30.6 s built natively. How close `x86-64-v3` comes to native has not been measured.

## The GPU of a Mac

The Mac's server has the `metal` feature, as `start.sh` builds it: the Preflop Lab and flops and turns with two or three players solve on the Mac's own GPU ([metal.md](metal.md)). The kernels are in the program as text, and macOS compiles them when the first solve needs them, so nothing else is in the app. That part needs macOS 13. The app itself starts from macOS 11 on; before 13 the processor solves everything.

## NVIDIA cards on Windows

Both Windows servers have the `gpu` feature. With an NVIDIA card they solve on it.

What a card runs (the `.cu` files) has to be compiled. A checkout does that on the user's computer, with NVIDIA's runtime compiler (nvrtc), which the user installs. A package brings the result along instead, in `cache/card-programs/`, so a player needs the card's driver and nothing else, and no file of NVIDIA's is in the setup. The files hold PTX, a text that the driver turns into the card's own code the first time it is used. nvrtc makes the same text on a player's computer, so both ways end in the same code.

`build.py` fetches two versions of nvrtc from PyPI (pinned, with their checksums) and has the server it just built write the files (`gto-server --write-card-programs`):

| File | Compiler | For | Driver on Windows |
| --- | --- | --- | --- |
| `compute_61-*.ptx` | 12.4 | GTX 10 series | 551.61 (February 2024) or newer |
| `compute_75-*.ptx` | 12.4 | GTX 16, RTX 20, 30 and 40 series | the same |
| `compute_120-*.ptx` | 12.8 | RTX 50 series and newer | any that knows the card |

- A card takes the newest file that is not newer than itself (`crates/solver/src/gpu/programs.rs`). Newer cards need no new file.
- The compiler's version decides which drivers can read the text. For these kernels 12.4 writes the same text as 12.6 and 12.9 apart from its header, and the same for every card from the GTX 16 to the RTX 40 series (all ten kernels compared in December 2026). The one difference is in four lines of the three-player kernel, where the older compiler adds a number with `red` and the newer ones with `atom`, which also hands back the old value that nothing reads.
- The name of a file holds a number made of the kernel's text, so a file that does not belong to the program is never used.
- **A new `.cu` file, or a new way to put one together,** has to be in `texts()` (`gpu/programs.rs`) or, for the Preflop Lab, in `kernel_texts()` (`preflop/gpu.rs`). A forgotten one still works in a checkout; in a package the solves that need it go to the processor. A unit test finds a forgotten file, and `SOLVER_NVRTC=0` runs the tests on a card with nothing but the files:

```sh
target/release/gto-server --write-card-programs cache/card-programs 61 75 120
SOLVER_NVRTC=0 cargo test --release --features gpu -p solver --test gpu --test preflop_gpu -- --test-threads=1
```

The files need nvrtc, but no card, so GitHub's machines can make them. They also work in a checkout on a computer without nvrtc.

## AMD cards on Windows

Both Windows servers have the `rocm` feature too, and use the card that is there ([amd-cards.md](amd-cards.md)). Nothing for it is in the setup: AMD's graphics driver brings the runtime and the compiler, which makes the card's own code out of the same `.cu` files the first time a solve needs them, and keeps it. With both cards in one computer the NVIDIA card solves.

## Build one

```sh
python3 tools/package/build.py                      # on an Apple silicon Mac
python3 tools/package/smoke.py /path/to/GTOpen.app  # try a copy of it
```

```powershell
python tools\package\build.py                       # on Windows, with Inno Setup 6
```

The result is in `target/package/`. The smoke test uses an empty home folder and a spare port, so it does not touch a GTOpen that is running. It solves, saves and loads, quits during a solve, moves the app while it runs (on a Mac), and checks that the program's folder did not change. `cargo test --release -p launcher` tries the launcher alone, with a stand-in for the server. For tests the launcher reads `PORT`, `GTOPEN_DATA` (another data folder) and `GTOPEN_NO_BROWSER=1`.

A package that is given out must come from the official Rust toolchain, which holds the notices of the Rust standard library. Homebrew's does not; `build.py` says so, and stops for it on GitHub.

## Release

1. The newest entry of `CHANGELOG.md` is the version.
2. Run the **Packages** workflow by hand on that commit and try both files.
3. Push the tag, for example `v1.72.0`. The workflow stops if the tag is not that version. It builds both files again and puts them in a **draft** release with their checksums.
4. Look at the draft and publish it. Until then nobody else sees it.

The files carry no paid signature. The Mac app has an ad-hoc one, which Apple silicon needs to start a program at all, and no secret is involved.

GTOpen does not look for new versions. A check would have to ask GitHub each time, which is the maintainer's choice. The version link in the top bar opens the change log on GitHub, where a newer version shows, and its tip names the releases page.
