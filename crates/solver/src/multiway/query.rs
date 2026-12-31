//! Browsing a three-player solution: walk an action/card path, then
//! summarize the node for the Browse page in the same shape the heads-up
//! solver answers with (`crate::query::NodeView`), for three players.

use serde::Serialize;

use super::{
    eval::{compatible_mass, showdown_equity},
    game::MwSpot,
    solver::{Dealt, MwSolver},
    tree::{MwNode, KIND_ACTION, KIND_CHANCE, KIND_TERM_FOLD, KIND_TERM_SHOWDOWN, NP},
};
use crate::{
    cards::*,
    query::{
        ActionView, ExploitHandView, ExploitView, HandView, HistoryStep, PathStep, PlayerView,
        Prices,
    },
    tree::{Action, SENTINEL},
};

/// A node of a three-player solve, shaped like the heads-up `NodeView`.
#[derive(Debug, Clone, Serialize)]
pub struct MwNodeView {
    pub node_type: String,
    pub street: u8,
    pub board: Vec<String>,
    pub pot: f64,
    /// With prizes or a side game: what the whole pot is worth to each
    /// player, in the units of the EVs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worth: Option<[f64; NP]>,
    /// It is a side game's money that makes it so, not prizes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub side_game: bool,
    pub put: [f64; NP],
    /// Players who have not folded.
    pub live: [bool; NP],
    pub player: Option<u8>,
    pub actions: Vec<ActionView>,
    /// What each action leads to: "action" (this street goes on), "chance"
    /// (the next card), "terminal_fold" or "terminal_showdown".
    pub next: Vec<String>,
    /// Chance nodes: cards that can come next.
    pub available_cards: Option<Vec<String>>,
    pub players: [PlayerView; NP],
    pub locked: bool,
    /// One entry per node along the path, plus the current node (chosen=None).
    pub history: Vec<HistoryStep>,
    /// EVs left out because the subtree is too big to evaluate on the CPU
    /// while browsing: "others" (only the player to act has EVs) or "all".
    pub ev_skipped: Option<&'static str>,
}

/// One card of a `MwRunoutsReport`: the node after it, each range summed up.
#[derive(Debug, Clone, Serialize)]
pub struct MwRunoutRow {
    pub card: String,
    /// How often the player to act takes each action (empty when the money
    /// is in and nobody acts).
    pub freqs: Vec<f32>,
    /// Equity and EV of each range, `None` for a player who folded.
    pub eq: [Option<f32>; NP],
    pub ev: [Option<f32>; NP],
}

/// Every card that can come at a chance node, the heads-up `RunoutsReport`
/// for three players.
#[derive(Debug, Clone, Serialize)]
pub struct MwRunoutsReport {
    pub actions: Vec<ActionView>,
    pub player: Option<u8>,
    pub pot: f64,
    pub rows: Vec<MwRunoutRow>,
}

impl MwRunoutsReport {
    /// Add the row of `card`, whose node is `v`. (Cards come in the order of
    /// `runout_cards`.)
    pub fn add(&mut self, card: &str, v: &MwNodeView) {
        self.actions.clone_from(&v.actions);
        self.player = v.player;
        self.pot = v.pot;
        // A hand counts by how often it is there: its reach times what the
        // others can hold beside it. Only then do the EVs add up to the pot.
        let mean = |p: usize, of: &dyn Fn(&HandView) -> Option<f32>| {
            let (mut sum, mut mass) = (0f64, 0f64);
            for h in &v.players[p].hands {
                if let Some(x) = of(h) {
                    let w = h.reach as f64 * h.valid as f64;
                    sum += w * x as f64;
                    mass += w;
                }
            }
            (mass > 0.0).then_some((sum / mass) as f32)
        };
        let freqs = v.player.map_or_else(Vec::new, |p| {
            (0..v.actions.len())
                .map(|a| {
                    mean(p as usize, &|h| h.strategy.as_ref().map(|s| s[a])).unwrap_or_default()
                })
                .collect()
        });
        self.rows.push(MwRunoutRow {
            card: card.to_string(),
            freqs,
            eq: std::array::from_fn(|p| mean(p, &|h| h.eq)),
            ev: std::array::from_fn(|p| mean(p, &|h| h.ev)),
        });
    }

