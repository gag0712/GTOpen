// Put in front of the engines' kernels when hipRTC compiles them for an AMD
// card.
//
// The kernels are written for CUDA and stay as they are. HIP knows nearly
// every name they use (__shared__, blockIdx, __syncthreads, __float_as_uint
// ...); what differs is set right here. CUDA never sees this file.

// HIP's own __shfl_up_sync and __shfl_down_sync only take a 64-bit mask, and
// the kernels pass CUDA's 32-bit one. The mask is not needed: the kernels only
// shuffle with every lane of a 32-wide warp taking part, which is why the host
// refuses a card or a build whose waves are not 32 wide (selftest.cu).
__device__ __forceinline__ float gto_shfl_up(float value, int delta)
{
    return __shfl_up(value, (unsigned int)delta);
}
__device__ __forceinline__ float gto_shfl_down(float value, int delta)
{
    return __shfl_down(value, (unsigned int)delta);
}
#undef __shfl_up_sync
#undef __shfl_down_sync
#define __shfl_up_sync(mask, value, delta) gto_shfl_up((value), (delta))
#define __shfl_down_sync(mask, value, delta) gto_shfl_down((value), (delta))
