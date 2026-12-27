// Preflop CFR over the 169 hand classes for Apple GPUs. The arithmetic is that
// of the processor's engine (preflop/mod.rs, multiway.rs, removal.rs, icm.rs);
// keep the two in step. The layout is plan.rs beside this file.
//
// One pass of a seat: its pots are priced (heads_up, product, deck_N, exact;
// before them prizes and after them split in a game with payouts or a side
// game), leaves turns the
// prices into values, up_sum and up_own carry them to the root and update the
// seat's strategy, down and masses give the seat its new reaches.
//
// Most kernels run one thread for each class of each entry of a work list.

#include <metal_stdlib>
using namespace metal;

#define NC 169u
#define NONE 0xFFFFFFFFu
#define FOLDED 0x80000000u
#define LEARNS 0
#define SUMS 1
#define FORCED 2

struct Node {
    uint off, kids, forced, slot, mine;
    float paid;
    uchar actor, actions, source, frozen;
};
struct Item {
    uint node, mask;
    float weight, amount;
};
struct Leaf {
    uint node, slot, corr;
    float cost, chips;
};
struct Term {
    uint node, live;
    uint2 pots, ends, all_in_pots, all_in_ends; // first, count
    float weight;
    uint single;
};
struct Prize {
    uint term, leaf, items;
    float commit, pot, split;
    uint odds;
    float gross, share_of;
};

// Field for field `Tables` in metal/preflop/mod.rs.
struct Tables {
    device const Node* nodes;
    device const Node* read_nodes; // with a trust dial: the seats as they were read
    device const uint* sources;
    device const uint* kid_slots;
    device const uint* lists;
    device Item* items; // (prizes writes the amounts, and what the leaves cost)
    device Leaf* leaves;
    device const Term* terms;
    device const Prize* prizes;
    device const uint* prize_items;
    device const uint* masks;
    device const uint* winners;
    device const float* changes;
    device const float* forced;
    device const float* model; // three tables of 169 x 169, opponent's class first
    device const float* plain;
    device const float* even;
    device const float* ties;
    device const float* deals;
    device const float* base;
    device const uint4* order;
    device const ushort4* places;
    device const uint* pairs;     // the table for three players (ThreeTables in plan.rs)
    device const float4* jointly;
    device const float4* dealt;
    device float* corrections; // (nets.metal writes them)
    device const float* reads; // their reaches, laid out like the learners' arenas
    device float* reach;
    device float* mass;
    device float* ranks;
    device float* matchups; // of each reach block, by `even`; then the rows by `ties`
    device const uint* tie_rows; // which of those a reach block has, if any
    device float* regrets;
    device float* sums;
    device float* values;
    device float* roots;
    // The leaf nets' (nets.metal): the flops they price, all weights, what the
    // payouts make of each flop, the payout net's inputs for the cards of each
    // class, and working space.
    device const struct Flop* flops;
    device const float* weights;
    device const float* stakes;
    device const float4* cards;
    device float* rows;
    float low, high; // limits of the calibrated realization
    uint seats;
    uint blockers;
    uint blocks;   // reach blocks that others see
    float trust;   // how likely a seat is the player it was read as
    uint arena;    // where the learners' arenas start, behind the game's own
};

struct Args {
    uint first, count; // entries of a work list
    uint p;            // the traverser
    uint mode;         // down: 1 = average strategies; up_own, discount: see there; heads_up: Realization;
                       // matchups: 1 = by `ties`
    uint add;          // pots: 1 = not the terminal's first
    float pos, neg, sums; // discounts
    uint batch, batches;  // deck: the first run of 32 particles and how many of them, round the end
    // The leaf nets': the first flop of the batch, where the rows a step reads
    // and writes start and how long they are, and where its weights start.
    uint start, from, to, weights, inputs, outputs;
};

#define EACH                                                          \
    constant Tables& t [[buffer(0)]], constant Args& g [[buffer(1)]], \
    uint i [[thread_position_in_grid]]

// Entry e of the list and class h; the last threadgroup has threads to spare.
#define ENTRY                      \
    if (i >= g.count * NC) return; \
    const uint e = g.first + i / NC, h = i % NC;

