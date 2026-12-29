//! Independent Chip Model (Malmuth–Harville) for tournament payoffs.
//!
//! A player's chance of finishing first is their share of the chips; given
//! the players placed above, the chance of taking the next place is their
//! share of the chips still unplaced. Expected prize is the sum over places
//! of payout times that probability.
//!
//! Counted by who has been placed so far, the work doubles with every player
//! who has a stack of their own. [`Race`] counts the same chances another
//! way. Give every player a clock that rings once, at a random moment, the
//! more chips the sooner (exponential, at a rate equal to the stack). The
//! first to ring is each player with the chance of their share of the chips,
//! and because such a clock does not know how long it has been waiting, so is
//! the next one among those still quiet: the clocks ring in the order of
//! finish.
//!
//! At any one moment the clocks have nothing to do with each other, and that
//! makes it short. A player's prize is the sum over the moments at which
//! their clock can ring, each with what the place pays that they then take,
//! and the place hangs on no more than how many others have rung by then. The
//! field at other tables is the same after every way a hand can end, so its
//! part in that is counted once.
use rayon::prelude::*;

pub mod bounty;
pub mod postflop;

/// Players of equal stacks at other tables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Group {
    pub stack: f64,
    pub count: usize,
}

/// How far apart the moments of a race lie on their axis (see `Race::new`).
///
/// The more clocks there are, as far as places are paid, the more suddenly
/// the paid places are gone, in proportion to the root of that number, and
/// the steps have to be short enough for that. What even steps miss of such a
/// sum falls with the square of their number in the exponent: at these it is
/// under 1e-13 of the first prize, where steps a fifth longer would already
/// miss a hundred times as much. The tests count place by place as well.
fn step(players: usize, places: usize) -> f64 {
    0.9 / ((players as f64).min(1.2 * places as f64) + 10.0).sqrt()
}

/// The most additions a field may take to be priced: a second or two.
const MOST_WORK: f64 = 2e10;

/// Whether the field beside a table of `seats` players is small enough to be
/// priced with this many paid places.
pub fn fits(seats: usize, groups: &[Group], payouts: usize) -> bool {
    let Some(players) = groups.iter().try_fold(seats, |n, g| n.checked_add(g.count)) else {
        return false;
    };
    let places = payouts.min(players);
    // each group on every place, as often as the groups are halved
    let numbers = |g: &Group| (g.count as f64 + 1.0).min(10.0 * (g.count as f64).sqrt() + 2.0);
    let work: f64 = groups.iter().map(numbers).sum();
    let kept = if groups.len() > 1 { places } else { seats };
    let halved = (groups.len().max(1) as f64).log2() + 1.0;
    60.0 / step(players, places) * work * kept as f64 * halved <= MOST_WORK
}

/// By a moment, the chance that the clock of a stack is still quiet, and that
/// it has rung.
fn quiet_or_rung(stack: f64, moment: f64) -> (f64, f64) {
    let x = -stack * moment;
    (x.exp(), -x.exp_m1())
}

/// How many of `count` clocks have rung: the first number with a chance worth
/// counting, and the chances from there on.
fn rings(count: usize, (quiet, rung): (f64, f64)) -> (usize, Vec<f64>) {
    const NOTHING: f64 = 1e-18;
    // from the likeliest number down and up, each chance from the one before
    let top = (((count as f64 + 1.0) * rung) as usize).min(count);
    let mut chances = vec![1.0];
    let mut last = 1.0;
    for n in (1..=top).rev() {
        last *= n as f64 * quiet / ((count - n + 1) as f64 * rung);
        if last < NOTHING {
            break;
        }
        chances.push(last);
    }
    let first = top + 1 - chances.len();
    chances.reverse();
    last = 1.0;
    for n in top..count {
        last *= (count - n) as f64 * rung / ((n + 1) as f64 * quiet);
        if last < NOTHING {
            break;
        }
        chances.push(last);
    }
    let all: f64 = chances.iter().sum();
    chances.iter_mut().for_each(|chance| *chance /= all);
    (first, chances)
}

