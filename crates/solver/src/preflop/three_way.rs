//! What a hand wins of a pot that three players are in: all three hands dealt from one deck.
//!
//! [`table`] holds it for every three classes, counted over every deal and board. A pot is a sum
//! over the 14,365 pairs of classes two opponents can hold, which is too slow for every pot of a
//! solve. So a solve prices with a short form of the table ([`squeeze`]): an opponent's range
//! becomes [`DIRECTIONS`] numbers, the two opponents' numbers together become as many of hero's,
//! and those every class's part of the pot. That is a thirtieth of the work. In the pots of eight
//! solved games a hand's part was off by 0.03 to 0.12% of the pot on average, where the 1,024
//! sample deals of [`super::multiway`], which price pots of four and more, were off by 1.4 to 3.3%.
//!
//! How likely the three hands can be dealt together, by which that part is divided, has a closed
//! form ([`chances`]). Hands that a pair of the opponents' leaves hardly possible are priced from
//! the exact table itself ([`blocked`]). The processor, cards and a Mac's GPU all do the same sums.
use std::{array::from_fn, sync::OnceLock};

use super::equity::NUM_CLASSES;
use blocked::Blocked;
use chances::{chances, Cards};

pub mod blocked;
mod chances;
mod count;
pub mod squeeze;
pub mod table;

pub const MODEL: &str = "three_way_table_v1";
const N: usize = NUM_CLASSES;
/// A number for every class, in whole vectors.
const LANES: usize = 176;
/// How many numbers stand for a range.
pub(crate) const DIRECTIONS: usize = 48;
/// The first of them that will do for rare pots in a round on the processor (`sample_share`): off
/// by 0.4 to 0.9% of the pot, and by 0.1 to 0.2%.
pub(super) const FIRST: [usize; 2] = [16, 32];
/// The pairs of the [`DIRECTIONS`], with each itself.
pub(crate) const PAIRS: usize = DIRECTIONS * (DIRECTIONS + 1) / 2;
/// The short form, made by `examples/build_three_way_table.rs`.
const SHORT: &[u8] = include_bytes!("three_way/short.bin");
const MAGIC: &[u8; 8] = b"GTO3WAYS";

/// What prices the pots of three.
pub struct ThreeWay {
    pub(crate) short: Short,
    pub(crate) blocked: Blocked,
}

/// The short form of the exact table.
pub(crate) struct Short {
    /// `[class]`: what an opponent's hand adds to its range's numbers.
    pub(crate) others: Vec<[f32; DIRECTIONS]>,
    /// `[pair]` ([`pairs`]): what the product of two of the opponents' numbers adds to hero's.
    pub(crate) core: Vec<[f32; DIRECTIONS]>,
    /// `[direction]`: what one of hero's numbers adds to every class's part of the pot.
    hero: Vec<[f32; LANES]>,
}

/// Every pair r <= s of an opponent's numbers, in the order of [`ThreeWay::core`]: the pairs of the
/// first few numbers come first.
fn pairs() -> impl Iterator<Item = (usize, usize)> {
    (0..DIRECTIONS).flat_map(|s| (0..=s).map(move |r| (r, s)))
}

impl Short {
    fn from_file(bytes: &[u8]) -> Option<Self> {
        let (head, numbers) = bytes.split_at_checked(MAGIC.len())?;
        let (numbers, rest) = numbers.as_chunks::<4>();
        let numbers: Vec<f32> = numbers.iter().map(|&x| f32::from_le_bytes(x)).collect();
        if head != MAGIC || !rest.is_empty() || numbers.len() != (2 * N + PAIRS) * DIRECTIONS {
            return None;
        }
        let (rows, hero) = numbers.split_at((N + PAIRS) * DIRECTIONS);
        let (others, core) = rows.as_chunks().0.split_at(N);
        let hero = hero.as_chunks::<N>().0.iter().map(|row| {
            let mut lanes = [0.0; LANES];
            lanes[..N].copy_from_slice(row);
            lanes
        });
        Some(Self {
            others: others.to_vec(),
            core: core.to_vec(),
            hero: hero.collect(),
        })
    }

    /// `[direction][class]`, without the empty places.
    #[cfg_attr(not(any(feature = "card", feature = "metal")), allow(dead_code))]
    pub(crate) fn hero(&self) -> impl Iterator<Item = &[f32]> {
        self.hero.iter().map(|row| &row[..N])
    }

