//! Learning on a share of the multiway samples.
//!
//! Pots three or more players see are priced on 1,024 fixed sample deals
//! (multiway.rs), and that is most of the work of a round. While a game is far
//! from solved a round does not need all of them: it takes a window of them,
//! another one for every seat's update, and what one round prices too high the
//! next one prices too low. A window is a run of the samples in their order, so
//! each deal is used equally often and nothing is added on average.
//!
//! On the processor a pot that hardly ever comes up reads fewer still
//! (`run_of`), in a round and in the accuracy checks of a solve. Cards and a
//! Mac's GPU treat all pots alike and check on all 1,024. What somebody reads
//! off a chart is priced on all of them too, whoever solved it.
//!
//! Pots of three go by the exact 3-way table (three_way.rs) in a new game and
//! read no samples. A rare one is still priced a little less closely in a round
//! on the processor (`Share::directions`).
//!
//! The window goes by the seed, the round and the seat, not by what was before:
//! rounds that were stopped and picked up again give the same digits as in one
//! go. They are not the digits of rounds on every sample.
use super::{
    multiway::{LANES, SAMPLES},
    three_way::{self, DIRECTIONS},
    PreflopSolver,
};

/// Every sample.
pub const ALL_SAMPLES: u32 = SAMPLES as u32;
/// The app's seed: results must not depend on the day or the machine.
pub const LEARN_SEED: u64 = 90211;
/// Windows start at every `WINDOW_STEP`th sample, whatever the engine: one that
/// treats all pots alike (`learn_on`) takes the same deals as the others.
pub(crate) const WINDOW_STEP: usize = 32;
pub(crate) const WINDOWS: usize = SAMPLES / WINDOW_STEP;

/// Down to which gap (bb, of all seats that learn) a solve's rounds read how
/// many samples; under the last one they read all of them.
const STEPS: [(f64, u32); 2] = [(0.003, 64), (0.001, 256)];
/// The same on the processor, where only the pots that count read so many (`FULL`). They are few,
/// so that more samples cost little, and it is their noise that holds up a solve.
const STEPS_BY_WEIGHT: [(f64, u32); 2] = [(0.02, 64), (0.001, 256)];
/// What a solve begins with.
pub const LEARN_SAMPLES: u32 = STEPS[0].1;

/// The gaps at which a solve changes its ways, for the plan of its checks. (The first change comes
/// earlier on the processor, where the checks are close together anyway.)
pub(crate) fn marks() -> impl Iterator<Item = f64> {
    STEPS.iter().map(|step| step.0)
}

/// On the processor a pot that hardly ever comes up reads fewer samples than the plan says. What
/// counts is its weight: how often the other players' play leads to it, times what is at stake there
/// in bb: its size, or what winning it is worth where prizes or a side game count.
/// From this weight on it reads them all.
const FULL: f64 = 0.02;
/// The same for a solve's accuracy checks, which read every sample of the pots that count. Checks
/// that read every sample of every pot found the same gap to 0.000006 bb, with six and more players
/// in 3 to 18 times the time.
const FULL_IN_CHECKS: f64 = 1e-4;

/// How many samples a pot reads when one of full weight reads `samples` and this one has `part` of
/// that weight: 8, 16, 32 and so on up to that. Most pots of a preflop game come up less than once
/// in a million hands, and they took most of the time, though what they add to the noise is lost in
/// that of the others.
///
/// That noise is about the sum of each pot's weight over the root of its samples, which for a
/// given number of samples in all is least when they go by the 2/3rd power of the weight. (In
/// steps of two, and without a power, which every library rounds its own way.)
fn run_of(samples: u32, part: f64) -> usize {
    let mut run = LANES;
    while run < samples as usize {
        let of = run as f64 / samples as f64;
        if of * of * of >= part * part {
            break;
        }
        run *= 2;
    }
    run.min(samples as usize)
}

/// How many samples the rounds of a solve in the app learn on.
///
/// What a share leaves out comes back as noise. Far from the end it does not
/// show: in the games tried (three to eight seats, 20 to 250 bb, tournaments)
/// the gap fell round for round as on every sample, in a third of the time. In
/// the end it stays at the noise: on 64 samples at 0.0005 bb in the easiest of
/// them, at 0.003 in others. So the share grows as a solve gets close, and one
/// that gets no closer goes on with every sample, whatever its gap. (On the
/// processor that is every sample of the pots that count, and of the others
/// only if it still gets no closer.)
#[derive(Debug, Clone)]
pub struct SharePlan {
    samples: u32,
    /// The same for a pot of full weight on the processor.
    by_weight: u32,
    /// Never a share (`GTOPEN_FULL_SAMPLES`, to compare against).
    never: bool,
    /// The checks so far: (round, gap).
    seen: Vec<(u32, f64)>,
    /// The gap at which a share got no closer.
    stuck: Option<f64>,
    /// On the processor: the big pots read every sample since, and that got no closer either.
    full: bool,
}