/// What the next `kept` places pay on average, when `pays` says what each
/// pays and `count` more clocks, with these chances, may ring before.
fn past(mut pays: Vec<f64>, kept: usize, count: usize, chances: (f64, f64)) -> Vec<f64> {
    if count > 6 {
        let (first, rings) = rings(count, chances);
        let mut out = vec![0.0; kept];
        for (n, chance) in (first..pays.len()).zip(rings) {
            for (out, pay) in out.iter_mut().zip(&pays[n..]) {
                *out += chance * pay;
            }
        }
        return out;
    }
    // so few are quicker one after the other
    for _ in 0..count {
        for m in 1..pays.len() {
            pays[m - 1] = chances.0 * pays[m - 1] + chances.1 * pays[m];
        }
        if let Some(last) = pays.last_mut() {
            *last *= chances.0;
        }
    }
    pays.truncate(kept);
    pays
}

/// Prices the stacks of one table beside a field that stays as it is, for as
/// many ends of a hand as are asked for.
pub struct Race {
    field: Vec<Group>,
    /// As far as places are paid and there are players to take them.
    payouts: Vec<f64>,
    seats: usize,
    /// The table's chips, and the smallest stack the moments go on for.
    chips: f64,
    least: f64,
    /// The moments, and how much each counts.
    moments: Vec<f64>,
    weights: Vec<f64>,
    /// By how many of the table have rung, and by moment: what the next place
    /// pays on average over how many of the field have.
    pays: Vec<f64>,
}

impl Race {
    /// For a table of `seats` players who have `chips` between them and none
    /// of whom, as long as they have any, has less than `least`.
    pub fn new(seats: usize, chips: f64, least: f64, groups: &[Group], payouts: &[f64]) -> Race {
        let mut field: Vec<Group> = groups.iter().copied().filter(|g| g.count > 0).collect();
        // the largest last: by then few places are left to be looked at
        field.sort_by_key(|g| g.count);
        let elsewhere: usize = field.iter().map(|g| g.count).sum();
        let players = seats + elsewhere;
        let paid = payouts.iter().take(players).rposition(|&x| x > 0.0);
        let payouts = payouts[..paid.map_or(0, |k| k + 1)].to_vec();
        let all = chips + field.iter().map(|g| g.stack * g.count as f64).sum::<f64>();
        let least = field.iter().map(|g| g.stack).fold(least, f64::min);

        // Moments t = e^(x - e^-x) over all the chips, at even steps of x: the
        // sum falls off at both ends faster than any power, so a plain sum
        // comes to the integral. By the first of them nobody has rung, and
        // after the last nobody is quiet.
        let step = step(players, payouts.len());
        let end = ((40.0 * all).ln() - least.ln()).min(700.0);
        let steps = (-3.7 / step).ceil() as i64..=(end / step).ceil() as i64;
        let mut at: Vec<(f64, f64, Vec<f64>)> = steps
            .into_par_iter()
            .map(|k| {
                let x = k as f64 * step;
                let moment = (x - (-x).exp()).exp() / all;
                let mut pays = payouts.clone();
                let mut later = players;
                for g in &field {
                    later -= g.count;
                    let kept = later.max(1).min(payouts.len());
                    pays = past(pays, kept, g.count, quiet_or_rung(g.stack, moment));
                }
                pays.resize(seats.max(1), 0.0);
                (moment, step * moment * (1.0 + (-x).exp()), pays)
            })
            .collect();
        // from some moment on all the prizes are gone
        let most = payouts.iter().copied().fold(0.0, f64::max);
        while at
            .last()
            .is_some_and(|(_, _, pays)| pays.iter().all(|&x| x <= 1e-20 * most))
        {
            at.pop();
        }
        let pays = (0..seats).flat_map(|m| at.iter().map(move |(_, _, pays)| pays[m]));
        Race {
            pays: pays.collect(),
            moments: at.iter().map(|x| x.0).collect(),
            weights: at.iter().map(|x| x.1).collect(),
            field,
            payouts,
            seats,
            chips,
            least,
        }
    }