// Actions side by side for the usual numbers of them. f<N>(.., number)
// (mod.rs defines MOST, from MOST_CHOICES in plan.rs.)
#define BY_ACTIONS(n, f, ...)              \
    switch (n) {                           \
    case 2: f<2>(__VA_ARGS__, 2); break;   \
    case 3: f<3>(__VA_ARGS__, 3); break;   \
    case 4: f<4>(__VA_ARGS__, 4); break;   \
    case 5: f<5>(__VA_ARGS__, 5); break;   \
    default: f<MOST>(__VA_ARGS__, n);      \
    }

// What a node's seat plays with class h.
template <uint N>
inline void strategy(constant Tables& t, Node n, uint h, bool average, thread float* s, uint na)
{
    if (n.source == FORCED) {
        device const float* f = t.forced + n.forced + h;
        for (uint a = 0; a < na; a++) s[a] = f[a * NC];
        return;
    }
    const bool sums = average || n.source == SUMS;
    device const float* from = (sums ? t.sums : t.regrets) + n.off + h;
    float total = 0.f;
    for (uint a = 0; a < na; a++) {
        s[a] = max(from[a * NC], 0.f);
        total += s[a];
    }
    const bool some = total > 1e-12f;
    const float even = 1.f / (float)na;
    for (uint a = 0; a < na; a++) s[a] = some ? s[a] / total : even;
}

template <uint N>
inline void reach_on(constant Tables& t, constant Args& g, uint id, uint h, uint na)
{
    const Node n = t.nodes[id];
    float s[N];
    strategy<N>(t, n, h, g.mode, s, na);
    const float r = t.reach[n.mine * NC + h];
    device float* to = t.reach + (t.seats + n.kids) * NC + h;
    if (n.off < t.arena) {
        for (uint a = 0; a < na; a++) to[a * NC] = r * s[a];
        return;
    }
    // A seat under the trust dial (rnr.rs) learns for itself, and the others
    // see that player and the one it was read as mixed.
    const uint at = n.off - t.arena + h;
    device float* mine = t.reach + t.blocks * NC + at;
    for (uint a = 0; a < na; a++) {
        const float own = r * s[a];
        mine[a * NC] = own;
        to[a * NC] = t.trust * t.reads[at + a * NC] + (1.f - t.trust) * own;
    }
}

// Reaches after each action of a list of nodes.
kernel void down(EACH)
{
    ENTRY
    const uint id = t.lists[e];
    BY_ACTIONS(t.nodes[id].actions, reach_on, t, g, id, h)
}

// The weight of whole ranges, one thread each.
kernel void masses(EACH)
{
    if (i >= g.count) return;
    const uint b = t.lists[g.first + i];
    device const packed_float4* r = (device const packed_float4*)(t.reach + b * NC);
    float4 sum = 0.f;
    for (uint k = 0; k < NC / 4; k++) sum += float4(r[k]);
    t.mass[b] = (sum.x + sum.y) + (sum.z + sum.w) + t.reach[b * NC + NC - 1];
}

// The part of a range that holds one given card of each rank: a quarter of
// the rank's row and column in the grid of classes (removal.rs).
kernel void ranks(EACH)
{
    if (i >= g.count * 13) return;
    const uint b = t.lists[g.first + i / 13], rank = i % 13;
    device const float* r = t.reach + b * NC;
    float sum = 0.f;
    for (uint k = 0; k < 13; k++) sum += r[rank * 13 + k] + r[k * 13 + rank];
    t.ranks[b * 13 + rank] = 0.25f * sum;
}

// How many hands a class has.
inline float combos(uint h)
{
    const uint hi = h / 13, lo = h % 13;
    return hi == lo ? 6.f : hi > lo ? 4.f : 12.f;
}

// The chance that the other seats hold hands that come this far, for class h
// of seat p: with blockers each range less the hands p's own cards rule out.
inline float chance(constant Tables& t, device const uint* src, uint p, uint h)
{
    const uint hi = h / 13, lo = h % 13;
    const float hands = combos(h);
    float c = 1.f;
    for (uint q = 0; q < t.seats; q++) {
        if (q == p) continue;
        const uint b = src[q];
        float m = t.mass[b];
        if (t.blockers) {
            device const float* r = t.ranks + b * 13;
            m = m - r[hi] - r[lo] + t.reach[b * NC + h] / hands;
            m = max(0.f, (1326.f / 1225.f) * m);
        }
        c *= m;
    }
    return c;
}

// Whether another seat never comes this far: then nothing here counts.
inline bool dead(constant Tables& t, device const uint* src, uint p)
{
    for (uint q = 0; q < t.seats; q++)
        if (q != p && !(t.mass[src[q]] > 0.f)) return true;
    return false;
}

