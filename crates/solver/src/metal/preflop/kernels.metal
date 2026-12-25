// Preflop CFR over the 169 hand classes for Apple GPUs. The arithmetic is that
// of the processor's engine (preflop/mod.rs, multiway.rs, removal.rs); keep the
// two in step. The layout is preflop/plan.rs beside this file.
//
// One pass of a seat: its pots are priced (heads_up, product, deck_N), leaves
// turns the prices into values, up_sum and up_own carry them to the root and
// update the seat's strategy, down and masses give the seat its new reaches.
//
// Most kernels run one thread for each class of each entry of a work list.

#include <metal_stdlib>
using namespace metal;

#define NC 169u
#define NONE 0xFFFFFFFFu
#define FOLDED 0x80000000u
#define FOLD_WIN 1
#define LEARNS 0
#define SUMS 1
#define FORCED 2

struct Node {
    uint off, kids, forced, slot, pots;
    ushort live;
    uchar actor, actions;
    uchar kind, source, frozen, pot_count;
    float chips;
};
struct Item {
    uint node, pot;
    float weight;
};
struct Leaf {
    uint node, corr;
    float cost;
};

// Field for field `Tables` in metal/preflop/mod.rs.
struct Tables {
    device const Node* nodes;
    device const uint* sources;
    device const uint* kid_slots;
    device const uint* lists;
    device const Item* items;
    device const Leaf* leaves;
    device const float* pot_amounts;
    device const uint* pot_masks;
    device const float* forced;
    device const float* model; // three tables of 169 x 169, opponent's class first
    device const float* plain;
    device const float* even;
    device const float* deals;
    device const float* base;
    device const uint4* order;
    device const ushort4* places;
    device const float* corrections;
    device float* reach;
    device float* mass;
    device float* ranks;
    device float* regrets;
    device float* sums;
    device float* values;
    device float* roots;
    float low, high; // limits of the calibrated realization
    uint seats;
    uint blockers;
};

struct Args {
    uint first, count; // entries of a work list
    uint p;            // the traverser
    uint mode;         // down: 1 = average strategies; up_own: see there; heads_up: Realization
    uint add;          // pots: 1 = not the terminal's first
    float pos, neg, sums; // discounts
};

#define EACH                                                          \
    constant Tables& t [[buffer(0)]], constant Args& g [[buffer(1)]], \
    uint i [[thread_position_in_grid]]

// Entry e of the list and class h; the last threadgroup has threads to spare.
#define ENTRY                      \
    if (i >= g.count * NC) return; \
    const uint e = g.first + i / NC, h = i % NC;

// Actions side by side for the usual numbers of them. f<N>(.., number)
#define BY_ACTIONS(n, f, ...)              \
    switch (n) {                           \
    case 2: f<2>(__VA_ARGS__, 2); break;   \
    case 3: f<3>(__VA_ARGS__, 3); break;   \
    case 4: f<4>(__VA_ARGS__, 4); break;   \
    case 5: f<5>(__VA_ARGS__, 5); break;   \
    default: f<MOST>(__VA_ARGS__, n);      \
    }
#define MOST 32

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
    const float r = t.reach[t.sources[id * t.seats + n.actor] * NC + h];
    device float* to = t.reach + (t.seats + n.kids) * NC + h;
    for (uint a = 0; a < na; a++) to[a * NC] = r * s[a];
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