    /// The expected prize of each player with one of `stacks`, all of them
    /// above 0, when these are all the table has left.
    pub fn prizes(&self, stacks: &[f64]) -> Vec<f64> {
        let mut prizes = vec![0.0; stacks.len()];
        if self.moments.is_empty() {
            return prizes;
        }
        if stacks.len() == 1 && self.field.is_empty() {
            return self.payouts[..1].to_vec(); // the last player left
        }
        let least = stacks.iter().copied().fold(f64::INFINITY, f64::min);
        if least < self.least {
            let race = Race::new(self.seats, self.chips, least, &self.field, &self.payouts);
            return race.prizes(stacks);
        }
        let quiet = |stack: &f64| self.moments.iter().map(|t| (-stack * t).exp()).collect();
        let quiet: Vec<Vec<f64>> = stacks.iter().map(quiet).collect();
        let pays = self.pays[..stacks.len() * self.moments.len()].to_vec();
        self.split(&quiet, pays, &mut prizes);
        prizes.iter_mut().zip(stacks).for_each(|(p, s)| *p *= s);
        prizes
    }

    /// The prizes, for each chip, of the players with the clocks `quiet`, when
    /// `pays` has counted everybody else.
    fn split(&self, quiet: &[Vec<f64>], pays: Vec<f64>, prizes: &mut [f64]) {
        if let [quiet] = quiet {
            let sum = |sum, ((pay, quiet), weight)| sum + pay * quiet * weight;
            prizes[0] = pays.iter().zip(quiet).zip(&self.weights).fold(0.0, sum);
        } else if !quiet.is_empty() {
            let (a, b) = quiet.split_at(quiet.len() / 2);
            let (of_a, of_b) = prizes.split_at_mut(a.len());
            self.split(a, self.counted(pays.clone(), b), of_a);
            self.split(b, self.counted(pays, a), of_b);
        }
    }

    /// `pays` when the clocks `quiet` are counted as well.
    fn counted(&self, mut pays: Vec<f64>, quiet: &[Vec<f64>]) -> Vec<f64> {
        let moments = self.moments.len();
        for quiet in quiet {
            let left = pays.len() - moments;
            for row in (0..left).step_by(moments) {
                let (pays, next) = pays[row..].split_at_mut(moments);
                for ((pay, next), quiet) in pays.iter_mut().zip(next).zip(quiet) {
                    *pay = *next + quiet * (*pay - *next);
                }
            }
            pays.truncate(left);
        }
        pays
    }

    /// The expected prize of each player of each of `groups`, which are the
    /// field, beside a table with these stacks.
    fn field_prizes(&self, stacks: &[f64], groups: &[Group]) -> Vec<f64> {
        let by_moment: Vec<Vec<f64>> = (self.moments.par_iter())
            .map(|&moment| {
                let pays = stacks.iter().fold(self.payouts.clone(), |pays, &stack| {
                    past(pays, self.payouts.len(), 1, quiet_or_rung(stack, moment))
                });
                let mut prizes = vec![0.0; groups.len()];
                split_field(groups, pays, moment, &mut prizes);
                prizes
            })
            .collect();
        let mut prizes = vec![0.0; groups.len()];
        for (at, weight) in by_moment.iter().zip(&self.weights) {
            prizes
                .iter_mut()
                .zip(at)
                .for_each(|(p, x)| *p += weight * x);
        }
        prizes
    }

    /// Expected prize of each player of the table after a hand. `before` and
    /// `after` are their chips before and after it (all `before` > 0). Players
    /// who still have chips share the top places with the field; players who
    /// busted in this hand finish below them all, a larger starting stack
    /// finishing higher, with equal starting stacks splitting the places they
    /// cover.
    pub fn after_hand(&self, before: &[f64], after: &[f64]) -> Vec<f64> {
        let n = before.len();
        assert_eq!(after.len(), n);
        let alive: Vec<usize> = (0..n).filter(|&i| after[i] > 1e-9).collect();
        let mut out = vec![0.0; n];
        let stacks: Vec<f64> = alive.iter().map(|&i| after[i]).collect();
        for (&i, prize) in alive.iter().zip(self.prizes(&stacks)) {
            out[i] = prize;
        }
        let mut busted: Vec<usize> = (0..n).filter(|&i| after[i] <= 1e-9).collect();
        busted.sort_by(|&a, &b| before[b].partial_cmp(&before[a]).unwrap());
        let pay = |place: usize| self.payouts.get(place).copied().unwrap_or(0.0);
        let mut place = alive.len() + self.field.iter().map(|g| g.count).sum::<usize>();
        let mut i = 0;
        while i < busted.len() {
            let mut j = i + 1;
            while j < busted.len() && (before[busted[j]] - before[busted[i]]).abs() <= 1e-9 {
                j += 1;
            }
            let share = (place..place + (j - i)).map(pay).sum::<f64>() / (j - i) as f64;
            for &b in &busted[i..j] {
                out[b] = share;
            }
            place += j - i;
            i = j;
        }
        out
    }
}

