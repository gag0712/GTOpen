//! When a solve should measure its accuracy.
//!
//! A check never changes a solve, but it costs as much as some rounds, and a
//! solve only learns that it is done from a check. Checking every so many
//! rounds therefore spends most of its checks far from the target, where
//! nothing can come of them. The plan keeps that spacing as a grid and leaves
//! out the checks that have no chance of being the last one: a solve's gap
//! falls roughly as a power of the round count, so a line through the last
//! checks (both on a log scale) says about when the target will be met, and
//! the next check goes most of the way there.
//!
//! So a solve still ends only on a check that meets its target, and never at
//! a round where the plain spacing would not have looked. On recorded solves
//! (`tools/research/check_timing.py`) it ended at the very same round for
//! every target tried, with half to a third of the checks.
//!
//! The plan reads nothing but rounds and gaps, never the clock: the same solve
//! must stop at the same round on every machine and on every run. (`ends` does
//! read it. That is for the person who waits; no solve goes by it.)

use std::time::{Duration, Instant};

use crate::preflop::sample_share;

/// How far of the way to the expected round the next check goes.
const REACH: f64 = 0.85;
/// The slope is read between the last check and one at this share of its round.
const WINDOW: f64 = 0.5;
/// The rounds may grow by this much between two checks...
const STRETCH: f64 = 0.5;
/// ...and by no more than this many steps of the grid: the figure on screen
/// should not grow old, and a gap that wobbles should not slip by.
const MOST_STEPS: f64 = 4.0;
/// How a gap usually falls: with this power of the round count. Solves of every
/// kind (two and three players, before the flop, after a lock) stay so close to
/// it that `ends` does better with it than with the slope between two checks. On
/// 28 recorded solves half of its guesses in the first half of a solve were
/// within a fifth of the real time and four in five within half of it; by the
/// slope that was 1.3 to 2.3 times off, and up to 2.5 times for four in five...
const USUAL: f64 = 1.9;
/// ...except for a solve that is stuck. It may fall this many times as steeply
/// from here as it did lately, and no slower than `STUCK`.
const PICKS_UP: f64 = 2.5;
const STUCK: f64 = 0.4;

/// Rounds get quicker as a solve goes on: hands give lines up, and what nobody
/// plays costs little. The time one takes falls with about this power of the
/// round count. (After the flop they ended up a fifth to a third quicker than
/// they began, before it as quick as at the start or up to 2.3 times.)
const QUICKER: f64 = 0.2;

/// Rounds between the checks of a postflop solve near its target.
pub const POSTFLOP_EVERY: u32 = 10;
/// The same in the Preflop Lab. Leafnet refreshes on these rounds too, and a
/// check where it just ran does not need it again.
pub const PREFLOP_EVERY: u32 = 50;

/// When one solve checks its accuracy next.
#[derive(Debug, Clone)]
pub struct CheckPlan {
    /// Gaps the solve wants to notice, falling; the last one is its target.
    marks: Vec<f64>,
    /// Checks fall on multiples of this many rounds.
    grid: u32,
    /// A caller's own fixed spacing instead of a plan.
    fixed: Option<u32>,
    /// The checks since the start: (round, gap).
    seen: Vec<(u32, f64)>,
    next: u32,
    /// The last check on the clock, and what `ends` said then.
    clock: Option<(u32, Instant)>,
    ends: Option<Instant>,
}

impl CheckPlan {
    /// A plan for a solve that stands at round `base` and would look every
    /// `grid` rounds. `marks`: the target, and before it any larger gap at
    /// which the solve changes its ways. The first check is `first` steps of
    /// the grid away.
    pub fn new(base: u32, marks: &[f64], grid: u32, first: u32) -> CheckPlan {
        let mut marks = marks.to_vec();
        marks.sort_by(|a, b| b.total_cmp(a));
        let grid = grid.max(1);
        CheckPlan {
            marks,
            grid,
            fixed: None,
            seen: Vec::new(),
            next: on_grid(grid, base, (first * grid) as f64),
            clock: None,
            ends: None,
        }
    }