inline void pay(constant Tables& t, constant Args& g, uint node, uint h, float won)
{
    device float& v = t.values[t.nodes[node].slot * NC + h];
    v = g.add ? v + won : won;
}

// The only pot of two players. g.mode: how equity becomes a share of the pot,
// 0 weighted, 1 calibrated, 2 balanced (plain_terminal_value and
// removal_heads_up on the processor).
kernel void heads_up(EACH)
{
    ENTRY
    const Item item = t.items[e];
    device const uint* src = t.sources + item.node * t.seats;
    if (dead(t, src, g.p)) return;
    device const float* r = t.reach + src[ctz(item.mask & ~(1u << g.p))] * NC;
    device const float* raw = t.model + h;
    device const float* rel = raw + (item.weight < 1.f ? 1 : 2) * NC * NC;
    const float blend = g.mode == 2 ? min(abs(item.weight - 1.f) / 0.08f, 1.f) : 0.f;
    float all = 0.f, eq = 0.f, placed = 0.f;
    for (uint j = 0; j < NC; j++) {
        float x = r[j];
        if (t.blockers) x *= t.deals[j * NC + h];
        all += x;
        eq += x * raw[j * NC];
        if (blend > 0.f) placed += x * rel[j * NC];
    }
    float won = 0.f;
    if (all > 0.f) {
        eq /= all;
        if (g.mode == 2)
            won = eq + blend * (placed / all - eq);
        else if (g.mode == 1)
            won = eq * clamp(t.base[h] * item.weight, t.low, t.high);
        else
            won = min(eq * item.weight, 1.f);
    }
    pay(t, g, item.node, h, item.amount * won);
}

// The chances against each opponent multiplied: side pots of one or two
// players, and pots of more in games from before the coupled deck.
kernel void product(EACH)
{
    ENTRY
    const Item item = t.items[e];
    device const uint* src = t.sources + item.node * t.seats;
    if (dead(t, src, g.p)) return;
    uint others = item.mask & ~(1u << g.p);
    device const float* table = (popcount(others) == 1 ? t.even : t.plain) + h;
    float share = 1.f;
    for (; others; others &= others - 1) {
        const uint b = src[ctz(others)];
        device const float* r = t.reach + b * NC;
        float sum = 0.f;
        for (uint j = 0; j < NC; j++) sum += r[j] * table[j * NC];
        share *= sum / t.mass[b];
    }
    pay(t, g, item.node, h, item.amount * min(share * item.weight, 1.f));
}

// Two players all in: what the chance of a split adds (icm_add_split).
kernel void split(EACH)
{
    ENTRY
    const Item item = t.items[e];
    device const uint* src = t.sources + item.node * t.seats;
    if (dead(t, src, g.p)) return;
    device const float* r = t.reach + src[ctz(item.mask & ~(1u << g.p))] * NC;
    float all = 0.f, tied = 0.f;
    for (uint j = 0; j < NC; j++) {
        float x = r[j];
        if (t.blockers) x *= t.deals[j * NC + h];
        all += x;
        tied += x * t.ties[j * NC + h];
    }
    pay(t, g, item.node, h, all > 0.f ? item.amount * (tied / all) : 0.f);
}

// ---- The coupled deck: pots of three to nine players ----
//
// In each of 1,024 particles the classes have an order. With an opponent's
// weight l below a class and u up to it with its ties, the class's share of
// the pot is the integral over s from 0 to 1 of the product of l + s (u - l)
// over the opponents: a Gauss rule of as many points as its degree needs.
//
// A lane has a particle, a threadgroup 32 of them at a time. Its six
// simdgroups each take a part of the places: first they add up their parts,
// then each works out the shares of its classes with what lies below. After
// that a lane has a class and adds up its shares.

#define PARTS 6

// Five to eight opponents: four, and the rest.
template <typename B> struct Wide {
    float4 a;
    B b;
};