    pub fn new() -> Self {
        MwRunoutsReport {
            actions: Vec::new(),
            player: None,
            pot: 0.0,
            rows: Vec::new(),
        }
    }
}

impl Default for MwRunoutsReport {
    fn default() -> Self {
        Self::new()
    }
}

/// The cards that can come at the chance node `path` leads to, high to low.
pub fn runout_cards(s: &MwSolver, path: &[PathStep]) -> Result<Vec<String>, String> {
    let (idx, _, dealt) = walk(s, path)?;
    let node = &s.spot.tree.nodes[idx as usize];
    if node.kind != KIND_CHANCE {
        return Err("runouts report requires a chance (card) node".to_string());
    }
    let mut cards = next_cards(s, node, dealt);
    cards.reverse();
    Ok(cards)
}

fn next_cards(s: &MwSolver, node: &MwNode, dealt: Dealt) -> Vec<String> {
    let child = |c: u8| s.spot.tree.children[node.children_start as usize + c as usize];
    (0..52u8)
        .filter(|&c| child(c) != SENTINEL && !dealt.contains(c))
        .map(card_to_string)
        .collect()
}

/// Arena entries above which root-street EVs are skipped while browsing (one
/// pass over this many takes some 4 seconds on an M1 Max). One pass gives one
/// player's EVs, so all three players get theirs up to a third of this.
const EV_MAX_ENTRIES: u64 = 1_200_000_000;

/// Index 0..169 of a combo's hand class: pairs on the diagonal, suited above
/// (row = higher rank), offsuit below; row 0 = aces.
pub fn class_index(c1: Card, c2: Card) -> usize {
    let (r1, r2) = (
        12 - rank(c1).max(rank(c2)) as usize,
        12 - rank(c1).min(rank(c2)) as usize,
    );
    if r1 == r2 {
        r1 * 13 + r1
    } else if suit(c1) == suit(c2) {
        r1 * 13 + r2
    } else {
        r2 * 13 + r1
    }
}

pub fn class_label(k: usize) -> String {
    let (r, c) = (k / 13, k % 13);
    let ch = |i: usize| RANK_CHARS[12 - i];
    if r == c {
        format!("{}{}", ch(r), ch(r))
    } else if r < c {
        format!("{}{}s", ch(r), ch(c))
    } else {
        format!("{}{}o", ch(c), ch(r))
    }
}

/// Reach of every player and the dealt cards after `path`.
pub fn walk(s: &MwSolver, path: &[PathStep]) -> Result<(u32, [Vec<f32>; NP], Dealt), String> {
    let spot = &*s.spot;
    let mut reach: [Vec<f32>; NP] = spot.weights.clone();
    let mut dealt = Dealt::default();
    let mut idx = 0u32;
    for (i, step) in path.iter().enumerate() {
        let node = &spot.tree.nodes[idx as usize];
        match (node.kind, step) {
            (KIND_ACTION, PathStep::Action { index: a }) => {
                let na = node.num_children as usize;
                if *a >= na {
                    return Err(format!("step {i}: action {a} out of range ({na} actions)"));
                }
                let k = node.player as usize;
                let nh = spot.hands[k].len();
                let sigma = s.average_strategy(idx);
                for j in 0..nh {
                    reach[k][j] *= sigma[a * nh + j];
                }
                idx = spot.tree.child(node, *a);
            }
            (KIND_CHANCE, PathStep::Card { card: cs }) => {
                let c = card_from_str(cs)?;
                let ch = spot.tree.children[node.children_start as usize + c as usize];
                if ch == SENTINEL || dealt.contains(c) {
                    return Err(format!("step {i}: card {cs} cannot be dealt here"));
                }
                let cm = card_mask(c);
                for k in 0..NP {
                    for (j, h) in spot.hands[k].iter().enumerate() {
                        if h.mask & cm != 0 {
                            reach[k][j] = 0.0;
                        }
                    }
                }
                dealt = dealt.push(c);
                idx = ch;
            }
            _ => {
                return Err(format!(
                    "step {i} does not match the node (kind {})",
                    node.kind
                ))
            }
        }
    }
    Ok((idx, reach, dealt))
}

