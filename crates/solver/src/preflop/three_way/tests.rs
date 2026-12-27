use super::*;
use crate::preflop::equity::class_label;

/// A coarse table, shared by the tests (a few seconds to build).
pub(crate) fn small() -> Arc<ThreeWayTable> {
    static T: OnceLock<Arc<ThreeWayTable>> = OnceLock::new();
    T.get_or_init(|| Arc::new(ThreeWayTable::build(48))).clone()
}

/// The table that ships.
fn shipped() -> &'static ThreeWayTable {
    static T: OnceLock<ThreeWayTable> = OnceLock::new();
    T.get_or_init(|| {
        let path = format!("{}/../../{EXACT_PATH}", env!("CARGO_MANIFEST_DIR"));
        ThreeWayTable::from_file(&std::fs::read(path).unwrap()).unwrap()
    })
}

fn class(label: &str) -> usize {
    (0..N).find(|&c| class_label(c) == label).unwrap()
}

/// A range of one class.
fn only(class: usize) -> [f32; N] {
    from_fn(|c| if c == class { 1.0 } else { 0.0 })
}

fn fraction(hero: usize, a: usize, b: usize) -> f64 {
    compatible(&only(a), &only(b))[hero]
}

fn share(t: &ThreeWayTable, hero: usize, a: usize, b: usize) -> f64 {
    t.shares(&only(a), &only(b))[hero]
}

/// Ranges as a solve has them: some classes often, some hardly, many never.
fn some_ranges() -> Vec<[f32; N]> {
    let mut rng = Rng(7);
    (0..12)
        .map(|k| {
            let range: [f32; N] = from_fn(|_| match rng.below(4) {
                0 => rng.below(1000) as f32 / 1000.0,
                1 if k % 3 > 0 => rng.below(1000) as f32 * 1e-9,
                _ if k % 3 > 1 => 0.3,
                _ => 0.0,
            });
            let all: f32 = range.iter().sum();
            range.map(|x| x / all)
        })
        .collect()
}

#[test]
fn compatible_fractions_count_jointly_dealt_combos() {
    let (aa, kk, qq, aks) = (class("AA"), class("KK"), class("QQ"), class("AKs"));
    assert_eq!(fraction(aa, aa, aa), 0.0);
    assert_eq!(fraction(aa, kk, qq), 1.0);
    // Each AA combo leaves exactly one disjoint AA combo; KK is unaffected.
    assert!((fraction(aa, aa, kk) - 1.0 / 6.0).abs() < 1e-12);
    // Three AKs need three different suits: 4 x 3 x 2 of 64.
    assert!((fraction(aks, aks, aks) - 24.0 / 64.0).abs() < 1e-12);

    let combos = combos();
    let counted = |hero: usize, a: usize, b: usize| {
        let all = [hero, a, b].map(|c| combos[c].len() as f64);
        count::deals([hero, a, b], &combos) as f64 / all.iter().product::<f64>()
    };
    for (k, [a, b, _]) in triples().step_by(3109).enumerate() {
        let got = compatible(&only(a), &only(b));
        for hero in (k % 5..N).step_by(5) {
            let want = counted(hero, a, b);
            assert!((got[hero] - want).abs() < 1e-12, "{hero} {a} {b}: {want}");
        }
    }
    // and for whole ranges
    let ranges = some_ranges();
    for (a, b) in ranges.iter().zip(ranges.iter().skip(1)) {
        let got = compatible(a, b);
        for hero in (0..N).step_by(23) {
            let held = |(c, x): (usize, &f32)| (*x > 0.0).then_some((c, *x as f64));
            let want: f64 = a
                .iter()
                .enumerate()
                .filter_map(held)
                .flat_map(|(i, x)| {
                    let other = b.iter().enumerate().filter_map(held);
                    other.map(move |(j, y)| x * y * counted(hero, i, j))
                })
                .sum();
            assert!((got[hero] - want).abs() < 1e-12, "{hero}: {want}");
        }
    }
}

