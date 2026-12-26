// Put in front of the engines' kernels when hipRTC compiles them for an AMD
// card.
//
// The kernels are written for CUDA and stay as they are. HIP knows nearly
// every name they use (__shared__, blockIdx, __syncthreads, __float_as_uint
// ...); what differs is set right here. CUDA never sees this file.

// HIP's own __shfl_sync and its kin only take a 64-bit mask, and the kernels
// pass CUDA's 32-bit one. The mask is not needed: the kernels only shuffle and
// vote with every lane of a 32-wide warp taking part, which is why the host
// refuses a card or a build whose waves are not 32 wide (selftest.cu).
template <class T>
__device__ __forceinline__ T gto_shfl(T value, int lane) { return __shfl(value, lane); }
template <class T>
__device__ __forceinline__ T gto_shfl_up(T value, int delta) { return __shfl_up(value, (unsigned int)delta); }
template <class T>
__device__ __forceinline__ T gto_shfl_down(T value, int delta) { return __shfl_down(value, (unsigned int)delta); }
template <class T>
__device__ __forceinline__ T gto_shfl_xor(T value, int lanes) { return __shfl_xor(value, lanes); }
#undef __shfl_sync
#undef __shfl_up_sync
#undef __shfl_down_sync
#undef __shfl_xor_sync
#undef __all_sync
#define __shfl_sync(mask, value, lane) gto_shfl((value), (lane))
#define __shfl_up_sync(mask, value, delta) gto_shfl_up((value), (delta))
#define __shfl_down_sync(mask, value, delta) gto_shfl_down((value), (delta))
#define __shfl_xor_sync(mask, value, lanes) gto_shfl_xor((value), (lanes))
#define __all_sync(mask, predicate) __all(predicate)

// HIP 6 has no __syncwarp. The lanes of a wave run in step, so it only has to
// keep the compiler from moving loads and stores past it; these are the lines
// HIP 7 has for it.
__device__ __forceinline__ void gto_syncwarp()
{
    __builtin_amdgcn_fence(__ATOMIC_RELEASE, "wavefront");
    __builtin_amdgcn_wave_barrier();
    __builtin_amdgcn_fence(__ATOMIC_ACQUIRE, "wavefront");
}
#undef __syncwarp
#define __syncwarp() gto_syncwarp()
