//! River games whose answers are known without a solver.
//!
//! `river_oracle.rs` checks one two-hand game against a matrix LP. These games
//! add whole ranges with card removal, a polarized player in either seat, two
//! bet sizes, a board where every hand ties, and an ordinary wide-range spot
//! with raises. The polarized game and the wide spot are also played with a
//! side game: money that changes hands with the pot, not the same for the two.
//!
//! The wide spot has no closed form, so a referee replays the solved strategy
//! combo against combo. It ranks the hands and counts the chips itself and
//! takes only the tree's shape and the strategies from the solver, then
//! compares its own EVs and exploitability with the ones the solver reports.

use solver::cards::parse_cards;
use solver::query::{NodeView, PostflopStats};
use solver::tree::{parse_sizes, StreetSizing, TreeConfig};
use solver::{Algorithm, PathStep, RunOptions, Solver, Spot, SpotConfig, Storage};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[cfg(feature = "card")]
use solver::gpu::GpuSolver;

/// The polarized games trade small mistakes back and forth for a while; an
/// iteration of one takes microseconds.
const MAX_ITERATIONS: u32 = 20_000;
const CHECK_EVERY: u32 = 10;
/// Where a solve stops, and what it has to reach, in % of the pot.
const TARGET_PCT: f64 = 0.001;
const REQUIRED_PCT: f64 = 0.01;

#[derive(Clone, Copy, Debug)]
enum Backend {
    Cpu(Storage),
    #[cfg(feature = "card")]
    Gpu,
}

fn river(bet: &str, raise: &str) -> [StreetSizing; 3] {
    let last = StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: vec![],
    };
    [Default::default(), Default::default(), last]
}

fn solve(config: SpotConfig, algo: Algorithm, backend: Backend) -> (Solver, f64) {
    solve_to(config, algo, backend, MAX_ITERATIONS, REQUIRED_PCT)
}

fn solve_to(
    config: SpotConfig,
    algo: Algorithm,
    backend: Backend,
    max_iterations: u32,
    required_pct: f64,
) -> (Solver, f64) {
    let pot = config.tree.starting_pot;
    let spot = Arc::new(Spot::new(config).unwrap());
    let (solver, exploitability) = match backend {
        Backend::Cpu(storage) => {
            let mut solver = Solver::with_storage(spot, storage);
            solver.algo = algo;
            let options = RunOptions {
                max_iterations,
                target_exploit_pct: TARGET_PCT,
                check_every: CHECK_EVERY,
            };
            let end = solver.run(&options, &AtomicBool::new(false), |_| {});
            (solver, end.exploit_chips)
        }
        #[cfg(feature = "card")]
        Backend::Gpu => {
            let mut host = Solver::new(spot);
            host.algo = algo;
            let mut gpu = GpuSolver::new(&host).unwrap();
            let mut exploitability = f64::INFINITY;
            while gpu.iteration < max_iterations && exploitability > pot * TARGET_PCT / 100.0 {
                for _ in 0..CHECK_EVERY {
                    gpu.iterate().unwrap();
                }
                exploitability = gpu.exploitability(&host).unwrap();
            }
            gpu.sync_to_cpu(&mut host).unwrap();
            (host, exploitability)
        }
    };
    let pct = exploitability / pot * 100.0;
    assert!(
        pct < required_pct,
        "{algo:?} {backend:?}: still {pct:.5}% of the pot exploitable"
    );
    (solver, exploitability)
}

fn assert_close(label: &str, got: f64, want: f64, tolerance: f64) {
    assert!(
        (got - want).abs() <= tolerance,
        "{label}: got {got:.6}, want {want:.6}, tolerance {tolerance}"
    );
}

fn action(view: &NodeView, kind: &str) -> usize {
    view.actions.iter().position(|a| a.kind == kind).unwrap()
}

fn after(solver: &Solver, line: &[&str]) -> NodeView {
    let mut path = vec![];
    for kind in line {
        let index = action(&solver.node_view(&path).unwrap(), kind);
        path.push(PathStep::Action { index });
    }
    solver.node_view(&path).unwrap()
}

