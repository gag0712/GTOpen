//! Practice against the open THREE-player postflop solve:
//! `/api/mw/practice/deal`, `/act` and `/why`, with the bodies and replies of
//! `practice.rs`. What differs: three hands of `cards`, `stacks` for `stack`,
//! the end of a hand says what each seat takes (`won`), since there can be
//! side pots, and WHY goes by what the two others do (why_three.rs).
//!
//! On the first street of a very big tree the price of an action takes too
//! long to wait for (`ev_budget`). The decision then has `unpriced: true` and
//! no `evs`; the page judges the answer by how often the solve makes the play,
//! and WHY is refused, as in Browse.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Weak,
};

use solver::{
    cards::combo_to_string,
    evaluator::category_name,
    multiway::{
        deal::{ActionEvs, MwDealt, MwDecision, MwSettled, MwStand, HELD},
        query::{prices, walk},
        MwSolver, NP,
    },
    reasons::PLAYED,
};

use super::*;
use crate::{
    practice::{fresh_rng, no_card_twice, two_cards, SolveNames, WhyRequest, MOVED},
    why_three,
};

type Cards = (u8, u8);

/// The name of the open solve (`practice::solve_name`).
pub(crate) fn solve_name(solver: &Arc<Mutex<MwSolver>>) -> String {
    static NAMES: SolveNames<Mutex<MwSolver>> = SolveNames::new();
    format!("3-{}", NAMES.of(solver))
}

/// Run `f` with the open solve locked, off the async threads, as
/// `practice::with_solve` does.
async fn with_solve<T: Send + 'static>(
    dealt_from: Option<String>,
    f: impl FnOnce(&Open, String) -> Result<T, String> + Send + 'static,
) -> Result<T, ApiError> {
    if multiway_api::running() {
        return Err((
            StatusCode::CONFLICT,
            "A solve is running. Practice can deal from it when it has stopped.".into(),
        ));
    }
    let solver = match multiway_api::session_solver() {
        Err(_) if dealt_from.is_some() => return Err(bad_request(MOVED)),
        found => found?,
    };
    tokio::task::spawn_blocking(move || {
        let name = solve_name(&solver);
        let mut s = multiway_api::handler_lock(&solver);
        if dealt_from.is_some_and(|d| d != name) {
            return Err(MOVED.into());
        }
        if s.iteration == 0 {
            return Err("The open spot is not solved yet.".into());
        }
        s.ensure_symmetric();
        let from = Arc::downgrade(&solver);
        f(&Open { s: &s, from }, name)
    })
    .await
    .map_err(|e| bad_request(e.to_string()))?
    .map_err(bad_request)
}

/// The open solve while it is held.
struct Open<'a> {
    s: &'a MwSolver,
    from: Weak<Mutex<MwSolver>>,
}

/// What the actions of one decision were worth, and in which state of which
/// solve.
struct Kept {
    from: Weak<Mutex<MwSolver>>,
    state: u64,
    evs: ActionEvs,
}

/// Decisions kept. A round asks for the same few of the first street again
/// and again.
const KEPT: usize = 12;
static PRICES: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

impl Open<'_> {
    /// `MwSolver::decision`, with the prices of a decision on the first
    /// street kept: they take a walk of the whole tree, some seconds on a big
    /// one, and are the same for every hand dealt there.
    fn decision(&self, path: &[PathStep]) -> Result<MwDecision, String> {
        if path.iter().any(|x| matches!(x, PathStep::Card { .. })) {
            return self.s.decision(path, None);
        }
        let mut state = DefaultHasher::new();
        multiway_api::answer_id(self.s).hash(&mut state);
        for step in path {
            if let PathStep::Action { index } = step {
                index.hash(&mut state);
            }
        }
        let state = state.finish();
        let known = {
            let mut kept = lock_unpoisoned(&PRICES);
            kept.retain(|k| k.from.ptr_eq(&self.from));
            let one = kept.iter().find(|k| k.state == state);
            one.map(|k| k.evs.clone())
        };
        let new = known.is_none();
        let d = self.s.decision(path, known)?;
        if let (true, Some(evs)) = (new, &d.evs) {
            let mut kept = lock_unpoisoned(&PRICES);
            if kept.len() == KEPT {
                kept.remove(0);
            }
            kept.push(Kept {
                from: self.from.clone(),
                state,
                evs: evs.clone(),
            });
        }
        Ok(d)
    }
}

