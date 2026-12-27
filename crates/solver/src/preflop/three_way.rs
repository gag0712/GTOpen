//! What three hands dealt from one deck win of a pot, by class.
//!
//! For hero class h against opponent classes a and b, the table holds the
//! hero's expected pot share (ties split) over every card-compatible triple
//! of combos and every board, times the fraction of combo triples that are
//! compatible at all. Against independent opponent class distributions dA,
//! dB the hero's share is then
//!
//!   sum_ab dA[a] dB[b] w[h,a,b] e[h,a,b] / sum_ab dA[a] dB[b] w[h,a,b],
//!
//! so card removal between all three hands is exact at the class level. The
//! table that ships is counted over every deal and board ([`count`]), and
//! rounded to 65535ths of the pot. Pots of four and more keep the
//! coupled-deck model.
use std::{
    array::from_fn,
    sync::{Arc, OnceLock},
};

use rayon::prelude::*;

pub use super::equity::EXACT;
use super::equity::{class_combos, class_index, NUM_CLASSES};
use crate::evaluator::evaluate7;

mod count;

pub const MODEL: &str = "three_way_table_v1";
/// The exact table, relative to the GTOpen folder.
pub const EXACT_PATH: &str = "cache/preflop_eq169x3_exact.bin";
const N: usize = NUM_CLASSES;
const MAGIC: &[u8; 8] = b"GTO3WAY2";
/// A whole pot in the table's numbers.
const WHOLE: f64 = 65535.0;
/// A number for every class, in whole vectors.
const LANES: usize = 176;

pub struct ThreeWayTable {
    /// By the opponents' classes, a <= b ([`pair`]): each hero class's share
    /// of the pot times the compatible fraction, in 65535ths.
    rows: Vec<[u16; LANES]>,
    /// Monte-Carlo boards per class triple; `EXACT` for the exact table.
    pub samples: u32,
}