fn node_type(node: &MwNode) -> String {
    match node.kind {
        KIND_ACTION => "action",
        KIND_CHANCE => "chance",
        KIND_TERM_FOLD => "terminal_fold",
        KIND_TERM_SHOWDOWN => "terminal_showdown",
        _ => "?",
    }
    .to_string()
}

/// The node's actions, labelled like the heads-up solver's.
pub fn action_views(s: &MwSolver, node_idx: u32) -> Vec<ActionView> {
    let spot = &*s.spot;
    let node = &spot.tree.nodes[node_idx as usize];
    if node.kind != KIND_ACTION {
        return Vec::new();
    }
    let k = node.player as usize;
    let pot: f64 = node.put.iter().map(|&x| x as f64).sum();
    let cfg = &spot.tree.config;
    (0..node.num_children as usize)
        .map(|a| {
            let action = spot.tree.node_actions(node)[a];
            let child = &spot.tree.nodes[spot.tree.child(node, a) as usize];
            // (nodes keep the money in as f32: nearer to all of it is not told)
            let all = spot.tree.root_put() + cfg.stacks[k];
            let all_in = action.is_aggressive() && child.put[k] as f64 >= all * (1.0 - 1e-6);
            ActionView {
                label: action.label(pot, all_in),
                kind: match action {
                    Action::Fold => "fold",
                    Action::Check => "check",
                    Action::Call(_) => "call",
                    Action::Bet(_) => "bet",
                    Action::Raise(_) => "raise",
                }
                .to_string(),
                amount: match action {
                    Action::Call(_) => (child.put[k] - node.put[k]) as f64,
                    Action::Bet(x) | Action::Raise(x) => x,
                    _ => 0.0,
                },
            }
        })
        .collect()
}

/// One HistoryStep per node along the path, plus the current node.
pub fn build_history(s: &MwSolver, path: &[PathStep]) -> Result<Vec<HistoryStep>, String> {
    let spot = &*s.spot;
    let cfg = &spot.tree.config;
    let stack_of =
        |node: &MwNode, p: usize| cfg.stacks[p] - (node.put[p] as f64 - spot.tree.root_put());
    let pot_of = |node: &MwNode| node.put.iter().map(|&x| x as f64).sum::<f64>();
    let mut history = Vec::with_capacity(path.len() + 1);
    let mut idx = 0u32;
    for step in path {
        let node = &spot.tree.nodes[idx as usize];
        match (node.kind, step) {
            (KIND_ACTION, PathStep::Action { index }) => {
                history.push(HistoryStep {
                    kind: "action".to_string(),
                    player: Some(node.player),
                    stack: stack_of(node, node.player as usize),
                    pot: pot_of(node),
                    street: node.street,
                    actions: action_views(s, idx),
                    chosen: Some(*index),
                    card: None,
                });
                idx = spot.tree.child(node, *index);
            }
            (KIND_CHANCE, PathStep::Card { card }) => {
                let c = card_from_str(card)?;
                history.push(HistoryStep {
                    kind: "card".to_string(),
                    player: None,
                    stack: 0.0,
                    pot: pot_of(node),
                    street: node.street,
                    actions: Vec::new(),
                    chosen: None,
                    card: Some(card_to_string(c)),
                });
                idx = spot.tree.children[node.children_start as usize + c as usize];
            }
            _ => return Err("path step does not match node type".to_string()),
        }
    }
    let node = &spot.tree.nodes[idx as usize];
    let actor = node.kind == KIND_ACTION;
    history.push(HistoryStep {
        kind: match node.kind {
            KIND_ACTION => "action",
            KIND_CHANCE => "card",
            _ => "terminal",
        }
        .to_string(),
        player: actor.then_some(node.player),
        stack: if actor {
            stack_of(node, node.player as usize)
        } else {
            0.0
        },
        pot: pot_of(node),
        street: node.street,
        actions: action_views(s, idx),
        chosen: None,
        card: None,
    });
    Ok(history)
}

