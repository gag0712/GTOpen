use super::*;
use crate::multiway::{
    eval::{folded_cfv, terminal_cfv},
    game::MwSpotConfig,
    tree::{others, MwTreeConfig, KIND_TERM_FOLD, KIND_TERM_SHOWDOWN},
};
use crate::tree::BetSize;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn config(board: &str, stacks: [f64; NP]) -> MwSpotConfig {
    let mut tree = MwTreeConfig::uniform(
        6.0,
        20.0,
        &[BetSize::PotPct(60.0)],
        &[BetSize::PotPct(80.0)],
    );
    tree.stacks = stacks;
    tree.add_allin = true;
    MwSpotConfig {
        board: board.into(),
        ranges: [
            "22+,A2s+,K9s+,QTs+,JTs,T9s,98s,AJo+,KQo".into(),
            "55+,A8s+,KTs+,QTs+,J9s+,T8s+,76s,65s,ATo+,KJo+".into(),
            "88+,ATs+,KJs+,QJs,AQo+:0.5".into(),
        ],
        tree,
        seats: None,
    }
}

/// Every leaf's values with reaches at random, against the CPU's.
fn compare(config: MwSpotConfig) {
    let spot = Arc::new(MwSpot::new(config).unwrap());
    let solver = MwSolver::new(spot.clone(), crate::Storage::F32);
    let hands = HandTables::new(&spot);
    let plan = Plan::new(&spot, true, &HashMap::new(), &hands).unwrap();
    let mut gpu = MwMetalSolver::new(&solver).unwrap();
    let n = by_player(|p| stride(spot.hands[p].len()));
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut worst = HashMap::new();
    for p in 0..NP {
        let (q, r) = others(p);
        for k in [q, r] {
            for row in 0..plan.reach_rows[k] {
                let some = rng.next();
                // SAFETY: nothing is queued.
                let to = unsafe { gpu.work[k].part::<f32>(row * n[k], spot.hands[k].len()) };
                to.fill_with(|| match rng.next() {
                    x if x < 0.3 => 0.0,
                    _ => some * rng.next(),
                });
            }
        }
        // hands the board blocks are in no reach
        for (leaf, (_, dealt)) in plan.leaves[p].iter().zip(&plan.at[p]) {
            for (row, k) in leaf.reach.into_iter().zip([q, r]) {
                let to =
                    unsafe { gpu.work[k].part::<f32>(row as usize * n[k], spot.hands[k].len()) };
                for (w, h) in to.iter_mut().zip(&spot.hands[k]) {
                    if dealt.contains(h.c1) || dealt.contains(h.c2) {
                        *w = 0.0;
                    }
                }
            }
        }
        let mut ops = Ops {
            device: &gpu.device,
            plan: &plan,
            tables: &gpu.tables,
            kernels: Vec::new(),
            made: HashMap::new(),
        };
        let mut list = Vec::new();
        ops.leaves(&mut list, p).unwrap();
        gpu.kernels = ops.kernels;
        let none = Discounts {
            pos: 0.0,
            neg: 0.0,
            strat: 0.0,
        };
        gpu.submit(&list, none, &|| false).unwrap();
        gpu.synchronize().unwrap();
        let values = unsafe { gpu.work[NP].slice::<f32>() };
        for (kind, &(from, count)) in Kind::ALL.iter().zip(&plan.kinds[p]) {
            for batch in &plan.batches[p][from as usize..(from + count) as usize] {
                for i in batch.first..batch.first + batch.count {
                    let (leaf, at) = (&plan.leaves[p][i as usize], &plan.at[p][i as usize]);
                    let node = &spot.tree.nodes[at.0 as usize];
                    let mut reach: [&[f32]; NP] = std::array::from_fn(|k| &spot.weights[k][..]);
                    for (row, k) in leaf.reach.into_iter().zip([q, r]) {
                        let from = row as usize * n[k];
                        let all = unsafe { gpu.work[k].slice::<f32>() };
                        reach[k] = &all[from..from + spot.hands[k].len()];
                    }
                    let mut out = vec![0f32; spot.hands[p].len()];
                    if matches!(node.kind, KIND_TERM_FOLD | KIND_TERM_SHOWDOWN) {
                        terminal_cfv::<f64>(&spot, node, at.1.as_slice(), p, reach, &mut out, None);
                    } else {
                        folded_cfv::<f64>(&spot, node, p, reach, &mut out);
                    }
                    let first = spot.mirrors(p, at.1.as_slice());
                    let sum = |k: usize| reach[k].iter().map(|&w| w as f64).sum::<f64>();
                    let size = sum(q) * sum(r) * node.put.iter().map(|&x| x as f64).sum::<f64>();
                    for (h, &cpu) in out.iter().enumerate() {
                        let first = first.map_or(h, |f| f[h] as usize);
                        let cpu = if first == h { cpu } else { out[first] };
                        let gpu = values[leaf.out as usize * n[p] + h];
                        let off = (gpu - cpu).abs() as f64 / size.max(1e-9);
                        let worst = worst.entry(format!("{kind:?}")).or_insert((0f64, 0));
                        worst.0 = worst.0.max(off);
                        worst.1 += 1;
                        assert!(
                            off < 1e-5,
                            "player {p}, {kind:?}, node {}, hand {h}: {gpu} against {cpu} of {size}",
                            at.0
                        );
                    }
                }
            }
        }
    }
    println!("{worst:?}");
}

