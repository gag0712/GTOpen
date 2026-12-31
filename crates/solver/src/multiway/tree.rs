//! Three-player postflop game tree.
//!
//! Players are indexed in postflop action order: 0 acts first on every
//! street, 2 acts last. A fold with two players left continues the hand
//! heads-up inside the same tree; the folder's reach freezes and only
//! removes cards. Stacks may differ: a short all-in creates side pots, which
//! terminal payoffs resolve from each player's total contribution.

use serde::{Deserialize, Serialize};

use crate::tree::{geometric, Action, BetSize, StreetSizing, FIXED_LIMIT, SAME_AMOUNT, SENTINEL};

pub const NP: usize = 3;
/// A bit for every card.
const CARDS: u64 = (1 << 52) - 1;

pub const KIND_ACTION: u8 = 0;
pub const KIND_CHANCE: u8 = 1;
/// One live player left; everyone else folded.
pub const KIND_TERM_FOLD: u8 = 2;
/// River showdown (or all-in runout) between two or three live players.
pub const KIND_TERM_SHOWDOWN: u8 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MwTreeConfig {
    /// Chips in the pot at the root (split equally into the three players'
    /// contributions; dead money therefore sits in the main pot).
    pub starting_pot: f64,
    /// Chips behind for each player at the root, in action order.
    pub stacks: [f64; NP],
    #[serde(default)]
    pub rake_pct: f64,
    #[serde(default)]
    pub rake_cap: f64,
    /// Sizing per player (action order) and street (flop, turn, river).
    /// `donk` lists are ignored: every player leads with `bet`.
    pub sizing: [[StreetSizing; 3]; NP],
    /// A bet or raise to this share of what the player can win or lose is an
    /// all-in (`MwRules::threshold_of_stake`).
    #[serde(default = "default_allin_threshold")]
    pub allin_threshold: f64,
    #[serde(default)]
    pub add_allin: bool,
    /// Raises per street (an all-in still ends the action anyway).
    #[serde(default = "default_max_raises")]
    pub max_raises: u8,
    /// Tournament payouts: terminals pay ICM prize-equity changes (see
    /// `multiway::icm`). Stacks come from `stacks`, so `behind` must be unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icm: Option<crate::icm::postflop::PostflopIcm>,
    /// A side game of the table, as in `tree::TreeConfig.side_gains`, for the
    /// three players in the order of the tree. The main pot decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_gains: Option<crate::side_game::Gains>,
}

fn default_allin_threshold() -> f64 {
    0.85
}
fn default_max_raises() -> u8 {
    2
}

impl MwTreeConfig {
    /// Same bet and raise menus for every player on every street.
    pub fn uniform(starting_pot: f64, stack: f64, bets: &[BetSize], raises: &[BetSize]) -> Self {
        let s = StreetSizing {
            bet: bets.to_vec(),
            raise: raises.to_vec(),
            donk: Vec::new(),
        };
        MwTreeConfig {
            starting_pot,
            stacks: [stack; NP],
            rake_pct: 0.0,
            rake_cap: 0.0,
            sizing: std::array::from_fn(|_| std::array::from_fn(|_| s.clone())),
            allin_threshold: default_allin_threshold(),
            add_allin: false,
            max_raises: default_max_raises(),
            icm: None,
            side_gains: None,
        }
    }