// ---- Polarized range against a bluff catcher ----

/// Aces and sixes against jacks on K Q 8 5 2: the aces always win, the sixes
/// never do, and there are six of each. The polarized player may bet `bet`
/// once and the other player can only call or fold. In equilibrium the aces
/// always bet, the sixes bet bet/(pot+bet) of the time, which leaves the jacks
/// indifferent, and the jacks call pot/(pot+bet), which leaves the sixes
/// indifferent.
///
/// `side`: with a side game. Taking the pot is then worth another amount on
/// top of it to each of the two. What it is worth to the jacks decides how
/// often the sixes bluff, what it is worth to the bettor how often the jacks
/// call.
fn polarized(polar: usize, bet: f64, side: bool, algo: Algorithm, backend: Backend) {
    const POT: f64 = 10.0;
    const FREQ: f64 = 0.01;
    const EV: f64 = 0.005 * POT;

    let ranges = ["AA,66", "JJ"];
    let size = (bet / POT * 100.0).to_string();
    let bettor = river(&size, "");
    let (oop, ip) = match polar {
        0 => (bettor, Default::default()),
        _ => (Default::default(), bettor),
    };
    // the bettor wins 3 with the pot and pays 1 without it, the other one wins
    // half a chip and pays 2.5
    let gains = |winner: usize, player: usize| match (winner == player, player == polar) {
        (true, true) => 3.0,
        (false, true) => -1.0,
        (true, false) => 0.5,
        (false, false) => -2.5,
    };
    let side_gains = side.then(|| {
        let row = |w: usize| [0, 1].map(|p| gains(w, p)).to_vec();
        vec![row(0), row(1)]
    });
    // what the pot is worth to the bettor and to the other one
    let (to_polar, to_other) = if side {
        (POT + 4.0, POT + 3.0)
    } else {
        (POT, POT)
    };
    let (solver, _) = solve(
        SpotConfig {
            board: "KcQd8h5s2c".to_string(),
            range_oop: ranges[polar].to_string(),
            range_ip: ranges[1 - polar].to_string(),
            tree: TreeConfig {
                starting_pot: POT,
                effective_stack: bet,
                oop,
                ip,
                allin_threshold: 1.0,
                side_gains,
                ..Default::default()
            },
        },
        algo,
        backend,
    );

    let name = format!("{algo:?} {backend:?} polar={polar} bet={bet} side={side}");
    let bluffs = bet / (to_other + bet);
    let calls = to_polar / (to_polar + bet);
    let polar_acts: &[&str] = if polar == 0 { &[] } else { &["check"] };
    let to_catcher = [polar_acts, &["bet"]].concat();

    let view = after(&solver, polar_acts);
    let (check, bets) = (action(&view, "check"), action(&view, "bet"));
    assert_eq!(view.actions.len(), 2);
    assert_eq!(view.players[polar].hands.len(), 12);
    for hand in &view.players[polar].hands {
        let aces = hand.combo.starts_with('A');
        // The six combos of a pair may bluff at different rates: only their
        // average is fixed, and it is checked below.
        let evs = hand.evs.as_ref().unwrap();
        let (want_check, want_bet) = if aces {
            let freq = hand.strategy.as_ref().unwrap()[bets] as f64;
            assert_close(&format!("{name} {} bets", hand.combo), freq, 1.0, FREQ);
            (to_polar, to_polar + calls * bet)
        } else {
            (0.0, 0.0)
        };
        for (what, index, want) in [("check", check, want_check), ("bet", bets, want_bet)] {
            let got = evs[index].unwrap() as f64;
            assert_close(&format!("{name} {} EV {what}", hand.combo), got, want, EV);
        }
    }
    let mean = |view: &NodeView, player: usize, rank: char, index: usize| {
        let of_rank = view.players[player].hands.iter();
        let freqs: Vec<f64> = of_rank
            .filter(|h| h.combo.starts_with(rank))
            .map(|h| h.strategy.as_ref().unwrap()[index] as f64)
            .collect();
        assert_eq!(freqs.len(), 6);
        freqs.iter().sum::<f64>() / 6.0
    };
    let got = mean(&view, polar, '6', bets);
    assert_close(&format!("{name} bluffs"), got, bluffs, FREQ);

    let view = after(&solver, &to_catcher);
    assert_eq!(view.actions.len(), 2);
    let got = mean(&view, 1 - polar, 'J', action(&view, "call"));
    assert_close(&format!("{name} calls"), got, calls, FREQ);
    for hand in &view.players[1 - polar].hands {
        for ev in hand.evs.as_ref().unwrap() {
            let got = ev.unwrap() as f64;
            assert_close(
                &format!("{name} {} call or fold EV", hand.combo),
                got,
                0.0,
                EV,
            );
        }
    }

    // The jacks win the pot when the sixes give up, and nothing otherwise.
    for hand in &after(&solver, &[]).players[1 - polar].hands {
        let got = hand.ev.unwrap() as f64;
        let want = to_other * (1.0 - bluffs) / 2.0;
        assert_close(&format!("{name} {} EV", hand.combo), got, want, EV);
    }
}

