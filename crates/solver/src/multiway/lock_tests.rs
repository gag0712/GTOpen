//! Node locks of three-player solves (`locks.rs`).

use std::{io::Cursor, sync::Arc};

use super::{
    query::{exploit_view, node_view, walk, MwNodeView},
    save::{check, load, peek, save, save_small, validate_locks, MwSaveHeader},
    tree::{MwRules, KIND_ACTION},
    MwSolver, MwSpot, MwSpotConfig, MwTreeConfig,
};
use crate::{
    query::{HandEdit, LockMode, PathStep},
    store::Storage,
    tree::parse_sizes,
    warm::WARM_CLOCK,
};

const POT: f64 = 30.0;

fn act(index: usize) -> PathStep {
    PathStep::Action { index }
}

fn card(card: &str) -> PathStep {
    PathStep::Card { card: card.into() }
}

fn solver(board: &str, ranges: [&str; 3], storage: Storage) -> MwSolver {
    let bets = parse_sizes("75").unwrap();
    let raises = parse_sizes("a").unwrap();
    let spot = MwSpot::new(MwSpotConfig {
        board: board.into(),
        ranges: ranges.map(String::from),
        tree: MwTreeConfig::uniform(POT, 60.0, &bets, &raises),
        seats: None,
    });
    MwSolver::new(Arc::new(spot.unwrap()), storage)
}

fn river(storage: Storage) -> MwSolver {
    let ranges = [
        "AA,KK,99,AK,KQ,QJ,JT,T8s",
        "QQ-88,AK,KQ,KJs,QJs,JTs",
        "KK,TT-77,AK,AQ,KTs,QTs,65s",
    ];
    solver("Ks9d4c7h2s", ranges, storage)
}

/// Three suits that mirror each other, on the turn.
fn mirrored() -> MwSolver {
    let r = "AA,KK,QQ,JJ,AKs,AKo,QJs";
    solver("AhKhQh2h", [r, r, r], Storage::F32)
}

fn rounds(s: &mut MwSolver, n: u32) -> f64 {
    for _ in 0..n {
        s.iterate();
    }
    s.progress(0.0).exploit_pct_pot
}

/// Lock the way the server does, as one undoable edit.
fn lock(s: &mut MwSolver, path: &[PathStep], mode: LockMode) -> Result<(), String> {
    s.record_lock_edit(|s| {
        let at = s.path_description(path)?;
        s.lock_node(path, mode, at.clone())?;
        Ok(((), format!("Lock · {at}")))
    })
}

fn range(freqs: &[f32]) -> LockMode {
    let freqs = freqs.to_vec();
    LockMode::Range { freqs }
}

fn hands(edits: &[(&str, &[f32])]) -> LockMode {
    LockMode::Hands {
        edits: edits
            .iter()
            .map(|(combo, freqs)| HandEdit {
                combo: combo.to_string(),
                freqs: freqs.to_vec(),
            })
            .collect(),
    }
}

/// How the player to act plays one hand in a node's view.
fn plays(v: &MwNodeView, combo: &str) -> Vec<f32> {
    let cards = |c: &str| crate::cards::parse_cards(c).unwrap();
    let want = cards(combo);
    let hand = v.players[v.player.unwrap() as usize]
        .hands
        .iter()
        .find(|h| want.contains(&h.c1) && want.contains(&h.c2));
    hand.unwrap().strategy.clone().unwrap()
}