/// Which of player `p`'s actions at `node` is a fold, in a game with prizes.
pub(super) fn folds_for_prizes(spot: &MwSpot, node: &MwNode, p: usize) -> Option<usize> {
    if spot.icm.is_none() || node.kind != KIND_ACTION || node.player as usize != p {
        return None;
    }
    let mut actions = spot.tree.node_actions(node).iter();
    actions.position(|a| matches!(a, Action::Fold))
}

/// What the EVs of player `p`'s hands at `node` are counted from: giving up
/// there, so a fold is 0. In chips that is what the player has put in. With
/// prizes it also counts who gets those chips, and after a fold the others'
/// play decides it. So where the player can fold, the fold's own value is
/// taken: `values` has those of all actions, not yet divided by `mass`.
pub fn zeros(
    spot: &MwSpot,
    node: &MwNode,
    p: usize,
    mass: &[f32],
    values: &[Vec<f32>],
) -> Vec<f64> {
    let given_up = spot.given_up(node, p);
    let fold = folds_for_prizes(spot, node, p).and_then(|a| values.get(a));
    let mut zero = vec![given_up; mass.len()];
    if let Some(fold) = fold {
        for (i, zero) in zero.iter_mut().enumerate().filter(|(i, _)| mass[*i] > 0.0) {
            *zero = fold[i] as f64 / mass[i] as f64;
        }
    }
    zero
}

/// `Prices` at the decision at `path`, with tournament payouts only
/// (`crate::Solver::prices`). The bet or raise faced is told where the player
/// to act answers it alone and at once: it was the last action.
pub fn prices(s: &MwSolver, path: &[PathStep]) -> Result<Option<Prices>, String> {
    let spot = &*s.spot;
    let tree = &spot.tree;
    let icm = tree.config.icm.as_ref();
    if icm.is_none_or(|icm| icm.winner_take_all()) {
        return Ok(None);
    }
    let at = |path: &[PathStep]| Ok::<_, String>(&tree.nodes[walk(s, path)?.0 as usize]);
    let node = at(path)?;
    if node.kind != KIND_ACTION {
        return Ok(None);
    }
    let price = |from: &MwNode, to: &MwNode, p: usize| spot.price(from, to, p).map(|x| x as f32);
    let faced = match path.split_last() {
        Some((PathStep::Action { .. }, before)) => {
            let from = at(before)?;
            let p = from.player as usize;
            // (a check or a call puts in no more than somebody has)
            let most = from.put.iter().fold(0.0f32, |m, &x| m.max(x));
            (node.put[p] > most).then(|| price(from, node, p))
        }
        _ => None,
    };
    let p = node.player as usize;
    let actions = (0..node.num_children as usize)
        .map(|a| {
            let child = &tree.nodes[tree.child(node, a) as usize];
            (child.put[p] > node.put[p]).then(|| price(node, child, p))
        })
        .collect();
    Ok(Some(Prices { actions, faced }))
}

/// Which EVs a node view may work out: (the player to act, the others).
/// Below the root street a pass is cheap; on it, one pass per player is a
/// third of an iteration's work each.
pub(super) fn ev_budget(s: &MwSolver, node: &MwNode) -> (bool, bool) {
    let tree = &s.spot.tree;
    let first_street = node.street == tree.root_street
        || (node.kind == KIND_CHANCE && node.street == tree.root_street + 1);
    let entries: u64 = tree.data_size.iter().sum();
    if !first_street || entries <= EV_MAX_ENTRIES / NP as u64 {
        (true, true)
    } else {
        (entries <= EV_MAX_ENTRIES, false)
    }
}

/// Summarize the node reached by `path` for the Browse page: every
/// player's hands with reach, the card-removal mass (`valid`), showdown
/// equity and EV; the player to act also gets the strategy and an EV per
/// action. A folded player has no equity and no EV.
pub fn node_view(s: &MwSolver, path: &[PathStep]) -> Result<MwNodeView, String> {
    view(s, path, Values::Budget)
}