    /// Hero's classes' parts of the pot against two opponents' ranges, not yet divided by how
    /// likely the hands can be dealt together, by the first `K` directions.
    #[inline(always)]
    fn won<const K: usize>(&self, a: &[f32; N], b: &[f32; N]) -> [f32; LANES] {
        let (x, y): ([f32; K], [f32; K]) = (mix(&self.others, a), mix(&self.others, b));
        let mut products = [0f32; PAIRS];
        for s in 0..K {
            for (r, product) in products[s * (s + 1) / 2..][..=s].iter_mut().enumerate() {
                *product = x[r] * y[s] + x[s] * y[r];
            }
        }
        let sums: [f32; K] = mix(&self.core[..K * (K + 1) / 2], &products);
        mix(&self.hero[..K], &sums)
    }

    /// The same by as many directions as [`FIRST`] says, or by all.
    fn won_by(&self, directions: usize, a: &[f32; N], b: &[f32; N]) -> [f32; LANES] {
        const FEW: usize = FIRST[0];
        const MORE: usize = FIRST[1];
        match directions {
            FEW => self.won::<FEW>(a, b),
            MORE => self.won::<MORE>(a, b),
            _ => self.won::<DIRECTIONS>(a, b),
        }
    }
}

impl ThreeWay {
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<ThreeWay> = OnceLock::new();
        SHARED.get_or_init(|| {
            let short = Short::from_file(SHORT).expect("the short form of the 3-way table");
            let blocked = Blocked::new(blocked::FILE, &short).expect("its deals with a pair");
            Self { short, blocked }
        })
    }

    /// Hero class h's expected share of a 3-way pot against two independent,
    /// normalized opponent class distributions. A hero class that cannot be
    /// dealt alongside any opponent mass gets an even third.
    pub fn shares(&self, a: &[f32], b: &[f32]) -> [f64; N] {
        self.shares_in::<DIRECTIONS>(a, b)
    }

    /// The same by all directions or as many as [`FIRST`] says, the ones that say most.
    pub(super) fn shares_by(&self, directions: usize, a: &[f32], b: &[f32]) -> [f64; N] {
        const FEW: usize = FIRST[0];
        const MORE: usize = FIRST[1];
        match directions {
            FEW => self.shares_in::<FEW>(a, b),
            MORE => self.shares_in::<MORE>(a, b),
            _ => self.shares(a, b),
        }
    }

    fn shares_in<const K: usize>(&self, a: &[f32], b: &[f32]) -> [f64; N] {
        let (a, b) = (
            a.as_array().expect("every class"),
            b.as_array().expect("every class"),
        );
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        if std::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has AVX2
            return unsafe { self.shares_avx2::<K>(a, b) };
        }
        self.shares_portable::<K>(a, b)
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[target_feature(enable = "avx2")]
    unsafe fn shares_avx2<const K: usize>(&self, a: &[f32; N], b: &[f32; N]) -> [f64; N] {
        self.shares_portable::<K>(a, b)
    }

    #[inline(always)]
    fn shares_portable<const K: usize>(&self, a: &[f32; N], b: &[f32; N]) -> [f64; N] {
        let mut won = self.short.won::<K>(a, b);
        let mut chances = chances(&Cards::new(a), &Cards::new(b));
        self.blocked.put_right::<K>(a, b, &mut won, &mut chances);
        from_fn(|h| match chances[h] {
            chance if chance > 0.0 => (won[h] / chance).clamp(0.0, 1.0) as f64,
            _ => 1.0 / 3.0,
        })
    }
}

/// The first `K` numbers of the sum of the rows, each times its number. (Four rows at a time, so
/// that the sums are read and written less often.)
#[inline(always)]
fn mix<const L: usize, const K: usize>(rows: &[[f32; L]], numbers: &[f32]) -> [f32; K] {
    let mut sums = [0f32; K];
    let ((rows, last), (numbers, least)) = (rows.as_chunks::<4>(), numbers.as_chunks::<4>());
    for ([r0, r1, r2, r3], four) in rows.iter().zip(numbers) {
        if *four == [0.0; 4] {
            continue; // (most of a range that a rare line leaves)
        }
        let [n0, n1, n2, n3] = four;
        for k in 0..K {
            sums[k] += n0 * r0[k] + n1 * r1[k] + n2 * r2[k] + n3 * r3[k];
        }
    }
    for (row, n) in last.iter().zip(least) {
        for k in 0..K {
            sums[k] += n * row[k];
        }
    }
    sums
}

#[cfg(test)]
mod tests;