#[test]
fn a_locked_node_keeps_its_strategy_and_the_others_adapt() {
    for storage in [Storage::F32, Storage::Compressed] {
        let mut s = river(storage);
        assert!(rounds(&mut s, 200) < 0.5);
        let (evs, _) = s.exploitability();

        // the first player gives up: never bets, and folds to any bet
        let bet = [act(0), act(1)]; // check, the second player bets
        let answer = [act(0), act(1), act(0)]; // the third folds
        let v = node_view(&s, &answer).unwrap();
        assert_eq!((v.player, v.actions[0].kind.as_str()), (Some(0), "fold"));
        lock(&mut s, &[], range(&[1.0, 0.0])).unwrap();
        lock(&mut s, &answer, range(&[1.0, 0.0, 0.0])).unwrap();
        let root = s.locks[&0].clone();
        let regrets_before = {
            let mut v = vec![0f32; root.len()];
            unsafe { s.regrets[0].read_f32(0, s.spot.tree.nodes[0].data_offset, v.len(), &mut v) };
            v
        };
        s.restart_after_locks();
        let gap = rounds(&mut s, 200);
        // (a best response may not leave a lock, so the locked game has a gap
        // of its own that closes)
        assert!(gap < 0.5, "gap {gap}");

        let nh = s.spot.hands[0].len();
        assert_eq!(s.average_strategy(0), root);
        assert!(root[..nh].iter().all(|&x| x == 1.0) && root[nh..].iter().all(|&x| x == 0.0));
        let idx = walk(&s, &answer).unwrap().0;
        assert_eq!(s.average_strategy(idx), s.locks[&idx], "to the last bit");
        let v = node_view(&s, &answer).unwrap();
        assert!(v.locked && !node_view(&s, &bet).unwrap().locked);
        for h in &v.players[0].hands {
            let x = h.strategy.as_ref().unwrap();
            assert!((x[0] - 1.0).abs() < 1e-6 && x[1..] == [0.0, 0.0], "{x:?}");
        }
        let mut regrets = vec![0f32; root.len()];
        unsafe {
            s.regrets[0].read_f32(
                0,
                s.spot.tree.nodes[0].data_offset,
                root.len(),
                &mut regrets,
            )
        };
        assert_eq!(regrets, regrets_before, "a locked node learns nothing");

        // the two others take what he gives up, he is worse off for it
        let (locked, _) = s.exploitability();
        assert!(locked[0] < evs[0] - 0.1, "{evs:?} -> {locked:?}");
        for p in 1..3 {
            assert!(locked[p] >= evs[p] - 0.003 * POT, "{evs:?} -> {locked:?}");
        }
        assert!(locked.iter().sum::<f64>().abs() < 0.02 * POT);
    }
}

#[test]
fn unlocking_brings_the_plain_solve_back() {
    let mut plain = river(Storage::Compressed);
    rounds(&mut plain, 250);
    let (evs, _) = plain.exploitability();

    let mut s = river(Storage::Compressed);
    rounds(&mut s, 100);
    assert!(!s.locks_moved());
    lock(&mut s, &[], range(&[0.0, 1.0])).unwrap();
    assert!(s.locks_moved());
    s.restart_after_locks();
    assert_eq!(s.iteration, WARM_CLOCK);
    assert!(s.locks_moved(), "no round has played the lock yet");
    let started = s.average_strategy(1);
    s.restart_after_locks();
    assert_eq!(s.average_strategy(1), started, "nothing to do again");
    assert!(!s.iterate_until(&|| true) && s.locks_moved());
    rounds(&mut s, 100);
    assert!(!s.locks_moved());
    let (locked, _) = s.exploitability();
    assert!(locked[0] < evs[0], "{evs:?} -> {locked:?}");

    assert!(s.unlock_node(&[]).unwrap());
    assert!(!s.unlock_node(&[]).unwrap(), "it is gone");
    assert!(s.locks_moved() && s.locks.is_empty() && s.lock_labels.is_empty());
    let before = s.average_strategy(0);
    s.restart_after_locks();
    let after = s.average_strategy(0);
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() < 1e-5, "a restart changes no average");
    }
    let gap = rounds(&mut s, 250);
    assert!(gap < 0.5, "gap {gap}");
    let (back, _) = s.exploitability();
    for p in 0..3 {
        assert!((back[p] - evs[p]).abs() < 0.01 * POT, "{evs:?} {back:?}");
    }
}

