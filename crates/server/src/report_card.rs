//! Which of a report's flops are too big for the graphics card, said before
//! the report runs.
//!
//! A report solves a flop whole on the card, on an AMD card under Windows in
//! smaller numbers if it has to (`GpuSolver::in_batch`). One the card cannot
//! hold goes to the processor (`report_solve_inner`), which can take a hundred
//! times as long, so the New report form warns first. How much memory a flop needs
//! follows from its tree and from how many suits it treats alike, not from its
//! ranks, so one flop of each kind is built and measured; nothing is solved.
//!
//! Not counted: what a report against a player model with the trust dial keeps
//! on the card besides. A build without the card engine, or a machine without
//! a card, has nothing to warn about: every solve there is on the processor.

use super::*;

/// What does not fit.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Short {
    /// Flops the card cannot hold, of `flops` in the report.
    over: usize,
    flops: usize,
    /// What the largest of them needs, and what the card has for it.
    need_gb: f64,
    card_gb: f64,
    /// `card_gb` is what is free now. False while another solve is on the
    /// card: then it is all the card has, and only what can never fit counts.
    free: bool,
}

/// How many ways of swapping suits leave a board as it is: 1 for a rainbow
/// flop, 2 for a two-tone or a rainbow paired one, 6 for a monotone one. The
/// solver does the same work once for cards that differ by such a swap.
#[cfg_attr(not(feature = "card"), allow(dead_code))]
fn suit_swaps(board: &str) -> usize {
    let cards = solver::cards::parse_cards(board).unwrap_or_default();
    let set = |swap: [u8; 4]| {
        cards
            .iter()
            .fold(0u64, |m, &c| m | 1 << (c & !3 | swap[(c & 3) as usize]))
    };
    let same = set([0, 1, 2, 3]);
    let mut n = 0;
    for code in 0..256u32 {
        let swap = [0, 2, 4, 6].map(|shift| (code >> shift & 3) as u8);
        let all = swap.iter().fold(0u8, |m, s| m | 1 << s) == 0b1111;
        n += usize::from(all && set(swap) == same);
    }
    n
}

/// One board of each kind (its length and `suit_swaps`) and how many boards
/// of the report are of that kind.
#[cfg_attr(not(feature = "card"), allow(dead_code))]
fn kinds(boards: &[(String, u32)]) -> Vec<(String, usize)> {
    let mut out: Vec<((usize, usize), String, usize)> = Vec::new();
    for (board, _) in boards {
        let kind = (board.trim().len(), suit_swaps(board));
        match out.iter_mut().find(|k| k.0 == kind) {
            Some(k) => k.2 += 1,
            None => out.push((kind, board.clone(), 1)),
        }
    }
    out.into_iter().map(|(_, board, n)| (board, n)).collect()
}

/// One kind of flop: how many the report has, and what one takes on the card
/// (MB), in the normal layout and in the smallest numbers.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(feature = "card"), allow(dead_code))]
struct Need {
    flops: usize,
    normal: f64,
    least: f64,
}

/// `card_mb`: what the card has for a flop. `beside_mb`: what other programs
/// leave of that, where its driver does not count them (all of it, if not
/// `free`). One that does not fit there in any numbers still gets the card if
/// its normal layout does.
#[cfg_attr(not(feature = "card"), allow(dead_code))]
fn short_of(needs: &[Need], card_mb: f64, beside_mb: Option<f64>, free: bool) -> Option<Short> {
    let has_mb = if free { beside_mb } else { None }.unwrap_or(card_mb);
    let fits = |n: &Need| n.normal <= card_mb || beside_mb.is_some_and(|mb| n.least <= mb);
    let over: usize = needs.iter().filter(|n| !fits(n)).map(|n| n.flops).sum();
    let need = |n: &Need| beside_mb.map_or(n.normal, |_| n.least);
    let gb = |mb: f64| (mb / 100.0).round() / 10.0;
    (over > 0).then(|| Short {
        over,
        flops: needs.iter().map(|n| n.flops).sum(),
        need_gb: gb(needs.iter().map(need).fold(0.0, f64::max)),
        card_gb: gb(has_mb),
        free,
    })
}

