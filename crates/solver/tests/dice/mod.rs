//! Random games for the tests that hold the graphics card to the processor
//! (random_preflop.rs, random_postflop.rs, random_three.rs).
//!
//! Every game has a number, and the number says all of it. SOLVER_RANDOM is
//! how many are played (20 without it), SOLVER_RANDOM_FROM the first one.

use std::fmt::Display;

/// Chance from a number: the same number throws the same.
#[derive(Clone)]
pub struct Dice(u64);

impl Dice {
    pub fn new(number: u64) -> Dice {
        Dice(number.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5bf0_3635)
    }

    fn throw(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.throw() % n as u64) as usize
    }

    /// From 0 up to 1.
    pub fn share(&mut self) -> f64 {
        (self.throw() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn chance(&mut self, share: f64) -> bool {
        self.share() < share
    }

    pub fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }

    /// From `low` to `high`, in steps of a tenth.
    pub fn tenth(&mut self, low: f64, high: f64) -> f64 {
        ((low + (high - low) * self.share()) * 10.0).round() / 10.0
    }
}

fn setting(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse().ok()
}

/// Play the games one after another and fail at the end if one went wrong.
/// `play` gives a line about a game that went well.
pub fn play_all<E: Display>(play: impl Fn(u64) -> Result<String, E>) {
    let first = setting("SOLVER_RANDOM_FROM").unwrap_or(1);
    let games = setting("SOLVER_RANDOM").unwrap_or(20);
    let mut wrong = Vec::new();
    for number in first..first + games {
        match play(number) {
            Ok(line) => println!("{number}: {line}"),
            Err(why) => {
                println!("{number}: WRONG: {why}");
                wrong.push(number);
            }
        }
    }
    println!("{games} games, {} wrong", wrong.len());
    assert!(wrong.is_empty(), "games {wrong:?} went wrong");
}

/// The largest difference between two lists. A number that is none is one.
pub fn apart(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0.0, |most: f32, (x, y)| {
        let d = (x - y).abs();
        if d.is_nan() {
            f32::INFINITY
        } else {
            most.max(d)
        }
    })
}

/// The same for two lists of results.
pub fn far(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0.0, |most: f64, (x, y)| {
        let d = (x - y).abs();
        if d.is_nan() {
            f64::INFINITY
        } else {
            most.max(d)
        }
    })
}