#[test]
fn every_mode_sets_what_it_says() {
    let mut s = river(Storage::F32);
    rounds(&mut s, 60);
    let solved = s.average_strategy(0);
    let nh = s.spot.hands[0].len();
    let bets = |s: &MwSolver| {
        let v = node_view(s, &[]).unwrap();
        let (mut w, mut x) = (0f32, 0f32);
        for h in &v.players[0].hands {
            w += h.reach;
            x += h.reach * h.strategy.as_ref().unwrap()[1];
        }
        x / w
    };
    lock(&mut s, &[], LockMode::Freeze).unwrap();
    assert_eq!(s.average_strategy(0), solved);

    for freqs in [vec![7.0, 3.0], vec![0.4, 0.6]] {
        let want = freqs[1] / (freqs[0] + freqs[1]);
        lock(&mut s, &[], range(&freqs)).unwrap();
        assert!((bets(&s) - want).abs() < 1e-3);
        lock(&mut s, &[], LockMode::Fit { freqs }).unwrap();
        assert!((bets(&s) - want).abs() < 1e-2, "{} vs {want}", bets(&s));
    }
    // hand edits stack on the lock that is there; the other hands stay
    lock(&mut s, &[], range(&[1.0, 0.0])).unwrap();
    lock(&mut s, &[], hands(&[("AhAd", &[0.25, 0.75])])).unwrap();
    lock(&mut s, &[], hands(&[("KhKd", &[0.0, 2.0])])).unwrap();
    let v = node_view(&s, &[]).unwrap();
    assert_eq!(plays(&v, "AhAd"), [0.25, 0.75]);
    assert_eq!(plays(&v, "KhKd"), [0.0, 1.0]);
    assert_eq!(plays(&v, "AhAc"), [1.0, 0.0]);
    // and a range lock starts from the solve again, not from the lock
    lock(&mut s, &[], LockMode::Freeze).unwrap();
    assert_eq!(s.average_strategy(0), solved);

    let locks = s.locks.clone();
    for (path, mode, why) in [
        (
            vec![],
            hands(&[("3h3d", &[1.0, 0.0])]),
            "is not in player 1's range",
        ),
        (
            vec![],
            hands(&[("AhAd", &[1.0])]),
            "expected 2 action frequencies",
        ),
        (vec![], range(&[0.0, 0.0]), "at least one frequency"),
        (vec![], range(&[-1.0, 2.0]), ">= 0"),
        (vec![act(9)], LockMode::Freeze, "out of range"),
        (
            vec![act(0), act(0), act(0)],
            LockMode::Freeze,
            "only action nodes",
        ),
    ] {
        let e = lock(&mut s, &path, mode).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    assert_eq!(s.locks, locks, "a refused lock changes nothing");
    assert_eq!(s.locks[&0].len(), 2 * nh);
}

#[test]
fn edits_undo_redo_and_keep_the_line() {
    let mut s = river(Storage::F32);
    rounds(&mut s, 30);
    // check, bet, fold: the first player's answer; only his own check is kept
    let path = [act(0), act(1), act(0)];
    let line = |s: &mut MwSolver, own: bool| {
        s.record_lock_edit(|s| {
            s.lock_node(&path, range(&[1.0, 0.0, 0.0]), "here".into())?;
            let n = s.freeze_line(&path, "here", own)?;
            Ok((n, "line".into()))
        })
        .unwrap()
    };
    assert_eq!(line(&mut s, true), 1);
    let view = s.locks_view();
    assert_eq!(view.locks.len(), 2);
    assert_eq!(view.locks[0].kind, "kept");
    assert_eq!(view.locks[0].line.len(), 0);
    let (at, l) = (serde_json::to_value(&path).unwrap(), &view.locks[1]);
    assert_eq!(serde_json::to_value(&l.path).unwrap(), at);
    assert_eq!(
        (l.player, l.kind, l.line[0].as_str()),
        (0, "manual", "Check")
    );
    assert_eq!(l.freqs, [1.0, 0.0, 0.0]);
    assert_eq!(line(&mut s, false), 2, "the two others' decisions as well");
    assert_eq!(s.locks.len(), 4);

    assert_eq!(s.step_lock_history(true).unwrap().as_deref(), Some("line"));
    assert_eq!(s.locks.len(), 2);
    let gone = s.record_lock_edit(|s| Ok((s.clear_all_locks(), "Clear all locks".into())));
    assert_eq!(gone, Ok(2));
    assert!(s.locks.is_empty());
    assert!(s.lock_history().redo.is_empty(), "a new edit ends redo");
    s.step_lock_history(true).unwrap();
    assert_eq!(s.locks.len(), 2);
    s.step_lock_history(true).unwrap();
    assert!(s.locks.is_empty());
    assert_eq!(s.step_lock_history(true), Ok(None));
    s.step_lock_history(false).unwrap();
    assert_eq!(s.locks.len(), 2);

    // an edit that fails half way leaves nothing behind
    let (before, history) = (s.locks.clone(), s.lock_history().undo);
    let failed = s.record_lock_edit(|s| {
        s.lock_node(&[act(1)], LockMode::Freeze, "x".into())?;
        Err::<((), String), _>("no".into())
    });
    assert_eq!(failed, Err("no".into()));
    assert_eq!(s.locks, before);
    assert_eq!(s.lock_history().undo, history);
}

#[test]
fn a_lock_covers_the_suit_twins_and_no_other_hand() {
    let mut s = mirrored();
    rounds(&mut s, 10);
    s.ensure_symmetric();
    let on = |c: &str| vec![act(0), act(0), act(0), card(c)];

    // named on the 7s; the solver visits the 7c. Clubs and diamonds mirror
    // each other there, so one of the two alone is refused, by its own name.
    let e = lock(&mut s, &on("7s"), hands(&[("JsJc", &[1.0, 0.0])])).unwrap_err();
    assert!(
        e.contains("JsJc is mirrored by JsJd") || e.contains("JcJs is mirrored by JdJs"),
        "{e}"
    );
    assert!(s.locks.is_empty() && s.lock_history().undo.is_empty());
    let both: [(&str, &[f32]); 2] = [("JsJc", &[0.25, 0.75]), ("JsJd", &[0.25, 0.75])];
    lock(&mut s, &on("7s"), hands(&both)).unwrap();
    s.ensure_symmetric();
    assert_eq!(s.locks.len(), 1);
    for (c, locked, free) in [
        ("7s", ["JsJc", "JsJd"], "JcJd"),
        ("7c", ["JcJs", "JcJd"], "JsJd"),
        ("7d", ["JdJs", "JdJc"], "JsJc"),
    ] {
        let v = node_view(&s, &on(c)).unwrap();
        assert!(v.locked, "{c}");
        for h in locked {
            let p = plays(&v, h);
            assert!((p[1] - 0.75).abs() < 1e-6, "{h} on {c}: {p:?}");
        }
        assert!((plays(&v, free)[1] - 0.75).abs() > 1e-3, "{free} on {c}");
        // the best reply holds him to the lock on every twin
        let e = exploit_view(&s, &on(c), 0).unwrap();
        assert!(e.locked);
        let br = |combo: &str| {
            let want = crate::cards::parse_cards(combo).unwrap();
            let is = |c1, c2| want.contains(&c1) && want.contains(&c2);
            let h = e.hands.iter().find(|h| is(h.c1, h.c2)).unwrap();
            h.br_strategy.clone().unwrap()
        };
        assert_eq!(br(locked[0]), [0.25, 0.75]);
        assert!(e.avg_gain.unwrap() >= -1e-4);
    }
    assert!(!node_view(&s, &on("8s")).unwrap().locked);
    // the list names the card the solver visits; unlocking works from any twin
    let view = s.locks_view();
    assert_eq!(view.locks[0].line[3], "7c");
    assert!(s.unlock_node(&on("7d")).unwrap());
    s.ensure_symmetric();
    assert!(!node_view(&s, &on("7s")).unwrap().locked);
}

/// The best reply is as clear on a line the two others hardly ever play.
#[test]
fn a_rare_line_has_its_best_reply_too() {
    let mut s = river(Storage::F32);
    rounds(&mut s, 60);
    let line = [act(0), act(1), act(1)]; // check, bet, call
    lock(&mut s, &line[..1], range(&[1.0, 1e-5])).unwrap();
    lock(&mut s, &line[..2], range(&[1.0, 1e-5, 0.0])).unwrap();
    let e = exploit_view(&s, &line, 0).unwrap();
    let mut clear = 0;
    for h in e.hands.iter().filter(|h| h.br_ev.is_some()) {
        let evs = h.evs.as_ref().unwrap().iter().map(|ev| ev.unwrap());
        for (plays, ev) in h.br_strategy.as_ref().unwrap().iter().zip(evs) {
            let short = h.br_ev.unwrap() - ev;
            assert!(*plays == 0.0 || short < 1e-3, "{}: {short}", h.combo);
            clear += (short > 1.0) as u32;
        }
    }
    assert!(clear > 20, "{clear}");
}

#[test]
fn a_lock_means_the_same_with_and_without_suit_folding() {
    let on = |c: &str| vec![act(0), act(0), act(0), card(c)];
    let mut a = mirrored();
    let mut b = mirrored();
    b.use_isomorphism = false;
    // a turn lock, and a river lock on a card with twins: without folding
    // each twin is a branch of its own, locked with its own suits
    for s in [&mut a, &mut b] {
        lock(s, &[act(0)], range(&[0.3, 0.7])).unwrap();
    }
    let river_lock = |x: &str, y: &str, z: &str| {
        let (h1, h2) = (format!("J{x}J{y}"), format!("J{x}J{z}"));
        hands(&[(&h1, &[1.0, 0.0]), (&h2, &[1.0, 0.0])])
    };
    lock(&mut a, &on("7d"), river_lock("d", "c", "s")).unwrap();
    for (x, y, z) in [("c", "d", "s"), ("d", "c", "s"), ("s", "c", "d")] {
        lock(&mut b, &on(&format!("7{x}")), river_lock(x, y, z)).unwrap();
    }
    assert_eq!((a.locks.len(), b.locks.len()), (2, 4));
    // (One round: from then on a hand that wins as much either way plays on
    // the last digits, and those depend on the order things are added up in.)
    for s in [&mut a, &mut b] {
        rounds(s, 1);
    }
    let close = |x: &[f64], y: &[f64], what: &str| {
        for (u, v) in x.iter().zip(y) {
            assert!((u - v).abs() < 2e-3, "{what}: {x:?} vs {y:?}");
        }
    };
    let (ea, ga) = a.exploitability();
    let (eb, gb) = b.exploitability();
    close(&ea, &eb, "EVs");
    close(&ga, &gb, "gaps");
    a.ensure_symmetric();
    for (i, n) in a.spot.tree.nodes.iter().enumerate() {
        if n.kind == KIND_ACTION && n.street == a.spot.tree.root_street {
            let (x, y) = (a.average_strategy(i as u32), b.average_strategy(i as u32));
            assert!(x.iter().zip(&y).all(|(u, v)| (u - v).abs() < 2e-3), "{i}");
            // what each action gained, against the biggest gain there
            let gains = |s: &MwSolver| {
                let mut v = vec![0f32; x.len()];
                let of = &s.regrets[n.player as usize];
                unsafe { of.read_f32(i as u32, n.data_offset, v.len(), &mut v) };
                v
            };
            let (x, y) = (gains(&a), gains(&b));
            let most = x.iter().fold(0f32, |m, g| m.max(g.abs()));
            let off = x.iter().zip(&y).map(|(u, v)| (u - v).abs());
            assert!(off.fold(0.0, f32::max) <= 1e-4 * most, "{i}");
        }
    }
    for c in ["7c", "7d", "7s"] {
        for p in 0..3 {
            let (x, y) = (exploit_view(&a, &on(c), p), exploit_view(&b, &on(c), p));
            let (x, y) = (x.unwrap(), y.unwrap());
            assert_eq!((x.locked, y.locked), (true, true));
            close(
                &[x.avg_br_ev.unwrap() as f64, x.avg_cur_ev.unwrap() as f64],
                &[y.avg_br_ev.unwrap() as f64, y.avg_cur_ev.unwrap() as f64],
                c,
            );
            for (h, k) in x.hands.iter().zip(&y.hands) {
                assert_eq!(h.combo, k.combo);
                assert!((h.reach - k.reach).abs() < 2e-3, "{} on {c}", h.combo);
            }
        }
    }
}

#[test]
fn saves_keep_locks_and_older_saves_load() {
    let bytes = |s: &mut MwSolver| {
        s.ensure_symmetric();
        let mut out = Vec::new();
        save(s, Some(1.5), &mut out).unwrap();
        out
    };
    let header = |b: &[u8]| {
        let text = b.splitn(3, |&c| c == b'\n').take(2);
        let text: Vec<_> = text
            .map(|l| String::from_utf8(l.to_vec()).unwrap())
            .collect();
        (text[0].clone(), text[1].clone())
    };
    let mut s = mirrored();
    rounds(&mut s, 5);
    // without locks: the file older versions wrote and the rules of the tree,
    // which they pass over, so they still read it
    let plain = bytes(&mut s);
    let (magic, json) = header(&plain);
    assert_eq!(magic, "GTOMW1");
    let keys: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut keys: Vec<_> = keys.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["algo", "config", "exploit_pct_pot", "iteration", "rules"]
    );
    let (t, _) = load(Cursor::new(&plain[..]), Storage::F32).unwrap();
    assert!(t.locks.is_empty() && !t.locks_moved() && t.use_isomorphism);

    let at = vec![act(0), act(0), act(0), card("7d")];
    lock(&mut s, &at, range(&[0.2, 0.8])).unwrap();
    lock(&mut s, &[], range(&[0.6, 0.4])).unwrap();
    let locked = bytes(&mut s);
    assert_eq!(header(&locked).0, "GTOMW4", "older programs must refuse it");
    assert_eq!(peek(&locked[..]).unwrap().locks.len(), 2);
    for storage in [Storage::F32, Storage::Compressed] {
        let (mut t, _) = load(Cursor::new(&locked[..]), storage).unwrap();
        assert_eq!(t.locks, s.locks);
        assert_eq!(t.lock_labels, s.lock_labels);
        assert!(t.locks_moved(), "the next solve restarts for them");
        let (x, y) = (node_view(&s, &at).unwrap(), node_view(&t, &at).unwrap());
        assert!(y.locked);
        for (h, k) in x.players[0].hands.iter().zip(&y.players[0].hands) {
            let (h, k) = (h.strategy.as_ref().unwrap(), k.strategy.as_ref().unwrap());
            assert!(h.iter().zip(k).all(|(u, v)| (u - v).abs() < 1e-4));
        }
        let kept = t.locks.clone();
        rounds(&mut t, 3);
        assert_eq!(t.locks, kept);
        assert_eq!(t.average_strategy(0), kept[&0]);
        // unlocked after loading, a decision has its solved play back
        assert!(t.unlock_node(&[]).unwrap());
        assert_ne!(t.average_strategy(0), kept[&0]);
        assert_eq!(header(&bytes(&mut t)).0, "GTOMW4", "one lock is left");
    }

    // a small save: the locks to the last digit, the solved play under them
    let mut small = Vec::new();
    save_small(&s, None, &mut small).unwrap();
    assert_eq!(header(&small).0, "GTOMWP", "older programs must refuse it");
    assert_eq!(
        check(Cursor::new(&small[..]), None).unwrap().0.locks.len(),
        2
    );
    let (mut t, _) = load(Cursor::new(&small[..]), Storage::Compressed).unwrap();
    assert_eq!((&t.locks, &t.lock_labels), (&s.locks, &s.lock_labels));
    assert!(t.locks_moved());
    let mut again = Vec::new();
    save_small(&t, None, &mut again).unwrap();
    assert!(small == again, "saving again changed the file");
    t.ensure_symmetric();
    // (`at` in another suit: the twins of a locked card are locked too)
    let twin = vec![act(0), act(0), act(0), card("7s")];
    for line in [&at, &twin] {
        let (x, y) = (node_view(&s, line).unwrap(), node_view(&t, line).unwrap());
        assert_eq!((x.locked, y.locked), (true, true));
        for (h, k) in x.players[0].hands.iter().zip(&y.players[0].hands) {
            let (h, k) = (h.strategy.as_ref().unwrap(), k.strategy.as_ref().unwrap());
            assert!(h.iter().zip(k).all(|(u, v)| (u - v).abs() < 1e-4));
        }
    }
    let solved = |s: &MwSolver, line: &[PathStep]| {
        let idx = walk(s, line).unwrap().0;
        let n = &s.spot.tree.nodes[idx as usize];
        let mut v = vec![0f32; s.average_strategy(idx).len()];
        s.solved_strategy_into(idx, n, &mut v);
        v
    };
    for line in [&at[..], &twin, &[]] {
        let (x, y) = (solved(&s, line), solved(&t, line));
        assert!(x.iter().zip(&y).all(|(u, v)| (u - v).abs() < 0.02));
    }
    // a lock that does not fit is found before the open spot is dropped
    let text = String::from_utf8_lossy(&small[..small.iter().position(|b| *b == 0).unwrap()]);
    let end = text.match_indices('\n').nth(1).unwrap().0;
    let bad = text[..end].replacen("\"locks\":[[0,[", "\"locks\":[[0,[0.5,", 1);
    let bad = [bad.as_bytes(), &small[end..]].concat();
    assert!(check(Cursor::new(&bad[..]), None)
        .err()
        .unwrap()
        .contains("bad lock"));
}

