// A stand-in for AMD's HIP runtime and hipRTC that runs the kernels on the CPU
// (threads.h). It shows two cards, a processor's small unit first, as a desktop
// Ryzen with a Radeon may. It says nothing about a real card's hardware or
// driver: it checks GTOpen's side of the calls. See README.md.
//
//   STANDIN_FAIL=<call>:<code>[:<n>]   that call (* is every one) fails, always
//                                or once n kernels have run
//   STANDIN_WAVE=64              waves of 64
//   STANDIN_O1=1                 a compiler that fails without -O1
//   STANDIN_MB=<n>               memory of the card
//   STANDIN_SHARED=<n>           KB of shared memory a block can have (64)
//   STANDIN_LOG=<file>           every call, one a line
#include "engine.h"
using namespace standin;

static thread_local int current = 0;
static bool started = false;
static int launches = 0;

static int fail(const char* call)
{
    char name[64];
    int code, after = 0;
    if (sscanf(env("STANDIN_FAIL").c_str(), "%63[^:]:%d:%d", name, &code, &after) < 2) return 0;
    bool this_one = !strcmp(name, "*") || !strcmp(name, call);
    return this_one && launches >= after ? code : 0;
}
#define CALL(name)                          \
    GUARD;                                  \
    if (int code = fail(name)) return code; \
    if (!started && strcmp(name, "hipInit")) return 3;
#define ON_CARD if (current != 1) return 101; /* the wrong card */

API int hipInit(unsigned) { CALL("hipInit") started = true; return 0; }
API int hipRuntimeGetVersion(int* v) { *v = 70253211; return 0; }
API int hipDriverGetVersion(int* v) { *v = 70253211; return 0; }
API const char* hipGetErrorName(int code) { return code == 2 ? "hipErrorOutOfMemory" : "hipErrorStandIn"; }
API const char* hipGetErrorString(int) { return "the stand-in was told to fail"; }
API int hipGetDeviceCount(int* n) { CALL("hipGetDeviceCount") *n = 2; return 0; }
API int hipSetDevice(int d) { CALL("hipSetDevice") current = d; return 0; }
API int hipDeviceGetName(char* name, int len, int d)
{
    snprintf(name, len, "%s", d ? "Stand-in RX 9070 XT" : "Stand-in small unit");
    return 0;
}
API int hipDeviceGetAttribute(int* v, int which, int d)
{
    switch (which) {
    case 16: *v = d == 0; return 0;
    case 56: *v = 1024; return 0;
    case 74: *v = (int)shared_memory("64"); return 0;
    case 87: *v = atoi(env("STANDIN_WAVE", "32").c_str()); return 0;
    case 10015: *v = d ? 64 : 2; return 0;
    }
    return 1;
}
API int hipDeviceTotalMem(size_t* n, int d) { *n = d ? capacity() : 2 * capacity(); return 0; }
API int hipGetDevicePropertiesR0600(void* p, int d)
{
    memset(p, 0, 1472);
    strcpy((char*)p + 1160, d ? "gfx1201" : "gfx1036");
    return 0;
}
API int hipMemGetInfo(size_t* f, size_t* t)
{
    CALL("hipMemGetInfo") ON_CARD
    *t = capacity();
    *f = *t > used ? *t - used : 0;
    return 0;
}
API int hipMalloc(void** p, size_t n)
{
    CALL("hipMalloc") ON_CARD
    *p = take(n);
    log("malloc " + std::to_string(n) + " = " + where((uint64_t)*p));
    return *p ? 0 : 2;
}
API int hipFree(void* p) { CALL("hipFree") log("free " + where((uint64_t)p)); return give((uint64_t)p) ? 0 : 1; }
API int hipHostMalloc(void** p, size_t n, unsigned) { CALL("hipHostMalloc") return posix_memalign(p, 4096, n) ? 2 : 0; }
API int hipHostFree(void* p) { free(p); return 0; }
API int hipMemcpy(void* to, const void* from, size_t n, int kind)
{
    CALL("hipMemcpy") ON_CARD
    std::string line = "copy " + std::to_string(kind) + " " + std::to_string(n);
    if (kind == 1 || kind == 3) line += " to " + where((uint64_t)to, n);
    if (kind == 2 || kind == 3) line += " from " + where((uint64_t)from, n);
    log(line);
    memmove(to, from, n);
    return 0;
}
API int hipMemset(void* p, int v, size_t n)
{
    CALL("hipMemset") ON_CARD
    log("set " + where((uint64_t)p, n) + " " + std::to_string(n));
    memset(p, v, n);
    return 0;
}
API int hipDeviceSynchronize() { CALL("hipDeviceSynchronize") return 0; }
API int hipModuleLoadData(void** m, const void* image)
{
    CALL("hipModuleLoadData") ON_CARD
    *m = dlopen((const char*)image, RTLD_NOW | RTLD_LOCAL);
    return *m ? 0 : 200;
}
// (a kernel started after this takes the program down)
API int hipModuleUnload(void* m)
{
    CALL("hipModuleUnload")
    log("unload");
    return dlclose(m) ? 400 : 0;
}
API int hipModuleGetFunction(void** f, void* m, const char* name)
{
    CALL("hipModuleGetFunction")
    *f = kernel(m, name);
    return *f ? 0 : 500;
}
API int hipFuncGetAttribute(int* v, int which, void*)
{
    CALL("hipFuncGetAttribute")
    if (which != 1) return 1;
    *v = FIXED_SHARED;
    return 0;
}
API int hipModuleLaunchKernel(void* f, unsigned gx, unsigned gy, unsigned gz, unsigned bx,
                              unsigned by, unsigned bz, unsigned shared, void* stream,
                              void** arguments, void** extra)
{
    CALL("hipModuleLaunchKernel") ON_CARD
    if (stream || extra || !gx || !gy || (uint64_t)gx * bx > 0xffffffffull) return 1;
    // HIP looks at what the launch asks for alone. What a card does when that
    // does not fit beside the kernel's fixed arrays, nobody knows.
    if (shared + FIXED_SHARED > shared_memory("64")) {
        fprintf(stderr, "stand-in: %u bytes of shared memory at launch\n", shared);
        abort();
    }
    unsigned grid[] = {gx, gy, gz}, block[] = {bx, by, bz};
    Launch l((Kernel*)f, grid, block, shared, arguments);
    log(l.line());
    l.run();
    launches++;
    return 0;
}