#[test]
fn shares_are_symmetric_and_split_each_pot() {
    for t in [&*small(), shipped()] {
        for [x, y, z] in triples().step_by(9973) {
            let w = fraction(x, y, z);
            assert!((w - fraction(y, z, x)).abs() < 1e-12);
            if w == 0.0 {
                assert_eq!(share(t, x, y, z), 1.0 / 3.0);
                continue;
            }
            assert_eq!(share(t, x, y, z), share(t, x, z, y));
            let total = share(t, x, y, z) + share(t, y, x, z) + share(t, z, x, y);
            // three numbers are rounded to 65535ths of what can be dealt
            assert!(
                (total - 1.0).abs() < 1.6 / WHOLE / w,
                "{x} {y} {z}: {total}"
            );
        }
    }
}

#[test]
fn ranges_weight_by_compatibility() {
    let t = small();
    let (aa, kk, qq) = (class("AA"), class("KK"), class("QQ"));
    // Against {AA, KK} half and half, AA only ever meets the KK half
    // alongside another AA one time in six: the weights must say so.
    let mix: [f32; N] = from_fn(|c| if c == aa || c == kk { 0.5 } else { 0.0 });
    let got = t.shares(&mix, &only(qq))[aa];
    let w_aa = fraction(aa, aa, qq);
    let want =
        (0.5 * w_aa * share(&t, aa, aa, qq) + 0.5 * share(&t, aa, kk, qq)) / (0.5 * w_aa + 0.5);
    assert!((got - want).abs() < 1e-6);
    // Impossible deals get an even third.
    assert_eq!(t.shares(&only(aa), &only(aa))[aa], 1.0 / 3.0);
}

/// Every pair of the opponents' classes counts as often as they hold it,
/// whatever is left out on the way.
#[test]
fn ranges_add_up_every_pair_of_classes() {
    let t = small();
    let ranges = some_ranges();
    for (k, a) in ranges.iter().enumerate() {
        let b = &ranges[(k * 5 + 1) % ranges.len()];
        let fractions = compatible(a, b);
        let got = t.shares(a, b);
        for hero in 0..N {
            let of = |i: usize, j: usize| t.rows[pair(i, j)][hero] as f64 * b[j] as f64;
            let won: f64 = (0..N)
                .map(|i| a[i] as f64 * (0..N).map(|j| of(i, j)).sum::<f64>())
                .sum();
            let want = won / WHOLE / fractions[hero];
            assert!(
                (got[hero] - want).abs() < 3e-6,
                "{hero}: {} {want}",
                got[hero]
            );
        }
    }
}

#[test]
fn simulated_shares_approach_known_equities() {
    // AA vs KK vs QQ all in preflop: about 67.0% / 17.7% / 15.3%.
    let combos = combos();
    let (aa, kk, qq) = (class("AA"), class("KK"), class("QQ"));
    let (s, w) = simulate([qq, kk, aa], &combos, 40_000);
    assert_eq!(w, 1.0);
    let total: f32 = s.iter().sum();
    assert!((total - 1.0).abs() < 1e-5);
    assert!((s[2] - 0.6698).abs() < 0.012, "AA {}", s[2]);
    assert!(s[1] > s[0], "KK {} should beat QQ {}", s[1], s[0]);
}