/// What a node view works out besides the strategy, the reach and `valid`: the
/// equities and EVs, which take nearly all of its time.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Values {
    Nothing,
    /// Every equity, and the EVs that `ev_budget` allows.
    Budget,
    /// Everything, however long it takes.
    All,
    /// Everything of this player and nothing of the others.
    Only(usize),
}

/// `node_view` with the strategy, reach and `valid` only: no equities and no
/// EVs, which take nearly all of the time.
pub fn strategy_view(s: &MwSolver, path: &[PathStep]) -> Result<MwNodeView, String> {
    view(s, path, Values::Nothing)
}

pub(crate) fn view(s: &MwSolver, path: &[PathStep], values: Values) -> Result<MwNodeView, String> {
    let spot = &*s.spot;
    let (idx, reach, dealt) = walk(s, path)?;
    let node = &spot.tree.nodes[idx as usize];
    let mut board: Vec<String> = spot.board.iter().map(|&c| card_to_string(c)).collect();
    board.extend(dealt.as_slice().iter().map(|&c| card_to_string(c)));
    let put = node.put.map(|x| x as f64);
    let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
    let (ev_actor, ev_others) = match values {
        Values::Nothing => (false, false),
        Values::Budget => ev_budget(s, node),
        Values::All | Values::Only(_) => (true, true),
    };
    let actor = (node.kind == KIND_ACTION).then_some(node.player as usize);
    let na = node.num_children as usize;

    let available_cards = (node.kind == KIND_CHANCE).then(|| next_cards(s, node, dealt));

    let dealt_mask = dealt.as_slice().iter().fold(0u64, |m, &c| m | (1u64 << c));
    let mut skipped_actor = false;
    let mut skipped_others = false;
    // The compressed copy on a mirrored branch can round a lock. Read
    // the original frequencies in the suits of the requested board.
    let mirrored = if actor.is_some()
        && !s.locks.is_empty()
        && !s.locks.contains_key(&idx)
        && s.use_isomorphism
    {
        let (canon, perm) = s.canonical_path_with_perm(path);
        if perm == [0, 1, 2, 3] {
            None
        } else {
            let source = walk(s, &canon)?.0;
            let k = spot
                .suit_perms
                .iter()
                .position(|&pm| pm == perm)
                .ok_or("invalid suit permutation")?;
            s.locks.get(&source).map(|lock| (lock, k))
        }
    } else {
        None
    };
    let players: [PlayerView; NP] = std::array::from_fn(|p| {
        let nh = spot.hands[p].len();
        let live = node.live & (1 << p) != 0;
        let mut mass = vec![0f32; nh];
        compatible_mass(spot, p, rr, &mut mass);
        for (m, h) in mass.iter_mut().zip(&spot.hands[p]) {
            if h.mask & dealt_mask != 0 {
                *m = 0.0;
            }
        }
        let asked = match values {
            Values::Nothing => false,
            Values::Budget | Values::All => true,
            Values::Only(q) => q == p,
        };
        let eq = if asked {
            showdown_equity(spot, node.live, dealt.as_slice(), p, rr, &mass)
        } else {
            vec![f32::NAN; nh]
        };
        let mut ev: Vec<Option<f32>> = vec![None; nh];
        let mut evs: Option<Vec<Vec<Option<f32>>>> = None;
        let mut sigma: Option<Vec<f32>> = None;
        if actor == Some(p) {
            let mut sg = s.average_strategy(idx);
            if let Some((lock, k)) = mirrored {
                for (i, x) in sg.iter_mut().enumerate() {
                    *x = lock[i / nh * nh + spot.hand_perm[p][k][i % nh] as usize];
                }
            }
            if asked && ev_actor {
                let mut per = vec![vec![None; na]; nh];
                let mut total = vec![0f64; nh];
                let cfv: Vec<Vec<f32>> = (0..na)
                    .map(|a| s.node_values(spot.tree.child(node, a), p, rr, dealt, false))
                    .collect();
                let zero = zeros(spot, node, p, &mass, &cfv);
                for i in (0..nh).filter(|&i| mass[i] > 0.0) {
                    for a in 0..na {
                        let e = (cfv[a][i] as f64 / mass[i] as f64 - zero[i]) as f32;
                        per[i][a] = Some(e);
                        total[i] += sg[a * nh + i] as f64 * e as f64;
                    }
                }
                for i in 0..nh {
                    ev[i] = (mass[i] > 0.0).then_some(total[i] as f32);
                }
                evs = Some(per);
            } else {
                skipped_actor = true;
            }
            sigma = Some(sg);
        } else if live {
            let over = matches!(node.kind, KIND_TERM_FOLD | KIND_TERM_SHOWDOWN);
            if asked && (ev_others || over) {
                let cfv = s.node_values(idx, p, rr, dealt, false);
                let zero = spot.given_up(node, p);
                for i in (0..nh).filter(|&i| mass[i] > 0.0) {
                    ev[i] = Some((cfv[i] as f64 / mass[i] as f64 - zero) as f32);
                }
            } else {
                skipped_others = true;
            }
        }
        let hands = (0..nh)
            .map(|i| {
                let h = &spot.hands[p][i];
                HandView {
                    combo: combo_to_string(h.c1, h.c2),
                    c1: h.c1,
                    c2: h.c2,
                    weight: h.weight,
                    reach: reach[p][i],
                    valid: mass[i],
                    eq: (!eq[i].is_nan()).then_some(eq[i]),
                    ev: ev[i],
                    strategy: sigma
                        .as_ref()
                        .map(|sg| (0..na).map(|a| sg[a * nh + i]).collect()),
                    evs: evs.as_ref().map(|e| e[i].clone()),
                }
            })
            .collect();
        PlayerView { hands }
    });

    Ok(MwNodeView {
        node_type: node_type(node),
        street: node.street,
        board,
        pot: put.iter().sum(),
        worth: spot.pot_worth(node),
        side_game: spot.tree.config.side_gains.is_some(),
        put,
        live: std::array::from_fn(|k| node.live & (1 << k) != 0),
        player: actor.map(|k| k as u8),
        actions: action_views(s, idx),
        next: (actor.is_some().then_some(0..na).into_iter().flatten())
            .map(|a| node_type(&spot.tree.nodes[spot.tree.child(node, a) as usize]))
            .collect(),
        available_cards,
        players,
        locked: mirrored.is_some() || s.locks.contains_key(&idx),
        history: build_history(s, path)?,
        ev_skipped: if skipped_actor {
            Some("all")
        } else if skipped_others {
            Some("others")
        } else {
            None
        },
    })
}