fn polarized_games(side: bool, algo: Algorithm, backend: Backend) {
    for polar in [0, 1] {
        for bet in [5.0, 10.0] {
            polarized(polar, bet, side, algo, backend);
        }
    }
}

// ---- The referee ----

struct Combo {
    cards: [u8; 2],
    weight: f64,
    /// Category, then the ranks that break ties, highest first.
    rank: [u8; 6],
}

enum Line {
    Fold { winner: usize, lost: f64 },
    Showdown { each: f64 },
    Decision(Box<Decision>),
}

struct Decision {
    player: usize,
    view: NodeView,
    /// The solver's EVs count from this node on: chips already in come back.
    put: f64,
    next: Vec<Line>,
}

struct Referee {
    hands: [Vec<Combo>; 2],
    root: Line,
    pot: f64,
    /// A side game: `gains[w][p]` is what player `p` gets when `w` takes the
    /// pot alone.
    gains: [[f64; 2]; 2],
    /// A share of the pot, and the most that is.
    rake: [f64; 2],
}

/// Rank of the best five of seven cards, flushes left out: the boards here
/// cannot make one (`Referee::new` checks).
fn rank_of(cards: &[u8]) -> [u8; 6] {
    let mut best = [0; 6];
    for a in 0..7 {
        for b in a + 1..7 {
            let five = (0..7).filter(|&i| i != a && i != b).map(|i| cards[i] / 4);
            let mut count = [0u8; 13];
            five.for_each(|r| count[r as usize] += 1);
            // (how many, rank), the largest group first
            let mut groups: Vec<(u8, u8)> = (0..13u8)
                .filter(|&r| count[r as usize] > 0)
                .map(|r| (count[r as usize], r))
                .collect();
            groups.sort_by(|x, y| y.cmp(x));
            let wheel = groups.iter().map(|g| g.1).eq([12, 3, 2, 1, 0]);
            let straight = groups.len() == 5 && (groups[0].1 - groups[4].1 == 4 || wheel);
            if wheel {
                groups = vec![(1, 3)];
            }
            let category = match (groups[0].0, groups.get(1).map_or(0, |g| g.0)) {
                (4, _) => 6,
                (3, 2) => 5,
                _ if straight => 4,
                (3, _) => 3,
                (2, 2) => 2,
                (2, _) => 1,
                _ => 0,
            };
            let mut rank = [category, 0, 0, 0, 0, 0];
            for (slot, group) in rank[1..].iter_mut().zip(&groups) {
                *slot = group.1;
            }
            best = best.max(rank);
        }
    }
    best
}