// ---- hipRTC
struct Program { std::string source, log, path; };
API int hiprtcVersion(int* a, int* b) { *a = 9; *b = 0; return 0; }
API const char* hiprtcGetErrorString(int c) { return c == 6 ? "HIPRTC_ERROR_COMPILATION" : "HIPRTC_ERROR"; }
API int hiprtcCreateProgram(void** p, const char* source, const char*, int, const char**, const char**)
{
    *p = new Program{source, "", ""};
    return 0;
}
API int hiprtcCompileProgram(void* p, int n, const char** options)
{
    GUARD;
    if (int code = fail("hiprtcCompileProgram")) return code;
    auto* program = (Program*)p;
    bool less = n == 2 && !strcmp(options[1], "-O1");
    if ((n != 1 && !less) || strcmp(options[0], "--offload-arch=gfx1201")) return 5;
    if (!less && env("STANDIN_O1") == "1") {
        program->log = "stand-in: only with -O1";
        return 6;
    }
    log("compile " + digest(program->source));
    program->path = compile(program->source, false, program->log);
    return program->path.empty() ? 6 : 0;
}
API int hiprtcGetProgramLogSize(void* p, size_t* n) { *n = ((Program*)p)->log.size() + 1; return 0; }
API int hiprtcGetProgramLog(void* p, char* to) { strcpy(to, ((Program*)p)->log.c_str()); return 0; }
API int hiprtcGetCodeSize(void* p, size_t* n) { *n = ((Program*)p)->path.size() + 1; return 0; }
API int hiprtcGetCode(void* p, char* to) { strcpy(to, ((Program*)p)->path.c_str()); return 0; }
API int hiprtcDestroyProgram(void** p) { delete (Program*)*p; *p = nullptr; return 0; }