/// The shipped table against every deal of a few class triples on every
/// board, dealt out: suited hands, pairs, two seats and three with one class.
#[test]
fn the_shipped_table_is_what_every_deal_and_board_come_to() {
    let combos = combos();
    for labels in [
        ["AKs", "QQ", "76s"],
        ["T9s", "T9s", "T8s"],
        ["AA", "KK", "KK"],
        ["54s", "54s", "54s"],
    ] {
        let t = labels.map(class);
        // hero's hands are all alike up to the names of the suits
        let first = combos[t[0]][0];
        let deals: Vec<[u64; 3]> = combos[t[1]]
            .iter()
            .flat_map(|&y| combos[t[2]].iter().map(move |&z| [first, y, z]))
            .filter(|[x, y, z]| x & y == 0 && (x | y) & z == 0)
            .collect();
        let sixths: [u64; 3] = deals
            .par_iter()
            .map(|deal| {
                let used = deal[0] | deal[1] | deal[2];
                let deck: Vec<u8> = (0..52).filter(|c| used >> c & 1 == 0).collect();
                let hands = deal.map(cards);
                let mut won = [0; 3];
                for e in 4..46 {
                    for d in 3..e {
                        for c in 2..d {
                            for b in 1..c {
                                for a in 0..b {
                                    let [a, b, c, d, e] = [a, b, c, d, e].map(|k| deck[k]);
                                    let made =
                                        hands.map(|[x, y]| evaluate7(&[a, b, c, d, e, x, y]));
                                    let best = made[0].max(made[1]).max(made[2]);
                                    let winners = made.iter().filter(|&&m| m == best).count();
                                    for (won, m) in won.iter_mut().zip(made) {
                                        *won += if m == best { 6 / winners as u64 } else { 0 };
                                    }
                                }
                            }
                        }
                    }
                }
                won
            })
            .reduce(|| [0; 3], |a, b| from_fn(|seat| a[seat] + b[seat]));
        assert_eq!(
            sixths.iter().sum::<u64>(),
            6 * count::RUNOUTS * deals.len() as u64
        );
        let whole = 6 * count::RUNOUTS * (combos[t[1]].len() * combos[t[2]].len()) as u64;
        for seat in 0..3 {
            // seats with one class win as much as each other
            let same: Vec<usize> = (0..3).filter(|&other| t[other] == t[seat]).collect();
            let won: u64 = same.iter().map(|&other| sixths[other]).sum();
            let want = won as f64 / same.len() as f64 / whole as f64 * WHOLE;
            let row = &shipped().rows[pair(t[(seat + 1) % 3], t[(seat + 2) % 3])];
            assert_eq!(
                row[t[seat]],
                want.round() as u16,
                "{labels:?} seat {seat}: {want}"
            );
        }
    }
}

/// All of it against random deals: no triple off by more than chance.
#[test]
fn the_shipped_table_agrees_with_random_deals() {
    let (drawn, exact) = (small(), shipped());
    assert_eq!(exact.samples, EXACT);
    let (mut squares, mut count) = (0.0, 0.0);
    for ([a, b], row) in (0..N)
        .flat_map(|a| (a..N).map(move |b| [a, b]))
        .zip(&exact.rows)
    {
        let fractions = compatible(&only(a), &only(b));
        for hero in (0..N).filter(|&hero| fractions[hero] > 0.0) {
            let whole = WHOLE * fractions[hero];
            let (want, got) = (
                row[hero] as f64 / whole,
                drawn.rows[pair(a, b)][hero] as f64 / whole,
            );
            // the odds of winning a whole pot; split pots vary less
            let chance = (want * (1.0 - want)).max(1e-3) / drawn.samples as f64;
            let off = (got - want).powi(2) / chance;
            assert!(off < 60.0, "{hero} {a} {b}: {want} and {got} drawn");
            squares += off;
            count += 1.0;
        }
    }
    let mean = squares / count;
    assert!((0.85..1.0).contains(&mean), "{mean}");
}

/// Minutes: the shipped file is what [`count`] counts, to the last byte.
/// (`build_three_way_table` does the same and writes the file.)
#[test]
#[ignore]
fn the_shipped_file_is_what_is_counted() {
    assert!(shipped().file() == ThreeWayTable::counted().file());
}

#[test]
fn a_stored_table_is_read_back() {
    let bytes = shipped().file();
    let back = ThreeWayTable::from_file(&bytes).unwrap();
    assert!(back.rows == shipped().rows);
    assert!(ThreeWayTable::from_file(&bytes[..bytes.len() - 6]).is_none());
    assert!(ThreeWayTable::from_file(&[b"GTO3WAY1", &bytes[8..]].concat()).is_none());
    assert!(ThreeWayTable::from_file(b"GTO").is_none());
}