impl Referee {
    fn new(solver: &Solver) -> Referee {
        let config = &solver.spot.tree.config;
        let root = solver.node_view(&[]).unwrap();
        let board = parse_cards(&root.board.concat()).unwrap();
        assert_eq!(board.len(), 5);
        for suit in 0..4 {
            assert!(board.iter().filter(|&&c| c % 4 == suit).count() < 3);
        }
        let hands = [0, 1].map(|p| {
            let read = |h: &solver::query::HandView| {
                let cards = parse_cards(&h.combo).unwrap();
                Combo {
                    cards: [cards[0], cards[1]],
                    weight: h.weight as f64,
                    rank: rank_of(&[&board[..], &cards[..]].concat()),
                }
            };
            root.players[p].hands.iter().map(read).collect()
        });
        let half = config.starting_pot / 2.0;
        Referee {
            hands,
            root: Self::line(solver, &mut vec![], [half; 2], half),
            pot: config.starting_pot,
            gains: match &config.side_gains {
                None => [[0.0; 2]; 2],
                Some(g) => [[g[0][0], g[0][1]], [g[1][0], g[1][1]]],
            },
            rake: [config.rake_pct, config.rake_cap],
        }
    }

    /// Everything below `path`. `put` is what each player has in, `half` their
    /// part of the starting pot.
    fn line(solver: &Solver, path: &mut Vec<PathStep>, put: [f64; 2], half: f64) -> Line {
        let view = solver.node_view(path).unwrap();
        // The out-of-position player starts and the players take turns.
        let player = path.len() % 2;
        assert_eq!(view.player, Some(player as u8));
        let next = (0..view.actions.len())
            .map(|index| {
                let mut put = put;
                let choice = &view.actions[index];
                let ends = match choice.kind.as_str() {
                    "fold" => {
                        let (winner, lost) = (1 - player, put[player]);
                        return Line::Fold { winner, lost };
                    }
                    "call" => {
                        put[player] = put[1 - player];
                        true
                    }
                    "check" => player == 1,
                    "bet" | "raise" => {
                        put[player] = half + choice.amount;
                        false
                    }
                    other => panic!("unexpected action {other}"),
                };
                if ends {
                    return Line::Showdown { each: put[0] };
                }
                path.push(PathStep::Action { index });
                let below = Self::line(solver, path, put, half);
                path.pop();
                below
            })
            .collect();
        Line::Decision(Box::new(Decision {
            player,
            view,
            put: put[player],
            next,
        }))
    }

    /// Chips hand `i` of player `p` wins from here on average, a side game's
    /// with them, times the weight of the hands it can meet. With `best`, `p`
    /// plays the best reply instead of the solved strategy.
    fn value(&self, line: &Line, p: usize, i: usize, reach: &[f64], best: bool) -> f64 {
        let mine = &self.hands[p][i];
        let against = |pay: &dyn Fn(&Combo) -> f64| -> f64 {
            let theirs = self.hands[1 - p].iter().zip(reach);
            theirs
                .filter(|(o, _)| !o.cards.iter().any(|c| mine.cards.contains(c)))
                .map(|(o, r)| r * pay(o))
                .sum()
        };
        let rake = |each: f64| (2.0 * each * self.rake[0]).min(self.rake[1]);
        // what `p` gets when `winner` takes a pot both have `each` in: nothing
        // of the side game is raked
        let taken = |winner: usize, each: f64| {
            let chips = if winner == p {
                each - rake(each)
            } else {
                -each
            };
            chips + self.gains[winner][p]
        };
        match line {
            Line::Fold { winner, lost } => against(&|_| taken(*winner, *lost)),
            Line::Showdown { each } => against(&|o| match mine.rank.cmp(&o.rank) {
                std::cmp::Ordering::Greater => taken(p, *each),
                std::cmp::Ordering::Equal => -rake(*each) / 2.0,
                std::cmp::Ordering::Less => taken(1 - p, *each),
            }),
            Line::Decision(d) if d.player == p => {
                let values = d.next.iter().map(|n| self.value(n, p, i, reach, best));
                if best {
                    values.fold(f64::NEG_INFINITY, f64::max)
                } else {
                    let strategy = d.view.players[p].hands[i].strategy.as_ref().unwrap();
                    values.zip(strategy).map(|(v, &s)| v * s as f64).sum()
                }
            }
            Line::Decision(d) => (0..d.next.len())
                .map(|a| self.value(&d.next[a], p, i, &self.pass(d, reach, a), best))
                .sum(),
        }
    }