    /// Two or three players after the flop; `target` in % of the pot.
    pub fn postflop(base: u32, target: f64) -> CheckPlan {
        CheckPlan::new(base, &[target], POSTFLOP_EVERY, 1)
    }

    /// The Preflop Lab; `target` is the summed gap in bb. `slow`: every seat
    /// still learns and Leafnet prices the flops. Its first refresh comes with
    /// the first step and moves everything, so nothing can end there. On the
    /// way to a low target it also looks for the gaps at which its rounds learn
    /// on more samples (`SharePlan`).
    pub fn preflop(base: u32, target: f64, slow: bool) -> CheckPlan {
        let first = if base == 0 && slow { 2 } else { 1 };
        let mut marks: Vec<f64> = sample_share::marks().filter(|&m| m > target).collect();
        marks.push(target);
        CheckPlan::new(base, &marks, PREFLOP_EVERY, first)
    }

    /// Check every `rounds` rounds from `base` on instead (a caller that asks
    /// for its own spacing).
    pub fn every(mut self, base: u32, rounds: Option<u32>) -> CheckPlan {
        self.fixed = rounds.map(|n| n.max(1));
        if self.fixed.is_some() {
            self.restart(base);
        }
        self
    }

    /// The averages started again at round `base`: earlier checks say nothing now.
    pub fn restart(&mut self, base: u32) {
        self.seen.clear();
        (self.clock, self.ends) = (None, None);
        self.next = match self.fixed {
            Some(n) => base.saturating_add(n),
            None => on_grid(self.grid, base, self.grid as f64),
        };
    }

    /// Whether the solve should check now that `round` is done.
    pub fn due(&self, round: u32) -> bool {
        round >= self.next
    }

    /// A check at `round` found this gap: plan the next one.
    pub fn measured(&mut self, round: u32, gap: f64) {
        self.next = match self.fixed {
            Some(n) => round.saturating_add(n),
            None => on_grid(self.grid, round, self.step(round, gap)),
        };
        self.seen.push((round, gap));
    }

    /// About when the solve will be done, for people to read: at the check that
    /// finds it at its target, or after round `last` at the latest. To be asked
    /// at each check, right after `measured`. None until two checks show how
    /// fast it goes.
    pub fn ends(&mut self, last: u32) -> Option<Instant> {
        self.ends_from(last, Instant::now())
    }

    fn ends_from(&mut self, last: u32, now: Instant) -> Option<Instant> {
        let &(round, gap) = self.seen.last()?;
        let before = self.clock.replace((round, now));
        let target = *self.marks.last()?;
        let new = || {
            let (from, then) = before.filter(|b| b.0 < round)?;
            // (at its target it waits for something else, a fit)
            if !gap.is_finite() || gap <= target {
                return None;
            }
            let lately = self.power(round, gap).unwrap_or(USUAL);
            let power = (PICKS_UP * lately).clamp(STUCK, USUAL);
            let rounds = round as f64 * ((gap / target).powf(1.0 / power) - 1.0);
            // it ends on a check
            let every = self.fixed.unwrap_or(self.grid) as f64;
            let end = round as f64 + (rounds / every).ceil() * every;
            let end = end.max(self.next as f64).min(last as f64);
            let work = |rounds: f64| rounds.powf(1.0 - QUICKER);
            let done = work(round as f64);
            let pace = now.duration_since(then).as_secs_f64() / (done - work(from as f64));
            let left = pace * (work(end) - done).max(0.0);
            now.checked_add(Duration::try_from_secs_f64(left).ok()?)
        };
        // (a check that tells nothing leaves what was said before)
        self.ends = new().or(self.ends);
        self.ends
    }