impl SharePlan {
    /// Before the first check.
    pub fn new() -> SharePlan {
        SharePlan::but(std::env::var_os("GTOPEN_FULL_SAMPLES").is_some())
    }

    fn but(never: bool) -> SharePlan {
        SharePlan {
            samples: if never { ALL_SAMPLES } else { LEARN_SAMPLES },
            by_weight: STEPS_BY_WEIGHT[0].1,
            never,
            seen: Vec::new(),
            stuck: None,
            full: false,
        }
    }

    /// What the next rounds learn on.
    pub fn samples(&self) -> u32 {
        self.samples
    }

    /// Whether every pot is to read every sample, however seldom it comes up.
    fn in_full(&self) -> bool {
        self.never || self.full
    }

    /// A check after round `round` found this gap. The gap can go up again: a
    /// game with learned flop values may read low at first and jump when they
    /// are refreshed. It is far from solved then, and learns on few samples.
    pub fn measured(&mut self, round: u32, gap: f64) {
        if self.stuck.is_some_and(|at| gap > 2.0 * at) {
            (self.stuck, self.full) = (None, false);
            self.seen.clear();
        }
        if self.flat(round, gap) {
            // (near the end the big pots read every sample as it is)
            self.full = self.stuck.is_some() || self.by_weight == ALL_SAMPLES;
            // (what comes now has to show in the checks from here on)
            self.stuck.get_or_insert(gap);
            self.seen.clear();
        }
        self.seen.push((round, gap));
        let of = |steps: &[(f64, u32)]| match steps.iter().find(|step| gap >= step.0) {
            Some(step) if !self.never && self.stuck.is_none() => step.1,
            _ => ALL_SAMPLES,
        };
        (self.samples, self.by_weight) = (of(&STEPS), of(&STEPS_BY_WEIGHT));
    }

    /// Whether the gap has all but stopped falling. It usually halves at least
    /// while the rounds double; in the first few hundred it goes up and down.
    fn flat(&self, round: u32, gap: f64) -> bool {
        let before = self.seen.iter().rev().find(|(n, _)| 2 * n <= round);
        round >= 400
            && before.is_some_and(|&(n, g)| {
                let (fell, rounds) = (g / gap, round as f64 / n as f64);
                fell.ln() < 0.7 * rounds.ln()
            })
    }
}

impl Default for SharePlan {
    fn default() -> Self {
        SharePlan::new()
    }
}

/// The window of seat `seat`'s update in round `round`.
pub(crate) fn window(seed: u64, round: u32, seat: usize) -> usize {
    (drawn(seed, round, seat) % WINDOWS as u64) as usize
}

