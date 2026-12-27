//! Rounds of the Preflop Lab on an Apple silicon GPU against the CPU engine.
//!
//!   cargo run --release -p solver --features metal --example preflop_metal_bench -- \
//!       [2|4|6|8|6icm|settings.json]... [--pairs N] [--reversed] [--metal-only] [--exact] \
//!       [--samples 64|256|1024]
//!
//! To be run in the repo root. A game first goes through 52 rounds on the GPU,
//! so that both engines are timed on a solve that is under way (later rounds
//! have more pots to price than the first). Then every pair times both for a
//! second or more, one after the other, the order changing from pair to pair.
//! The leaf nets are the CPU's with both engines, every 50 rounds, and have a
//! line of their own. `cores` is how many processors the CPU engine really
//! got: on a busy machine its times say little. `--exact` prices three players
//! by the table that deals all hands from one deck (a rough one, made here in
//! half a minute). Both engines learn on 64 of the 1,024 sample deals, as they
//! do for nearly all of a solve, or on what `--samples` says.

#[cfg(not(all(feature = "metal", target_os = "macos")))]
fn main() {
    eprintln!("needs macOS and --features metal");
}

#[cfg(all(feature = "metal", target_os = "macos"))]
fn main() {
    use solver::{
        metal::preflop::MetalPreflop,
        preflop::{equity::EquityTable, three_way::ThreeWayTable, PreflopSolver},
    };
    use std::{sync::Arc, time::Instant};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let pairs = args
        .iter()
        .position(|a| a == "--pairs")
        .map_or(3, |i| args[i + 1].parse::<usize>().expect("--pairs N"));
    let samples = args
        .iter()
        .position(|a| a == "--samples")
        .map_or(64, |i| args[i + 1].parse::<u32>().expect("--samples N"));
    let metal_only = args.iter().any(|a| a == "--metal-only");
    let reversed = args.iter().any(|a| a == "--reversed") as usize;
    let mut names: Vec<&str> = Vec::new();
    let mut words = args.iter().map(String::as_str);
    while let Some(word) = words.next() {
        match word {
            "--pairs" | "--samples" => drop(words.next()),
            _ if word.starts_with("--") => {}
            _ => names.push(word),
        }
    }
    if names.is_empty() {
        names = vec!["2", "4", "6", "8", "6icm"];
    }
    // seconds of processor time so far
    let cpu_time = || unsafe {
        let mut u: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut u);
        let s = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 * 1e-6;
        s(u.ru_utime) + s(u.ru_stime)
    };
    println!(
        "{} CPU threads, rounds on {samples} samples",
        rayon::current_num_threads()
    );
    let equity = Arc::new(EquityTable::standard());
    let exact = args.iter().any(|a| a == "--exact");
    let exact = exact.then(|| Arc::new(ThreeWayTable::build(100)));
    for name in names {
        let config = serde_json::from_value(game(name)).expect("a game's settings");
        let mut s = PreflopSolver::new(config, equity.clone()).unwrap();
        assert!(s.realization_note.is_empty(), "{}", s.realization_note);
        if let Some(table) = &exact {
            s.set_three_way_table(table.clone()).unwrap();
        }
        s.learn_on(samples).unwrap();
        let mut gpu = MetalPreflop::new(&s).unwrap();
        gpu.learn_on(samples).unwrap();
        println!(
            "\n{name}: {} nodes, {:.0} MB on the CPU, {:.0} MB more on the GPU",
            s.nodes.len(),
            s.arena_mb(),
            gpu.bytes() as f64 / 1e6
        );
        const START: u32 = 52; // no refresh is due before round 100
        while s.iteration < START {
            gpu.iterate(&mut s, None).unwrap();
        }
        gpu.sync_to_cpu(&mut s).unwrap();
        drop(gpu);
        let t = Instant::now();
        if s.refresh_leaf_values().is_some() | s.refresh_leaf3_values().is_some() {
            println!("  leaf nets {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        }

        // milliseconds a round, over a second at least
        let time = |round: &mut dyn FnMut(u32)| {
            let (t, mut rounds) = (Instant::now(), 0);
            while rounds < 2 || t.elapsed().as_secs_f64() < 1.0 {
                round(START + rounds % 40);
                rounds += 1;
            }
            (t, rounds as f64)
        };
        let mut best = [f64::MAX; 2];
        for pair in 0..pairs {
            let mut order = if metal_only { vec![1] } else { vec![0, 1] };
            if (pair + reversed) % 2 == 1 {
                order.reverse();
            }
            for which in order {
                print!("  pair {} {}", pair + 1, ["cpu  ", "metal"][which]);
                let ms = if which == 0 {
                    let c = cpu_time();
                    let (t, rounds) = time(&mut |at| {
                        s.iteration = at;
                        s.iterate();
                    });
                    let secs = t.elapsed().as_secs_f64();
                    let cores = (cpu_time() - c) / secs;
                    let t = Instant::now();
                    s.gaps_and_evs();
                    let check = t.elapsed().as_secs_f64() * 1e3;
                    let ms = secs * 1e3 / rounds;
                    println!(" {ms:10.3} ms/round  check {check:9.2} ms  cores {cores:.2}");
                    ms
                } else {
                    let t = Instant::now();
                    let mut gpu = MetalPreflop::new(&s).unwrap();
                    gpu.learn_on(samples).unwrap();
                    let start = t.elapsed().as_secs_f64();
                    let (t, rounds) = time(&mut |mut at| {
                        gpu.try_iterate(&mut at, None).unwrap();
                    });
                    gpu.synchronize().unwrap();
                    let ms = t.elapsed().as_secs_f64() * 1e3 / rounds;
                    let t = Instant::now();
                    gpu.gaps_and_evs().unwrap();
                    let check = t.elapsed().as_secs_f64() * 1e3;
                    let t = Instant::now();
                    gpu.sync_to_cpu(&mut s).unwrap();
                    let copy = t.elapsed().as_secs_f64() * 1e3;
                    println!(
                        " {ms:10.3} ms/round  check {check:9.2} ms  start {start:.2} s  copy {copy:.1} ms"
                    );
                    ms
                };
                best[which] = best[which].min(ms);
            }
        }
        if !metal_only {
            println!("  the best of each: {:.1} times", best[0] / best[1]);
        }
    }
}

/// The games the Lab's page builds from its own settings, for so many seats.
#[cfg(all(feature = "metal", target_os = "macos"))]
fn game(name: &str) -> serde_json::Value {
    use serde_json::json;
    let cash = |positions: &[&str]| {
        let mut posts = vec![0.0; positions.len()];
        posts[positions.len() - 2..].copy_from_slice(&[0.5, 1.0]);
        json!({"positions": positions, "posts": posts, "stack": 100.0, "limp": true,
            "open_raises": [2.5, 4.0], "raise_mults": [3.0], "raise_mults_oop": [4.0],
            "fourbet_mults": [2.3], "fourbet_mults_oop": [2.7], "limper_extra": 1.0,
            "caller_extra": 1.0, "max_raises": 3, "allin_threshold": 0.3, "rake_pct": 5.0,
            "rake_cap": 3.0, "no_flop_no_drop": true, "realization": "leafnet",
            "leaf_net": "v4", "leaf_net_3p": "v1", "card_removal": true})
    };
    match name {
        "2" => cash(&["SB", "BB"]),
        "4" => cash(&["CO", "BTN", "SB", "BB"]),
        "6" => cash(&["UTG", "HJ", "CO", "BTN", "SB", "BB"]),
        // a live game with two blinds of the same size
        "8" => json!({"positions": ["UTG", "UTG1", "MP", "HJ", "CO", "BTN", "SB", "BB"],
            "posts": [0, 0, 0, 0, 0, 0, 1, 1], "stack": 150.0, "limp": true,
            "open_raises": [7.5, 10.0], "raise_mults": [3.0], "raise_mults_oop": [4.0],
            "limper_extra": 1.0, "caller_extra": 1.0, "max_raises": 2, "allin_threshold": 0.3,
            "rake_pct": 10.0, "rake_cap": 8.5, "no_flop_no_drop": true,
            "realization": "leafnet", "leaf_net": "v4", "leaf_net_3p": "v1",
            "card_removal": true}),
        // six left of eight, with six prizes
        "6icm" => json!({"positions": ["UTG", "MP", "CO", "BTN", "SB", "BB"],
            "posts": [0.0, 0.0, 0.0, 0.0, 0.5, 1.0], "stack": 20.0, "bb_ante": 1.0,
            "limp": true, "open_raises": [2.0], "raise_mults": [3.0], "max_raises": 3,
            "add_allin": true, "allin_threshold": 0.3, "realization": "leafnet",
            "leaf_net": "v4", "leaf_net_3p": "v1", "leaf_net_icm": "v1", "card_removal": true,
            "icm": {"payouts": [40, 25, 15, 10, 6, 4], "field": [15, 30], "stack_off_3p": 0.2}}),
        path => {
            let text = std::fs::read_to_string(path).expect("no such game, and no such file");
            serde_json::from_str(&text).unwrap()
        }
    }
}