    /// The acting player's reach after action `a`.
    fn pass(&self, d: &Decision, reach: &[f64], a: usize) -> Vec<f64> {
        let hands = d.view.players[d.player].hands.iter();
        hands
            .zip(reach)
            .map(|(h, r)| r * h.strategy.as_ref().unwrap()[a] as f64)
            .collect()
    }

    fn meets(&self, p: usize, i: usize, reach: &[f64]) -> f64 {
        let mine = &self.hands[p][i].cards;
        let theirs = self.hands[1 - p].iter().zip(reach);
        theirs
            .filter(|(o, _)| !o.cards.iter().any(|c| mine.contains(c)))
            .map(|(_, r)| r)
            .sum()
    }

    fn weights(&self, p: usize) -> Vec<f64> {
        self.hands[p].iter().map(|h| h.weight).collect()
    }

    /// What player `p` makes on average, over the start of the hand, by the
    /// solved strategy or by the best reply to the other player's.
    fn root_value(&self, p: usize, best: bool) -> f64 {
        let theirs = self.weights(1 - p);
        let (mut won, mut pairs) = (0.0, 0.0);
        for (i, hand) in self.hands[p].iter().enumerate() {
            won += hand.weight * self.value(&self.root, p, i, &theirs, best);
            pairs += hand.weight * self.meets(p, i, &theirs);
        }
        won / pairs
    }

    /// What the two players' best replies would win them on top of what they
    /// make now, on average, in chips. (Without a side game what they make now
    /// is nothing together.)
    fn exploitability(&self) -> f64 {
        let gain = |p| self.root_value(p, true) - self.root_value(p, false);
        (gain(0) + gain(1)) / 2.0
    }

    /// Compare every action EV at and below `line`; returns how many.
    fn check_evs(&self, name: &str, line: &Line, reach: [Vec<f64>; 2], tolerance: f64) -> usize {
        let Line::Decision(d) = line else { return 0 };
        let p = d.player;
        let mut checked = 0;
        for (i, hand) in d.view.players[p].hands.iter().enumerate() {
            let strategy = hand.strategy.as_ref().unwrap();
            let sum: f64 = strategy.iter().map(|&s| s as f64).sum();
            assert_close(
                &format!("{name} {} strategy sum", hand.combo),
                sum,
                1.0,
                1e-4,
            );
            // Where the opponent almost never arrives, an EV is a quotient of
            // two rounding errors.
            let meets = self.meets(p, i, &reach[1 - p]);
            if meets < 1e-2 {
                continue;
            }
            for (a, next) in d.next.iter().enumerate() {
                // (an EV counts from giving up here, which leaves the pot and
                // the side game to the other player)
                let given_up = self.gains[1 - p][p] - d.put;
                let want = self.value(next, p, i, &reach[1 - p], false) / meets - given_up;
                let got = hand.evs.as_ref().unwrap()[a].unwrap() as f64;
                let label = format!("{name} {} {}", hand.combo, d.view.actions[a].label);
                assert_close(&label, got, want, tolerance);
                checked += 1;
            }
        }
        for (a, next) in d.next.iter().enumerate() {
            let mut reach = reach.clone();
            reach[p] = self.pass(d, &reach[p], a);
            checked += self.check_evs(name, next, reach, tolerance);
        }
        checked
    }
}