template <typename B> inline Wide<B> operator+(Wide<B> x, Wide<B> y) { return {x.a + y.a, x.b + y.b}; }
inline float2 pick(float2 x, float2 y, bool c) { return select(x, y, c); }
inline float3 pick(float3 x, float3 y, bool c) { return select(x, y, c); }
inline float4 pick(float4 x, float4 y, bool c) { return select(x, y, c); }
template <typename B> inline Wide<B> pick(Wide<B> x, Wide<B> y, bool c) { return {select(x.a, y.a, c), select(x.b, y.b, c)}; }
inline void fill(thread float2& v, float x) { v = x; }
inline void fill(thread float3& v, float x) { v = x; }
inline void fill(thread float4& v, float x) { v = x; }
template <typename B> inline void fill(thread Wide<B>& v, float x) { v.a = x; v.b = x; }
inline float first(float2 x) { return x.x; }
inline float first(float3 x) { return x.x; }
inline float first(float4 x) { return x.x; }
template <typename B> inline float first(Wide<B> x) { return x.a.x; }
inline float times(float x) { return x; }
inline float times(float2 x) { return x.x * x.y; }
inline float times(float3 x) { return x.x * x.y * x.z; }
inline float times(float4 x) { return (x.x * x.y) * (x.z * x.w); }

constant float2 T2 = float2(0.211324865405187f, 0.788675134594813f);
constant float3 T3 = float3(0.112701665379258f, 0.5f, 0.887298334620742f);
constant float3 W3 = float3(0.277777777777778f, 0.444444444444444f, 0.277777777777778f);
constant float4 T4 = float4(0.069431844202974f, 0.330009478207572f, 0.669990521792428f, 0.930568155797026f);
constant float4 W4 = float4(0.173927422568727f, 0.326072577431273f, 0.326072577431273f, 0.173927422568727f);
constant float T5[5] = {0.046910077030668f, 0.230765344947158f, 0.5f, 0.769234655052842f, 0.953089922969332f};
constant float W5[5] = {0.118463442528095f, 0.239314335249683f, 0.284444444444444f, 0.239314335249683f, 0.118463442528095f};

template <int O> inline float share(float2 l, float2 u)
{
    const float2 s = l + u, d = u - l;
    return 0.25f * s.x * s.y + (1.f / 12.f) * d.x * d.y;
}
template <int O> inline float share(float3 l, float3 u)
{
    const float3 d = u - l;
    const float2 p = (l.x + T2 * d.x) * (l.y + T2 * d.y) * (l.z + T2 * d.z);
    return 0.5f * (p.x + p.y);
}
template <int O> inline float share(float4 l, float4 u)
{
    const float4 d = u - l;
    const float3 p = (l.x + T3 * d.x) * (l.y + T3 * d.y) * (l.z + T3 * d.z) * (l.w + T3 * d.w);
    return dot(W3, p);
}
template <int O, typename B> inline float share(Wide<B> l, Wide<B> u)
{
    const float4 a = u.a - l.a;
    const B b = u.b - l.b;
    const uint points = O <= 5 ? 3 : O <= 7 ? 4 : 5;
    float sum = 0.f;
    for (uint k = 0; k < points; k++) {
        const float t = points == 3 ? T3[k] : points == 4 ? T4[k] : T5[k];
        const float weight = points == 3 ? W3[k] : points == 4 ? W4[k] : W5[k];
        sum += weight * (times(l.a + t * a) * times(l.b + t * b));
    }
    return sum;
}

