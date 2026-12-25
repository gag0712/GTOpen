#!/bin/sh
# Compile the AMD kernels without a card or an AMD SDK: AMD's own HIP headers
# and any clang that has the amdgcn target. A check for people who change the
# kernels (gpu, multiway, preflop) or hip/*; GTOpen itself compiles them with
# hipRTC at run time.
#
#   tools/hip/compile_kernels.sh <hip include dir> <hipamd include dir> [arch]
#
# Both folders are in github.com/ROCm/rocm-systems (tag rocm-7.2.0):
# projects/hip/include and projects/clr/hipamd/include. They need a
# hip/hip_version.h, which this script writes for itself.
#
# Some kernels are put together by the program, so a test of the solver writes
# down every text it would compile. TEXTS=<folder> takes them from there.
set -eu
hip=$1
amd=$2
arch=${3:-gfx1201}
clang=${CLANG:-clang}
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${OUT:-$(mktemp -d)}
mkdir -p "$out/inc/hip"
printf '#define HIP_VERSION_MAJOR 7\n#define HIP_VERSION_MINOR 2\n#define HIP_VERSION_PATCH 0\n' \
    > "$out/inc/hip/hip_version.h"
# what hipRTC puts in front of a program (hipamd/src/hiprtc/CMakeLists.txt),
# as far as the kernels use it
{
    echo '#include <hip/hip_runtime.h>'
    for header in device_library_decls hip_assert library_types math_fwd amd_warp_functions amd_device_functions \
        amd_warp_sync_functions amd_hip_unsafe_atomics amd_hip_atomic amd_math_functions; do
        dir=hip/amd_detail
        [ $header = library_types ] && dir=hip
        echo "#include <$dir/$header.h>"
    done
} > "$out/inc/rtc.h"
texts=${TEXTS:-$out/texts}
if [ -z "${TEXTS:-}" ]; then
    mkdir -p "$texts"
    (cd "$root" && KERNELS_TO="$texts" cargo test --quiet --release -p solver --features rocm --lib \
        every_kernel_text_has_kernels)
fi
for file in "$texts"/*.cu; do
    name=$(basename "$file" .cu)
    { cat "$root/crates/solver/src/hip/prelude.h"; echo "#line 1 \"$name.cu\""; cat "$file"; } > "$out/$name.hip"
    # -target: hipRTC on Windows compiles for the MSVC ABI (32-bit long)
    for host in x86_64-pc-windows-msvc x86_64-unknown-linux-gnu; do
        "$clang" -x hip --target=$host -fms-extensions -nogpulib -nogpuinc \
            --cuda-device-only --offload-arch="$arch" -O3 -std=c++17 \
            -D__HIPRTC__ -D__HIPCC_RTC__ -D__HIP_PLATFORM_AMD__ ${EXTRA:-} \
            -include __clang_hip_runtime_wrapper.h -include "$out/inc/rtc.h" -I "$out/inc" -I "$hip" -I "$amd" \
            -S -o "$out/$name.$host.s" "$out/$name.hip"
        echo "$name $arch $host: $(grep -c "\.amdhsa_kernel " "$out/$name.$host.s") kernels," \
            "wave width $(grep '\.wavefront_size:' "$out/$name.$host.s" | sort -u | tr -s ' ')"
    done
done
echo "assembly in $out"