mod solver {
    use std::sync::Arc;

    use super::small;
    use crate::preflop::{
        equity::{EquityTable, NUM_CLASSES},
        reach_mass, PreflopConfig, PreflopSolver, KIND_POT_SHARE,
    };

    fn table() -> Arc<EquityTable> {
        static T: std::sync::OnceLock<Arc<EquityTable>> = std::sync::OnceLock::new();
        T.get_or_init(|| Arc::new(EquityTable::build(200))).clone()
    }

    fn game(positions: &[&str]) -> PreflopSolver {
        let n = positions.len();
        let mut posts = vec![0.0; n];
        posts[n - 2] = 0.5;
        posts[n - 1] = 1.0;
        let cfg: PreflopConfig = serde_json::from_value(serde_json::json!({
            "positions": positions, "posts": posts, "stack": 10.0, "limp": true,
            "open_raises": [2.5], "raise_mults": [], "max_raises": 1, "add_allin": true,
            "rake_pct": 5.0, "rake_cap": 1.0, "realization": "raw"
        }))
        .unwrap();
        PreflopSolver::new(cfg, table()).unwrap()
    }

    fn reaches(n: usize) -> Vec<Vec<f32>> {
        (0..n)
            .map(|q| {
                (0..NUM_CLASSES)
                    .map(|h| ((h * 7 + q * 13) % 11) as f32 / 40.0)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn three_seat_pots_use_the_table_and_bigger_pots_stay_coupled() {
        let mut s = game(&["CO", "BTN", "SB", "BB"]);
        let coupled = game(&["CO", "BTN", "SB", "BB"]);
        s.set_three_way_table(small()).unwrap();
        assert_eq!(s.multiway_equity_model(), super::MODEL);
        let r = reaches(4);
        let mut checked = [false; 2];
        for (t, nd) in s.nodes.iter().enumerate() {
            if nd.kind != KIND_POT_SHARE || nd.live.count_ones() < 3 || !nd.side_pots.is_empty() {
                continue;
            }
            for p in (0..4).filter(|&p| nd.live & (1 << p) != 0) {
                let mut got = vec![0f32; NUM_CLASSES];
                s.terminal_value(t, p, &r, &mut got);
                let mut want = vec![0f32; NUM_CLASSES];
                if nd.live.count_ones() == 3 {
                    let opp: Vec<Vec<f32>> = (0..4)
                        .filter(|&q| q != p && nd.live & (1 << q) != 0)
                        .map(|q| {
                            let m = reach_mass(&r[q]);
                            r[q].iter().map(|x| x / m).collect()
                        })
                        .collect();
                    let shares = small().shares(&opp[0], &opp[1]);
                    let prob: f64 = (0..4)
                        .filter(|&q| q != p)
                        .map(|q| reach_mass(&r[q]) as f64)
                        .product();
                    let pot = nd.pot - s.rake_of(nd.pot);
                    for h in 0..NUM_CLASSES {
                        want[h] = (prob * (pot * shares[h] - nd.invested[p])) as f32;
                    }
                    checked[0] = true;
                } else {
                    coupled.terminal_value(t, p, &r, &mut want);
                    checked[1] = true;
                }
                assert_eq!(got, want, "terminal {t} seat {p}");
            }
        }
        assert_eq!(checked, [true, true]);
    }

    #[test]
    fn the_model_is_recorded_and_fixed_once_solving() {
        let mut s = game(&["BTN", "SB", "BB"]);
        s.set_three_way_table(small()).unwrap();
        s.iterate();
        assert!(s.set_multiway_equity_model("coupled_deck_v1").is_err());
        let path =
            std::env::temp_dir().join(format!("gtopen-3way-save-{}.gtop", std::process::id()));
        s.save_game(path.to_str().unwrap()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        let header = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_string();
        assert!(header.contains("\"multiway_equity_model\":\"three_way_table_v1\""));
    }
}