/// `Race::split` for the groups of a field at one moment: the prize of a
/// player of each, if it is now that their clock rings.
fn split_field(groups: &[Group], pays: Vec<f64>, moment: f64, prizes: &mut [f64]) {
    if let [g] = groups {
        if g.count > 0 {
            let chances = quiet_or_rung(g.stack, moment);
            prizes[0] = g.stack * chances.0 * past(pays, 1, g.count - 1, chances)[0];
        }
    } else if !groups.is_empty() {
        let (a, b) = groups.split_at(groups.len() / 2);
        let (of_a, of_b) = prizes.split_at_mut(a.len());
        let places = pays.len();
        let counted = |pays, groups: &[Group]| {
            groups.iter().fold(pays, |pays, g| {
                past(pays, places, g.count, quiet_or_rung(g.stack, moment))
            })
        };
        split_field(a, counted(pays.clone(), b), moment, of_a);
        split_field(b, counted(pays, a), moment, of_b);
    }
}

/// Expected prize of each table player and of each player in each group.
/// Every stack must be > 0; `payouts[k]` is the prize for place k+1, places
/// beyond the number of players are ignored and missing places pay 0.
pub fn malmuth_harville_groups(
    stacks: &[f64],
    groups: &[Group],
    payouts: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let least = stacks.iter().copied().fold(f64::INFINITY, f64::min);
    let race = Race::new(stacks.len(), stacks.iter().sum(), least, groups, payouts);
    (race.prizes(stacks), race.field_prizes(stacks, groups))
}