/// Best response of player `p` from the node reached by `path`, against
/// the other two players' solved strategies: what each of p's hands makes
/// by playing perfectly from here on, next to what the solved strategy
/// makes. Same shape as the heads-up `ExploitView`.
pub fn exploit_view(s: &MwSolver, path: &[PathStep], p: usize) -> Result<ExploitView, String> {
    if p >= NP {
        return Err("exploiter must be 0, 1 or 2".to_string());
    }
    let spot = &*s.spot;
    // Worked out on the branch the solver visits, where the locks are, and
    // read back through the suit swap: `at[i]` is hand i of the board on
    // screen as that branch holds it.
    let (canon, perm) = s.canonical_path_with_perm(path);
    let (idx, reach, dealt) = walk(s, &canon)?;
    let k = spot.suit_perms.iter().position(|pm| *pm == perm);
    let at = &spot.hand_perm[p][k.unwrap_or(0)];
    let node = &spot.tree.nodes[idx as usize];
    let (ev_actor, ev_others) = ev_budget(s, node);
    if !(ev_actor && ev_others) {
        return Err(
            "this spot is too big to work out the best response here; pick a later street"
                .to_string(),
        );
    }
    let nh = spot.hands[p].len();
    let rr = [&reach[0][..], &reach[1][..], &reach[2][..]];
    let dealt_mask = dealt.as_slice().iter().fold(0u64, |m, &c| m | (1u64 << c));
    let mut mass = vec![0f32; nh];
    compatible_mass(spot, p, rr, &mut mass);
    for (m, h) in mass.iter_mut().zip(&spot.hands[p]) {
        if h.mask & dealt_mask != 0 {
            *m = 0.0;
        }
    }
    let is_actor = node.kind == KIND_ACTION && node.player as usize == p;
    let na = if node.kind == KIND_ACTION {
        node.num_children as usize
    } else {
        0
    };
    let lock = s.locks.get(&idx);

    let mut acfv: Vec<Vec<f32>> = Vec::new();
    let (br_cfv, cur_cfv) = if is_actor {
        let mut cur = vec![0f32; nh];
        for (a, play) in s.average_strategy(idx).chunks_exact(nh).enumerate() {
            let (best, solved) = s.best_and_played(spot.tree.child(node, a), p, rr, dealt);
            let sums = cur.iter_mut().zip(play).zip(solved);
            sums.for_each(|((x, s), v)| *x += s * v);
            acfv.push(best);
        }
        let br = (0..nh)
            .map(|i| match lock {
                Some(l) => (0..na).map(|a| l[a * nh + i] * acfv[a][i]).sum(),
                None => (0..na)
                    .map(|a| acfv[a][i])
                    .fold(f32::NEG_INFINITY, f32::max),
            })
            .collect();
        (br, cur)
    } else {
        s.best_and_played(idx, p, rr, dealt)
    };
    let zero = zeros(spot, node, p, &mass, &acfv);
    let ev_of = |cfv: f32, i: usize| {
        (mass[i] > 0.0).then(|| (cfv as f64 / mass[i] as f64 - zero[i]) as f32)
    };

    let hands: Vec<ExploitHandView> = (0..nh)
        .map(|i| {
            let h = &spot.hands[p][i];
            let i = at[i] as usize;
            let br_ev = ev_of(br_cfv[i], i);
            let cur_ev = ev_of(cur_cfv[i], i);
            let (br_strategy, evs) = if is_actor {
                let strat: Vec<f32> = match lock {
                    Some(l) => (0..na).map(|a| l[a * nh + i]).collect(),
                    None => {
                        let m = (0..na)
                            .map(|a| acfv[a][i])
                            .fold(f32::NEG_INFINITY, f32::max);
                        // (of the chips a hand has there, however rarely)
                        let eps = (m.abs() * 1e-5).max(1e-5 * mass[i]);
                        let win: Vec<bool> = (0..na).map(|a| m - acfv[a][i] <= eps).collect();
                        let w = win.iter().filter(|&&x| x).count().max(1) as f32;
                        (0..na)
                            .map(|a| if win[a] { 1.0 / w } else { 0.0 })
                            .collect()
                    }
                };
                (
                    Some(strat),
                    Some((0..na).map(|a| ev_of(acfv[a][i], i)).collect()),
                )
            } else {
                (None, None)
            };
            ExploitHandView {
                combo: combo_to_string(h.c1, h.c2),
                c1: h.c1,
                c2: h.c2,
                weight: h.weight,
                reach: reach[p][i],
                valid: mass[i],
                br_ev,
                cur_ev,
                gain: br_ev.zip(cur_ev).map(|(b, c)| b - c),
                br_strategy,
                evs,
            }
        })
        .collect();

    // Range averages weight by reach x valid, like every other range EV.
    let mut wsum = 0f64;
    let (mut b, mut c) = (0f64, 0f64);
    for h in &hands {
        if let (Some(be), Some(ce)) = (h.br_ev, h.cur_ev) {
            let w = h.reach as f64 * h.valid as f64;
            if w > 0.0 {
                wsum += w;
                b += w * be as f64;
                c += w * ce as f64;
            }
        }
    }
    let avg = |x: f64| (wsum > 1e-12).then_some((x / wsum) as f32);
    Ok(ExploitView {
        node_type: node_type(node),
        exploiter: p as u8,
        player: (node.kind == KIND_ACTION).then_some(node.player),
        actions: action_views(s, idx),
        locked: lock.is_some(),
        hands,
        avg_br_ev: avg(b),
        avg_cur_ev: avg(c),
        avg_gain: avg(b - c),
    })
}