/// A number of the round's and the seat's own (SplitMix64 of the three).
fn drawn(seed: u64, round: u32, seat: usize) -> u64 {
    let mut z = seed
        .wrapping_add(((round as u64) << 8 | (seat as u64 & 0xff)).wrapping_mul(0x9e3779b97f4a7c15))
        .wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// Whether a round can learn on `samples`: in whole steps, or on every one.
pub(crate) fn fits(samples: u32) -> Result<(), String> {
    let count = samples as usize;
    if count == 0 || count > SAMPLES || !count.is_multiple_of(WINDOW_STEP) {
        return Err(format!(
            "a round learns on whole steps of {WINDOW_STEP} samples up to {SAMPLES}, not on {samples}"
        ));
    }
    Ok(())
}

/// What the processor reads of the samples.
pub(super) struct Share {
    /// A learning pass, in samples.
    samples: u32,
    /// Whether that is for a pot of full weight (`run_of`), and not for all.
    by_weight: bool,
    walk: Walk,
}

/// What goes through the pots now.
#[derive(Clone, Copy, PartialEq)]
enum Walk {
    /// Numbers for someone to read: every sample.
    Shown,
    /// A learning pass. Where its runs of samples begin.
    Learning(usize),
    /// An accuracy check of a solve that learns by weight.
    Check,
}

impl Default for Share {
    fn default() -> Self {
        Share {
            samples: ALL_SAMPLES,
            by_weight: false,
            walk: Walk::Shown,
        }
    }
}

impl Share {
    /// The learning pass of `seat` in round `round` begins.
    pub(super) fn open(&mut self, round: u32, seat: usize) {
        self.walk = Walk::Learning(match self.by_weight {
            true => any_run(round, seat),
            false => window(LEARN_SEED, round, seat) * WINDOW_STEP,
        });
    }

    /// An accuracy check begins.
    pub(super) fn open_check(&mut self) {
        if self.by_weight {
            self.walk = Walk::Check;
        }
    }

    /// It is over: whatever else is asked for reads every sample.
    pub(super) fn close(&mut self) {
        self.walk = Walk::Shown;
    }

    /// The samples that the pot of `weight` at `node` reads now: the first and how many. None: all.
    pub(super) fn window(&self, weight: f64, node: usize) -> Option<(usize, usize)> {
        let (first, count) = match self.walk {
            Walk::Shown => return None,
            Walk::Learning(first) if self.by_weight => (first, run_of(self.samples, weight / FULL)),
            Walk::Learning(first) => (first, self.samples as usize),
            // (each pot its own ones, so that what one gets too high another gets too low)
            Walk::Check => (
                any_run(node as u32, NO_SEAT),
                run_of(ALL_SAMPLES, weight / FULL_IN_CHECKS),
            ),
        };
        (count < SAMPLES).then_some((first, count))
    }

    /// By how many directions of the exact 3-way table a pot of three with this weight is priced
    /// now. In a round the first few say enough of a rare one: they are off by less than the
    /// sample deals are, and its part of the gap is lost in that of the others.
    pub(super) fn directions(&self, weight: f64) -> usize {
        let [few, more] = three_way::FIRST;
        match self.walk {
            Walk::Learning(_) if self.by_weight && weight < FULL_IN_CHECKS => few,
            Walk::Learning(_) if self.by_weight && weight < FULL => more,
            _ => DIRECTIONS,
        }
    }
}

/// For what is drawn once for every pot and not for a seat's update.
const NO_SEAT: usize = 0xff;

/// Where a run of samples begins: at any eighth one, so that a run of eight comes by all of them.
fn any_run(round: u32, seat: usize) -> usize {
    (drawn(LEARN_SEED, round, seat) % (SAMPLES / LANES) as u64) as usize * LANES
}

impl PreflopSolver {
    /// Learn on `samples` of the 1,024 a pass from the next round on, the same
    /// for every pot, as the graphics cards do. This is for rounds on the
    /// processor; the engines for cards have their own.
    pub fn learn_on(&mut self, samples: u32) -> Result<(), String> {
        fits(samples)?;
        (self.share.samples, self.share.by_weight) = (samples, false);
        Ok(())
    }

    /// Learn by `plan` from the next round on, as the app does on the
    /// processor: pots that hardly ever come up read fewer samples than it
    /// says, big ones more.
    pub fn learn_by(&mut self, plan: &SharePlan) {
        self.share.by_weight = !plan.in_full();
        self.share.samples = match self.share.by_weight {
            true => plan.by_weight,
            false => ALL_SAMPLES,
        };
    }

    /// `gaps_and_evs` for the solve that goes on: one that learns by weight leaves out samples of
    /// pots that hardly ever come up here too (`FULL_IN_CHECKS`).
    pub fn check_accuracy(&mut self) -> (Vec<f64>, Vec<f64>) {
        self.share.open_check();
        let found = self.gaps_and_evs();
        self.share.close();
        found
    }

    /// What is asked for from here on is priced on every sample, also when a
    /// round or a check broke off in the middle.
    pub fn read_every_sample(&mut self) {
        self.share.close();
    }

    /// Samples a learning pass on the processor reads.
    pub fn learning_samples(&self) -> u32 {
        self.share.samples
    }
}

#[cfg(test)]
mod tests {
    use super::{super::equity::NUM_CLASSES, super::multiway::CoupledDeck, *};
    use crate::preflop::{archetypes, equity::EquityTable, PreflopConfig};
    use std::sync::{Arc, OnceLock};

    /// Rough equities do here.
    fn equities() -> Arc<EquityTable> {
        static TABLE: OnceLock<Arc<EquityTable>> = OnceLock::new();
        let build = || Arc::new(EquityTable::build(300));
        TABLE.get_or_init(build).clone()
    }

    /// Ranges of `n` opponents that have little in common.
    fn ranges(n: usize) -> Vec<Vec<f32>> {
        (0..n)
            .map(|q| {
                let weight = |h: usize| ((h * (7 + 4 * q) + 13 * q) % 23) as f32 + 0.1;
                let all: f32 = (0..NUM_CLASSES).map(weight).sum();
                (0..NUM_CLASSES).map(|h| weight(h) / all).collect()
            })
            .collect()
    }

    /// The mean over every window is the value on every sample, however long
    /// the windows are: no sample counts more than another. The same for the
    /// runs of a pot that reads by its weight, which begin at every eighth one.
    #[test]
    fn the_windows_together_are_every_sample() {
        let deck = CoupledDeck::shared();
        let windows = [(2, 64), (3, 256), (5, 96), (8, 32), (4, 992)].map(|w| (w, WINDOW_STEP));
        let runs = [(2, 8), (3, 16), (6, 8), (4, 64), (8, 512)].map(|r| (r, LANES));
        for ((opponents, samples), step) in windows.into_iter().chain(runs) {
            let ranges = ranges(opponents);
            let every = deck.equities(&ranges);
            let mut mean = [0f64; NUM_CLASSES];
            let mut moved = 0f64;
            for first in (0..SAMPLES).step_by(step) {
                let some = deck.equities_on(&ranges, Some((first, samples)));
                for ((mean, some), every) in mean.iter_mut().zip(some).zip(every) {
                    *mean += some / (SAMPLES / step) as f64;
                    moved = moved.max((some - every).abs());
                }
            }
            assert!(moved > 0.001, "{opponents}: a window changed nothing");
            for (h, (mean, every)) in mean.iter().zip(every).enumerate() {
                let off = (mean - every).abs();
                assert!(off < 1e-9, "{opponents} on {samples}, class {h}: {off}");
            }
        }
        let ranges = ranges(3);
        let every = deck.equities_on(&ranges, Some((0, SAMPLES)));
        assert_eq!(every, deck.equities(&ranges));
    }

    #[test]
    fn every_window_start_is_drawn() {
        let mut seen = [0u32; WINDOWS];
        for round in 0..534 {
            for seat in 0..6 {
                seen[window(1, round, seat)] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n > 50 && n < 150), "{seen:?}");
        // a seat must not be tied to a few windows, nor a round to one
        for seat in 0..6 {
            let mut own = [false; WINDOWS];
            (0..534).for_each(|round| own[window(1, round, seat)] = true);
            assert!(own.iter().all(|&x| x));
        }
        assert!((0..6).any(|seat| window(1, 9, seat) != window(1, 9, 0)));
        assert_eq!(window(1, 40, 3), window(1, 40, 3));
        // and all the places where the runs of pots begin that read by their weight
        let mut share = Share {
            by_weight: true,
            ..Share::default()
        };
        let mut seen = [0u32; SAMPLES / LANES];
        for (round, seat) in (0..2000).flat_map(|round| (0..6).map(move |seat| (round, seat))) {
            share.open(round, seat);
            let (first, count) = share.window(0.0, 0).unwrap();
            assert_eq!((first % LANES, count), (0, LANES));
            seen[first / LANES] += 1;
        }
        assert!(seen.iter().all(|&n| n > 50 && n < 150), "{seen:?}");
        share.close();
        assert_eq!(share.window(0.0, 0), None);
    }

    #[test]
    fn a_rare_pot_reads_few_samples_and_a_big_one_what_the_plan_says() {
        for samples in [64, 256, 1024] {
            for part in [1.0, 2.0, 1e9, f64::INFINITY, f64::NAN] {
                assert_eq!(run_of(samples, part), samples as usize, "{part}");
            }
            // the lighter the fewer, down to eight
            let runs: Vec<usize> = (0..400).map(|i| run_of(samples, 0.95f64.powi(i))).collect();
            assert!(runs.is_sorted_by(|a, b| a >= b), "{runs:?}");
            assert!(runs.iter().all(|&n| n >= LANES && n.is_power_of_two()));
            assert_eq!((runs[399], run_of(samples, 0.0)), (LANES, LANES));
        }
        // an eighth of them for 8^1.5 = 22.6 times less weight
        assert_eq!(run_of(64, 1.0 / 22.0), 16);
        assert_eq!(run_of(64, 1.0 / 23.0), 8);
        assert_eq!(run_of(1024, 1.0 / 23.0), 128);
    }

    /// So is a pot of three priced by fewer directions when it is rare, in a
    /// round that learns by weight and nowhere else.
    #[test]
    fn a_rare_pot_of_three_goes_by_fewer_directions() {
        let mut s = four_seats(serde_json::json!({}));
        let weights = [0.0, 0.99e-4, 1e-4, 0.0199, 0.02, 1e9, f64::NAN];
        let by = |s: &PreflopSolver| weights.map(|weight| s.share.directions(weight));
        s.learn_by(&SharePlan::but(false));
        assert_eq!(by(&s), [48; 7], "what is shown");
        s.share.open(7, 1);
        assert_eq!(by(&s), [16, 16, 32, 32, 48, 48, 48]);
        s.share.open_check();
        assert_eq!(by(&s), [48; 7], "a check");
        s.learn_by(&SharePlan::but(true));
        s.share.open(7, 1);
        assert_eq!(by(&s), [48; 7], "a plan that wants everything");
        s.learn_on(64).unwrap();
        s.share.open(7, 1);
        assert_eq!(by(&s), [48; 7], "all pots alike, as on a card");
    }

    /// Where a share gets no closer, and where none was asked for, a rare pot
    /// reads every sample as well.
    #[test]
    fn a_plan_that_wants_every_sample_wants_it_of_rare_pots_too() {
        let mut s = four_seats(serde_json::json!({}));
        let mut reads = |plan: &SharePlan| {
            s.learn_by(plan);
            s.share.open(7, 1);
            let read = [0.0, 1.0].map(|weight| s.share.window(weight, 0).map(|run| run.1));
            s.share.close();
            read
        };
        let mut plan = SharePlan::but(false);
        assert_eq!(reads(&plan), [Some(8), Some(64)]);
        plan.measured(500, 0.004);
        assert_eq!(reads(&plan), [Some(8), Some(256)]);
        for (round, reading) in [
            (1000, [Some(8), None]), // stuck: every sample of the big pots
            (1500, [Some(8), None]), // which takes its time to show
            (2000, [None, None]),    // stuck again: of all pots
            (4000, [None, None]),
        ] {
            plan.measured(round, 0.004);
            assert_eq!(plan.samples(), ALL_SAMPLES);
            assert_eq!(reads(&plan), reading, "round {round}");
        }
        plan.measured(4050, 0.04);
        assert_eq!(reads(&plan), [Some(8), Some(64)], "far off again");
        // near the end big pots read all of them already, so what is left are the rare ones
        plan.measured(6000, 0.0009);
        assert_eq!(reads(&plan), [Some(8), None]);
        plan.measured(12000, 0.0008);
        assert_eq!(reads(&plan), [None, None]);
        assert_eq!(reads(&SharePlan::but(true)), [None, None]);
    }

    /// What a solve whose gap is `gap(round)` learns on after a check at each
    /// of `rounds`.
    fn planned(rounds: &[u32], gap: impl Fn(u32) -> f64) -> Vec<u32> {
        let mut plan = SharePlan::but(false);
        assert_eq!(plan.samples(), LEARN_SAMPLES);
        let after = |&round: &u32| {
            plan.measured(round, gap(round));
            plan.samples()
        };
        rounds.iter().map(after).collect()
    }

    #[test]
    fn the_share_grows_as_a_solve_gets_close() {
        // as gaps usually fall, and as slowly as in the slowest games
        let usual = |n: u32| 0.003 * (600.0 / n as f64).powf(1.9);
        let rounds = [50, 100, 200, 400, 550, 600, 650, 1000, 1100, 1500];
        let seen = planned(&rounds, usual);
        assert_eq!(seen, [64, 64, 64, 64, 64, 64, 256, 256, 1024, 1024]);
        let slow = |n: u32| 0.02 * (700.0 / n as f64);
        let rounds: Vec<u32> = (1..=60).map(|i| 50 * i).collect();
        assert!(planned(&rounds, slow).iter().all(|&n| n == 64));
        // and back to few when the gap jumps
        let jump = |n: u32| if n == 100 { 0.0008 } else { 0.4 };
        assert_eq!(planned(&[100, 200], jump), [1024, 64]);
        // a target that is never met, a gap that is no number
        assert_eq!(planned(&[50, 100], |_| 0.0), [1024, 1024]);
        assert_eq!(planned(&[50, 400], |_| f64::NAN), [1024, 1024]);
    }

    /// The pots that count read more of them earlier on the processor.
    #[test]
    fn on_the_processor_it_grows_sooner() {
        let mut plan = SharePlan::but(false);
        let seen = [
            (100, 0.05),
            (200, 0.02),
            (300, 0.019),
            (900, 0.002),
            (1400, 0.0009),
        ]
        .map(|(round, gap)| {
            plan.measured(round, gap);
            (plan.samples(), plan.by_weight)
        });
        assert_eq!(
            seen,
            [(64, 64), (64, 64), (64, 256), (256, 256), (1024, 1024)]
        );
    }

    #[test]
    fn a_solve_that_gets_no_closer_reads_every_sample() {
        // 64 samples keep this game at 0.007 bb
        let floor = |n: u32| 0.007 + 0.3 * (50.0 / n as f64).powi(2);
        let rounds: Vec<u32> = (1..=30).map(|i| 50 * i).collect();
        let seen = planned(&rounds, floor);
        let at = seen.iter().position(|&n| n == ALL_SAMPLES).unwrap();
        assert!((400..=800).contains(&rounds[at]), "{}", rounds[at]);
        assert!(seen[at..].iter().all(|&n| n == ALL_SAMPLES), "{seen:?}");
        // the first rounds go up and down, which says nothing
        let early = |n: u32| [0.35, 0.25, 0.3, 0.3, 0.12, 0.08, 0.05, 0.04][n as usize / 50 - 1];
        let rounds: Vec<u32> = (1..=8).map(|i| 50 * i).collect();
        assert!(planned(&rounds, early).iter().all(|&n| n == 64));
        // stuck, then far off again: a new start
        let mut plan = SharePlan::but(false);
        for (round, gap, samples) in [
            (250, 0.008, 64),
            (500, 0.007, ALL_SAMPLES),
            (550, 0.0065, ALL_SAMPLES),
            (600, 0.05, 64),
            (650, 0.045, 64),
        ] {
            plan.measured(round, gap);
            assert_eq!(plan.samples(), samples, "after round {round}");
        }
    }

    #[test]
    fn nothing_but_every_sample_where_that_is_asked_for() {
        let mut plan = SharePlan::but(true);
        for round in [50, 100, 500] {
            assert_eq!(plan.samples(), ALL_SAMPLES);
            plan.measured(round, 1.0 / round as f64);
        }
        assert_eq!(plan.samples(), ALL_SAMPLES);
    }

    #[test]
    fn a_share_is_whole_steps() {
        for samples in [32, 64, 96, 256, 992, 1024] {
            fits(samples).unwrap();
        }
        for samples in [0, 1, 31, 48, 1025, 1056, u32::MAX] {
            fits(samples).unwrap_err();
        }
    }

    fn four_seats(changes: serde_json::Value) -> PreflopSolver {
        let mut cfg = serde_json::json!({
            "positions": ["CO", "BTN", "SB", "BB"], "stack": 5.0, "posts": [0.0, 0.0, 0.5, 1.0],
            "limp": true, "open_raises": [2.0], "raise_mults": [3.0], "max_raises": 1,
            "add_allin": false, "rake_pct": 5.0, "rake_cap": 1.0, "realization": "raw"
        });
        for (key, value) in changes.as_object().unwrap() {
            cfg[key] = value.clone();
        }
        let cfg: PreflopConfig = serde_json::from_value(cfg).unwrap();
        PreflopSolver::new(cfg, equities()).unwrap()
    }

    fn total(s: &PreflopSolver) -> f64 {
        s.gaps_and_evs().0.iter().sum()
    }

    /// Stopped and picked up from its save, a solve ends on the digits of one
    /// that ran through; they are not those of rounds on every sample.
    #[test]
    fn a_solve_is_the_same_in_one_go_or_in_parts() {
        in_one_go_or_in_parts(|s, samples| s.learn_on(samples).unwrap());
        in_one_go_or_in_parts(|s, samples| {
            let mut plan = SharePlan::but(samples == ALL_SAMPLES);
            plan.by_weight = samples;
            s.learn_by(&plan);
        });
    }

    fn in_one_go_or_in_parts(learn: impl Fn(&mut PreflopSolver, u32)) {
        let on = |s: &mut PreflopSolver, samples: u32, rounds: u32| {
            learn(s, samples);
            (0..rounds).for_each(|_| s.iterate());
        };
        let plain = || four_seats(serde_json::json!({}));
        let (mut through, mut parts, mut every) = (plain(), plain(), plain());
        on(&mut through, 64, 9);
        on(&mut parts, 64, 4);
        let file = std::env::temp_dir().join(format!("gtopen-share-{}.gtop", std::process::id()));
        parts.save_game(file.to_str().unwrap()).unwrap();
        let mut parts = PreflopSolver::load_game(file.to_str().unwrap(), equities()).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(parts.learning_samples(), ALL_SAMPLES, "a save has no share");
        on(&mut parts, 64, 5);
        assert!(parts.arena_snapshot() == through.arena_snapshot());
        on(&mut every, ALL_SAMPLES, 9);
        assert!(every.arena_snapshot() != through.arena_snapshot());
        // and from here on every sample, whatever it learned on before
        on(&mut through, ALL_SAMPLES, 3);
        on(&mut parts, ALL_SAMPLES, 3);
        assert!(parts.arena_snapshot() == through.arena_snapshot());
    }

    /// The amounts of a side game do not go by the samples: a pass on a
    /// window counts them in full, and over all windows a pot of three or four
    /// is worth what it is on every sample.
    #[test]
    fn a_window_prices_a_side_game_in_full() {
        let short = serde_json::json!([5.0, 12.0, 7.0, 9.0]);
        let squid = serde_json::json!({"kind": "squid", "amount": 3.0, "held": [0, 1, 0, 0]});
        let mut s = four_seats(serde_json::json!({"stacks": short, "add_allin": true,
            "side_game": squid}));
        let plain = four_seats(serde_json::json!({"stacks": short, "add_allin": true}));
        let reaches = ranges(4);
        let value = |s: &PreflopSolver, node: usize, seat: usize| {
            let mut v = [0f32; NUM_CLASSES];
            s.terminal_value(node, seat, &reaches, &mut v);
            v.map(|x| x as f64)
        };
        let far = |a: &[f64], b: &[f64]| {
            let apart = a.iter().zip(b).map(|(x, y)| (x - y).abs());
            apart.fold(0f64, f64::max)
        };
        s.learn_on(64).unwrap();
        let (mut pots, mut sides) = (0, 0);
        for node in 0..s.nodes.len() {
            let nd = &s.nodes[node];
            if nd.kind != crate::preflop::KIND_POT_SHARE || nd.live.count_ones() < 3 {
                continue;
            }
            (pots, sides) = (pots + 1, sides + usize::from(!nd.side_pots.is_empty()));
            for seat in 0..4 {
                s.share.close();
                let every = value(&s, node, seat);
                assert!(
                    far(&every, &value(&plain, node, seat)) > 0.3,
                    "{node} {seat}"
                );
                let mut mean = [0f64; NUM_CLASSES];
                for w in 0..WINDOWS {
                    s.share.walk = Walk::Learning(w * WINDOW_STEP);
                    let some = value(&s, node, seat);
                    let each = mean.iter_mut().zip(some);
                    each.for_each(|(mean, x)| *mean += x / WINDOWS as f64);
                }
                let off = far(&mean, &every);
                assert!(off < 2e-5, "terminal {node}, seat {seat}: {off} bb apart");
            }
        }
        assert!(
            pots > 10 && sides > 3,
            "{pots} pots, {sides} with side pots"
        );
    }

    /// Kinds of pots the samples price, a game for each: plain ones, side pots
    /// with blockers, payouts, bounties, a side game, five seats, and a hero
    /// who trusts a read by half.
    fn game(kind: usize) -> Option<(&'static str, PreflopSolver)> {
        let short = serde_json::json!([5.0, 12.0, 7.0, 9.0]);
        let payouts = [50.0, 30.0, 20.0];
        let (name, changes) = match kind {
            0 | 1 => (["plain", "a read"][kind], serde_json::json!({})),
            2 => (
                "side pots and blockers",
                serde_json::json!({"stacks": short, "add_allin": true, "card_removal": true}),
            ),
            3 => (
                "payouts",
                serde_json::json!({"stacks": short, "add_allin": true, "rake_pct": 0.0,
                    "icm": {"payouts": payouts}}),
            ),
            4 => (
                "bounties",
                serde_json::json!({"stacks": short, "add_allin": true, "rake_pct": 0.0,
                    "icm": {"payouts": payouts, "bounties": {"start": 5.0,
                        "seats": [5.0, 20.0, 5.0, 10.0], "elsewhere": 0.0, "paid": 0.5}}}),
            ),
            5 => (
                "a side game",
                serde_json::json!({"stacks": short, "add_allin": true, "side_game": {
                    "kind": "stand_up", "amount": 4.0, "standing": [true, false, true, true]}}),
            ),
            6 => (
                "five seats",
                serde_json::json!({"positions": ["HJ", "CO", "BTN", "SB", "BB"],
                    "posts": [0.0, 0.0, 0.0, 0.5, 1.0]}),
            ),
            _ => return None,
        };
        let mut s = four_seats(changes);
        if name == "a read" {
            (0..60).for_each(|_| s.iterate());
            let maniac = archetypes().into_iter().find(|(name, _)| *name == "Maniac");
            let profile = s.generate_profile(3, &maniac.unwrap().1, "Maniac");
            let profiles = vec![None, None, None, Some(profile.unwrap().0)];
            s.set_table(vec![false; 4], profiles).unwrap();
            (0..60).for_each(|_| s.iterate());
            s.set_hero(Some(1)).unwrap();
            s.set_trust(Some(0.5)).unwrap();
        }
        Some((name, s))
    }

    /// The gap falls as with every sample, for each kind of pot the samples
    /// price.
    #[test]
    fn a_share_gets_a_game_as_close() {
        for kind in 0.. {
            let Some((name, mut some)) = game(kind) else {
                break;
            };
            let [mut fewer, mut every] = [(); 2].map(|_| game(kind).unwrap().1);
            some.learn_on(64).unwrap();
            fewer.learn_by(&SharePlan::but(false));
            let mut after = |rounds: usize| {
                [&mut some, &mut fewer, &mut every].map(|s| {
                    (0..rounds).for_each(|_| s.iterate());
                    total(s)
                })
            };
            let (before, [some, fewer, every]) = (after(60), after(120));
            println!("{name}: {some:.5} on 64 samples, {fewer:.5} by weight, {every:.5} on all");
            for (gap, before) in [some, fewer].into_iter().zip(before) {
                assert!(gap < before, "{name}: {gap} after {before}");
                assert!(gap < 1.3 * every + 0.01, "{name}: {gap} and {every}");
            }
        }
    }

    /// A check of a solve that learns by weight finds what one on every sample
    /// does, and what is read afterwards is on every sample again.
    #[test]
    fn a_check_by_weight_finds_the_same_gap() {
        for kind in 0.. {
            let Some((name, mut s)) = game(kind) else {
                break;
            };
            s.learn_by(&SharePlan::but(false));
            (0..150).for_each(|_| s.iterate());
            let every = s.gaps_and_evs();
            let some = s.check_accuracy();
            assert_eq!(s.gaps_and_evs(), every);
            let apart = |a: &[f64], b: &[f64]| {
                let off = a.iter().zip(b).map(|(a, b)| (a - b).abs());
                off.fold(0.0, f64::max)
            };
            let off = [apart(&some.0, &every.0), apart(&some.1, &every.1)];
            println!("{name}: {:.1e} and {:.1e} bb off", off[0], off[1]);
            assert!(off.iter().all(|&off| off > 0.0 && off < 1e-6), "{off:?}");
            for plan in [None, Some(SharePlan::but(true))] {
                match plan {
                    Some(plan) => s.learn_by(&plan),
                    None => s.learn_on(64).unwrap(),
                }
                assert_eq!(s.check_accuracy(), every);
            }
            // a round that broke off
            s.learn_by(&SharePlan::but(false));
            s.share.open(150, 2);
            assert_ne!(s.gaps_and_evs(), every);
            s.read_every_sample();
            assert_eq!(s.gaps_and_evs(), every);
        }
    }

    /// Which samples a pot reads does not go by the threads that work on it.
    #[test]
    fn a_solve_by_weight_is_the_same_on_any_number_of_threads() {
        let on = |threads: usize| {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
            pool.build().unwrap().install(|| {
                let mut s = game(6).unwrap().1;
                s.learn_by(&SharePlan::but(false));
                (0..10).for_each(|_| s.iterate());
                (s.check_accuracy(), s.arena_snapshot())
            })
        };
        assert!(on(1) == on(4));
    }

    /// A pot counts for what can be won there: one of few chips reads its
    /// whole share when much hangs on it.
    #[test]
    fn a_pot_counts_for_what_is_at_stake() {
        let mut reaches = ranges(4);
        for reach in reaches.iter_mut().flatten() {
            *reach *= 0.05;
        }
        // how far one seat's values are from those on the whole share, at worst
        let off = |stacks: [f64; 4], prize: f64| {
            let mut game = serde_json::json!({"stacks": stacks, "add_allin": true});
            if prize > 0.0 {
                game["side_game"] =
                    serde_json::json!({"kind": "seat_prize", "amount": prize, "seat": 2});
            }
            let mut s = four_seats(game);
            let mut off = 0f32;
            for node in 0..s.nodes.len() {
                let nd = &s.nodes[node];
                let many = nd.live.count_ones() >= 3 && nd.live & 1 << 2 != 0;
                if nd.kind != crate::preflop::KIND_POT_SHARE || !many {
                    continue;
                }
                let [some, whole] = [true, false].map(|by_weight| {
                    s.share = Share {
                        samples: 64,
                        by_weight,
                        walk: Walk::Learning(LANES * node % SAMPLES),
                    };
                    let mut v = [0f32; NUM_CLASSES];
                    s.terminal_value(node, 2, &reaches, &mut v);
                    v
                });
                for (a, b) in some.iter().zip(whole) {
                    off = off.max((a - b).abs());
                }
            }
            off
        };
        let [one_pot, side_pots] = [[9.0; 4], [5.0, 12.0, 7.0, 9.0]];
        assert_eq!(off(one_pot, 400.0), 0.0);
        // (side pots have no part in the prize)
        assert!(off(side_pots, 400.0) < 1e-3);
        for stacks in [one_pot, side_pots] {
            assert!(off(stacks, 0.0) > 1e-4 && off(stacks, 1.0) > 1e-4);
        }
    }
}
