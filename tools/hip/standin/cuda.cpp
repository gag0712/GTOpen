// A stand-in for NVIDIA's driver and NVRTC, the twin of hip.cpp: the same
// kernels on the CPU, behind the calls cudarc makes. With STANDIN_LOG it writes
// down every one, which shows whether a change of the shared host code changed
// what an NVIDIA card is asked. See README.md.
#include "engine.h"
using namespace standin;

struct Stream {
    int id;
    bool recording = false;
    std::vector<Launch> launches;
    std::vector<std::pair<int, std::vector<uint64_t>>> order;  // 0 launch, 1 copy, 2 set
};
struct Graph { Stream work; };
static thread_local void* current = nullptr;
static int streams = 0, graphs = 0;
static char context;

API int cuGetErrorName(int, const char** s) { *s = "STANDIN_ERROR"; return 0; }
API int cuGetErrorString(int, const char** s) { *s = "a call of the stand-in failed"; return 0; }
API int cuInit(unsigned) { return 0; }
API int cuDeviceGetCount(int* n) { *n = 1; return 0; }
API int cuDeviceGet(int* d, int) { *d = 0; return 0; }
API int cuDeviceGetName(char* name, int len, int) { snprintf(name, len, "Stand-in RTX"); return 0; }
API int cuDeviceGetAttribute(int* v, int which, int)
{
    // compute capability 12.0, memory pools
    *v = which == 75 ? 12 : which == 76 ? 0 : 1;
    return 0;
}
API int cuDevicePrimaryCtxRetain(void** c, int) { GUARD; log("context"); *c = &context; return 0; }
API int cuDevicePrimaryCtxRelease_v2(int) { return 0; }
API int cuCtxGetCurrent(void** c) { *c = current; return 0; }
API int cuCtxSetCurrent(void* c) { current = c; return 0; }
API int cuMemGetInfo_v2(size_t* f, size_t* t) { GUARD; *t = capacity(); *f = *t - used; return 0; }

API int cuStreamCreate(void** s, unsigned flags)
{
    GUARD;
    *s = new Stream{++streams};
    log("stream " + std::to_string(flags));
    return 0;
}
API int cuStreamDestroy_v2(void*) { return 0; }
API int cuStreamSynchronize(void*) { GUARD; log("synchronize"); return 0; }

static int allocate(uint64_t* p, size_t n)
{
    *p = (uint64_t)take(n);
    log("malloc " + std::to_string(n) + " = " + where(*p));
    return *p || !n ? 0 : 2;  // (cudarc asks for empty buffers)
}
API int cuMemAlloc_v2(uint64_t* p, size_t n) { GUARD; return allocate(p, n); }
API int cuMemAllocAsync(uint64_t* p, size_t n, void*) { GUARD; return allocate(p, n); }
API int cuMemFree_v2(uint64_t p) { GUARD; log("free " + where(p)); return !p || give(p) ? 0 : 1; }
API int cuMemFreeAsync(uint64_t p, void*) { return cuMemFree_v2(p); }
API int cuMemHostAlloc(void** p, size_t n, unsigned flags)
{
    GUARD;
    log("host " + std::to_string(n) + " " + std::to_string(flags));
    return posix_memalign(p, 4096, n) ? 2 : 0;
}
API int cuMemFreeHost(void* p) { GUARD; log("host free"); free(p); return 0; }