#[test]
fn leaves_are_worth_what_the_cpu_says() {
    compare(config("Qs7h2d8c3s", [20.0; NP]));
    compare(config("Qs7h2d8c3s", [20.0, 9.0, 14.0]));
    compare(config("QsJhTd8c", [20.0; NP]));
    compare(config("QsJh7d8c", [5.0, 9.0, 14.0]));
}

/// Rounds on both, then the largest difference of regrets and sums, by the
/// node's largest number.
fn rounds(config: MwSpotConfig, count: u32) {
    let spot = Arc::new(MwSpot::new(config).unwrap());
    let mut cpu = MwSolver::new(spot.clone(), crate::Storage::F32);
    let mut gpu = MwMetalSolver::new(&cpu).unwrap();
    for _ in 0..count {
        cpu.iterate();
        gpu.iterate().unwrap();
    }
    let (evs, gaps) = cpu.exploitability();
    let (gpu_evs, gpu_gaps) = gpu.exploitability().unwrap();
    println!("round {count}: values {evs:?} {gpu_evs:?}\n  gaps {gaps:?} {gpu_gaps:?}");
    let mut back = MwSolver::new(spot.clone(), crate::Storage::F32);
    gpu.sync_to_cpu(&mut back).unwrap();
    for p in 0..NP {
        for (what, a, b) in [
            ("regrets", &cpu.regrets[p], &back.regrets[p]),
            ("sums", &cpu.strat[p], &back.strat[p]),
        ] {
            let mut worst = 0f32;
            for &(n, _) in &gpu.decisions[p] {
                let node = &spot.tree.nodes[n as usize];
                let len = node.num_children as usize * spot.hands[p].len();
                let read = |s: &Store| {
                    let mut v = vec![0f32; len];
                    unsafe { s.read_f32(n, node.data_offset, len, &mut v) };
                    v
                };
                let (a, b) = (read(a), read(b));
                let size = a.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
                let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs());
                worst = worst.max(off.fold(0f32, f32::max) / size);
            }
            println!("  player {p} {what}: {worst:e}");
        }
    }
}

#[test]
fn rounds_are_the_cpus() {
    rounds(config("Qs7h2d8c3s", [20.0, 9.0, 14.0]), 1);
    rounds(config("Qs7h2d8c3s", [20.0, 9.0, 14.0]), 2);
    rounds(config("QsJhTd8c", [20.0; NP]), 1);
    rounds(config("QsJhTd8c", [20.0; NP]), 20);
}