/// The solver's EVs and exploitability against the referee's.
fn assert_replays(name: &str, solver: &Solver, exploitability: f64) {
    let referee = Referee::new(solver);
    let tolerance = 1e-4 * referee.pot;
    let reach = [referee.weights(0), referee.weights(1)];
    let checked = referee.check_evs(name, &referee.root, reach, tolerance);
    assert!(checked > 200, "{name}: only {checked} EVs compared");
    let label = format!("{name} exploitability");
    assert_close(&label, exploitability, referee.exploitability(), tolerance);
}

// ---- Ordinary bet and raise sizes ----

fn full_tree(board: &str, oop: &str, ip: &str) -> SpotConfig {
    SpotConfig {
        board: board.to_string(),
        range_oop: oop.to_string(),
        range_ip: ip.to_string(),
        tree: TreeConfig {
            starting_pot: 20.0,
            effective_stack: 60.0,
            oop: river("75,a", "60,a"),
            ip: river("75,a", "60,a"),
            allin_threshold: 0.67,
            max_raises: 2,
            ..Default::default()
        },
    }
}

/// Broadway on the board: every hand ties, so nobody can win a chip and every
/// combo owns half the pot, whatever sizes the players may bet.
fn chopped_board(algo: Algorithm, backend: Backend) {
    let pairs = "99,88,77,66,55,44,33,22";
    let (solver, exploitability) = solve(full_tree("AsKdQhJcTs", pairs, pairs), algo, backend);
    let name = format!("{algo:?} {backend:?} chopped board");
    let root = solver.node_view(&[]).unwrap();
    for hand in root.players.iter().flat_map(|p| &p.hands) {
        let label = format!("{name} {}", hand.combo);
        assert_close(&label, hand.ev.unwrap() as f64, 10.0, 0.02);
        assert_close(&label, hand.eq.unwrap() as f64, 0.5, 1e-6);
    }
    assert_replays(&name, &solver, exploitability);
}

fn wide_ranges(algo: Algorithm, backend: Backend) {
    let oop = "AA,KK,AK,KQ,K9s,77,98s,QJs,T8s,65s,A3s,33";
    let ip = "JJ,TT,AQ,K7s,KJs,T8s,65s,54s,99,A2s";
    let (solver, exploitability) = solve(full_tree("Kh7d2c9s3h", oop, ip), algo, backend);
    let name = format!("{algo:?} {backend:?} wide ranges");
    assert_replays(&name, &solver, exploitability);

    // What the two ranges own adds up to the pot.
    let root = solver.node_view(&[]).unwrap();
    let owned = root.players.iter().map(|player| {
        let (mut ev, mut weight) = (0.0, 0.0);
        for hand in &player.hands {
            let w = hand.reach as f64 * hand.valid as f64;
            ev += w * hand.ev.unwrap() as f64;
            weight += w;
        }
        ev / weight
    });
    assert_close(&format!("{name} sum"), owned.sum(), 20.0, 2e-3);
}

/// Rake, and a side game that is worth more to one of the two: every EV of
/// every hand at every decision, and how far the play is from the best reply,
/// by the referee's own count.
fn wide_ranges_with_a_side_game(algo: Algorithm, backend: Backend) {
    let mut config = full_tree(
        "Kh7d2c9s3h",
        "AA,KK,AK,KQ,K9s,77,98s,QJs,T8s,65s,A3s,33",
        "JJ,TT,AQ,K7s,KJs,T8s,65s,54s,99,A2s",
    );
    (config.tree.rake_pct, config.tree.rake_cap) = (0.05, 2.0);
    config.tree.side_gains = Some(vec![vec![9.0, -2.0], vec![-5.0, 1.0]]);
    let (solver, exploitability) = solve_to(config, algo, backend, 1_000, 0.5);
    let name = format!("{algo:?} {backend:?} wide ranges with a side game");
    assert_replays(&name, &solver, exploitability);
}