static uint64_t bytes_digest(const void* p, size_t n)
{
    uint64_t h = 1469598103934665603ull;
    for (size_t i = 0; i < n; i++) h = (h ^ ((const unsigned char*)p)[i]) * 1099511628211ull;
    return h;
}
API int cuMemcpyHtoDAsync_v2(uint64_t to, const void* from, size_t n, void*)
{
    GUARD;
    log("up " + where(to, n) + " " + std::to_string(n) + " " + std::to_string(bytes_digest(from, n)));
    memcpy((void*)to, from, n);
    return 0;
}
API int cuMemcpyDtoHAsync_v2(void* to, uint64_t from, size_t n, void*)
{
    GUARD;
    log("down " + where(from, n) + " " + std::to_string(n) + " " +
        std::to_string(bytes_digest((void*)from, n)));
    memcpy(to, (void*)from, n);
    return 0;
}
API int cuMemcpyDtoDAsync_v2(uint64_t to, uint64_t from, size_t n, void* s)
{
    GUARD;
    auto* stream = (Stream*)s;
    log(std::string(stream->recording ? "record " : "") + "copy " + where(to, n) + " " +
        where(from, n) + " " + std::to_string(n));
    if (stream->recording) stream->order.push_back({1, {to, from, n}});
    else memmove((void*)to, (void*)from, n);
    return 0;
}
API int cuMemsetD8Async(uint64_t p, unsigned char v, size_t n, void* s)
{
    GUARD;
    auto* stream = (Stream*)s;
    log(std::string(stream->recording ? "record " : "") + "set " + where(p, n) + " " +
        std::to_string(n));
    if (stream->recording) stream->order.push_back({2, {p, v, n}});
    else memset((void*)p, v, n);
    return 0;
}
API int cuModuleLoadData(void** m, const void* image)
{
    GUARD;
    log("module");
    *m = dlopen((const char*)image, RTLD_NOW | RTLD_LOCAL);
    return *m ? 0 : 200;
}
API int cuModuleUnload(void*) { return 0; }
API int cuModuleGetFunction(void** f, void* m, const char* name)
{
    GUARD;
    log(std::string("function ") + name);
    *f = kernel(m, name);
    return *f ? 0 : 500;
}
API int cuFuncGetAttribute(int* v, int, void*) { *v = 0; return 0; }
API int cuLaunchKernel(void* f, unsigned gx, unsigned gy, unsigned gz, unsigned bx, unsigned by,
                       unsigned bz, unsigned shared, void* s, void** arguments, void** extra)
{
    GUARD;
    if (extra || shared > 48 * 1024 || !gx) return 1;
    unsigned grid[] = {gx, gy, gz}, block[] = {bx, by, bz};
    Launch l((Kernel*)f, grid, block, shared, arguments);
    auto* stream = (Stream*)s;
    log((stream->recording ? "record " : "") + l.line());
    if (stream->recording) {
        stream->launches.push_back(l);
        stream->order.push_back({0, {stream->launches.size() - 1}});
    } else {
        l.run();
    }
    return 0;
}

API int cuStreamBeginCapture_v2(void* s, int mode)
{
    GUARD;
    auto* stream = (Stream*)s;
    log("capture " + std::to_string(mode));
    stream->recording = true;
    stream->launches.clear();
    stream->order.clear();
    return 0;
}
API int cuStreamEndCapture(void* s, void** g)
{
    GUARD;
    auto* stream = (Stream*)s;
    stream->recording = false;
    *g = new Graph{*stream};
    log("captured " + std::to_string(stream->order.size()));
    return 0;
}
API int cuGraphInstantiateWithFlags(void** e, void* g, unsigned flags)
{
    GUARD;
    log("graph " + std::to_string(flags));
    *e = g;
    return 0;
}
API int cuGraphInstantiate_v2(void** e, void* g, void*, void*, void*) { *e = g; return 0; }
API int cuGraphInstantiate(void** e, void* g, unsigned flags) { return cuGraphInstantiateWithFlags(e, g, flags); }
API int cuGraphLaunch(void* e, void*)
{
    GUARD;
    auto& w = ((Graph*)e)->work;
    log("graph launch " + std::to_string(w.order.size()));
    for (auto& [kind, v] : w.order) {
        if (kind == 0) w.launches[v[0]].run();
        else if (kind == 1) memmove((void*)v[0], (void*)v[1], v[2]);
        else memset((void*)v[0], (int)v[1], v[2]);
    }
    return 0;
}
API int cuGraphDestroy(void*) { return 0; }
API int cuGraphExecDestroy(void*) { return 0; }

// ---- NVRTC (a copy of the library of its own: its log goes to stderr)
struct Program { std::string source, log, path; };
API int nvrtcCreateProgram(void** p, const char* source, const char*, int, const char* const*, const char* const*)
{
    *p = new Program{source, "", ""};
    return 0;
}
API int nvrtcCompileProgram(void* p, int n, const char* const* options)
{
    auto* program = (Program*)p;
    std::string with;
    for (int i = 0; i < n; i++) with += std::string(" ") + options[i];
    fprintf(stderr, "nvrtc %s%s\n", digest(program->source).c_str(), with.c_str());
    program->path = compile(program->source, true, program->log);
    return program->path.empty() ? 6 : 0;
}
API int nvrtcGetProgramLogSize(void* p, size_t* n) { *n = ((Program*)p)->log.size() + 1; return 0; }
API int nvrtcGetProgramLog(void* p, char* to) { strcpy(to, ((Program*)p)->log.c_str()); return 0; }
API int nvrtcGetPTXSize(void* p, size_t* n) { *n = ((Program*)p)->path.size() + 1; return 0; }
API int nvrtcGetPTX(void* p, char* to) { strcpy(to, ((Program*)p)->path.c_str()); return 0; }
API int nvrtcDestroyProgram(void** p) { delete (Program*)*p; *p = nullptr; return 0; }