/// Where `want` is in the range of `player`.
fn place(s: &MwSolver, player: usize, want: Cards) -> Result<usize, String> {
    s.spot.hands[player]
        .iter()
        .position(|h| hands::same_combo((h.c1, h.c2), want))
        .ok_or_else(|| "your cards are not in that seat's range".into())
}

/// The user's cards at a decision, by their place in the range.
struct Mine<'a> {
    d: &'a MwDecision,
    i: usize,
    held: f64,
    want: Cards,
}

impl<'a> Mine<'a> {
    fn new(s: &MwSolver, d: &'a MwDecision, want: Cards) -> Result<Self, String> {
        let i = place(s, d.player, want)?;
        let weight = s.spot.weights[d.player][i];
        let held = (d.reach[i] / weight) as f64;
        Ok(Mine { d, i, held, want })
    }

    /// The decision with no action chosen yet, in the shape My Hands keeps
    /// its decisions in (`practice::decision`).
    fn reply(&self, s: &MwSolver, path: &[PathStep]) -> Result<serde_json::Value, String> {
        let Mine { d, i, held, want } = *self;
        let nh = d.reach.len();
        let mine: Vec<f32> = (0..d.actions.len()).map(|a| d.sigma[a * nh + i]).collect();
        let mut line = path.to_vec();
        let mut folds = Vec::new();
        for (a, action) in d.actions.iter().enumerate() {
            let bets = matches!(action.kind.as_str(), "bet" | "raise");
            line.push(PathStep::Action { index: a });
            folds.push(match bets && d.freqs[a] >= PLAYED as f64 {
                true => s.all_fold(&line, d.player, want)?,
                false => None,
            });
            line.pop();
        }
        Ok(serde_json::json!({
            "street": d.street,
            "board": d.board,
            "pot": d.pot,
            "actions": d.actions,
            "freqs": d.freqs,
            "mine": mine,
            "held": held,
            "evs": d.evs.as_ref().map(|evs| &evs[i]),
            "unpriced": d.evs.is_none(),
            "eq": (!d.eq[i].is_nan()).then_some(d.eq[i]),
            "folds": folds,
            "prices": prices(s, path)?,
            "ends": d.ends,
            "path": path,
        }))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DealRequest {
    /// The user's seat, in the order they act after the flop; none: any.
    #[serde(default)]
    seat: Option<usize>,
    /// The street of the user's first decision: 0 flop, 1 turn, 2 river.
    #[serde(default)]
    street: u8,
    /// Only cards for which the two best actions are worth about the same.
    #[serde(default)]
    close: bool,
    /// Deal to this decision and no other, for the player who acts there
    /// (Browse's DRILL HERE); `seat` and `street` then do not count.
    #[serde(default)]
    path: Option<Vec<PathStep>>,
    /// The solve `path` was dealt from before: it means something else in
    /// another one.
    #[serde(default)]
    solve: Option<String>,
}

pub(crate) async fn deal(
    Json(req): Json<DealRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let out = with_solve(req.solve.clone(), move |open, name| {
        let s = open.s;
        if req.street > 2 || req.seat.is_some_and(|p| p >= NP) {
            return Err("no such seat or street".into());
        }
        let mut rng = fresh_rng();
        let mut dealt = match &req.path {
            Some(path) => s.deal_at(path, &mut rng)?,
            None => {
                let seat = req.seat.unwrap_or_else(|| rng.below(NP as u64) as usize);
                // a spot that begins on the turn or river has no earlier street
                let street = req.street.max(s.spot.tree.root_street);
                s.deal_hand(seat, street, &mut rng)?
            }
        };
        let d = open.decision(&dealt.path)?;
        if req.close {
            s.deal_close(&mut dealt, &d, &mut rng);
        }
        let MwDealt { cards, hero, path } = dealt;
        let tree = &s.spot.config.tree;
        Ok(serde_json::json!({
            "solve": name,
            "hero": hero,
            "cards": cards.map(|c| combo_to_string(c.0, c.1)),
            "positions": s.spot.config.seats,
            "stacks": tree.stacks,
            "start": tree.starting_pot,
            "path": path,
            "history": d.history,
            "decision": Mine::new(s, &d, cards[hero])?.reply(s, &path)?,
        }))
    })
    .await?;
    Ok(Json(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActRequest {
    /// The solve the hand was dealt from (`solve` in the deal).
    solve: String,
    path: Vec<PathStep>,
    hero: usize,
    /// The three players' cards, in the order they act.
    cards: [String; NP],
    chosen: usize,
}

pub(crate) async fn act(Json(req): Json<ActRequest>) -> Result<Json<serde_json::Value>, ApiError> {
    let out = with_solve(Some(req.solve), move |open, _| {
        let s = open.s;
        let [a, b, c] = &req.cards;
        let cards = [two_cards(a)?, two_cards(b)?, two_cards(c)?];
        let hero = req.hero;
        let mut path = req.path;
        no_card_twice(&cards, &s.spot.board, walk(s, &path)?.2.as_slice())?;
        let (player, freqs, actions) = s.range_play(&path)?;
        if hero != player {
            return Err("it is not that seat's turn".into());
        }
        let Some(action) = actions.get(req.chosen) else {
            return Err("no such action".into());
        };
        path.push(PathStep::Action { index: req.chosen });
        let over = |path: Vec<PathStep>, end: serde_json::Value| {
            Ok(serde_json::json!({
                "path": path, "history": s.path_history(&path)?, "end": end,
            }))
        };
        // nobody was trained on the line behind an action the range hardly
        // takes: the hand ends with the answer (a fold has no line)
        if freqs[req.chosen] < PLAYED as f64 && action.kind != "fold" && !s.betting_over(&path)? {
            return over(path, serde_json::json!({"kind": "off"}));
        }
        let stand = s.play_on(&mut path, &cards, hero, 0, &mut fresh_rng())?;
        if stand == MwStand::Turn {
            let d = open.decision(&path)?;
            let mine = Mine::new(s, &d, cards[hero])?;
            // without prices an answer is judged by the solve's play with the
            // cards, and there is none where it never brings them
            if d.evs.is_none() && mine.held < HELD as f64 {
                return over(path, serde_json::json!({"kind": "blind"}));
            }
            return Ok(serde_json::json!({
                "path": path,
                "history": d.history,
                "decision": mine.reply(s, &path)?,
            }));
        }
        // the user folded with two players left: the hand is over for them
        let Some(MwSettled { board, won, ranks }) = s.settle(&path, &cards)? else {
            return over(path, serde_json::json!({"kind": "out"}));
        };
        let kind = if stand == MwStand::Showdown {
            "showdown"
        } else {
            "fold"
        };
        Ok(serde_json::json!({
            "path": path,
            "history": s.path_history(&path)?,
            "board": board,
            "end": {
                "kind": kind,
                "won": won,
                "ranks": ranks.map(|r| r.map(category_name)),
            },
        }))
    })
    .await?;
    Ok(Json(out))
}

/// WHY for an answer: the chosen action against every other solved choice.
pub(crate) async fn why(Json(req): Json<WhyRequest>) -> Result<Json<serde_json::Value>, ApiError> {
    let path = req.path.clone();
    let (from, splits, kinds, hand) = with_solve(Some(req.solve), move |open, _| {
        let s = open.s;
        let want = two_cards(&req.cards)?;
        let (player, freqs, actions) = s.range_play(&req.path)?;
        let hand = place(s, player, want)?;
        if req.chosen >= actions.len() {
            return Err("no such action".into());
        }
        let splits = why_three::against_others(&actions, &freqs, req.chosen);
        let kinds = why_three::kinds(s, &req.path)?;
        Ok((open.from.clone(), splits, kinds, hand))
    })
    .await?;
    let solver = from.upgrade().ok_or_else(|| bad_request(MOVED))?;
    let whys = why_three::of_answer(solver, path, splits, kinds, hand).await?;
    Ok(Json(serde_json::json!({ "whys": whys })))
}