/// [`Race::after_hand`] and the prize of each player in each group, for one
/// hand.
#[cfg(test)]
pub(crate) fn icm_after_hand(
    before: &[f64],
    after: &[f64],
    groups: &[Group],
    payouts: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let alive: Vec<f64> = after.iter().copied().filter(|&x| x > 1e-9).collect();
    let least = alive.iter().copied().fold(f64::INFINITY, f64::min);
    let race = Race::new(before.len(), alive.iter().sum(), least, groups, payouts);
    (
        race.after_hand(before, after),
        race.field_prizes(&alive, groups),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Every player tracked individually.
    fn malmuth_harville(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
        malmuth_harville_groups(stacks, &[], payouts).0
    }

    /// Place by place, by how many of each stack have been placed so far: the
    /// prize of a player of each, given as (stack, how many).
    fn place_by_place(stacks: &[(f64, usize)], payouts: &[f64]) -> Vec<f64> {
        let mut placed = BTreeMap::from([(vec![0; stacks.len()], 1.0)]);
        let mut out = vec![0.0; stacks.len()];
        let players = stacks.iter().map(|x| x.1).sum();
        for prize in payouts.iter().take(players) {
            let mut next: BTreeMap<Vec<usize>, f64> = BTreeMap::new();
            for (gone, chance) in &placed {
                let left = |k: usize| (stacks[k].1 - gone[k]) as f64 * stacks[k].0;
                let rest: f64 = (0..stacks.len()).map(left).sum();
                for k in (0..stacks.len()).filter(|&k| gone[k] < stacks[k].1) {
                    let p = chance * left(k) / rest;
                    out[k] += p * prize / stacks[k].1 as f64;
                    let mut gone = gone.clone();
                    gone[k] += 1;
                    *next.entry(gone).or_default() += p;
                }
            }
            placed = next;
        }
        out
    }

    /// Small and large fields, few places paid and all of them, prizes that
    /// fall slowly and prizes that end at a step, as in a satellite: always
    /// the count place by place, to 13 digits of the first prize.
    #[test]
    fn a_race_is_the_count_place_by_place() {
        let table = [12.0, 33.0, 7.0, 51.0, 28.0, 19.0, 44.0, 9.0, 60.0];
        let mut worst = 0f64;
        for (seats, groups) in [
            (2, vec![]),
            (3, vec![]),
            (9, vec![]),
            (4, vec![(0.02, 1), (1e4, 1)]),
            (3, vec![(25.0, 17)]),
            (3, vec![(25.0, 40), (4.0, 3)]),
            (8, vec![(25.0, 144)]),
            (2, vec![(25.0, 300), (70.0, 30)]),
            (2, vec![(25.0, 2000)]),
        ] {
            let mut stacks: Vec<(f64, usize)> = table[..seats].iter().map(|&s| (s, 1)).collect();
            stacks.extend(&groups);
            let players: usize = stacks.iter().map(|x| x.1).sum();
            let field = groups.iter().map(|&(stack, count)| Group { stack, count });
            let field: Vec<Group> = field.collect();
            for places in [1, 2, 3, 9, 20, 60, players / 2, players - 1, players] {
                if places > players || places == 0 || seats > 4 && places > 160 {
                    continue;
                }
                if players > 1000 && places > 300 || groups.len() == 2 && places > 170 {
                    continue; // takes the slow count too long
                }
                for satellite in [true, false] {
                    let prize = |k: usize| {
                        if satellite {
                            1.0
                        } else {
                            1.0 / (k as f64 + 1.0)
                        }
                    };
                    let payouts: Vec<f64> = (0..places).map(prize).collect();
                    let want = place_by_place(&stacks, &payouts);
                    let (table, others) =
                        malmuth_harville_groups(&table[..seats], &field, &payouts);
                    for (got, want) in table.iter().chain(&others).zip(&want) {
                        worst = worst.max((got - want).abs());
                        assert!(
                            (got - want).abs() < 1e-13,
                            "{seats} and {groups:?}, {places} paid, {satellite}: {got} and {want}"
                        );
                    }
                }
            }
        }
        println!("at worst {worst:.1e} off");
    }

    /// The smallest stack a race was made for is no limit: one below it gets
    /// a race that goes on for longer.
    #[test]
    fn a_race_prices_any_stack() {
        let field = [Group {
            stack: 20.0,
            count: 6,
        }];
        let payouts = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0, 3.0];
        let race = Race::new(3, 90.0, 10.0, &field, &payouts);
        for stacks in [vec![30.0, 40.0, 20.0], vec![1e-7, 89.0], vec![90.0]] {
            let mut all: Vec<(f64, usize)> = stacks.iter().map(|&s| (s, 1)).collect();
            all.push((20.0, 6));
            let want = place_by_place(&all, &payouts);
            for (got, want) in race.prizes(&stacks).iter().zip(&want) {
                assert!((got - want).abs() < 1e-11, "{stacks:?}: {got} and {want}");
            }
        }
    }

    /// Two hundred players with two hundred stacks, on the bubble: no count by
    /// who has been placed could be made of that.
    #[test]
    fn every_player_can_have_a_stack_of_their_own() {
        let table = [25.0, 31.0, 10.0, 40.0, 22.0, 18.0, 3.0, 57.0, 12.0];
        let field: Vec<Group> = (0..191)
            .map(|k| Group {
                stack: 2.0 + 0.37 * k as f64,
                count: 1,
            })
            .collect();
        let payouts: Vec<f64> = (0..190).map(|k| 1.0 / (k as f64 + 1.0)).collect();
        assert!(fits(9, &field, 190));
        let t = std::time::Instant::now();
        let (table_prizes, others) = malmuth_harville_groups(&table, &field, &payouts);
        println!("{:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let paid: f64 = payouts.iter().sum();
        let all = table_prizes.iter().chain(&others).sum::<f64>();
        assert!((all - paid).abs() < 1e-11 * paid, "{all} of {paid}");
        // more chips, more prize, and the same stacks the same
        assert!(others.is_sorted());
        let by_stack = |stack: f64| (stack - 2.0) / 0.37;
        for (stack, prize) in table.iter().zip(&table_prizes) {
            let below = others[by_stack(*stack).floor() as usize];
            let above = others[by_stack(*stack).ceil() as usize];
            assert!((below..=above).contains(prize), "{stack}: {prize}");
        }
    }

    /// Brute force over every finishing order.
    fn brute(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
        fn rec(
            stacks: &[f64],
            payouts: &[f64],
            left: &mut Vec<usize>,
            prob: f64,
            place: usize,
            out: &mut [f64],
        ) {
            if left.is_empty() {
                return;
            }
            let rest: f64 = left.iter().map(|&i| stacks[i]).sum();
            for k in 0..left.len() {
                let i = left[k];
                let p = prob * stacks[i] / rest;
                out[i] += p * payouts.get(place).copied().unwrap_or(0.0);
                left.remove(k);
                rec(stacks, payouts, left, p, place + 1, out);
                left.insert(k, i);
            }
        }
        let mut out = vec![0.0; stacks.len()];
        rec(
            stacks,
            payouts,
            &mut (0..stacks.len()).collect(),
            1.0,
            0,
            &mut out,
        );
        out
    }

    #[test]
    fn matches_brute_force() {
        let cases: Vec<(Vec<f64>, Vec<f64>)> = vec![
            (vec![5000.0, 3000.0, 2000.0], vec![50.0, 30.0, 20.0]),
            (vec![10.0, 20.0, 30.0, 40.0, 5.0], vec![40.0, 25.0, 15.0]),
            (
                vec![12.0, 12.0, 30.0, 7.5, 18.0, 25.0],
                vec![30.0, 20.0, 14.0, 10.0, 0.0, 0.0],
            ),
            (vec![1.0, 2.0], vec![100.0]),
        ];
        for (stacks, payouts) in cases {
            let a = malmuth_harville(&stacks, &payouts);
            let b = brute(&stacks, &payouts);
            for (x, y) in a.iter().zip(&b) {
                assert!(
                    (x - y).abs() < 1e-9,
                    "{stacks:?} {payouts:?}: {a:?} vs {b:?}"
                );
            }
            let paid: f64 = payouts.iter().take(stacks.len()).sum();
            assert!((a.iter().sum::<f64>() - paid).abs() < 1e-9);
        }
    }

    #[test]
    fn known_three_player_value() {
        // 50% / 30% / 20% stacks, 50 / 30 / 20 payouts (hand-checked orders).
        let v = malmuth_harville(&[50.0, 30.0, 20.0], &[50.0, 30.0, 20.0]);
        assert!((v[0] - 38.392857).abs() < 1e-5, "{v:?}");
        assert!((v[1] - 32.75).abs() < 1e-9, "{v:?}");
        assert!((v[2] - 28.857143).abs() < 1e-5, "{v:?}");
    }

    #[test]
    fn winner_take_all_is_linear() {
        let stacks = [3.0, 9.0, 4.5, 13.5];
        let v = malmuth_harville(&stacks, &[1.0]);
        for (x, s) in v.iter().zip(stacks) {
            assert!((x - s / 30.0).abs() < 1e-12);
        }
    }

    #[test]
    fn busted_players_finish_by_starting_stack() {
        // Two players bust in the same hand: the larger starting stack takes
        // the higher place; equal starting stacks split.
        let payouts = [50.0, 30.0, 20.0];
        let v = icm_after_hand(&[10.0, 20.0, 30.0], &[60.0, 0.0, 0.0], &[], &payouts).0;
        assert_eq!(v, vec![50.0, 20.0, 30.0]);
        let v = icm_after_hand(&[30.0, 15.0, 15.0], &[60.0, 0.0, 0.0], &[], &payouts).0;
        assert_eq!(v, vec![50.0, 25.0, 25.0]);
        let v = icm_after_hand(&[30.0, 15.0, 15.0], &[30.0, 30.0, 0.0], &[], &payouts).0;
        assert_eq!(v[2], 20.0);
        assert!((v[0] - 40.0).abs() < 1e-12 && (v[1] - 40.0).abs() < 1e-12);
    }

    #[test]
    fn groups_match_individual_players() {
        // Equal stacks are interchangeable: a group must price exactly like
        // listing its players one by one.
        let table = [12.0, 30.0, 7.5];
        let payouts = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
        let groups = [
            Group {
                stack: 20.0,
                count: 4,
            },
            Group {
                stack: 9.0,
                count: 3,
            },
        ];
        let (t, f) = malmuth_harville_groups(&table, &groups, &payouts);
        let mut all = table.to_vec();
        all.extend([20.0; 4]);
        all.extend([9.0; 3]);
        let v = malmuth_harville(&all, &payouts);
        for i in 0..3 {
            assert!((t[i] - v[i]).abs() < 1e-9, "{t:?} vs {v:?}");
        }
        assert!(
            (f[0] - v[3]).abs() < 1e-9 && (f[1] - v[7]).abs() < 1e-9,
            "{f:?} vs {v:?}"
        );
        let paid: f64 = payouts.iter().sum();
        assert!((t.iter().sum::<f64>() + 4.0 * f[0] + 3.0 * f[1] - paid).abs() < 1e-9);
    }

    #[test]
    fn large_field_bubble_is_fast_and_sums_to_the_prizes() {
        // 8 at the table, 144 elsewhere, 150 paid: the bubble.
        let table = [25.0, 25.0, 10.0, 40.0, 25.0, 25.0, 3.0, 25.0];
        let mut payouts: Vec<f64> = (0..150).map(|k| 1.0 / (k as f64 + 1.0).powf(0.9)).collect();
        payouts.iter_mut().for_each(|p| *p = p.max(0.02));
        let groups = [Group {
            stack: 25.0,
            count: 144,
        }];
        assert!(fits(8, &groups, 150));
        let t0 = std::time::Instant::now();
        let (t, f) = malmuth_harville_groups(&table, &groups, &payouts);
        assert!(t0.elapsed().as_secs_f64() < 1.0);
        let paid: f64 = payouts.iter().sum();
        assert!((t.iter().sum::<f64>() + 144.0 * f[0] - paid).abs() < 1e-6 * paid);
        // ICM favours the 3bb stack: worth more than its chip share.
        let chip = 3.0 / (178.0 + 144.0 * 25.0) * paid;
        assert!(t[6] > chip, "{} vs {chip}", t[6]);
    }

    #[test]
    fn extreme_stack_ratios_avoid_catastrophic_cancellation() {
        // 3p ITM: tiny stack must still receive the 3rd-place prize of 20.
        let v = malmuth_harville(&[1e8, 1e8, 1e-8], &[50.0, 30.0, 20.0]);
        assert!((v.iter().sum::<f64>() - 100.0).abs() < 1e-9, "{v:?}");
        assert!((v[2] - 20.0).abs() < 1e-9, "{v:?}");
        assert!(
            (v[0] - 40.0).abs() < 1e-6 && (v[1] - 40.0).abs() < 1e-6,
            "{v:?}"
        );

        // 4p bubble (no ITM floor subtraction): two tiny stacks must split 3rd place.
        let v = malmuth_harville(&[1e8, 1e8, 1e-8, 1e-8], &[50.0, 30.0, 20.0]);
        assert!((v.iter().sum::<f64>() - 100.0).abs() < 1e-9, "{v:?}");
        assert!(
            (v[2] - 10.0).abs() < 1e-9 && (v[3] - 10.0).abs() < 1e-9,
            "{v:?}"
        );

        // No phantom prize money when three large stacks dwarf a 1e-12 stack.
        let v = malmuth_harville(&[500.0, 500.0, 500.0, 1e-12], &[40.0, 30.0, 20.0, 10.0]);
        assert!((v.iter().sum::<f64>() - 100.0).abs() < 1e-9, "{v:?}");
        assert!((v[3] - 10.0).abs() < 1e-9, "{v:?}");

        // Same on a 5p bubble (no ITM floor subtraction).
        let v = malmuth_harville(
            &[500.0, 500.0, 500.0, 1e-12, 1e-12],
            &[40.0, 30.0, 20.0, 10.0],
        );
        assert!((v.iter().sum::<f64>() - 100.0).abs() < 1e-9, "{v:?}");
        assert!(
            (v[3] - 5.0).abs() < 1e-9 && (v[4] - 5.0).abs() < 1e-9,
            "{v:?}"
        );

        // Grouped extreme stack ratios on a bubble.
        let (t, f) = malmuth_harville_groups(
            &[1e8, 1e8],
            &[Group {
                stack: 1e-8,
                count: 2,
            }],
            &[50.0, 30.0, 20.0],
        );
        assert!((t.iter().sum::<f64>() + 2.0 * f[0] - 100.0).abs() < 1e-9);
        assert!((f[0] - 10.0).abs() < 1e-9, "{t:?} {f:?}");
    }

    #[test]
    fn zero_count_groups_preserve_output_length() {
        let groups = [
            Group {
                stack: 15.0,
                count: 0,
            },
            Group {
                stack: 20.0,
                count: 2,
            },
            Group {
                stack: 5.0,
                count: 0,
            },
        ];
        for payouts in [&[50.0, 30.0][..], &[50.0, 30.0, 20.0, 10.0][..]] {
            let (t, f) = malmuth_harville_groups(&[10.0, 30.0], &groups, payouts);
            let want = malmuth_harville(&[10.0, 30.0, 20.0, 20.0], payouts);
            assert_eq!(f.len(), groups.len());
            assert_eq!(f[0], 0.0);
            assert_eq!(f[2], 0.0);
            assert!((t[0] - want[0]).abs() < 1e-12 && (t[1] - want[1]).abs() < 1e-12);
            assert!((f[1] - want[2]).abs() < 1e-12);
        }
        let (t, f) = malmuth_harville_groups(
            &[],
            &[Group {
                stack: 10.0,
                count: 0,
            }],
            &[50.0],
        );
        assert!(t.is_empty() && f == [0.0]);
    }

    #[test]
    fn trailing_zeros_and_itm_floor_match_brute_force() {
        let cases: Vec<(Vec<f64>, Vec<f64>)> = vec![
            (vec![12.0, 30.0, 7.5, 22.0], vec![50.0, 30.0, 20.0, 10.0]),
            (vec![12.0, 30.0, 7.5], vec![25.0, 25.0, 25.0]),
            (vec![12.0, 30.0, 7.5, 22.0], vec![50.0, 20.0, 20.0, 20.0]),
            (vec![12.0, 30.0, 7.5], vec![50.0, 30.0, 20.0, 10.0, 5.0]),
            (vec![12.0, 30.0, 7.5, 22.0], vec![50.0, 30.0, 0.0, 0.0]),
            (vec![15.0], vec![100.0, 50.0]),
            (vec![12.0, 30.0], vec![0.0, 0.0]),
        ];
        for (stacks, payouts) in cases {
            let got = malmuth_harville(&stacks, &payouts);
            let want = brute(&stacks, &payouts);
            for (a, b) in got.iter().zip(&want) {
                assert!(
                    (a - b).abs() < 1e-12,
                    "{stacks:?} {payouts:?}: {got:?} vs {want:?}"
                );
            }
        }
        // Grouped ITM with floor subtraction and multi-digit mixed-radix odometer.
        let groups = [
            Group {
                stack: 20.0,
                count: 2,
            },
            Group {
                stack: 10.0,
                count: 2,
            },
        ];
        let payouts = [40.0, 25.0, 15.0, 10.0, 5.0, 5.0];
        let (t, f) = malmuth_harville_groups(&[12.0, 30.0], &groups, &payouts);
        let want = brute(&[12.0, 30.0, 20.0, 20.0, 10.0, 10.0], &payouts);
        assert!((t[0] - want[0]).abs() < 1e-12 && (t[1] - want[1]).abs() < 1e-12);
        assert!((f[0] - want[2]).abs() < 1e-12 && (f[1] - want[4]).abs() < 1e-12);
    }

    #[test]
    fn a_field_without_end_is_refused() {
        let field = |count: usize| [Group { stack: 10.0, count }];
        assert!(!fits(2, &field(usize::MAX), 3));
        assert!(!fits(9, &field(1 << 50), 3));
        // the largest there are, and every one of 2,000 players on their own
        assert!(fits(9, &field(100_000), 15_000));
        assert!(fits(9, &[field(300)[0], field(200)[0], field(500)[0]], 150));
        let own = |k: usize| Group {
            stack: 5.0 + k as f64,
            count: 1,
        };
        assert!(fits(9, &(0..2000).map(own).collect::<Vec<_>>(), 300));
        assert!(!fits(9, &(0..200_000).map(own).collect::<Vec<_>>(), 30_000));
        assert!(fits(9, &[], 9) && fits(2, &[], 1) && fits(3, &field(1), 0));
    }
}