/// A small save with locks is the same game again: with the suits that are
/// alike solved once or each on its own, before the first round that plays
/// against the locks and after it.
#[test]
fn a_small_save_with_locks_is_the_same_game() {
    let ranges = ["KK,JTs,A5s", "QQ,AJs,T9s", "99,KQs,65s"];
    for iso in [true, false] {
        let mut s = solver("Ks9s4d7h", ranges, Storage::Compressed);
        s.use_isomorphism = iso;
        rounds(&mut s, 20);
        lock(&mut s, &[], LockMode::Freeze).unwrap();
        lock(&mut s, &[act(0)], range(&[1.0, 2.0])).unwrap();
        for moved in [true, false] {
            assert_eq!(s.locks_moved(), moved);
            let mut file = Vec::new();
            save_small(&s, None, &mut file).unwrap();
            check(Cursor::new(&file), None).unwrap();
            let (t, _) = load(Cursor::new(&file), Storage::Compressed).unwrap();
            assert_eq!((&t.locks, &t.lock_labels), (&s.locks, &s.lock_labels));
            assert_eq!((t.locks_moved(), t.use_isomorphism), (moved, iso));
            let mut again = Vec::new();
            save_small(&t, None, &mut again).unwrap();
            assert!(file == again, "saving again changed the file");
            let (was, is) = (s.exploitability(), t.exploitability());
            let pairs = was.0.iter().zip(&is.0).chain(was.1.iter().zip(&is.1));
            for (a, b) in pairs {
                assert!((a - b).abs() < 0.01, "{was:?} became {is:?}");
            }
            s.iterate();
        }
    }
}