/// True when no solve of this program is on the card.
#[cfg_attr(not(feature = "card"), allow(dead_code))]
fn card_is_ours_to_measure(state: &AppState) -> bool {
    let preflop = lock_unpoisoned(&state.preflop)
        .as_ref()
        .is_some_and(|s| lock_unpoisoned(&s.status).state == "running");
    !preflop
        && !lock_unpoisoned(&state.report).running
        && lock_unpoisoned(&state.status).state != "running"
        && !multiway_api::running()
        && !state.hands.running()
}

/// Memory (MB) the card needs per kind of flop, or `None` when a tree cannot
/// be built: the report itself then says why. `small`: in small numbers too.
#[cfg(feature = "card")]
fn needs_of(req: &ReportRequest, boards: &[(String, u32)], small: bool) -> Option<Vec<Need>> {
    /// The last spot measured: the form asks again at every change.
    static LAST: Mutex<Option<(String, Vec<Need>)>> = Mutex::new(None);
    let mut spot = req.spot.clone();
    if let Some(spec) = &req.sweep {
        // the smallest size leaves most to bet behind it: the biggest tree
        let size = spec.sizes.iter().copied().fold(f64::MAX, f64::min);
        let street = boards.first()?.0.trim().len() / 2 - 3;
        spot = sweep::spot_with_size(&spot, spec.player, street, size).ok()?;
    }
    spot.positions = None;
    let kinds = kinds(boards);
    let key = serde_json::json!([spot, kinds, small]).to_string();
    // held while measuring: one at a time
    let mut last = lock_unpoisoned(&LAST);
    if let Some((_, needs)) = last.as_ref().filter(|(k, _)| *k == key) {
        return Some(needs.clone());
    }
    let cap_mb = mem_cap_mb();
    let mut needs = Vec::new();
    for (board, flops) in kinds {
        spot.board = board;
        let cfg = spot.to_spot_config().ok()?;
        let storage = batch_storage_policy().budget_storage();
        let nodes = node_budget(cap_mb, &cfg, storage);
        let built = Spot::new_with_limit(cfg, Some(nodes)).ok()?;
        let normal = solver::gpu::estimate_resident_bytes(&built, true) as f64 / 1e6;
        let least = if small {
            solver::gpu::estimate_whole_bytes(&built, true, storage) as f64 / 1e6
        } else {
            normal
        };
        needs.push(Need {
            flops,
            normal,
            least,
        });
    }
    *last = Some((key, needs.clone()));
    Some(needs)
}

#[cfg(feature = "card")]
fn short(state: &AppState, req: &ReportRequest, boards: &[(String, u32)]) -> Option<Short> {
    card_mb()?;
    let needs = needs_of(req, boards, solver::gpu::others_mb().is_some())?;
    // read after the measuring, which can take seconds
    let free = card_is_ours_to_measure(state);
    let (free_mb, total_mb) = card_mb()?;
    let mb = if free { free_mb } else { total_mb } as f64;
    let beside = solver::gpu::others_mb().map(|others| {
        let others = if free { others } else { 0.0 };
        (mb - others - GPU_MARGIN_MB as f64).max(0.0)
    });
    short_of(&needs, mb, beside, free)
}

#[cfg(not(feature = "card"))]
fn short(_: &AppState, _: &ReportRequest, _: &[(String, u32)]) -> Option<Short> {
    None
}

