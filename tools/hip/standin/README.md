# A card that is not there

Libraries with the names and calls of AMD's (`hip.cpp`) and NVIDIA's
(`cuda.cpp`) that run the real kernels on the CPU of an Apple Silicon Mac. The
kernel text is compiled with clang against `threads.h`, which plays the threads
of a block, shared memory, barriers and shuffles. So the host code of the
engines after the flop runs from end to end without a card.

It shows that the calls fit together, that sizes, arguments and copies are
right (a bad pointer or a copy past the end of a buffer is an error) and that
the results match the CPU's. It says nothing about speed, about AMD's compiler,
or about what a real card or driver does differently. Only `solve-cli
hip-check` on a card shows that (docs/rocm-windows-test.md).

```sh
tools/hip/standin/build.sh /some/folder
export HIP_PATH=/some/folder STANDIN_HEADERS=$PWD/tools/hip/standin
cargo test --release -p solver --features rocm --test hip -- --test-threads=1 --nocapture
```

For the NVIDIA side set `DYLD_LIBRARY_PATH=/some/folder/cuda` instead of
`HIP_PATH`, build with `--features gpu` and start the test program itself:
`cargo` does not pass that variable on.

- `STANDIN_LOG=<file>` writes down every call. Two versions of the host code
  that ask a card for the same things leave the same file.
- `STANDIN_FAIL=<call>:<code>` makes a HIP call fail, `STANDIN_WAVE=64` makes a
  card with wide waves, `STANDIN_MB=<n>` one of another size,
  `STANDIN_SHARED=<KB>` one with more or less shared memory for a block (64 on
  the AMD side, 96 on the NVIDIA side).
- `STANDIN_THREADS=<n>` is the number of cores it uses (3).
- A wide three-player flop takes minutes a round here.
  `gpu_flop_grouped_compressed` and the three-player test of `first_pass` did
  not end within 100 minutes, and `gpu_isomorphism_matches_full_tree` and
  `gpu_small_numbers_only_to_fit` play such flops too. Run a copy with fewer
  rounds, and hold it to a CPU solve of the same rounds in the same storage: 16
  bits are behind full precision at the start.
- The NVIDIA side does nothing until somebody waits for it, and then no more
  than that, so what the host code forgot to wait for is missing. With
  `STANDIN_ORDER=early` the streams that only copy run ahead instead, as far as
  their events allow, so what overwrites something too soon shows too. Run a
  test of copies that go on beside the work (paging) both ways.
