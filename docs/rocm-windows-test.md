# Testing GTOpen on an AMD card (Windows)

GTOpen can be built to solve on an AMD card: spots after the flop with two or
three players, and Preflop Lab games. **This has not yet run on a card.** It was
written and checked without one, so this page is for the first test: what to
install, what to run, and what to send back.

What runs where in this version:

| | AMD card |
| --- | --- |
| Two players after the flop: solving, locks, player models, reports, My Hands, WHY | on the card |
| Three players after the flop: solving | on the card |
| Preflop Lab: solving | on the card |

If the card cannot be used, or gives a wrong answer in the check GTOpen does
before the first solve, GTOpen solves on the CPU and says why. With three
players and very wide ranges in a tournament a spot can need more of the card's
fast memory than AMD cards have. The CPU solves those too, and Preflop Lab games
that are too big for the card's memory.

## The AMD HIP SDK is needed

The graphics driver alone is not enough. It brings the part that runs programs
on the card (`amdhip64_7.dll`), but not the part that compiles them
(`hiprtc….dll`). That one comes with AMD's free **HIP SDK for Windows**.
AMD supports it on Windows 11, with the RX 9000 and RX 7000 series
([list](https://rocm.docs.amd.com/projects/install-on-windows/en/latest/reference/system-requirements.html)).
The RX 6000 series is not supported by the current one.

You can do step 1 to 4 before installing it: the check then says that it is
missing, which is worth seeing once.

## 1. Install the tools

Open **PowerShell** (Start, type `powershell`, Enter) and paste these one at a
time. Say yes when Windows asks for permission.

```powershell
winget install --id Git.Git -e
winget install --id Rustlang.Rustup -e
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The last one is Microsoft's C++ compiler, a download of several GB.
**Close PowerShell and open it again** so that it finds the new programs. Then:

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo --version
```

The second line should print a version number.

## 2. Get GTOpen

```powershell
cd $HOME
git clone -c core.longpaths=true --filter=blob:none --sparse --branch rocm-preflop https://github.com/gag0712/GTOpen GTOpen-amd
cd GTOpen-amd
git sparse-checkout set --no-cone '/*' '!/research/' '!/web/research/' '/research/ignition-reraise/examples.json' '/research/preflop-evolution/conditional-hu-20260919/subtree.json' '/research/preflop-evolution/behavior/pass3/evidence-metadata.json'
```

Take them as they are. A plain `git clone` stops on Windows with "Filename too
long": some research records have very long names. These lines leave the
records out, except three that GTOpen or its tests read, which also saves about
6 GB.

If you have closed PowerShell since, start again with `cd $HOME\GTOpen-amd`.
All commands below are run in this folder.

## 3. Build it

```powershell
cargo build --release -p solver -p server --features rocm
```

It should end with `Finished`. This needs nothing from AMD.

## 4. The check

```powershell
cmd /c "target\release\solve-cli.exe hip-check 2>&1" | Tee-Object hip-check.log
```

It prints what it finds and writes the same to `hip-check.log`. It shows the
libraries and the card, compiles the kernels, runs small tests on the card and
solves small spots on both the CPU and the card: thirteen with two players, ten
with three, and eighteen Preflop Lab games. It also measures how fast the card
is, on a bigger three-player flop and a bigger Lab game. Near the end, `engines:`
says for each of the three whether it works. The last line is `RESULT: PASS` or
`RESULT: FAIL` with a reason. It goes on after a failure, so let it finish. The
screen may stutter while it runs. Lines in between such as `preflop gpu: …` are
notes of the engines.

Without the HIP SDK it ends with
`RESULT: FAIL (AMD's kernel compiler is missing: install the AMD HIP SDK)`.

## 5. Install the HIP SDK

1. Open <https://www.amd.com/en/developer/resources/rocm-hub/hip-sdk.html> and
   download the newest **HIP SDK** for **Windows 11** (7.2 when this was
   written). Accept the license to start the download.
2. Start it. The window lists what it can install, with everything ticked.
   Deselect all, then select only:
   - **HIP SDK Core**
   - **HIP Runtime Compiler** (Full)
3. Leave the **AMD display driver** in that list alone: choose no install
   type for it. Your driver is new enough to have the part GTOpen needs, and
   the bundled one would replace it. Never tick *Factory Reset*.
4. Install, and restart if it asks.

AMD's own guide with pictures:
<https://rocm.docs.amd.com/projects/install-on-windows/en/latest/install/install.html>.

You do not have to change `PATH`: GTOpen looks in
`C:\Program Files\AMD\ROCm`. If you installed it in another folder, set
`$env:HIP_PATH` to the folder that contains `bin` before running GTOpen.

Now run step 4 again. Under `libraries:` there should be a line with
`hiprtc….dll: loaded`. If the check says that no `amd_comgr` was found, run the
installer once more and add **HIP Libraries** (Runtime).

## 6. The tests

```powershell
cmd /c "cargo test --release -p solver --features rocm --test hip --test gpu --test gpu_fit --test gpu_rnr --test first_pass --no-fail-fast -- --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests.log
cmd /c "cargo test --release -p solver --features rocm --lib multiway -- --ignored --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests-three.log
cmd /c "cargo test --release -p solver --features rocm --test preflop_gpu --test preflop_gpu_rnr --no-fail-fast -- --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests-lab.log
cmd /c "cargo test --release -p solver --features rocm --lib preflop::gpu -- --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests-lab-parts.log
```

The second line has the tests for three players, the last two those for the
Preflop Lab. Each group ends with `test result: ok` or `FAILED`.

## 7. How fast it is

For three players and for the Preflop Lab the check of step 4 has measured it:
the lines `speed on a middle-sized flop` and `speed on a middle-sized game` in
`hip-check.log`. An RTX 5090 took about 350 ms a round on the same flop. The Lab
game has not been timed on an NVIDIA card yet. This does it, on a computer that
has one:

```powershell
cargo run --release --features gpu -p solver --example preflop_layouts -- crates/solver/src/hip/check/lab_speed.json
```

`share_round` and `check` in its first line of numbers are the two times, in
seconds.

Both lines of the check also say how long the card was kept busy without a
pause. Windows allows about 2,000 ms, and GTOpen aims for less than 200.

For two players, the same flop on the card and on the CPU, 200 rounds each:

```powershell
$env:SOLVER_GPU = "1"; $env:SOLVER_GPU_MAX_CARDS_PER_GROUP = "auto"
cmd /c "target\release\solve-cli.exe bench_spot.json 200 0.01 2>&1" | Tee-Object bench-card.log
$env:SOLVER_GPU = "0"; Remove-Item Env:SOLVER_GPU_MAX_CARDS_PER_GROUP
cmd /c "target\release\solve-cli.exe bench_spot.json 200 0.01 2>&1" | Tee-Object bench-cpu.log
Remove-Item Env:SOLVER_GPU
```

The `exploitability` after the same number of rounds should be close in the
two; the time is what differs. The CPU run can take a long while and needs
several GB of free memory.

Where the time goes on the card:

```powershell
$env:SOLVER_GPU = "1"; $env:SOLVER_GPU_PROFILE = "1"
cmd /c "target\release\solve-cli.exe bench_spot.json 200 0.01 2>&1" | Tee-Object bench-profile.log
Remove-Item Env:SOLVER_GPU, Env:SOLVER_GPU_PROFILE
```

## 8. The app

```powershell
.\target\release\gto-server.exe
```

Open <http://127.0.0.1:3737> in your browser. The **Preflop Lab** opens first.
The lines above **BUILD GAME** say whether the game fits the card and where it
will solve. Press **SOLVE** and look at the mark under the button: it says `GPU`
or `CPU`, and the mouse on it shows why. The first solve starts later than the
next ones: the kernels are compiled and the card is checked before it.

Then build a two-player spot on the setup page, press solve and look at the line
under the button: it says whether the card or the CPU is solving, and why. Do
the same with a three-player spot (the **Players** switch on that page). Stop the
app with Ctrl+C in PowerShell.

Use this command and not `GTOpen.cmd` for the test: the launcher makes a build
of its own, without the AMD part.

## 9. What to send back

`hip-check.log` first, then the four `hip-tests….log` and the three
`bench-….log` files, all in the `GTOpen-amd` folder. They contain the name of
the card, versions and folder names (which can include your Windows user name),
nothing else about you.

## If something goes wrong

- **The screen goes black for a moment and the check stops or fails.** Windows
  restarts a graphics driver that does not answer for about two seconds. GTOpen
  sends the card its work in short pieces to stay well below that, but how long a
  piece takes on this card is an estimate. The two speed lines of the check are
  the likeliest place. Send the log as it is, and say that this happened and
  whether *Hardware-accelerated GPU scheduling* is on (Settings, System, Display,
  Graphics): Windows handles long work differently with it.
- **`link.exe not found` while building.** The C++ tools of step 1 are missing
  or incomplete. Run that line again.
- **The build cannot write `gto-server.exe`.** The app is still running. Stop
  it first.
- **The check picks the wrong card, or none.** Its `cards:` lines show all it
  found. A small graphics unit inside the processor is not used on purpose.