/// `POST /api/reports/card`: the body of a run request (the name may be
/// empty); replies `{short: null | {over, flops, need_gb, card_gb, free}}`.
pub(crate) async fn card(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ReportRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    report_check_spot(&req)?;
    let boards = report_boards(&req).map_err(bad_request)?;
    let short = tokio::task::spawn_blocking(move || short(&state, &req, &boards))
        .await
        .map_err(|e| bad_request(e.to_string()))?;
    Ok(Json(serde_json::json!({ "short": short })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flops_of_a_kind_have_as_many_suits_alike() {
        for (board, swaps) in [
            ("AhKs2d", 1),
            ("AhKh2d", 2),
            ("AhKh2h", 6),
            ("7c7d2h", 2),
            ("7c7d2c", 2),
            ("7c7d7h", 6),
            ("AhKs2d7c", 1),
            ("AhKh2h7h", 6),
        ] {
            assert_eq!(suit_swaps(board), swaps, "{board}");
        }
        let all = solver::cards::canonical_flops_subset(95);
        let kinds = kinds(&all);
        assert!(kinds.len() <= 3, "{kinds:?}");
        assert_eq!(kinds.iter().map(|k| k.1).sum::<usize>(), all.len());
    }

    #[test]
    fn only_the_flops_over_the_cards_memory_are_counted() {
        let needs = [(31, 25_340.0), (58, 18_000.0), (6, 9_000.0)].map(|(flops, normal)| Need {
            flops,
            normal,
            least: normal / 2.0,
        });
        let short_of = |card, beside, free| short_of(&needs, card, beside, free);
        assert_eq!(short_of(25_340.0, None, true), None);
        let short = short_of(22_880.0, None, true).unwrap();
        assert_eq!((short.over, short.flops), (31, 95));
        assert_eq!(
            (short.need_gb, short.card_gb, short.free),
            (25.3, 22.9, true)
        );
        assert_eq!(short_of(8_000.0, None, false).unwrap().over, 95);
        assert_eq!(super::short_of(&[], 8_000.0, None, true), None);

        // where the driver does not count other programs: a flop goes to the
        // card in small numbers beside them, or as it is if that fits at all
        assert_eq!(short_of(16_000.0, Some(15_000.0), true), None);
        let short = short_of(16_000.0, Some(10_000.0), true).unwrap();
        assert_eq!((short.over, short.need_gb, short.card_gb), (31, 12.7, 10.0));
        assert_eq!(short_of(16_000.0, Some(5_000.0), true).unwrap().over, 89);
        assert_eq!(short_of(26_000.0, Some(1_000.0), true), None);
        // another solve has the card: all of it counts, less a margin
        assert_eq!(short_of(13_100.0, Some(12_700.0), false), None);
        let short = short_of(12_500.0, Some(12_000.0), false).unwrap();
        assert_eq!((short.over, short.need_gb, short.card_gb), (31, 12.7, 12.5));
    }

    /// Needs no card: the plan is built on the processor.
    #[cfg(feature = "card")]
    #[test]
    fn the_flop_measured_for_a_kind_stands_for_its_kind() {
        let req = |boards: &[&str]| -> ReportRequest {
            let side = serde_json::json!([{"bet": "50", "raise": "", "donk": ""}, {"bet": "50", "raise": "", "donk": ""}, {"bet": "50", "raise": "", "donk": ""}]);
            serde_json::from_value(serde_json::json!({
                "name": "", "boards": boards,
                "spot": {"board": "AhKs2d", "range_oop": "QQ-88,AJs+,KQs", "range_ip": "TT-66,ATs+,KQo",
                    "starting_pot": 10.0, "effective_stack": 40.0, "oop": side, "ip": side},
            }))
            .unwrap()
        };
        let needs = |boards: &[&str], small| {
            let r = req(boards);
            needs_of(&r, &report_boards(&r).unwrap(), small).unwrap()
        };
        let need = |board: &str| needs(&[board], false)[0].normal;
        let (a, b) = (need("Qh7s2d"), need("5h4s3d"));
        assert!((a / b - 1.0).abs() < 0.15, "{a} {b}");
        // the more suits are alike, the less there is to store
        let (two, mono) = (need("Qh7h2d"), need("Qh7h2h"));
        assert!(a > two && two > mono, "{a} {two} {mono}");
        let boards = ["Qh7s2d", "5h4s3d", "Qh7h2h"];
        let least = |n: &Need| n.least / n.normal;
        for (small, share) in [(false, 1.0..=1.0), (true, 0.0..=0.999)] {
            let needs = needs(&boards, small);
            assert_eq!(needs.iter().map(|n| n.flops).collect::<Vec<_>>(), [2, 1]);
            assert!(needs.iter().all(|n| share.contains(&least(n))), "{needs:?}");
        }
    }
}