/// A full save of `s`, its first line and its header.
fn written(s: &mut MwSolver) -> (Vec<u8>, String, MwSaveHeader) {
    s.ensure_symmetric();
    let mut file = Vec::new();
    save(s, None, &mut file).unwrap();
    let line = file.split(|&b| b == b'\n').next().unwrap();
    let line = String::from_utf8(line.to_vec()).unwrap();
    let header = peek(&file[..]).unwrap();
    (file, line, header)
}

/// What the original GTOpen writes too has the line it gives that, and opens
/// there. What it would drop, or build another tree for, has one of ours.
#[test]
fn a_full_save_with_locks_has_the_line_of_what_is_in_it() {
    type Change = fn(&mut MwTreeConfig);
    let make = |rules: MwRules, change: Change| {
        let mut c = river(Storage::F32).spot.config.clone();
        change(&mut c.tree);
        let spot = MwSpot::of_save(&c, &[rules], None, |_| true).unwrap();
        let mut s = MwSolver::new(Arc::new(spot.unwrap()), Storage::F32);
        rounds(&mut s, 5);
        s
    };
    let same: Change = |_| {};
    let prizes: Change = |t| {
        let icm = serde_json::json!({"payouts": [50.0, 30.0, 20.0], "others": [40.0]});
        t.icm = Some(serde_json::from_value(icm).unwrap());
    };
    let side_game: Change = |t| {
        t.side_gains = Some(vec![
            vec![2.0, -1.0, -1.0],
            vec![-1.0, 2.0, -1.0],
            vec![-1.0, -1.0, 2.0],
        ]);
    };
    let stacks: Change = |t| t.stacks = [100.0, 12.0, 40.0];
    let menus: Change = |t| t.sizing[1][2].bet = parse_sizes("40").unwrap();
    let (now, old) = (MwRules::NOW, MwRules::OLD);
    let cases = [
        ("nothing else", now, same, "GTOMW1", "GTOMW4"),
        ("prizes", now, prizes, "GTOMW2", "GTOMW4"),
        ("a side game", now, side_game, "GTOMWG", "GTOMWG"),
        ("other stacks", now, stacks, "GTOMWF", "GTOMWF"),
        ("other stacks, old rules", old, stacks, "GTOMW1", "GTOMW4"),
        ("menus by seat", now, menus, "GTOMWF", "GTOMWF"),
    ];
    for (what, rules, change, free, locked) in cases {
        let mut s = make(rules, change);
        assert_eq!(written(&mut s).1, free, "{what}");
        // every suit on its own is a thing to say as well
        s.use_isomorphism = false;
        assert_eq!(written(&mut s).1, locked, "{what}, no suits folded");
        s.use_isomorphism = true;
        let n = node_view(&s, &[act(0)]).unwrap().actions.len();
        lock(&mut s, &[act(0)], range(&vec![1.0; n])).unwrap();
        let (file, line, _) = written(&mut s);
        assert_eq!(line, locked, "{what}, with a lock");
        let (t, _) = load(Cursor::new(&file), Storage::F32).unwrap();
        assert_eq!((&t.locks, t.spot.tree.rules), (&s.locks, rules), "{what}");
    }
}