    /// Rounds from a check at `round` to the next one.
    fn step(&self, round: u32, gap: f64) -> f64 {
        let (n, near) = (round as f64, self.grid as f64);
        let far = (STRETCH * n).clamp(near, MOST_STEPS * near);
        let Some(&mark) = self.marks.iter().find(|&&m| gap > m) else {
            // at its target and waiting for something else (a fit)
            return near;
        };
        match self.expected(round, gap, mark) {
            Some(expected) => (REACH * (expected - n)).clamp(near, far),
            // no slope yet, or the gap went up
            None => (far / 2.0).max(near),
        }
    }

    /// The round at which the gap is expected to reach `mark`. The plan rather
    /// looks too early than too late, so nothing falls slower than 1/round.
    fn expected(&self, round: u32, gap: f64, mark: f64) -> Option<f64> {
        let power = self.power(round, gap)?.clamp(1.0, 4.0);
        Some(round as f64 * (gap / mark).powf(1.0 / power))
    }

    /// The power of the rounds with which the gap fell to `gap` lately. None
    /// before the second check, and when no check had a larger gap.
    fn power(&self, round: u32, gap: f64) -> Option<f64> {
        let mut from = None;
        for &(n, g) in self.seen.iter().rev() {
            if g > gap {
                from = Some((n, g));
                if (n as f64) <= WINDOW * round as f64 {
                    break;
                }
            }
        }
        let (n, g) = from?;
        Some((g / gap).ln() / (round as f64 / n as f64).ln())
    }
}

/// The multiple of `grid` nearest to `from + step`, later than `from`.
fn on_grid(grid: u32, from: u32, step: f64) -> u32 {
    let to = ((from as f64 + step) / grid as f64).round() as u32;
    to.max(from / grid + 1).saturating_mul(grid)
}

/// Copies of a running solve from the graphics card, for browsing it before
/// it ends. They change nothing in the solve, so unlike the checks they go by
/// the clock: a small share of the time, whatever the size of the solve.
#[derive(Debug)]
pub struct CopyPace {
    last: Instant,
    wait: Duration,
    /// The checks so far, and the gap the last one found (% of the pot).
    checks: u32,
    gap: Option<f64>,
    /// The gap when the last copy was made.
    shown: Option<f64>,
}

impl Default for CopyPace {
    fn default() -> Self {
        CopyPace::new()
    }
}

impl CopyPace {
    /// Never more often than this.
    const LEAST: Duration = Duration::from_secs(1);
    /// Solving time for each second of copying.
    const SOLVING: u32 = 20;
    /// Within this much of the pot the strategies say something.
    const READABLE: f64 = 10.0;
    /// Within this much the page opens Browse (`OPEN_AT` in `live_solve.js`).
    const OPENS: f64 = 1.5;

    pub fn new() -> CopyPace {
        CopyPace {
            last: Instant::now(),
            wait: CopyPace::LEAST,
            checks: 0,
            gap: None,
            shown: None,
        }
    }

    /// One that is due (tests).
    #[doc(hidden)]
    pub fn waited() -> CopyPace {
        CopyPace {
            wait: Duration::ZERO,
            ..CopyPace::new()
        }
    }

    pub fn due(&self) -> bool {
        self.last.elapsed() >= self.wait
    }

    /// A check after the flop found this gap, in % of the pot.
    pub fn measured(&mut self, gap: f64) {
        self.checks += 1;
        self.gap = Some(gap);
    }

    /// `due` for a solve after the flop, whose checks are `measured`. A copy
    /// of a big flop takes seconds and the next one waits twenty times as
    /// long, so with the first after round one Browse showed an even split
    /// for minutes. The first now waits until it says something, and a later
    /// one comes sooner when the solve got much better since, or good enough
    /// to open Browse.
    pub fn due_to_read(&self) -> bool {
        let Some(gap) = self.gap else { return false };
        let since = self.last.elapsed();
        let Some(was) = self.shown else {
            return since >= CopyPace::LEAST && (gap <= CopyPace::READABLE || self.checks >= 3);
        };
        let better = was >= 4.0 * gap || (was > CopyPace::OPENS && gap <= CopyPace::OPENS);
        since >= self.wait || (better && since >= CopyPace::LEAST.max(self.wait * 2 / 5))
    }