/// "Trust the read" in a game with a side game: the trust game settles, and
/// what the read wins and what a player who sees through it could make are the
/// referee's numbers too.
#[test]
fn a_read_trusted_in_part_with_a_side_game() {
    let mut config = full_tree(
        "Kh7d2c9s3h",
        "AA,KK,AK,KQ,K9s,77,98s,QJs,T8s,65s,A3s,33",
        "JJ,TT,AQ,K7s,KJs,T8s,65s,54s,99,A2s",
    );
    (config.tree.rake_pct, config.tree.rake_cap) = (0.05, 2.0);
    let gains = vec![vec![9.0, -2.0], vec![-5.0, 1.0]];
    config.tree.side_gains = Some(gains.clone());
    let folds: PostflopStats = serde_json::from_value(serde_json::json!({
        "cbet": [60.0, 55.0, 50.0], "fold_to_bet": [70.0, 70.0, 75.0], "raise_bet": 0.0, "donk": 30.0,
    }))
    .unwrap();
    for storage in [Storage::F32, Storage::Compressed] {
        let spot = Arc::new(Spot::new(config.clone()).unwrap());
        let mut solver = Solver::with_storage(spot, storage);
        (0..60).for_each(|_| solver.iterate());
        assert!(solver.lock_profile(1, &folds, None).unwrap().locked > 0);
        solver.set_trust(Some(0.6)).unwrap();
        (0..600).for_each(|_| solver.iterate());
        let read = solver.trust_readout().unwrap();
        assert_eq!((read.hero, read.villain), (0, 1));
        assert!(read.exploitability < 0.02, "{storage:?}: {read:?}");
        // (the other player's EV need not be what is left of the pot)
        assert_eq!(read.hero_worst_case_ev, None);

        // (the read is what a decision of the villain shows)
        let referee = Referee::new(&solver);
        let from_giving_up = |p: usize, x: f64| x + 10.0 - gains[1 - p][p];
        let hero = from_giving_up(0, referee.root_value(0, false));
        let villain = from_giving_up(1, referee.root_value(1, true));
        assert_close("EV against the read", read.hero_ev_vs_read, hero, 2e-3);
        let best = read.villain_best_response_ev;
        assert_close("the villain's best reply", best, villain, 2e-3);
        // and believing it less risks less: at 0 the villain has nothing on it
        solver.set_trust(Some(0.0)).unwrap();
        (0..600).for_each(|_| solver.iterate());
        let none = solver.trust_readout().unwrap();
        assert!(
            none.villain_best_response_ev < best - 0.05,
            "{none:?} {read:?}"
        );
        assert!(
            none.hero_ev_vs_read < read.hero_ev_vs_read - 0.05,
            "{none:?} {read:?}"
        );
    }
}

macro_rules! river_games {
    ($($module:ident: $algo:expr, $backend:expr;)*) => {$(
        mod $module {
            use super::*;

            #[test]
            fn polarized_range_against_bluff_catcher() {
                polarized_games(false, $algo, $backend);
            }

            #[test]
            fn polarized_range_with_a_side_game() {
                polarized_games(true, $algo, $backend);
            }

            #[test]
            fn chopped_board() {
                super::chopped_board($algo, $backend);
            }

            #[test]
            fn wide_ranges() {
                super::wide_ranges($algo, $backend);
            }

            #[test]
            fn wide_ranges_with_a_side_game() {
                super::wide_ranges_with_a_side_game($algo, $backend);
            }
        }
    )*};
}

river_games! {
    dcfr_cpu: Algorithm::Dcfr, Backend::Cpu(Storage::F32);
    dcfr_cpu_compressed: Algorithm::Dcfr, Backend::Cpu(Storage::Compressed);
    cfr_plus_cpu: Algorithm::CfrPlus, Backend::Cpu(Storage::F32);
    pcfr_plus_cpu: Algorithm::PcfrPlus, Backend::Cpu(Storage::F32);
}

#[cfg(feature = "card")]
river_games! {
    dcfr_gpu: Algorithm::Dcfr, Backend::Gpu;
    cfr_plus_gpu: Algorithm::CfrPlus, Backend::Gpu;
}