/// Where suits mirror each other one hand is solved for all of its mirror
/// images. A lock has them play alike too, where the solve or a save has them
/// a rounding apart.
#[test]
fn mirrored_hands_are_locked_alike() {
    let mut s = mirrored();
    rounds(&mut s, 30);
    // the second player at the root street, and the first on a river
    let river = [act(0), act(0), act(0), card("7c")];
    let paths = [&[act(0)][..], &river];
    let rough = |s: &MwSolver, path: &[PathStep]| {
        let idx = walk(s, path).unwrap().0;
        let n = s.spot.tree.nodes[idx as usize].clone();
        let mut play = vec![0f32; s.average_strategy(idx).len()];
        s.solved_strategy_into(idx, &n, &mut play);
        let nh = play.len() / 2;
        for i in 0..nh {
            // up to 1.6 points, as 8 bits have it
            let off = (i % 5) as f32 * 0.004;
            play[i] = (play[i] + off).min(1.0);
            play[nh + i] = 1.0 - play[i];
        }
        unsafe { s.strat[n.player as usize].write_f32(idx, n.data_offset, play.len(), &play) };
        (idx, play)
    };
    // how far mirror images and sums are off
    let off = |s: &MwSolver, idx: u32, path: &[PathStep]| {
        let (play, dealt) = (&s.locks[&idx], walk(s, path).unwrap().2);
        let p = s.spot.tree.nodes[idx as usize].player as usize;
        let first = s.spot.mirrors(p, dealt.as_slice()).unwrap();
        let nh = first.len();
        assert!(first.iter().enumerate().any(|(h, &f)| h != f as usize));
        for h in 0..nh {
            assert!((play[h] + play[nh + h] - 1.0).abs() < 1e-6);
        }
        let apart = |i: usize| (play[i] - play[i - i % nh + first[i % nh] as usize]).abs();
        (0..play.len()).map(apart).fold(0.0, f32::max)
    };
    for path in paths {
        let (idx, play) = rough(&s, path);
        let freqs = vec![0.3, 0.7];
        for mode in [
            LockMode::Freeze,
            range(&freqs),
            LockMode::Fit { freqs },
            hands(&[
                ("JhJs", &[1.0, 0.0]),
                ("JhJc", &[1.0, 0.0]),
                ("JhJd", &[1.0, 0.0]),
            ]),
        ] {
            let what = format!("{mode:?}");
            lock(&mut s, path, mode).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(off(&s, idx, path), 0.0, "{what}");
            assert!(s.unlock_node(path).unwrap());
        }
        // where every suit is played on its own it is taken as it is
        s.use_isomorphism = false;
        lock(&mut s, path, LockMode::Freeze).unwrap();
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(near(&s.locks[&idx], &play));
        assert!(off(&s, idx, path) > 0.01);

        // a save from before this
        s.use_isomorphism = true;
        let mut small = Vec::new();
        save_small(&s, None, &mut small).unwrap();
        for file in [written(&mut s).0, small] {
            let (t, _) = load(Cursor::new(&file), Storage::Compressed).unwrap();
            assert_eq!(off(&t, idx, path), 0.0);
            assert!(t.locks[&idx]
                .iter()
                .zip(&play)
                .all(|(a, b)| (a - b).abs() < 0.017));
        }
        s.unlock_node(path).unwrap();
    }
}