template <typename V, int O>
inline void deck(constant Tables& t, constant Args& g, uint b, uint tid, uint part, uint lane,
    threadgroup V* w, threadgroup float* shares, threadgroup V* sum_of, threadgroup V* closed_of)
{
    const Item item = t.items[g.first + b];
    device const uint* src = t.sources + item.node * t.seats;
    if (dead(t, src, g.p)) return;
    // each class's weights side by side; class 169 stands for an empty place
    if (tid <= NC) {
        threadgroup float* to = (threadgroup float*)(w + tid);
        uint others = item.mask & ~(1u << g.p);
        for (int q = 0; q < O; q++, others &= others - 1) {
            const uint block = src[ctz(others)];
            to[q] = tid < NC ? t.reach[block * NC + tid] / t.mass[block] : 0.f;
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    const V none = w[NC];
    const uint from = part * 7, to = part + 1 == PARTS ? 43 : from + 7;
    float won = 0.f;
    for (uint n = 0; n < g.batches; n++) {
        const uint batch = (g.batch + n) % 32;
        device const uint4* order = t.order + batch * 43 * 32 + lane;
        // this part's weight, and that up to where its last group ends
        V run = none, closed;
        fill(closed, -1.f);
        for (uint k = from; k < to; k++) {
            const uint4 e = order[k * 32];
            const V w0 = w[e.x & 0xff], w1 = w[e.y & 0xff], w2 = w[e.z & 0xff], w3 = w[e.w & 0xff];
            const bool4 end = bool4(e & 0x100);
            run = run + w0; closed = pick(closed, run, end.x);
            run = run + w1; closed = pick(closed, run, end.y);
            run = run + w2; closed = pick(closed, run, end.z);
            run = run + w3; closed = pick(closed, run, end.w);
        }
        sum_of[part * 32 + lane] = run;
        closed_of[part * 32 + lane] = closed;
        threadgroup_barrier(mem_flags::mem_threadgroup);
        V upto = none, below = none;
        for (uint k = 0; k < part; k++) {
            const V c = closed_of[k * 32 + lane];
            below = pick(below, upto + c, first(c) >= 0.f);
            upto = upto + sum_of[k * 32 + lane];
        }
        // A class before its group's end stores a share too: the one at the
        // end writes over it, and storing always is faster than a branch.
        for (uint k = from; k < to; k++) {
            const uint4 e = order[k * 32];
            const V w0 = w[e.x & 0xff], w1 = w[e.y & 0xff], w2 = w[e.z & 0xff], w3 = w[e.w & 0xff];
            const uint4 at = e >> 16;
            const bool4 end = bool4(e & 0x100);
            upto = upto + w0; shares[at.x] = share<O>(below, upto); below = pick(below, upto, end.x);
            upto = upto + w1; shares[at.y] = share<O>(below, upto); below = pick(below, upto, end.y);
            upto = upto + w2; shares[at.z] = share<O>(below, upto); below = pick(below, upto, end.z);
            upto = upto + w3; shares[at.w] = share<O>(below, upto); below = pick(below, upto, end.w);
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
        device const ushort4* place = t.places + (batch * PARTS + part) * 8 * 32 + lane;
        float sum = 0.f;
        for (uint k = 0; k < 8; k++) {
            const ushort4 at = place[k * 32];
            sum += (shares[at.x] + shares[at.y]) + (shares[at.z] + shares[at.w]);
        }
        won += sum;
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    const uint h = part * 32 + lane;
    if (h < NC) pay(t, g, item.node, h, item.amount * (won / float(32 * g.batches)));
}

#define DECK(name, V, O)                                                         \
    kernel void name(constant Tables& t [[buffer(0)]],                           \
        constant Args& g [[buffer(1)]],                                          \
        uint b [[threadgroup_position_in_grid]],                                 \
        uint tid [[thread_position_in_threadgroup]],                             \
        uint part [[simdgroup_index_in_threadgroup]],                            \
        uint lane [[thread_index_in_simdgroup]],                                 \
        threadgroup V* w [[threadgroup(0)]],                                     \
        threadgroup float* shares [[threadgroup(1)]],                            \
        threadgroup V* sum_of [[threadgroup(2)]],                                \
        threadgroup V* closed_of [[threadgroup(3)]])                             \
    {                                                                            \
        deck<V, O>(t, g, b, tid, part, lane, w, shares, sum_of, closed_of);      \
    }
DECK(deck_2, float2, 2)
DECK(deck_3, float3, 3)
DECK(deck_4, float4, 4)
DECK(deck_5, Wide<float>, 5)
DECK(deck_6, Wide<float2>, 6)
DECK(deck_7, Wide<float3>, 7)
DECK(deck_8, Wide<float4>, 8)

// ---- Pots of three by the table that deals all hands from one deck ----
//
// A class's share is the sum over the opponents' pairs of classes of the pair's
// weight * jointly[class][pair], as a part of the same sum of dealt. The table
// (three_way.rs) does not tell the opponents apart, so a pair stands for both
// ways to have it. A threadgroup prices 16 pots with every number it reads: it
// works out the weights of 128 pairs at a time, then a thread for each class
// and four of the pots adds them up.

#define PAIRS 14464 // 169 * 170 / 2 and some empty ones
#define PART 128

kernel void exact(constant Tables& t [[buffer(0)]],
    constant Args& g [[buffer(1)]],
    uint group [[threadgroup_position_in_grid]],
    uint tid [[thread_position_in_threadgroup]],
    uint threads [[threads_per_threadgroup]],
    threadgroup float4* first [[threadgroup(0)]],
    threadgroup float4* second [[threadgroup(1)]],
    threadgroup float4* weights [[threadgroup(2)]])
{
    // the opponents' ranges, the pots side by side
    for (uint i = tid; i < 32 * NC; i += threads) {
        const uint k = i % 16, at = min(group * 16 + k, g.count - 1), h = i / 32;
        const Item item = t.items[g.first + at];
        const uint others = item.mask & ~(1u << g.p);
        const uint b = t.sources[item.node * t.seats + ctz(i & 16 ? others & (others - 1) : others)];
        ((threadgroup float*)(i & 16 ? second : first))[h * 16 + k] = t.reach[b * NC + h] / max(t.mass[b], 1e-30f);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    const uint h = min(tid / 4, NC - 1), q = tid % 4;
    device const float4* jointly = t.jointly + h * (PAIRS / 4);
    device const float4* dealt = t.dealt + h * (PAIRS / 4);
    float4 won = 0.f, all = 0.f;
    for (uint from = 0; from < PAIRS; from += PART) {
        for (uint i = tid; i < PART * 4; i += threads) {
            const uint pair = t.pairs[from + i / 4], a = (pair & 0xff) * 4 + i % 4, b = (pair >> 8) * 4 + i % 4;
            weights[i] = first[a] * second[b] + first[b] * second[a];
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
        for (uint k = 0; k < PART / 4; k++) {
            const float4 s = jointly[from / 4 + k], d = dealt[from / 4 + k];
            threadgroup const float4* w = weights + k * 16 + q;
            won += w[0] * s.x + w[4] * s.y + w[8] * s.z + w[12] * s.w;
            all += w[0] * d.x + w[4] * d.y + w[8] * d.z + w[12] * d.w;
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    if (tid >= 4 * NC) return;
    for (uint i = 0; i < 4; i++) {
        const uint at = group * 16 + q * 4 + i;
        if (at >= g.count) return;
        const Item item = t.items[g.first + at];
        if (dead(t, t.sources + item.node * t.seats, g.p)) continue;
        pay(t, g, item.node, h, item.amount * (all[i] > 0.f ? won[i] / all[i] : 1.f / 3.f));
    }
}

// ---- Prizes ----
//
// With payouts, or a side game on top of the chips, a seat's value is linear
// in its chances of the pots (icm.rs).
// Let V[t] be its mean prize change when pot t is the first it wins, and V[j]
// when it wins none of its j pots: the value is V[j] + the sum over t < j of
// chance[t] (V[t] - V[t+1]). Before a seat's pots are priced this kernel puts
// those differences where the amounts are and -V[j] where the cost is. How the
// other pots fall goes by the other seats' ranges against each other. In a
// flop that may turn into an all-in the all-in's values are blended in. The
// difference of the only pot stands for the pot after rake; what is a share of
// the pot before rake is worth `gross` times that (1 with payouts, where there
// is no rake).

#define SEATS 9

// How a range does against each hand, for four ranges of a list at a time: the
// table is large and read once for all of them.
kernel void matchups(EACH)
{
    ENTRY
    device const uint* b = t.lists + 4 * e;
    device const packed_float4* r0 = (device const packed_float4*)(t.reach + b[0] * NC);
    device const packed_float4* r1 = (device const packed_float4*)(t.reach + b[1] * NC);
    device const packed_float4* r2 = (device const packed_float4*)(t.reach + b[2] * NC);
    device const packed_float4* r3 = (device const packed_float4*)(t.reach + b[3] * NC);
    device const float* table = (g.mode ? t.ties : t.even) + h * NC;
    device const packed_float4* row = (device const packed_float4*)table;
    float4 s = table[NC - 1] * float4(t.reach[b[0] * NC + NC - 1], t.reach[b[1] * NC + NC - 1],
        t.reach[b[2] * NC + NC - 1], t.reach[b[3] * NC + NC - 1]);
    for (uint k = 0; k < NC / 4; k++) {
        const float4 x = float4(row[k]);
        s += float4(dot(x, float4(r0[k])), dot(x, float4(r1[k])), dot(x, float4(r2[k])), dot(x, float4(r3[k])));
    }
    for (uint k = 0; k < 4; k++) {
        const float m = t.mass[b[k]];
        const uint to = g.mode ? t.blocks + t.tie_rows[b[k]] : b[k];
        t.matchups[to * NC + h] = m > 0.f ? s[k] / m : 0.f;
    }
}

// How the range with matchups x does against range y. A lane adds up its part
// of y's hands.
inline float meet(constant Tables& t, uint x, uint y, uint lane)
{
    float s = 0.f;
    for (uint h = lane; h < NC; h += 32) s += t.reach[y * NC + h] * t.matchups[x * NC + h];
    return simd_sum(s) / t.mass[y];
}

// The chance that seat w has the best hand of those in `set`: its chances
// against each multiplied, as a part of everybody's (icm_range_odds).
inline float best_of(threadgroup const float* odds, uint set, uint w)
{
    float all = 0.f, mine = 0.f;
    for (uint a = set; a; a &= a - 1) {
        const uint q = ctz(a);
        float v = 1.f;
        for (uint x = set & ~(1u << q); x; x &= x - 1) v *= odds[q * SEATS + ctz(x)];
        all += v;
        if (q == w) mine = v;
    }
    return all > 0.f ? mine / all : 1.f / (float)popcount(set);
}

// V[first] over the ways the pots can fall, for a seat with j pots (icm_v).
inline float mean_change(constant Tables& t, threadgroup const float* odds, uint p, uint2 pots, uint2 ends,
    uint first, uint j)
{
    device const uint* masks = t.masks + pots.x;
    const uint me = 1u << p;
    float sum = 0.f, all = 0.f;
    for (uint way = ends.x; way < ends.x + ends.y; way++) {
        const uint winners = t.winners[way];
        float chance = 1.f;
        for (uint k = 0; k < pots.y && chance > 0.f; k++) {
            const uint mask = masks[k], w = winners >> (4 * k) & 15;
            const uint before = k ? winners >> (4 * (k - 1)) & 15 : 0;
            if (k && mask >> before & 1) { // who won the bigger pot wins this one
                if (w != before) chance = 0.f;
                continue;
            }
            uint set = mask;
            if (mask & me) {
                if (k == first) {
                    if (w != p) chance = 0.f;
                    continue;
                }
                // (it has won a bigger pot already: this way does not happen)
                set = first == j ? mask & ~me : k < first ? mask & ~masks[first] & ~me : 0;
            }
            if (!(set >> w & 1))
                chance = 0.f;
            else if (popcount(set) > 1)
                chance *= best_of(odds, set, w);
        }
        if (chance > 0.f) {
            sum += chance * t.changes[way * t.seats + p];
            all += chance;
        }
    }
    return all > 0.f ? sum / all : 0.f;
}

// One simdgroup for each prize of seat g.p.
kernel void prizes(constant Tables& t [[buffer(0)]],
    constant Args& g [[buffer(1)]],
    uint b [[threadgroup_position_in_grid]],
    uint lane [[thread_position_in_threadgroup]],
    threadgroup float* odds [[threadgroup(0)]],
    threadgroup float* worth [[threadgroup(1)]])
{
    const Prize prize = t.prizes[g.first + b];
    const Term term = t.terms[prize.term];
    device const uint* src = t.sources + term.node * t.seats;
    const uint me = 1u << g.p, others = term.live & ~me;
    float tied = 0.f;
    if (popcount(others) > 1) {
        const bool asks = prize.odds;
        if ((asks || prize.split != 0.f) && dead(t, src, g.p)) return;
        // how often each of them beats each; where that changes nothing for the
        // seat, any chances do
        for (uint a = others; a; a &= a - 1) {
            const uint x = ctz(a);
            for (uint c = a & (a - 1); c; c &= c - 1) {
                const uint y = ctz(c);
                const float s = asks ? meet(t, src[x], src[y], lane) : 0.5f;
                if (lane == 0) {
                    odds[x * SEATS + y] = s;
                    odds[y * SEATS + x] = 1.f - s;
                }
            }
        }
        if (prize.split != 0.f)
            tied = meet(t, t.blocks + t.tie_rows[src[ctz(others)]], src[ctz(others & (others - 1))], lane);
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    // its pots, here and in the all-in: a lane for each V
    uint j = 0, k = 0;
    while (j < term.pots.y && t.masks[term.pots.x + j] & me) j++;
    while (k < term.all_in_pots.y && t.masks[term.all_in_pots.x + k] & me) k++;
    if (lane <= j)
        worth[lane] = mean_change(t, odds, g.p, term.pots, term.ends, lane, j);
    else if (term.all_in_pots.y && lane >= 30)
        worth[lane - 20] = mean_change(t, odds, g.p, term.all_in_pots, term.all_in_ends, lane == 30 ? 0 : k, k);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (lane) return;

    float base = worth[j ? 1 : 0], slope = j ? worth[0] - worth[1] : 0.f;
    if (term.all_in_pots.y) {
        const float win = worth[10], lose = worth[11];
        base = mix(base, k ? lose + prize.commit * (win - lose) : win, term.weight);
        slope = k ? mix(slope, prize.pot * (win - lose), term.weight) : slope;
    }
    device Leaf& leaf = t.leaves[prize.leaf];
    if (j == 0) { // it has folded
        leaf.cost = -(base + tied * prize.split);
    } else if (term.single) {
        leaf.cost = -base;
        slope = max(slope, 0.f);
        leaf.chips = slope * prize.gross;
        t.items[t.prize_items[prize.items]].amount = slope * prize.share_of;
    } else {
        leaf.cost = -worth[j];
        for (uint n = 0; n < j; n++) t.items[t.prize_items[prize.items + n]].amount = worth[n] - worth[n + 1];
    }
}

// ---- Values ----

// The terminals: what the seat wins less what it has put in, times the chance
// of coming here. Pots have left what they pay in the value's place.
kernel void leaves(EACH)
{
    ENTRY
    const Leaf leaf = t.leaves[e];
    device float& v = t.values[(leaf.slot & ~FOLDED) * NC + h];
    const float c = chance(t, t.sources + leaf.node * t.seats, g.p, h);
    float won = leaf.slot & FOLDED ? 0.f : v;
    if (leaf.corr != NONE) won += leaf.chips * t.corrections[leaf.corr * NC + h];
    v = c > 0.f ? c * (won - leaf.cost) : 0.f;
}

// Where another seat acts, its strategy is in its reaches.
kernel void up_sum(EACH)
{
    ENTRY
    const Node n = t.nodes[t.lists[e]];
    float sum = 0.f;
    for (uint a = 0; a < n.actions; a++)
        sum += t.values[(t.kid_slots[n.kids + a] & ~FOLDED) * NC + h];
    t.values[n.slot * NC + h] = sum;
}

template <uint N>
inline void own(constant Tables& t, constant Args& g, uint id, Node n, uint h, uint na)
{
    float v[N];
    for (uint a = 0; a < na; a++) {
        const uint slot = t.kid_slots[n.kids + a];
        v[a] = slot & FOLDED ? -n.paid * chance(t, t.sources + id * t.seats, g.p, h)
                             : t.values[slot * NC + h];
    }
    float out;
    if (g.mode == 2 || (g.mode == 3 && n.source == LEARNS)) {
        out = v[0];
        for (uint a = 1; a < na; a++) out = max(out, v[a]);
    } else {
        float s[N];
        strategy<N>(t, n, h, g.mode, s, na);
        out = 0.f;
        for (uint a = 0; a < na; a++) out += s[a] * v[a];
        if (g.mode == 0 && n.source == LEARNS) {
            const float r = t.reach[n.mine * NC + h];
            device float* regrets = t.regrets + n.off + h;
            device float* sums = t.sums + n.off + h;
            for (uint a = 0; a < na; a++) {
                regrets[a * NC] += v[a] - out;
                sums[a * NC] += r * s[a];
            }
        }
    }
    t.values[n.slot * NC + h] = out;
}

// Where the traverser acts. g.mode: 0 learns, 1 plays the averages, 2 best
// response, 3 best response where the seat learns, 4 plays as it was read.
kernel void up_own(EACH)
{
    ENTRY
    const uint id = t.lists[e];
    const Node n = (g.mode == 4 ? t.read_nodes : t.nodes)[id];
    BY_ACTIONS(n.actions, own, t, g, id, n, h)
}

// g.mode 1: the game's own arenas for every seat, those that were read too.
kernel void discount(EACH)
{
    ENTRY
    const Node n = (g.mode ? t.read_nodes : t.nodes)[t.lists[e]];
    for (uint a = 0; a < n.actions; a++) {
        const uint at = n.off + a * NC + h;
        const float r = t.regrets[at];
        t.regrets[at] = r * (r > 0.f ? g.pos : g.neg);
        if (!n.frozen) t.sums[at] *= g.sums;
    }
}

// The root's values, kept until the evaluation of every seat is done.
kernel void root(EACH)
{
    if (i < NC) t.roots[g.first * NC + i] = t.values[i];
}