// The chance that the other seats hold hands that come this far, for class h
// of seat p: with blockers each range less the hands p's own cards rule out.
inline float chance(constant Tables& t, device const uint* src, uint p, uint h)
{
    const uint hi = h / 13, lo = h % 13;
    const float combos = hi == lo ? 6.f : hi > lo ? 4.f : 12.f;
    float c = 1.f;
    for (uint q = 0; q < t.seats; q++) {
        if (q == p) continue;
        const uint b = src[q];
        float m = t.mass[b];
        if (t.blockers) {
            device const float* r = t.ranks + b * 13;
            m = m - r[hi] - r[lo] + t.reach[b * NC + h] / combos;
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
    const uint q = ctz(t.pot_masks[item.pot] & ~(1u << g.p));
    device const float* r = t.reach + src[q] * NC;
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
    const float pot = t.pot_amounts[item.pot];
    float won = 0.f;
    if (all > 0.f) {
        eq /= all;
        if (g.mode == 2)
            won = pot * (eq + blend * (placed / all - eq));
        else if (g.mode == 1)
            won = t.nodes[item.node].chips * eq * clamp(t.base[h] * item.weight, t.low, t.high);
        else
            won = min(pot * eq * item.weight, pot);
    }
    pay(t, g, item.node, h, won);
}

// The chances against each opponent multiplied: side pots of one or two
// players, and pots of more in games from before the coupled deck.
kernel void product(EACH)
{
    ENTRY
    const Item item = t.items[e];
    device const uint* src = t.sources + item.node * t.seats;
    if (dead(t, src, g.p)) return;
    uint others = t.pot_masks[item.pot] & ~(1u << g.p);
    device const float* table = (popcount(others) == 1 ? t.even : t.plain) + h;
    float share = 1.f;
    for (; others; others &= others - 1) {
        const uint b = src[ctz(others)];
        device const float* r = t.reach + b * NC;
        float sum = 0.f;
        for (uint j = 0; j < NC; j++) sum += r[j] * table[j * NC];
        share *= sum / t.mass[b];
    }
    const float pot = t.pot_amounts[item.pot];
    pay(t, g, item.node, h, min(pot * share * item.weight, pot));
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

// Five to eight opponents. One that is not there has the factor 1.
struct Eight {
    float4 a, b;
};

inline Eight operator+(Eight x, Eight y) { return {x.a + y.a, x.b + y.b}; }
inline float2 pick(float2 x, float2 y, bool c) { return select(x, y, c); }
inline float3 pick(float3 x, float3 y, bool c) { return select(x, y, c); }
inline float4 pick(float4 x, float4 y, bool c) { return select(x, y, c); }
inline Eight pick(Eight x, Eight y, bool c) { return {select(x.a, y.a, c), select(x.b, y.b, c)}; }
inline float first(float2 x) { return x.x; }
inline float first(float3 x) { return x.x; }
inline float first(float4 x) { return x.x; }
inline float first(Eight x) { return x.a.x; }

// Opponent q's weight on a class, zero for the others.
template <typename V> inline V only(int q, float x);
template <> inline float2 only<float2>(int q, float x) { return x * float2(q == 0, q == 1); }
template <> inline float3 only<float3>(int q, float x) { return x * float3(q == 0, q == 1, q == 2); }
template <> inline float4 only<float4>(int q, float x) { return x * float4(q == 0, q == 1, q == 2, q == 3); }
template <> inline Eight only<Eight>(int q, float x)
{
    return {x * float4(q == 0, q == 1, q == 2, q == 3), x * float4(q == 4, q == 5, q == 6, q == 7)};
}
// What lies below the weakest class: nothing, or the 1 of a missing opponent.
template <typename V> inline V bottom(int opponents) { return only<V>(0, 0.f); }
template <> inline Eight bottom<Eight>(int n) { return {float4(0.f), float4(0.f, n < 6, n < 7, n < 8)}; }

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
inline float at_point(Eight l, Eight u, float s)
{
    const float4 p = (l.a + s * (u.a - l.a)) * (l.b + s * (u.b - l.b));
    return (p.x * p.y) * (p.z * p.w);
}
template <int O> inline float share(Eight l, Eight u)
{
    float sum = 0.f;
    if (O <= 5)
        for (uint k = 0; k < 3; k++) sum += W3[k] * at_point(l, u, T3[k]);
    else if (O <= 7)
        for (uint k = 0; k < 4; k++) sum += W4[k] * at_point(l, u, T4[k]);
    else
        for (uint k = 0; k < 5; k++) sum += W5[k] * at_point(l, u, T5[k]);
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
        V x = only<V>(0, 0.f);
        uint others = t.pot_masks[item.pot] & ~(1u << g.p);
        for (int q = 0; q < O && tid < NC; q++, others &= others - 1) {
            const uint block = src[ctz(others)];
            x = x + only<V>(q, t.reach[block * NC + tid] / t.mass[block]);
        }
        w[tid] = x;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    const uint from = part * 7, to = part + 1 == PARTS ? 43 : from + 7;
    float won = 0.f;
    for (uint batch = 0; batch < 32; batch++) {
        device const uint4* order = t.order + batch * 43 * 32 + lane;
        // this part's weight, and that up to where its last group ends
        V run = only<V>(0, 0.f), closed = only<V>(0, -1.f);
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
        V upto = bottom<V>(O), below = upto;
        for (uint k = 0; k < part; k++) {
            const V c = closed_of[k * 32 + lane];
            below = pick(below, upto + c, first(c) >= 0.f);
            upto = upto + sum_of[k * 32 + lane];
        }
        for (uint k = from; k < to; k++) {
            const uint4 e = order[k * 32];
            const V w0 = w[e.x & 0xff], w1 = w[e.y & 0xff], w2 = w[e.z & 0xff], w3 = w[e.w & 0xff];
            const uint4 at = e >> 16;
            const bool4 end = bool4(e & 0x100);
            upto = upto + w0; if (end.x) shares[at.x] = share<O>(below, upto); below = pick(below, upto, end.x);
            upto = upto + w1; if (end.y) shares[at.y] = share<O>(below, upto); below = pick(below, upto, end.y);
            upto = upto + w2; if (end.z) shares[at.z] = share<O>(below, upto); below = pick(below, upto, end.z);
            upto = upto + w3; if (end.w) shares[at.w] = share<O>(below, upto); below = pick(below, upto, end.w);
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
    if (h < NC) pay(t, g, item.node, h, t.pot_amounts[item.pot] * (won / 1024.f));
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
DECK(deck_5, Eight, 5)
DECK(deck_6, Eight, 6)
DECK(deck_7, Eight, 7)
DECK(deck_8, Eight, 8)

// ---- Values ----

// The terminals: what the seat wins less what it has put in, times the chance
// of coming here. Pots have left what they pay in the value's place.
kernel void leaves(EACH)
{
    ENTRY
    const Leaf leaf = t.leaves[e];
    const Node n = t.nodes[leaf.node];
    device float& v = t.values[n.slot * NC + h];
    const float c = chance(t, t.sources + leaf.node * t.seats, g.p, h);
    float won = 0.f;
    if (n.kind == FOLD_WIN)
        won = t.pot_masks[n.pots] >> g.p & 1 ? t.pot_amounts[n.pots] : 0.f;
    else if (n.live >> g.p & 1)
        won = v;
    if (leaf.corr != NONE) won += n.chips * t.corrections[leaf.corr * NC + h];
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
inline void own(constant Tables& t, constant Args& g, uint id, uint h, uint na)
{
    const Node n = t.nodes[id];
    float v[N];
    for (uint a = 0; a < na; a++) {
        const uint slot = t.kid_slots[n.kids + a];
        v[a] = slot & FOLDED ? -n.chips * chance(t, t.sources + id * t.seats, g.p, h)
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
            const float r = t.reach[t.sources[id * t.seats + g.p] * NC + h];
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
// response, 3 best response where the seat learns.
kernel void up_own(EACH)
{
    ENTRY
    const uint id = t.lists[e];
    BY_ACTIONS(t.nodes[id].actions, own, t, g, id, h)
}

kernel void discount(EACH)
{
    ENTRY
    const Node n = t.nodes[t.lists[e]];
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