/// Damaged locks are refused before anything reads them.
#[test]
fn a_save_with_bad_locks_is_refused() {
    type Change = Box<dyn Fn(&mut MwSaveHeader)>;
    let mut s = mirrored();
    rounds(&mut s, 3);
    let on = |c: &str| vec![act(0), act(0), act(0), card(c)];
    lock(&mut s, &[], range(&[0.6, 0.4])).unwrap();
    lock(&mut s, &on("7c"), range(&[0.2, 0.8])).unwrap();
    let why = |s: &mut MwSolver, change: &dyn Fn(&mut MwSaveHeader)| {
        let mut h = written(s).2;
        change(&mut h);
        validate_locks(&s.spot, &h).err().unwrap_or_default()
    };
    let nh = s.spot.hands[0].len();
    let [chance, twin] = [&on("7c")[..3], &on("7s")].map(|path| walk(&s, path).unwrap().0);
    let cases: [(&str, Change); 10] = [
        ("", Box::new(|_| {})),
        ("", Box::new(|h| h.lock_labels.clear())),
        ("is not a decision", Box::new(|h| h.locks[0].0 = u32::MAX)),
        (
            "is not a decision",
            Box::new(move |h| h.locks[0].0 = chance),
        ),
        ("entries, expected", Box::new(|h| h.locks[0].1.truncate(1))),
        (
            "invalid frequency",
            Box::new(|h| h.locks[0].1[1] = f32::NAN),
        ),
        (
            "invalid frequency",
            Box::new(move |h| (h.locks[0].1[0], h.locks[0].1[nh]) = (-0.5, 1.5)),
        ),
        ("do not add up", Box::new(|h| h.locks[0].1[1] += 0.01)),
        (
            "locked twice",
            Box::new(|h| h.locks[1] = h.locks[0].clone()),
        ),
        ("has no lock", Box::new(|h| h.lock_labels[0].0 = 1)),
    ];
    for (want, change) in cases {
        let e = why(&mut s, &*change);
        assert!(
            if want.is_empty() {
                e.is_empty()
            } else {
                e.contains(want)
            },
            "{want}: {e}"
        );
    }
    // the 7s goes by the 7c, unless every suit is played on its own
    let moved = |h: &mut MwSaveHeader| (h.locks[1].0, h.lock_labels[1].0) = (twin, twin);
    let e = why(&mut s, &moved);
    assert!(e.contains("another card stands for"), "{e}");
    s.use_isomorphism = false;
    assert_eq!(why(&mut s, &moved), "");
    // and a header that never ends is given up
    let endless = std::io::Read::chain(&b"GTOMWP\n{"[..], std::io::repeat(b' '));
    assert!(peek(endless).is_err());
}

/// The page counts the locks by their names: one without gets that of its
/// place, as LOCK gives it.
#[test]
fn a_lock_without_a_name_is_still_listed() {
    let mut s = river(Storage::F32);
    rounds(&mut s, 3);
    for path in [&[][..], &[act(0), act(1)]] {
        lock(&mut s, path, LockMode::Freeze).unwrap();
    }
    let names = s.list_locks();
    s.lock_labels.remove(&0);
    let (t, _) = load(Cursor::new(&written(&mut s).0), Storage::F32).unwrap();
    assert_eq!(t.list_locks(), names);
    assert_eq!(t.locks_view().locks[0].label, "Ks9d4c7h2s root");
}