    /// Make a copy, timing it. The card must have finished its queued rounds.
    pub fn copied<T>(&mut self, copy: impl FnOnce() -> T) -> T {
        self.shown = self.gap;
        let t = Instant::now();
        let out = copy();
        self.wait = CopyPace::LEAST.max(t.elapsed() * CopyPace::SOLVING);
        self.last = Instant::now();
        out
    }

    /// The solve was copied for another reason just now.
    pub fn fresh(&mut self) {
        self.last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rounds a plan checks at on a solve whose gap is `gap(round)`.
    fn checks(mut plan: CheckPlan, target: f64, gap: impl Fn(u32) -> f64) -> Vec<u32> {
        let mut out = Vec::new();
        for round in 1..=1_000_000 {
            if plan.due(round) {
                out.push(round);
                if gap(round) <= target {
                    return out;
                }
                plan.measured(round, gap(round));
            }
        }
        panic!("never at {target}: {out:?}");
    }

    #[test]
    fn a_solve_ends_where_the_plain_spacing_ends_it_with_fewer_checks() {
        for power in [1.0, 1.3, 2.0, 3.0] {
            for met in [3u32, 10, 57, 140, 333, 900, 2500] {
                let target = 0.3;
                let gap = |n: u32| target * (met as f64 / n as f64).powf(power);
                let seen = checks(CheckPlan::postflop(0, target), target, gap);
                let plain = met.div_ceil(10) * 10;
                assert_eq!(seen.last(), Some(&plain), "{met} {power}: {seen:?}");
                assert!(seen.iter().all(|n| n % 10 == 0), "{seen:?}");
                assert!(seen.len() as u32 <= 6 + plain / 30, "{met}: {seen:?}");
            }
        }
    }

    #[test]
    fn a_bumpy_solve_still_ends_on_a_check_that_meets_the_target() {
        // the bumps are a fifth of the gap either way
        let gap = |n: u32| 30.0 / n as f64 * (1.0 + 0.2 * (n as f64 / 7.0).sin());
        for target in [1.0, 0.3, 0.05] {
            let end = *checks(CheckPlan::postflop(0, target), target, gap)
                .last()
                .unwrap();
            assert!(gap(end) <= target);
            assert!(end as f64 <= 1.2 * 30.0 / target + 40.0, "{target}: {end}");
        }
    }

    #[test]
    fn no_target_and_flat_or_odd_gaps_keep_checking() {
        for gap in [0.0, 1e-300, 1.0, f64::INFINITY, f64::NAN] {
            for target in [0.0, 0.005] {
                let mut plan = CheckPlan::preflop(0, target, false);
                let mut last = 0;
                for _ in 0..12 {
                    let round = (last + 1..).find(|&n| plan.due(n)).unwrap();
                    assert!(round <= last + 200, "{gap} {target}: {last} {round}");
                    plan.measured(round, gap);
                    last = round;
                }
            }
        }
    }

    #[test]
    fn preflop_looks_for_its_target_and_the_gaps_that_change_its_rounds() {
        let gap = |n: u32| 0.01 * (690.0 / n as f64).powi(2);
        let seen = checks(CheckPlan::preflop(0, 0.005, true), 0.005, gap);
        assert_eq!(seen, [100, 150, 250, 400, 600, 800, 950, 1000]);
        // far below, a check falls right behind every gap at which its rounds
        // learn on more samples
        let seen = checks(CheckPlan::preflop(0, 0.0005, true), 0.0005, gap);
        for mark in sample_share::marks() {
            let first = (50..).step_by(50).find(|&n| gap(n) <= mark).unwrap();
            assert!(seen.contains(&first), "{mark}: {first} not in {seen:?}");
        }
        // a game that may be done in a moment: from the first step on
        assert!(CheckPlan::preflop(0, 0.005, false).due(50));
        // gone on after STOP at an odd round: back on the refresh rounds
        let plan = CheckPlan::preflop(623, 0.005, true);
        assert!(!plan.due(649) && plan.due(650));
    }

    #[test]
    fn a_fixed_spacing_is_kept_to_the_round() {
        let mut plan = CheckPlan::postflop(7, 0.0).every(7, Some(10));
        let mut seen = Vec::new();
        for round in 8..60 {
            if plan.due(round) {
                seen.push(round);
                plan.measured(round, 1.0 / round as f64);
            }
            if round == 40 {
                plan.restart(40);
            }
        }
        assert_eq!(seen, [17, 27, 37, 50]);
    }

    #[test]
    fn a_restart_looks_again_soon() {
        let mut plan = CheckPlan::postflop(0, 0.3);
        assert!(!plan.due(9) && plan.due(10));
        plan.measured(400, 0.4);
        plan.restart(20);
        assert!(!plan.due(29) && plan.due(30));
    }

    /// What `ends` says at each check of a solve whose rounds take two seconds
    /// and whose gap is `gap(round)`: (round, seconds it says are left).
    fn said(
        mut plan: CheckPlan,
        last: u32,
        rounds: u32,
        gap: impl Fn(u32) -> f64,
    ) -> Vec<(u32, Option<f64>)> {
        let began = Instant::now();
        let mut out = Vec::new();
        for round in 1..=rounds {
            if plan.due(round) {
                plan.measured(round, gap(round));
                let now = began + at(round);
                let ends = plan.ends_from(last, now);
                out.push((
                    round,
                    ends.map(|t| t.saturating_duration_since(now).as_secs_f64()),
                ));
            }
        }
        out
    }

    /// When a round is done, in a solve whose rounds get quicker as usual.
    fn at(round: u32) -> Duration {
        Duration::from_secs_f64((round as f64).powf(1.0 - QUICKER))
    }

    fn between(from: u32, to: u32) -> f64 {
        (at(to) - at(from)).as_secs_f64()
    }

    /// The same moment but for rounding.
    fn near(said: Option<Instant>, want: Instant) -> bool {
        let off = said.map(|t| t.max(want) - t.min(want));
        off.is_some_and(|off| off < Duration::from_millis(1))
    }

    #[test]
    fn it_says_how_long_a_solve_still_takes() {
        // (falls with this power, how far off the guess may be)
        for (power, off) in [(1.9, 1.01), (1.6, 1.6), (2.3, 1.9)] {
            // the target is met at round 300
            let gap = |n: u32| 0.3 * (300.0 / n as f64).powf(power);
            let seen = said(CheckPlan::postflop(0, 0.3), 100_000, 299, gap);
            assert_eq!(seen[0].1, None, "one check says nothing");
            assert!(seen.len() > 3);
            for &(round, left) in &seen[1..] {
                let (left, real) = (left.unwrap(), between(round, 300));
                // (a check later or earlier is a step of the grid)
                let step = 1.1 * between(290, 300);
                let near = left <= off * real + step && left >= real / off - step;
                assert!(near, "{power} {round}: {left} {real}");
            }
        }
        // the end is a check, so it is never nearer than the next one
        let mut plan = CheckPlan::postflop(0, 0.3);
        let t = Instant::now();
        plan.measured(100, 0.4);
        plan.ends_from(1000, t + at(100));
        plan.measured(120, 0.301);
        assert!(near(plan.ends_from(1000, t + at(120)), t + at(130)));
    }

    #[test]
    fn a_solve_that_is_stuck_does_not_say_it_is_nearly_done() {
        let gap = |n: u32| 0.36 * (400.0 / n as f64).powf(0.1);
        let seen = said(CheckPlan::postflop(0, 0.3), 100_000, 400, gap);
        let &(round, left) = seen.last().unwrap();
        let (left, half) = (left.unwrap(), between(round, round + round / 2));
        assert!(left > half, "{round}: {left} {half}");
    }

    #[test]
    fn the_last_round_ends_a_solve_that_does_not_get_there() {
        for target in [0.0, 0.01] {
            let seen = said(CheckPlan::postflop(0, target), 100, 99, |n| 30.0 / n as f64);
            let &(round, left) = seen.last().unwrap();
            assert!((left.unwrap() - between(round, 100)).abs() < 1e-3);
        }
        // gone on from round 400 for 100 more
        let gap = |n: u32| 300.0 / n as f64;
        let seen = said(CheckPlan::postflop(400, 0.0), 500, 440, gap);
        let (round, left) = seen[1];
        assert!((left.unwrap() - between(round, 500)).abs() < 1e-3);
    }

    #[test]
    fn a_check_that_says_nothing_leaves_what_was_said() {
        let mut plan = CheckPlan::postflop(0, 0.3);
        let t = Instant::now();
        plan.measured(10, 3.0);
        assert_eq!(plan.ends_from(1000, t + at(10)), None);
        plan.measured(20, 1.5);
        // 20 * 5^(1/1.9) = 46.7, so the check at 50 finds it
        assert!(near(plan.ends_from(1000, t + at(20)), t + at(50)));
        // the gap went up: from here on as usual, 30 * 11.7^(1/1.9) = 109
        plan.measured(30, 3.5);
        let said = plan.ends_from(1000, t + at(30));
        assert!(near(said, t + at(110)));
        for odd in [f64::NAN, f64::INFINITY, 0.2] {
            plan.measured(40, odd);
            assert_eq!(plan.ends_from(1000, t + at(40)), said);
        }
        // the averages started again: nothing is known
        plan.restart(40);
        plan.measured(50, 1.0);
        assert_eq!(plan.ends_from(1000, t + at(50)), None);
    }

    #[test]
    fn copies_wait_in_proportion_to_what_they_cost() {
        let mut pace = CopyPace::new();
        assert!(!pace.due());
        pace.copied(|| std::thread::sleep(Duration::from_millis(100)));
        assert!(pace.wait >= Duration::from_secs(2) && !pace.due());
        assert!(CopyPace::waited().due());
    }

    #[test]
    fn the_first_copy_after_the_flop_is_one_to_read() {
        let ago = |s: u64| Instant::now() - Duration::from_secs(s);
        let mut pace = CopyPace::new();
        pace.last = ago(60);
        assert!(!pace.due_to_read(), "nothing measured yet");
        pace.measured(45.0);
        assert!(!pace.due_to_read());
        pace.measured(7.0);
        assert!(pace.due_to_read());
        // a small solve is there within the first second
        pace.last = Instant::now();
        assert!(!pace.due_to_read());

        // a small pot between deep stacks stays far off for long
        let mut deep = CopyPace::new();
        deep.last = ago(2);
        for gap in [160.0, 90.0] {
            deep.measured(gap);
            assert!(!deep.due_to_read());
        }
        deep.measured(60.0);
        assert!(deep.due_to_read());
    }

    #[test]
    fn a_much_better_solve_is_copied_sooner() {
        let ago = |s: u64| Instant::now() - Duration::from_secs(s);
        // a copy of six seconds at a gap of `was`: is one due `s` seconds later?
        let due = |was: f64, gap: f64, s: u64| {
            let mut pace = CopyPace::new();
            pace.measured(was);
            pace.copied(|| ());
            (pace.wait, pace.last) = (Duration::from_secs(120), ago(s));
            pace.measured(gap);
            pace.due_to_read()
        };
        assert!(due(7.0, 6.9, 121) && !due(7.0, 6.9, 119));
        // four times as near
        assert!(due(8.0, 2.0, 49) && !due(8.0, 2.1, 49) && !due(8.0, 2.0, 47));
        // near enough to open Browse, and only once
        assert!(due(3.0, 1.5, 49) && !due(1.4, 1.0, 49));
        // never twice within a second, however quick a copy is
        let mut pace = CopyPace::new();
        pace.measured(8.0);
        pace.copied(|| ());
        pace.measured(0.1);
        assert!(!pace.due_to_read());
    }
}
