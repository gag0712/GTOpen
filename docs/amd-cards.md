# GTOpen on an AMD card

GTOpen solves on AMD graphics cards: spots after the flop with two, three or four
players, those of reports, My Hands and SOLVE CLOSER among them, and Preflop Lab
games. On Windows the card's driver is all it needs, on [Linux](#on-linux) AMD's
ROCm. Start GTOpen as the [README](../README.md#get-started) says; it finds the
card by itself. In a computer with an NVIDIA card too, that one solves.

**One card has been tried so far**, a Radeon RX 9070 XT (16 GB) on Windows 11
with the driver of December 2026. What the card runs also compiles for every
other Radeon from the RX 5000 series on, with the compiler in AMD's newest driver
and with the older one in its drivers for the RX 5000 and 6000 series. The RX
9070 XT gets everything right with either of them. (Four players were compiled for
the others with clang only, which AMD's compiler is made from.) So the other cards may
work too, and GTOpen finds out by itself (see
[below](#how-gtopen-knows-the-card-is-right)). On Linux this version is untried.
The original GTOpen passed [the check](#the-check) there on an RX 9070, and on
Windows on an RX 6800 XT, an RX 6800 and an RX 5700 XT too
([issue 483](https://github.com/MatthewPDingle/GTOpen/issues/483)).

## How fast it is

The RX 9070 XT, in a PC with a Ryzen 7 9800X3D:

| | On the card | For comparison |
| --- | --- | --- |
| Two players, a flop of 1.35 million nodes (`bench_spot.json`) | 50 ms a round, 0.3% of the pot after 8 seconds | RTX 3090 about 52 ms, the PC's processor 0.26 s |
| Three players, a turn (`bench/multiway/turn_srp.json`) | 13 ms a round | |
| Three players, a flop that takes 7.8 GB on the card | 0.27 s a round | RTX 5090 0.35 s with GTOpen 1.60, which has become about a third faster there since |
| Four players, a turn with 100 hands each | 3.1 seconds for 20 rounds | the PC's processor 6.1 seconds, most likely beside a game |
| Preflop Lab, six players, 145,590 spots | 25 ms a round | |

The rows with three players are from December 2026. That part of the program was
rewritten in January 2027. It passes every test on this card, but these times are
from before.

A three-player flop too big for the card is solved in parts, in numbers that take
less room.

## On Linux

GTOpen needs AMD's ROCm there. `./start.sh` finds it where AMD or your Linux
installs it. If yours is somewhere else, for example unpacked from an archive, name
its folder, the one that has `lib` in it:

```sh
HIP_PATH=/folder/of/rocm ./start.sh
```

`ROCM_PATH` does as well. If you see "building CPU-only", it was not found. Without
`start.sh`, set `LD_LIBRARY_PATH` to that `lib` folder instead: ROCm's libraries need
one another, and Linux does not always look for them there by itself. It was tried
with ROCm 7.1 and 7.2.

## What solves on the card

The same as on an NVIDIA card. These go to the processor:

- A spot or game that does not fit the card's memory in any of the smaller
  forms GTOpen has. SOLVE says so before it starts.
- Four players, where the processor is done first: every river, small trees, and
  in cash games wide ranges when it has more than six cores. **Solve on** in Setup
  says otherwise.
- Everything, when the only AMD graphics are a small unit inside the processor.
  It would be slower than the processor itself, so GTOpen works as in a computer
  without a graphics card.

## When other programs use the card

A game, a video or an AI program can hold much of the card's memory. On Windows
GTOpen asks how much, and solves in what they leave: in smaller parts, or in
numbers that take less room. That costs little. With half of the card taken, a
two-player flop of the size above went on at the same speed.

What they hold also lies all over the card, so there can be plenty of room but no
large gap. Windows wants each block of memory in one gap, and puts one that finds
none into the computer's own memory without a word, where the card works ten times
slower. GTOpen notices and makes such a block of small pieces, one for each gap.

If even the smallest form does not fit beside them, GTOpen takes the memory all
the same. Windows then moves something into the computer's own memory, and the
solve can take many times as long. It helps to close the other program before
SOLVE.

## How GTOpen knows the card is right

The first time a solve wants the card, GTOpen gives it a few small spots or
games and compares with what the processor finds. If the card gets one wrong,
the processor solves instead. The line under **SOLVE** says what solves, and why
if it is not the card. In the Preflop Lab the lines about the size of the game say
it before a solve, and a mark, `CPU`, after one that the card did not do: the
mouse on it shows the reason.

So the first solve after every start of GTOpen begins a little later. The very
first one ever takes longest: the driver then compiles the programs for your
card. It keeps them.

A graphics driver can also crash the program that uses it. So whatever is new, a
card, a driver or a version of GTOpen, is first tried by a second GTOpen in the
background that you do not see. If that one crashes, yours goes on with the
processor, and what you have not saved yet is still there.

## If the card is not used

The reason stands under SOLVE (see above). The likely ones:

- **"AMD's compiler for the card's programs (amd_comgr) is not on this
  computer."** The driver is too old. Install the newest one from AMD's website.
- **"this AMD card failed GTOpen's own check and is not used".** The card got a
  spot wrong. Please [tell us](https://github.com/MatthewPDingle/GTOpen/issues),
  with the check below.
- **"AMD's graphics driver crashed"**, or **"did not answer when GTOpen tried the
  card"**, or **"cannot compile GTOpen's programs for this card".** The newest
  driver from AMD's website may do better. GTOpen tries again after every start.
- **No word of a card, with GTOpen from the source code.** The launcher builds it
  without the AMD part when it does not find the driver (`amdhip64_7.dll`, or
  `amdhip64_6.dll` in the ones for older cards). Install the newest one. On Linux
  it did not find ROCm: see [above](#on-linux).

A report says above its table how many boards the processor solved, and why. My
Hands leaves such hands out if you tick **GPU only**, and says why there too.

After a new driver, wait for saves to finish, then stop `gto-server.exe` or
`gto-server-older-pc.exe` in Windows' Task Manager and start GTOpen again.

## The check

It looks at everything one by one and says what works. The installed app does not
have it. In the folder with the [source code](../README.md#get-started), in
PowerShell:

```powershell
cmd /c "cargo run --release -p solver --features rocm --bin solve-cli -- hip-check 2>&1" | Tee-Object hip-check.log
```

On Linux:

```sh
cargo run --release -p solver --features rocm --bin solve-cli -- hip-check 2>&1 | tee hip-check.log
```

It shows the libraries and the card, compiles the programs, runs small tests on
the card and solves small spots on both the processor and the card: seventeen
with two players, fourteen with three, thirteen with four, and 27 Preflop Lab
games. It also measures how fast the card is. The RX 9070 XT needs about a minute
the first time and half of one after that. Near the end, `engines:` says for each of
the four whether it works, and the last line
is `RESULT: PASS` or `RESULT: FAIL` with a reason. The screen may stutter while
it runs. Lines such as `preflop gpu: …` are notes of the engines.

If you have another AMD card, `hip-check.log` tells us whether GTOpen works on
it, also when all is well: please attach it to an
[issue](https://github.com/MatthewPDingle/GTOpen/issues). It contains the name of
the card, versions and folder names (which can include your Windows user name),
nothing else about you.

The tests, for more:

```powershell
cmd /c "cargo test --release -p solver --features rocm --test hip --test hip_apart --test gpu --test gpu_fit --test gpu_rnr --test first_pass --test preflop_gpu --test preflop_gpu_rnr --no-fail-fast -- --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests.log
cmd /c "cargo test --release -p solver --features rocm --lib multiway -- --ignored --skip write_the_first_small_save --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests-three.log
cmd /c "cargo test --release -p solver --features rocm --lib multiway4::gpu -- --test-threads=1 --nocapture 2>&1" | Tee-Object hip-tests-four.log
```

## If the screen goes black for a moment

Windows restarts a graphics driver that does not answer for about two seconds,
and what the card was solving is lost. GTOpen sends the card its work in short
pieces to stay well below that: the longest on the RX 9070 XT was 0.1 seconds,
and 0.5 while another program kept the card busy. It never happened there, but
that PC allows its driver 20 seconds, so the usual two have not been tried.

If it happens, GTOpen notices that the card no longer answers, says so and solves
on with the processor. Save, stop GTOpen and start it again to use the card. And
please tell us in an [issue](https://github.com/MatthewPDingle/GTOpen/issues),
with the log of the check.