    /// Refuse what no new spot should have. A save may: its tree is built as
    /// it was (`MwSpot::of_save`).
    pub(super) fn check_new(&self) -> Result<(), String> {
        if !(self.allin_threshold > 0.0 && self.allin_threshold <= 1.0) {
            return Err(format!(
                "allin_threshold must be a finite fraction in (0, 1], got {}",
                self.allin_threshold
            ));
        }
        for (p, streets) in self.sizing.iter().enumerate() {
            for (st, s) in streets.iter().enumerate() {
                let small = |size: &&BetSize| matches!(size, BetSize::PrevMult(m) if *m <= 1.0);
                if let Some(BetSize::PrevMult(m)) = s.raise.iter().find(small) {
                    return Err(format!(
                        "player {p} street {st} raise: a multiple must be more than 1x, not {m}x"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The menus (flop, turn, river) when all three players have the same
    /// ones; `None` when a player's differ on some street.
    pub fn shared_sizing(&self) -> Option<&[StreetSizing; 3]> {
        let [first, rest @ ..] = &self.sizing;
        let same = |other: &[StreetSizing; 3]| {
            let mut streets = first.iter().zip(other);
            streets.all(|(a, b)| a.bet == b.bet && a.raise == b.raise)
        };
        rest.iter().all(same).then_some(first)
    }
}

/// The rules a tree was built by. They have changed, and a save holds numbers
/// for the tree it was solved on: so a tree keeps its rules, a save names them
/// (`MwSaveHeader::rules`), and what is built from a part of a tree goes by
/// that tree's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MwRules {
    /// Chips under a limit are none, and the limit grows with the amounts:
    /// what rounding leaves of a stack of millions is more than any fixed one,
    /// and a player who has chips left would act for ever. `false`: it is
    /// `FIXED_LIMIT`.
    pub growing_limit: bool,
    /// `allin_threshold` is a share of the most the player can win or lose.
    /// `false`: of their own stack, also where nobody has as much.
    pub threshold_of_stake: bool,
    /// After an all-in for less than a raise, a player who has acted may only
    /// call or fold, unless the raises since then add up to a full one.
    /// `false`: they may raise again.
    pub full_raise_reopens: bool,
}

impl MwRules {
    /// Those of a new spot.
    pub const NOW: MwRules = MwRules {
        growing_limit: true,
        threshold_of_stake: true,
        full_raise_reopens: true,
    };
    /// Those of a save that names none.
    pub const OLD: MwRules = MwRules {
        growing_limit: true,
        threshold_of_stake: false,
        full_raise_reopens: false,
    };

    /// The same with the fixed limit: some saves in big chips need it.
    pub fn with_fixed_limit(self) -> MwRules {
        MwRules {
            growing_limit: false,
            ..self
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MwNode {
    pub kind: u8,
    /// Action node: actor. Fold terminal: who folded last. Unused elsewhere.
    pub player: u8,
    /// Street of the node (chance nodes: the street dealt into).
    pub street: u8,
    pub num_children: u8,
    /// Bitmask of players who have not folded.
    pub live: u8,
    pub children_start: u32,
    pub actions_start: u32,
    pub data_offset: u64,
    /// Each player's total contribution (root share included).
    pub put: [f32; NP],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MwTree {
    pub config: MwTreeConfig,
    pub root_street: u8,
    pub nodes: Vec<MwNode>,
    /// Action nodes: one entry per action. Chance nodes: 52 slots by card.
    pub children: Vec<u32>,
    /// One menu for each history of the betting. The cards that were dealt
    /// change nothing about it, so the decisions of all runouts share it.
    pub actions: Vec<Action>,
    /// Arena elements per player (sum of actions x hands over its nodes).
    pub data_size: [u64; NP],
    pub rules: MwRules,
}

impl MwTree {
    pub fn bytes(&self) -> u64 {
        (self.nodes.len() * std::mem::size_of::<MwNode>()
            + self.children.len() * 4
            + self.actions.len() * std::mem::size_of::<Action>()) as u64
    }

    pub fn child(&self, node: &MwNode, i: usize) -> u32 {
        self.children[node.children_start as usize + i]
    }

    pub fn node_actions(&self, node: &MwNode) -> &[Action] {
        let s = node.actions_start as usize;
        &self.actions[s..s + node.num_children as usize]
    }

    /// Initial contribution of each player.
    pub fn root_put(&self) -> f64 {
        self.config.starting_pot / NP as f64
    }

    /// The decision that `slots` lead to from the root: an action's index at
    /// an action node, a card's number at a chance node. `None` when they do
    /// not lead to a decision.
    pub fn start_at(&self, slots: impl IntoIterator<Item = usize>) -> Option<MwStart> {
        // The line is played again from the root instead of read off a node:
        // nodes keep the money in as f32, and the last bit of it counts (the
        // ICM tables go by it).
        let rules = MwTreeBuilder::new(self.rules, &self.config, 0, [0; NP], None);
        let (mut st, mut idx) = (St::first(&self.config, self.root_street), 0);
        for slot in slots {
            let node = &self.nodes[idx as usize];
            if slot >= node.num_children as usize || self.child(node, slot) == SENTINEL {
                return None;
            }
            st = match node.kind {
                KIND_ACTION => rules.after(&st, self.node_actions(node)[slot]).0,
                _ => rules.deal(&st, slot as u8).0,
            };
            idx = self.child(node, slot);
        }
        (self.nodes[idx as usize].kind == KIND_ACTION).then_some(MwStart(st, self.rules))
    }
}

#[derive(Clone)]
struct St {
    street: u8,
    to_act: u8,
    put: [f64; NP],
    street_bet: [f64; NP],
    last_increment: f64,
    num_raises: u8,
    /// Decisions on this street so far.
    decisions: u32,
    /// The bet each player faced when they last acted on this street, their own
    /// if they made it (-1: they have not acted).
    acted: [f64; NP],
    live: u8,
    allin: u8,
    /// Cards dealt below the root board (skip their chance slots).
    dealt: u64,
}

impl St {
    fn first(cfg: &MwTreeConfig, street: u8) -> St {
        St {
            street,
            to_act: 0,
            put: [cfg.starting_pot / NP as f64; NP],
            street_bet: [0.0; NP],
            last_increment: 0.0,
            num_raises: 0,
            decisions: 0,
            acted: [-1.0; NP],
            live: (1 << NP) - 1,
            allin: 0,
            dealt: 0,
        }
    }

    /// The highest bet of the street so far.
    fn highest(&self) -> f64 {
        (0..NP)
            .filter(|&i| self.live & (1 << i) != 0)
            .map(|i| self.street_bet[i])
            .fold(0.0, f64::max)
    }
}

/// What follows an action.
enum Next {
    /// The street goes on with `St::to_act`.
    Action,
    /// Everyone has answered: a card or the showdown.
    StreetEnd,
    /// One player is left.
    Won,
}

/// A decision of a tree that another tree can begin with
/// (`MwTreeBuilder::build_from`), and that tree's rules, so that what comes
/// after is its own.
#[derive(Clone)]
pub struct MwStart(St, MwRules);

impl MwStart {
    /// What the player to act can do there with `sizes` in place of the
    /// config's (as `MwTreeBuilder::build_from` would build it).
    pub fn actions(&self, cfg: &MwTreeConfig, sizes: &[BetSize]) -> Vec<Action> {
        let rules = MwTreeBuilder::new(self.1, cfg, 0, [0; NP], None);
        rules.legal_actions(&self.0, Some(sizes))
    }
}

pub struct MwTreeBuilder<'a> {
    rules: MwRules,
    cfg: &'a MwTreeConfig,
    board_mask: u64,
    max_nodes: Option<usize>,
    nodes: Vec<MwNode>,
    children: Vec<u32>,
    actions: Vec<Action>,
    /// The sizes of the first decision, in place of the config's.
    first_sizes: Option<&'a [BetSize]>,
    /// Chips under this are none (`MwRules::growing_limit`).
    eps: f64,
    num_hands: [u64; NP],
    data_size: [u64; NP],
    /// Deal one card at each chance node, for `measure`: which card comes
    /// changes nothing about the betting after it.
    one_card: bool,
    omitted: Omitted,
    /// Children found so far of the decisions `expand` is at.
    pending: Vec<u32>,
}

/// The betting is played out for the first card of every deal only. What the
/// other cards add is counted on the way, so that the budget goes by the whole
/// tree, and copied at the end (`MwTreeBuilder::expand`).
#[derive(Default)]
struct Omitted {
    nodes: usize,
    children: usize,
    /// How many nodes there were, with these, when the budget was last asked.
    checked: usize,
}

/// A tree with one card at every deal.
struct Plan {
    nodes: Vec<MwNode>,
    children: Vec<u32>,
}

/// The cards of a set of bits, lowest first.
fn cards(mut set: u64) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        let card = (set != 0).then(|| set.trailing_zeros());
        set &= set.wrapping_sub(1);
        card
    })
}

fn validate_sizes(list: &[BetSize], what: &str) -> Result<(), String> {
    for s in list {
        let v = match s {
            BetSize::PotPct(p) | BetSize::AllInUpTo(p) => *p,
            BetSize::PrevMult(m) => *m,
            BetSize::Geometric(_, Some(most)) => *most,
            BetSize::AllIn | BetSize::Geometric(_, None) => continue,
        };
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("{what}: size {v} must be a positive finite number"));
        }
    }
    Ok(())
}

impl<'a> MwTreeBuilder<'a> {
    pub fn build(
        cfg: &'a MwTreeConfig,
        board_mask: u64,
        root_street: u8,
        num_hands: [usize; NP],
        max_nodes: Option<usize>,
    ) -> Result<MwTree, String> {
        let rules = MwRules::NOW;
        MwTreeBuilder::build_by(rules, cfg, board_mask, root_street, num_hands, max_nodes)
    }

    /// The nodes and the arena entries of the tree that `build` makes, by how
    /// many cards are dealt below the root (0, 1, 2), each counted for ONE
    /// runout: worked out from a tree with a single turn and river card, in
    /// about a thousandth of the time and memory of the whole one.
    pub fn measure(
        cfg: &'a MwTreeConfig,
        board_mask: u64,
        root_street: u8,
        num_hands: [usize; NP],
        max_nodes: Option<usize>,
    ) -> Result<[(u64, u64); 3], String> {
        let mut b = MwTreeBuilder::new(MwRules::NOW, cfg, board_mask, num_hands, max_nodes);
        b.one_card = true;
        let tree = b.whole(root_street)?;
        let mut out = [(0u64, 0u64); 3];
        for node in &tree.nodes {
            let street = match node.kind {
                KIND_CHANCE => node.street - 1,
                _ => node.street,
            };
            let level = &mut out[(street - root_street) as usize];
            level.0 += 1;
            if node.kind == KIND_ACTION {
                level.1 += node.num_children as u64 * num_hands[node.player as usize] as u64;
            }
        }
        Ok(out)
    }

    /// The tree as `rules` have it, for a save (`MwSpot::of_save`).
    pub fn build_by(
        rules: MwRules,
        cfg: &'a MwTreeConfig,
        board_mask: u64,
        root_street: u8,
        num_hands: [usize; NP],
        max_nodes: Option<usize>,
    ) -> Result<MwTree, String> {
        MwTreeBuilder::new(rules, cfg, board_mask, num_hands, max_nodes).whole(root_street)
    }

    /// The tree from the first decision on.
    fn whole(self, root_street: u8) -> Result<MwTree, String> {
        let cfg = self.cfg;
        if !(cfg.starting_pot > 0.0 && cfg.starting_pot.is_finite()) {
            return Err("starting pot must be a positive finite number".into());
        }
        for (i, s) in cfg.stacks.iter().enumerate() {
            if !(*s > 0.0 && s.is_finite()) {
                return Err(format!(
                    "stack of player {i} must be a positive finite number"
                ));
            }
        }
        if !cfg.rake_pct.is_finite()
            || !(0.0..1.0).contains(&cfg.rake_pct)
            || !cfg.rake_cap.is_finite()
            || cfg.rake_cap < 0.0
        {
            return Err(
                "rake_pct must be a finite fraction in [0, 1) and rake_cap finite and >= 0".into(),
            );
        }
        for (p, streets) in cfg.sizing.iter().enumerate() {
            for (st, s) in streets.iter().enumerate() {
                validate_sizes(&s.bet, &format!("player {p} street {st} bet"))?;
                validate_sizes(&s.raise, &format!("player {p} street {st} raise"))?;
                if s.bet.iter().any(|b| matches!(b, BetSize::PrevMult(_))) {
                    return Err(format!("player {p} street {st}: 'x' sizes are raise-only"));
                }
            }
        }
        self.tree(St::first(cfg, root_street))
    }

    /// Build only what comes after a decision of a tree of this same config:
    /// the same nodes in the same units (what each player has put in counts
    /// from the whole tree's root). `board_mask` has the board at the
    /// decision. `sizes` takes the place of the config's sizes at that one
    /// decision, an all-in only where it is listed.
    pub fn build_from(
        cfg: &'a MwTreeConfig,
        start: &MwStart,
        sizes: Option<&'a [BetSize]>,
        board_mask: u64,
        num_hands: [usize; NP],
        max_nodes: Option<usize>,
    ) -> Result<MwTree, String> {
        validate_sizes(sizes.unwrap_or_default(), "sizes")?;
        let mut b = MwTreeBuilder::new(start.1, cfg, board_mask, num_hands, max_nodes);
        b.first_sizes = sizes;
        b.tree(start.0.clone())
    }

    fn new(
        rules: MwRules,
        cfg: &'a MwTreeConfig,
        board_mask: u64,
        num_hands: [usize; NP],
        max_nodes: Option<usize>,
    ) -> Self {
        MwTreeBuilder {
            rules,
            cfg,
            board_mask,
            max_nodes,
            nodes: Vec::new(),
            children: Vec::new(),
            actions: Vec::new(),
            first_sizes: None,
            eps: match rules.growing_limit {
                true => {
                    SAME_AMOUNT.max(1e-12 * (cfg.starting_pot + cfg.stacks.iter().sum::<f64>()))
                }
                false => FIXED_LIMIT,
            },
            num_hands: num_hands.map(|n| n as u64),
            data_size: [0; NP],
            one_card: false,
            omitted: Omitted::default(),
            pending: Vec::new(),
        }
    }

    /// The tree that begins with `st`.
    fn tree(mut self, st: St) -> Result<MwTree, String> {
        let (root_street, gone) = (st.street, self.board_mask | st.dealt);
        self.action_node(st)?;
        self.actions.shrink_to_fit();
        if self.omitted.nodes > 0 {
            let nodes = self.nodes.len() + self.omitted.nodes;
            let children = self.children.len() + self.omitted.children;
            let plan = Plan {
                nodes: std::mem::replace(&mut self.nodes, Vec::with_capacity(nodes)),
                children: std::mem::replace(&mut self.children, Vec::with_capacity(children)),
            };
            self.data_size = [0; NP];
            self.expand(&plan, 0, gone);
            debug_assert_eq!(self.nodes.len(), nodes);
            debug_assert_eq!(self.children.len(), children);
        } else {
            self.nodes.shrink_to_fit();
            self.children.shrink_to_fit();
        }
        Ok(MwTree {
            config: self.cfg.clone(),
            root_street,
            nodes: self.nodes,
            children: self.children,
            actions: self.actions,
            data_size: self.data_size,
            rules: self.rules,
        })
    }

    /// Lays out `plan` from its node `at` on with every card dealt; the cards
    /// of `gone` cannot come. All of it lies where it would if each card had
    /// been played out by itself: a node before what is below it, its list of
    /// children after theirs.
    fn expand(&mut self, plan: &Plan, at: u32, gone: u64) -> u32 {
        let mut node = plan.nodes[at as usize].clone();
        let (kind, street, me) = (node.kind, node.street, node.player as usize);
        let slots = node.children_start as usize..;
        let slots = &plan.children[slots][..node.num_children as usize];
        if kind == KIND_ACTION {
            node.data_offset = self.data_size[me];
            self.data_size[me] += slots.len() as u64 * self.num_hands[me];
        }
        let idx = self.push(node);
        if kind == KIND_ACTION {
            let base = self.pending.len();
            for &child in slots {
                let child = self.expand(plan, child, gone);
                self.pending.push(child);
            }
            self.nodes[idx as usize].children_start = self.children.len() as u32;
            self.children.extend_from_slice(&self.pending[base..]);
            self.pending.truncate(base);
        } else if kind == KIND_CHANCE {
            let mut kids = [SENTINEL; 52];
            let mut free = cards(CARDS & !gone);
            while let Some(card) = free.next() {
                let (slots, data) = (self.children.len(), self.data_size);
                // (the plan's one card lies right behind its deal)
                let first = self.expand(plan, at + 1, gone | 1 << card);
                kids[card as usize] = first;
                if street == 2 {
                    self.copy_river(first as usize, slots, data, free.by_ref(), &mut kids);
                }
            }
            self.nodes[idx as usize].children_start = self.children.len() as u32;
            self.children.extend(kids);
        }
        idx
    }

    /// Nothing is dealt after the river, so what follows its first card is
    /// copied as it lies for the `others`: the nodes from `first` on, their
    /// children from `slots` on and the players' numbers from `data` on.
    fn copy_river(
        &mut self,
        first: usize,
        slots: usize,
        data: [u64; NP],
        others: impl Iterator<Item = u32>,
        kids: &mut [u32; 52],
    ) {
        let (end, end_slots) = (self.nodes.len(), self.children.len());
        let size: [u64; NP] = std::array::from_fn(|p| self.data_size[p] - data[p]);
        for card in others {
            kids[card as usize] = self.nodes.len() as u32;
            let by_nodes = (self.nodes.len() - first) as u32;
            let by_slots = (self.children.len() - slots) as u32;
            let by_data: [u64; NP] = std::array::from_fn(|p| self.data_size[p] - data[p]);
            for i in first..end {
                let mut node = self.nodes[i].clone();
                if node.kind == KIND_ACTION {
                    node.children_start += by_slots;
                    node.data_offset += by_data[node.player as usize];
                }
                self.nodes.push(node);
            }
            let start = self.children.len();
            self.children.extend_from_within(slots..end_slots);
            self.children[start..]
                .iter_mut()
                .for_each(|child| *child += by_nodes);
            for (all, size) in self.data_size.iter_mut().zip(size) {
                *all += size;
            }
        }
    }

    /// Asked before every decision and every deal.
    fn check_budget(&mut self) -> Result<(), String> {
        self.within_budget(self.nodes.len() + self.omitted.nodes)
    }

    fn within_budget(&mut self, count: usize) -> Result<(), String> {
        self.omitted.checked = count;
        match self.max_nodes {
            Some(cap) if count >= cap => Err(format!(
                "tree too large: over the budget of {cap} nodes; reduce sizes, raises or streets"
            )),
            _ => Ok(()),
        }
    }

    fn behind(&self, st: &St, p: usize) -> f64 {
        self.cfg.stacks[p] - (st.put[p] - self.cfg.starting_pot / NP as f64)
    }

    fn can_act(st: &St, p: usize) -> bool {
        st.live & (1 << p) != 0 && st.allin & (1 << p) == 0
    }

    /// Whether the player to act may raise at all: not when they have acted
    /// and the raises since then do not add up to a full one.
    fn reopened(&self, st: &St) -> bool {
        let last = st.acted[st.to_act as usize];
        !self.rules.full_raise_reopens
            || last < 0.0
            || st.highest() - last >= st.last_increment - self.eps
    }

    /// `only`: these sizes in place of the config's (and of its all-in).
    fn legal_actions(&self, st: &St, only: Option<&[BetSize]>) -> Vec<Action> {
        let me = st.to_act as usize;
        let hi = st.highest();
        let facing = hi - st.street_bet[me];
        let behind = self.behind(st, me);
        // The most any other player who can still act (or is live) could match.
        let others_can_act = (0..NP).any(|i| i != me && Self::can_act(st, i));
        let cover = (0..NP)
            .filter(|&i| i != me && st.live & (1 << i) != 0)
            .map(|i| {
                st.street_bet[i]
                    + if st.allin & (1 << i) != 0 {
                        0.0
                    } else {
                        self.behind(st, i)
                    }
            })
            .fold(0.0, f64::max);
        let own_max = st.street_bet[me] + behind;
        let max_to = own_max.min(cover.max(hi));
        let stake = match self.rules.threshold_of_stake {
            true => max_to,
            false => own_max,
        };
        // a bet or raise to this or more is an all-in
        let all_in_from = max_to.min(self.cfg.allin_threshold * stake) - self.eps;
        let sizing = &self.cfg.sizing[me][st.street as usize];
        let mut out = Vec::new();
        if facing > self.eps {
            out.push(Action::Fold);
            out.push(Action::Call(hi.min(own_max)));
            let can_raise = behind > facing + self.eps
                && st.num_raises < self.cfg.max_raises
                && others_can_act
                && self.reopened(st)
                && max_to > hi + self.eps;
            if can_raise {
                let pot_after_call: f64 = st.put.iter().sum::<f64>() + facing;
                let mut cands = Vec::new();
                for s in only.unwrap_or(&sizing.raise) {
                    cands.push(match s {
                        BetSize::PotPct(p) => hi + p / 100.0 * pot_after_call,
                        BetSize::PrevMult(m) => hi * m,
                        BetSize::AllIn => max_to,
                        BetSize::AllInUpTo(p) => {
                            if max_to - hi > p / 100.0 * pot_after_call + self.eps {
                                continue;
                            }
                            max_to
                        }
                        BetSize::Geometric(n, most) => {
                            hi + geometric(*n, *most, st.street, pot_after_call, max_to - hi)
                        }
                    });
                }
                if self.cfg.add_allin && only.is_none() {
                    cands.push(max_to);
                }
                let min_to = hi + st.last_increment.max(self.eps);
                let mut tos = Vec::new();
                for mut to in cands {
                    if to < min_to {
                        to = min_to;
                    }
                    if to >= all_in_from {
                        to = max_to;
                    }
                    if to > hi + self.eps {
                        tos.push(to);
                    }
                }
                dedupe(&mut tos);
                out.extend(tos.into_iter().map(Action::Raise));
            }
        } else {
            out.push(Action::Check);
            if behind > self.eps && others_can_act && max_to > self.eps {
                let pot: f64 = st.put.iter().sum();
                let mut cands = Vec::new();
                for s in only.unwrap_or(&sizing.bet) {
                    match s {
                        BetSize::PotPct(p) => cands.push(p / 100.0 * pot),
                        BetSize::AllIn => cands.push(max_to),
                        BetSize::AllInUpTo(p) => {
                            if max_to <= p / 100.0 * pot + self.eps {
                                cands.push(max_to);
                            }
                        }
                        BetSize::Geometric(n, most) => {
                            cands.push(geometric(*n, *most, st.street, pot, max_to))
                        }
                        BetSize::PrevMult(_) => {}
                    }
                }
                if self.cfg.add_allin && only.is_none() {
                    cands.push(max_to);
                }
                let mut tos = Vec::new();
                for mut to in cands {
                    if to <= self.eps {
                        continue;
                    }
                    if to >= all_in_from {
                        to = max_to;
                    }
                    tos.push(to);
                }
                dedupe(&mut tos);
                out.extend(tos.into_iter().map(Action::Bet));
            }
        }
        out
    }

    fn push(&mut self, n: MwNode) -> u32 {
        self.nodes.push(n);
        (self.nodes.len() - 1) as u32
    }

    fn action_node(&mut self, st: St) -> Result<u32, String> {
        self.check_budget()?;
        // (with the fixed limit of old saves what rounding leaves of a stack
        // can be played, and in some spots that never ends)
        if st.decisions > 20 + 3 * self.cfg.max_raises as u32 {
            return Err("a player with nothing left would act for ever".into());
        }
        let only = self.first_sizes.take();
        let acts = self.legal_actions(&st, only);
        let n = acts.len();
        if n == 0 || n > 250 {
            return Err(format!("invalid action count {n} during tree build"));
        }
        let me = st.to_act as usize;
        let actions_start = self.actions.len() as u32;
        self.actions.extend(acts.iter().copied());
        let data_offset = self.data_size[me];
        self.data_size[me] += n as u64 * self.num_hands[me];
        let idx = self.push(MwNode {
            kind: KIND_ACTION,
            player: st.to_act,
            street: st.street,
            num_children: n as u8,
            live: st.live,
            children_start: 0,
            actions_start,
            data_offset,
            put: st.put.map(|x| x as f32),
        });
        let mut kids = Vec::with_capacity(n);
        for a in &acts {
            kids.push(self.apply(&st, *a)?);
        }
        let cs = self.children.len() as u32;
        self.children.extend(kids);
        self.nodes[idx as usize].children_start = cs;
        Ok(idx)
    }

    fn apply(&mut self, st: &St, a: Action) -> Result<u32, String> {
        let (st, next) = self.after(st, a);
        match next {
            Next::Action => self.action_node(st),
            Next::StreetEnd => self.street_end(st),
            Next::Won => Ok(self.terminal(KIND_TERM_FOLD, &st)),
        }
    }

    fn after(&self, st0: &St, a: Action) -> (St, Next) {
        let mut st = st0.clone();
        let (me, hi) = (st.to_act as usize, st.highest());
        st.decisions += 1;
        st.acted[me] = hi;
        match a {
            Action::Fold => {
                st.live &= !(1 << me);
                if st.live.count_ones() == 1 {
                    return (st, Next::Won);
                }
            }
            Action::Check => {}
            Action::Call(to) => {
                st.put[me] += to - st.street_bet[me];
                st.street_bet[me] = to;
                if self.behind(&st, me) <= self.eps {
                    st.allin |= 1 << me;
                }
            }
            Action::Bet(to) | Action::Raise(to) => {
                st.last_increment = st.last_increment.max(to - hi);
                if matches!(a, Action::Raise(_)) {
                    st.num_raises += 1;
                }
                st.put[me] += to - st.street_bet[me];
                st.street_bet[me] = to;
                st.acted[me] = to;
                if self.behind(&st, me) <= self.eps {
                    st.allin |= 1 << me;
                }
            }
        }
        if self.street_over(&st) {
            return (st, Next::StreetEnd);
        }
        match self.next_actor(&st, me) {
            Some(n) => {
                st.to_act = n as u8;
                (st, Next::Action)
            }
            None => (st, Next::StreetEnd),
        }
    }

    /// The next street with `card` dealt, and whether anyone acts on it (with
    /// the money in nobody does).
    fn deal(&self, st: &St, card: u8) -> (St, bool) {
        let mut cs = st.clone();
        cs.street += 1;
        cs.street_bet = [0.0; NP];
        cs.last_increment = 0.0;
        cs.num_raises = 0;
        cs.decisions = 0;
        cs.acted = [-1.0; NP];
        cs.dealt |= 1u64 << card;
        let acts = (0..NP).filter(|&i| Self::can_act(st, i)).count() > 1;
        if acts {
            cs.to_act = self.next_actor(&cs, NP - 1).unwrap() as u8;
        }
        (cs, acts)
    }

    fn street_over(&self, st: &St) -> bool {
        let hi = st.highest();
        let done = |i: usize| st.acted[i] == hi && (st.street_bet[i] - hi).abs() < 1e-7;
        (0..NP).all(|i| !Self::can_act(st, i) || done(i))
    }

    fn next_actor(&self, st: &St, from: usize) -> Option<usize> {
        (1..=NP)
            .map(|k| (from + k) % NP)
            .find(|&j| Self::can_act(st, j))
    }

    fn street_end(&mut self, st: St) -> Result<u32, String> {
        if st.street == 2 {
            return Ok(self.terminal(KIND_TERM_SHOWDOWN, &st));
        }
        self.check_budget()?;
        let idx = self.push(MwNode {
            kind: KIND_CHANCE,
            player: 0,
            street: st.street + 1,
            num_children: 52,
            live: st.live,
            children_start: 0,
            actions_start: 0,
            data_offset: 0,
            put: st.put.map(|x| x as f32),
        });
        let mut kids = [SENTINEL; 52];
        let mut free = cards(CARDS & !(self.board_mask | st.dealt));
        if let Some(card) = free.next() {
            let nodes = self.nodes.len() + self.omitted.nodes;
            let children = self.children.len() + self.omitted.children;
            let (cs, acts) = self.deal(&st, card as u8);
            kids[card as usize] = if acts {
                self.action_node(cs)?
            } else {
                // All-in runout: no more decisions.
                self.street_end(cs)?
            };
            if !self.one_card {
                let others = free.count();
                let more = others * (self.nodes.len() + self.omitted.nodes - nodes);
                self.omitted.nodes += more;
                self.omitted.children +=
                    others * (self.children.len() + self.omitted.children - children);
                // The last card's branch is asked about where the first one's
                // was last. (The ends of the hand are not asked about: a run of
                // them may take the tree over its budget.)
                if self.omitted.checked >= nodes {
                    self.within_budget(self.omitted.checked + more)?;
                }
            }
        }
        let start = self.children.len() as u32;
        self.children.extend(kids);
        self.nodes[idx as usize].children_start = start;
        Ok(idx)
    }

    fn terminal(&mut self, kind: u8, st: &St) -> u32 {
        self.push(MwNode {
            kind,
            player: if kind == KIND_TERM_FOLD { st.to_act } else { 0 },
            street: st.street,
            num_children: 0,
            live: st.live,
            children_start: 0,
            actions_start: 0,
            data_offset: 0,
            put: st.put.map(|x| x as f32),
        })
    }
}

fn dedupe(v: &mut Vec<f64>) {
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < SAME_AMOUNT);
}

/// Payoff table for player `p` at a terminal: `pay[cq][cr]` is p's net chip
/// result given each opponent's hand relative to p's — 0 = the opponent's
/// hand is weaker (p beats it), 1 = tied, 2 = stronger. `q < r` are the
/// other two players. Folded players' categories do not matter (their rows/columns are
/// constant). Side pots are resolved layer by layer from the contributions;
/// rake is charged on the contested pot (uncalled excess is returned) and
/// taken from each contested layer in proportion to its size.
pub fn payoff_table(node: &MwNode, p: usize, rake_pct: f64, rake_cap: f64) -> [[f64; 3]; 3] {
    let put = node.put.map(|x| x as f64);
    let live = node.live;
    let (q, r) = others(p);
    // Distinct contribution levels, ascending.
    let mut levels: Vec<f64> = put.to_vec();
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    // Layers: (amount, contenders mask)
    let mut layers: Vec<(f64, u8)> = Vec::new();
    let mut prev = 0.0;
    for &lv in &levels {
        let payers = (0..NP).filter(|&i| put[i] >= lv - 1e-7).count() as f64;
        let amount = (lv - prev) * payers;
        let mut contenders = 0u8;
        for (i, &put_i) in put.iter().enumerate() {
            if live & (1 << i) != 0 && put_i >= lv - 1e-7 {
                contenders |= 1 << i;
            }
        }
        if amount > 0.0 {
            layers.push((amount, contenders));
        }
        prev = lv;
    }
    // Contested = layers with 2+ payers and at least one contender; a layer
    // only one player paid into (with nobody else live in it) is returned.
    let total: f64 = layers.iter().map(|l| l.0).sum();
    let returned: f64 = layers
        .iter()
        .zip(levels.iter())
        .filter(|&((_, c), &lv)| {
            c.count_ones() <= 1 && (0..NP).filter(|&i| put[i] >= lv - 1e-7).count() == 1
        })
        .map(|(l, _)| l.0)
        .sum();
    let contested = total - returned;
    let mut rake = rake_pct * contested;
    if rake_cap > 0.0 {
        rake = rake.min(rake_cap);
    }
    let rake_frac = if contested > 0.0 {
        rake / contested
    } else {
        0.0
    };
    let mut pay = [[0.0; 3]; 3];
    for (cq, prow) in pay.iter_mut().enumerate() {
        for (cr, entry) in prow.iter_mut().enumerate() {
            let mut won = 0.0;
            for (k, &(amount, cont)) in layers.iter().enumerate() {
                let lv = levels[k];
                let single =
                    (0..NP).filter(|&i| put[i] >= lv - 1e-7).count() == 1 && cont.count_ones() <= 1;
                let net = if single {
                    amount
                } else {
                    amount * (1.0 - rake_frac)
                };
                if cont & (1 << p) == 0 {
                    continue;
                }
                // p contends: is p best among contenders, and with how many ties?
                let mut best = true;
                let mut ties = 1.0;
                for (o, c) in [(q, cq), (r, cr)] {
                    if cont & (1 << o) == 0 {
                        continue;
                    }
                    match c {
                        0 => {}
                        1 => ties += 1.0,
                        _ => best = false,
                    }
                }
                if best {
                    won += net / ties;
                }
            }
            *entry = won - put[p];
        }
    }
    pay
}

/// The two players other than `p`, ascending.
#[inline]
pub fn others(p: usize) -> (usize, usize) {
    match p {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod rules_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// From the original GTOpen (pull request 644).
    #[test]
    fn one_card_budget_and_last_unchecked_terminal() {
        let cfg = MwTreeConfig::uniform(30.0, 90.0, &[], &[]);
        let one = |cap| {
            let mut b = MwTreeBuilder::new(MwRules::NOW, &cfg, 7, [1, 2, 3], Some(cap));
            b.one_card = true;
            b.whole(0)
        };
        let tree = one(11).unwrap();
        assert_eq!(tree.nodes.len(), 12);
        assert!(one(10).is_err());
        for (i, card) in [(3, 3), (7, 4)] {
            let chance = &tree.nodes[i];
            assert_eq!(chance.kind, KIND_CHANCE);
            for c in 0..52 {
                assert_eq!(
                    tree.child(chance, c),
                    if c == card { i as u32 + 1 } else { SENTINEL }
                );
            }
        }
        assert_eq!(
            MwTreeBuilder::measure(&cfg, 7, 0, [1, 2, 3], Some(11)).unwrap(),
            [(4, 6); 3]
        );
    }
}
