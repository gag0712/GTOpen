# GTOpen on an AMD card

GTOpen solves on AMD graphics cards: spots after the flop with two or three
players, and Preflop Lab games. The card's driver is all it needs. Start GTOpen
as the [README](../README.md#get-started) says; it finds the card by itself.

**One card has been tried so far**, a Radeon RX 9070 XT (16 GB) on Windows 11
with the driver of December 2026. What the card runs also compiles for every
other Radeon from the RX 5000 series on, so those may work too, and GTOpen finds
out by itself (see [below](#how-gtopen-knows-the-card-is-right)). On Linux with
AMD's ROCm it is untried.

## How fast it is

The RX 9070 XT, in a PC with a Ryzen 7 9800X3D:

| | On the card | For comparison |
| --- | --- | --- |
| Two players, a flop of 1.35 million nodes (`bench_spot.json`) | 50 ms a round, 0.3% of the pot after 8 seconds | RTX 3090 about 52 ms, the PC's processor 385 ms |
| Three players, a turn (`bench/multiway/turn_srp.json`) | 13 ms a round | |
| Three players, a flop that takes 8.3 GB on the card | 0.29 s a round | RTX 5090 0.35 s with GTOpen 1.60, which has become about a third faster there since |
| Preflop Lab, six players, 145,590 spots | 28 ms a round | |

A three-player flop too big for the card is solved in parts, in numbers that take
less room.

## What solves on the card

The same as on an NVIDIA card. These go to the processor:

- A spot or game that does not fit the card's memory in any of the smaller
  forms GTOpen has. SOLVE says so before it starts.
- Three players with very wide ranges in a tournament with prizes: such a spot
  can need more of the card's fast shared memory than AMD cards have (64 KB for
  a block of threads).
- Everything, when the only AMD graphics are a small unit inside the processor.
  It would be slower than the processor itself.

## When other programs use the card

A game, a video or an AI program can hold much of the card's memory. On Windows
GTOpen asks how much, and solves in what they leave: in smaller parts, or in
numbers that take less room. That costs little. With half of the card taken, a
two-player flop of the size above went on at the same speed.

If even the smallest form does not fit beside them, GTOpen takes the memory all
the same. Windows then moves something into the computer's own memory, and the
solve can take many times as long. It helps to close the other program before
SOLVE.

## How GTOpen knows the card is right

The first time a solve wants the card, GTOpen gives it a few small spots or
games and compares with what the processor finds. If the card gets one wrong,
the processor solves instead. The line under **SOLVE** says what solves, and why
if it is not the card. In the Preflop Lab that is a mark, `GPU` or `CPU`, and
the mouse on it shows the reason.

So the first solve after every start of GTOpen begins a little later. The very
first one ever takes longest: the driver then compiles the programs for your
card. It keeps them.

## If the card is not used

The reason stands under SOLVE (see above). The likely ones:

- **AMD's compiler is not on this computer.** The driver is too old: install the
  newest one from AMD's website and start GTOpen again.
- **The launcher built GTOpen without the AMD part.** It looks for the driver's
  `amdhip64_7.dll`. Install the newest driver and start `GTOpen.cmd` again.
- **The card got a spot wrong.** Please tell us, with the check below.

## The check

It looks at everything one by one and says what works. In the folder with the
source code, in PowerShell:

```powershell
cmd /c "cargo run --release -p solver --features rocm --bin solve-cli -- hip-check 2>&1" | Tee-Object hip-check.log
```

It shows the libraries and the card, compiles the programs, runs small tests on
the card and solves small spots on both the processor and the card: thirteen
with two players, ten with three, and eighteen Preflop Lab games. It also
measures how fast the card is. The RX 9070 XT needs under a minute. Near the
end, `engines:` says for each of the three whether it works, and the last line
is `RESULT: PASS` or `RESULT: FAIL` with a reason. The screen may stutter while
it runs. Lines such as `preflop gpu: …` are notes of the engines.

If you have another AMD card, `hip-check.log` tells us whether GTOpen works on
it, also when all is well. It contains the name of the card, versions and folder
names (which can include your Windows user name), nothing else about you.

The tests, for more:

```powershell
cmd /c "cargo test --release -p solver --features rocm --test hip --test gpu --test gpu_fit --test gpu_rnr --test first_pass --test preflop_gpu --test preflop_gpu_rnr --no-fail-fast -- --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests.log
cmd /c "cargo test --release -p solver --features rocm --lib multiway -- --ignored --skip write_the_first_small_save --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests-three.log
```

## If the screen goes black for a moment

Windows restarts a graphics driver that does not answer for about two seconds,
and what the card was solving is lost. GTOpen sends the card its work in short
pieces to stay well below that: the longest on the RX 9070 XT was 0.1 seconds,
and 0.5 while another program kept the card busy. It never happened there, but
that PC allows its driver 20 seconds, so the usual two have not been tried.
If it happens, send the log of the check as it is.