/// The row of two opponents' classes.
fn pair(a: usize, b: usize) -> usize {
    let (a, b) = (a.min(b), a.max(b));
    a * (2 * N + 1 - a) / 2 + b - a
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn combos() -> Vec<Vec<u64>> {
    let mut out = vec![Vec::new(); N];
    for a in 0..52u8 {
        for b in a + 1..52u8 {
            out[class_index(a / 4, b / 4, a % 4 == b % 4)].push((1u64 << a) | (1u64 << b));
        }
    }
    out
}

/// Every class multiset x <= y <= z, in the order the file holds them.
fn triples() -> impl Iterator<Item = [usize; 3]> {
    (0..N).flat_map(|x| (x..N).flat_map(move |y| (y..N).map(move |z| [x, y, z])))
}

fn cards(mask: u64) -> [u8; 2] {
    let a = mask.trailing_zeros() as u8;
    [a, (mask & !(1u64 << a)).trailing_zeros() as u8]
}

/// Seat shares [x, y, z] and the compatible fraction for one class multiset.
fn simulate(t: [usize; 3], combos: &[Vec<u64>], samples: u32) -> ([f32; 3], f32) {
    let [x, y, z] = t;
    let mut deals = Vec::new();
    for &cx in &combos[x] {
        for &cy in &combos[y] {
            if cx & cy != 0 {
                continue;
            }
            for &cz in &combos[z] {
                if (cx | cy) & cz == 0 {
                    deals.push([cx, cy, cz]);
                }
            }
        }
    }
    let total = (combos[x].len() * combos[y].len() * combos[z].len()) as f64;
    let w = deals.len() as f64 / total;
    if deals.is_empty() || samples == 0 {
        return ([0.0; 3], 0.0);
    }
    let mut rng = Rng(((x * N + y) * N + z) as u64 ^ 0x3a7_5eed);
    let mut sums = [0f64; 3];
    let mut deck = [0u8; 52];
    for _ in 0..samples {
        let deal = deals[rng.below(deals.len())];
        let used = deal[0] | deal[1] | deal[2];
        let mut m = 0;
        for c in 0..52u8 {
            if used & (1u64 << c) == 0 {
                deck[m] = c;
                m += 1;
            }
        }
        for k in 0..5 {
            let r = k + rng.below(m - k);
            deck.swap(k, r);
        }
        let mut values = [0u32; 3];
        for (seat, &mask) in deal.iter().enumerate() {
            let [a, b] = cards(mask);
            values[seat] = evaluate7(&[deck[0], deck[1], deck[2], deck[3], deck[4], a, b]);
        }
        let best = values.iter().copied().max().unwrap();
        let winners = values.iter().filter(|&&v| v == best).count() as f64;
        for seat in 0..3 {
            if values[seat] == best {
                sums[seat] += 1.0 / winners;
            }
        }
    }
    let s = samples as f64;
    (
        [
            (sums[0] / s) as f32,
            (sums[1] / s) as f32,
            (sums[2] / s) as f32,
        ],
        w as f32,
    )
}

impl ThreeWayTable {
    /// The table every game with this model is priced with: the exact one
    /// that ships, or counted and stored when the file is missing.
    pub fn shared() -> Arc<Self> {
        static TABLE: OnceLock<Arc<ThreeWayTable>> = OnceLock::new();
        TABLE
            .get_or_init(|| Arc::new(Self::load_or_count(EXACT_PATH)))
            .clone()
    }

    pub fn load_or_count(path: &str) -> Self {
        let read = |path: &std::path::Path| Self::from_file(&std::fs::read(path).ok()?);
        read(&crate::assets::shipped(path))
            .or_else(|| read(path.as_ref()))
            .unwrap_or_else(|| {
                eprintln!(
                    "{path} is missing: counting the exact 3-way table takes a minute or two"
                );
                let table = Self::counted();
                if let Err(e) = table.save(path) {
                    eprintln!("the 3-way table could not be saved: {e}");
                }
                table
            })
    }

    /// Every deal of every three classes on every board.
    pub fn counted() -> Self {
        let combos = combos();
        let parts = triples().zip(count::won()).map(|(t, won)| {
            let boards = count::POT * count::RUNOUTS;
            let whole = t.iter().map(|&c| combos[c].len() as u64).product::<u64>() * boards;
            won.map(|won| won as f64 / whole as f64)
        });
        Self::from_parts(parts, EXACT)
    }

    /// An estimate from this many random deals and boards per class triple
    /// (for tests).
    pub fn build(samples: u32) -> Self {
        let combos = combos();
        let parts: Vec<[f64; 3]> = triples()
            .collect::<Vec<_>>()
            .par_iter()
            .map(|&t| {
                let (shares, fraction) = simulate(t, &combos, samples);
                // seats of equal class are the same hero: average their shares
                from_fn(|seat| {
                    let same = (0..3).filter(|&other| t[other] == t[seat]);
                    let sum: f64 = same.clone().map(|other| shares[other] as f64).sum();
                    fraction as f64 * sum / same.count() as f64
                })
            })
            .collect();
        Self::from_parts(parts, samples)
    }

    /// From what each seat of every class triple wins, times the compatible fraction.
    fn from_parts(parts: impl IntoIterator<Item = [f64; 3]>, samples: u32) -> Self {
        let parts = parts.into_iter();
        Self::from_whole(
            parts.map(|part| part.map(|x| (x * WHOLE).round() as u16)),
            samples,
        )
    }

    fn from_whole(parts: impl Iterator<Item = [u16; 3]>, samples: u32) -> Self {
        let mut rows = vec![[0; LANES]; N * (N + 1) / 2];
        for ([x, y, z], part) in triples().zip(parts) {
            rows[pair(y, z)][x] = part[0];
            rows[pair(x, z)][y] = part[1];
            rows[pair(x, y)][z] = part[2];
        }
        Self { rows, samples }
    }

    fn from_file(bytes: &[u8]) -> Option<Self> {
        let (head, parts) = bytes.split_at_checked(MAGIC.len())?;
        let (parts, rest) = parts.as_chunks::<6>();
        if head != MAGIC || !rest.is_empty() || parts.len() != N * (N + 1) * (N + 2) / 6 {
            return None;
        }
        let part = |p: &[u8; 6]| from_fn(|seat| u16::from_le_bytes([p[2 * seat], p[2 * seat + 1]]));
        Some(Self::from_whole(parts.iter().map(part), EXACT))
    }

    /// The table as it is stored.
    pub fn file(&self) -> Vec<u8> {
        let parts = triples().flat_map(|[x, y, z]| [(x, y, z), (y, x, z), (z, x, y)]);
        let numbers = parts.flat_map(|(hero, a, b)| self.rows[pair(a, b)][hero].to_le_bytes());
        MAGIC.iter().copied().chain(numbers).collect()
    }

    pub fn save(&self, path: &str) -> Result<(), String> {
        if let Some(dir) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // Write then rename, so a reader never sees half a table.
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, self.file()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Hero class h's expected share of a 3-way pot against two independent,
    /// normalized opponent class distributions. A hero class that cannot be
    /// dealt alongside any opponent mass gets an even third.
    pub fn shares(&self, a: &[f32], b: &[f32]) -> [f64; N] {
        let (a, b) = (
            a.as_array().expect("every class"),
            b.as_array().expect("every class"),
        );
        let mut won = [0.0; LANES];
        add_rows(&self.rows, a, b, &mut won);
        let mut shares = compatible(a, b);
        for (share, won) in shares.iter_mut().zip(won) {
            *share = if *share > 0.0 {
                won / WHOLE / *share
            } else {
                1.0 / 3.0
            };
        }
        shares
    }

    /// For every pair of opponents' classes a <= b, by hero class: the share
    /// of the pot times the compatible fraction, and that fraction. What a
    /// card or a Mac's GPU prices with.
    #[cfg_attr(not(any(feature = "card", feature = "metal")), allow(dead_code))]
    pub(crate) fn pairs(&self) -> impl Iterator<Item = ([usize; 2], [f32; N], [f32; N])> {
        let only = |c: usize| from_fn(|k| if k == c { 1.0 } else { 0.0 });
        let pairs = (0..N).flat_map(|a| (a..N).map(move |b| [a, b]));
        pairs.zip(&self.rows).map(move |([a, b], row)| {
            let fraction = compatible(&only(a), &only(b)).map(|x| x as f32);
            (
                [a, b],
                from_fn(|h| (row[h] as f64 / WHOLE) as f32),
                fraction,
            )
        })
    }
}

/// `won[h]` grows by hero class h's numbers in every row, times how likely the
/// opponents hold the row's two classes.
fn add_rows(rows: &[[u16; LANES]], a: &[f32; N], b: &[f32; N], won: &mut [f64; LANES]) {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: the processor has AVX2
        unsafe { add_rows_avx2(rows, a, b, won) };
        return;
    }
    add_rows_portable(rows, a, b, won);
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn add_rows_avx2(rows: &[[u16; LANES]], a: &[f32; N], b: &[f32; N], won: &mut [f64; LANES]) {
    add_rows_portable(rows, a, b, won);
}

#[inline(always)]
fn add_rows_portable(rows: &[[u16; LANES]], a: &[f32; N], b: &[f32; N], won: &mut [f64; LANES]) {
    // four rows at a time, so that the sums are read and written less often
    let add = |four: &[(usize, f32); 4], sums: &mut [f32; LANES]| {
        let [r0, r1, r2, r3] = four.map(|(row, _)| &rows[row]);
        let k = four.map(|(_, often)| often);
        for h in 0..LANES {
            sums[h] += k[0] * r0[h] as f32
                + k[1] * r1[h] as f32
                + k[2] * r2[h] as f32
                + k[3] * r3[h] as f32;
        }
    };
    let mut four = [(0, 0.0); 4];
    let mut full = 0;
    for i in 0..N {
        if a[i] == 0.0 && b[i] == 0.0 {
            continue;
        }
        let mut sums = [0f32; LANES];
        for j in i..N {
            // for either opponent to hold either class
            let other = if i == j { 0.0 } else { a[j] * b[i] };
            four[full] = (pair(i, j), a[i] * b[j] + other);
            full += (four[full].1 != 0.0) as usize;
            if full == 4 {
                add(&four, &mut sums);
                full = 0;
            }
        }
        won.iter_mut()
            .zip(sums)
            .for_each(|(w, sum)| *w += sum as f64);
    }
    let mut sums = [0f32; LANES];
    four[full..].fill((0, 0.0));
    add(&four, &mut sums);
    won.iter_mut()
        .zip(sums)
        .for_each(|(w, sum)| *w += sum as f64);
}

/// How often a range has any hand, one with a given card (by its rank), and
/// one given hand.
struct Held {
    any: f64,
    card: [f64; 13],
    /// By class.
    hand: [f64; N],
    /// By the ranks of its two cards, of different suits and of one suit.
    ranks: [[[f64; 13]; 13]; 2],
}

impl Held {
    fn new(hand: [f64; N]) -> Self {
        let (mut any, mut card) = (0.0, [0.0; 13]);
        for (class, &often) in hand.iter().enumerate() {
            let often = often * class_combos(class) as f64;
            any += often;
            // each card is in a quarter of a class's hands, or in half of the pairs
            card[class / 13] += 0.25 * often;
            card[class % 13] += 0.25 * often;
        }
        let of = |r: usize, q: usize, suited| match (r == q, suited) {
            (true, true) => 0.0, // one card
            _ => hand[class_index(r as u8, q as u8, suited)],
        };
        let ranks = [false, true].map(|suited| from_fn(|r| from_fn(|q| of(r, q, suited))));
        Held {
            any,
            card,
            hand,
            ranks,
        }
    }

    /// How often it has a hand without either of hero's cards.
    fn beside(&self, hero: usize) -> f64 {
        self.any - self.card[hero / 13] - self.card[hero % 13] + self.hand[hero]
    }
}

/// For every hero class, how likely the two opponents' hands can be dealt
/// beside it and each other: over all pairs of hands without a card of
/// hero's, less those that share a card, card by card. (The same hand twice
/// shares two and comes off once too often.)
fn compatible(a: &[f32; N], b: &[f32; N]) -> [f64; N] {
    let hand = |range: &[f32; N]| from_fn(|c| range[c] as f64 / class_combos(c) as f64);
    let (a, b) = (Held::new(hand(a)), Held::new(hand(b)));
    let twice = Held::new(from_fn(|c| a.hand[c] * b.hand[c]));
    from_fn(|hero| {
        let (r1, r2) = (hero / 13, hero % 13);
        // both opponents have the same card of rank r, which is or is not of
        // the suits of hero's two cards
        let shared = |suits: [bool; 2]| {
            let [s1, s2] = suits.map(usize::from);
            let (a1, a2) = (&a.ranks[s1][r1], &a.ranks[s2][r2]);
            let (b1, b2) = (&b.ranks[s1][r1], &b.ranks[s2][r2]);
            let of = |r: usize| (a.card[r] - a1[r] - a2[r]) * (b.card[r] - b1[r] - b2[r]);
            let hero: f64 = (suits[0] as u8 as f64) * of(r1) + (suits[1] as u8 as f64) * of(r2);
            (0..13).map(of).sum::<f64>() - hero
        };
        let suited = r1 > r2;
        let shared = if suited {
            shared([true, true]) + 3.0 * shared([false, false])
        } else {
            shared([true, false]) + shared([false, true]) + 2.0 * shared([false, false])
        };
        let left = a.beside(hero) * b.beside(hero) - shared + twice.beside(hero);
        if left > 1e-12 {
            left
        } else {
            0.0
        }
    })
}

#[cfg(test)]
pub(crate) mod tests;
