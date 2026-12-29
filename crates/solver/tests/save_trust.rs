//! Saves of a solve that trusts a player model less than fully (`rnr.rs`).
//! The level of the dial and the villain who learns against the hero go into
//! both kinds, so what is loaded is the same game at the same point. Without
//! the dial a save is what it always was.

use std::{path::PathBuf, sync::Arc};

use solver::{
    save::{check_small, SavedTrust},
    store::Store,
    tree::{parse_sizes, StreetSizing, TreeConfig, KIND_ACTION},
    LockMode, PathStep, Solver, Spot, SpotConfig, Storage,
};

const TURN: &str = "KsQs2d7h";
const RIVER: &str = "KsQs2d7h7c";

fn sizing(bet: &str, raise: &str) -> StreetSizing {
    StreetSizing {
        bet: parse_sizes(bet).unwrap(),
        raise: parse_sizes(raise).unwrap(),
        donk: vec![],
    }
}

fn spot(board: &str) -> Arc<Spot> {
    let sizes = || [sizing("50", ""), sizing("50", "60"), sizing("50 a", "60")];
    let config = SpotConfig {
        board: board.to_string(),
        range_oop: "TT,99,88,77,AKs,AQs,AJs:0.5,JTs,T9s,87s,AKo,KQo".to_string(),
        range_ip: "QQ:0.3,JJ,TT,AKs,KQs,QJs,T9s,98s,AQo".to_string(),
        tree: TreeConfig {
            starting_pot: 60.0,
            effective_stack: 200.0,
            oop: sizes(),
            ip: sizes(),
            ..Default::default()
        },
    };
    Arc::new(Spot::new(config).unwrap())
}

/// Player `villain` plays like a model, everywhere.
fn model(s: &mut Solver, villain: usize) {
    let stats = serde_json::from_str(
        r#"{"cbet":[80,60,40],"fold_to_bet":[65,60,55],"raise_bet":8,"donk":10}"#,
    )
    .unwrap();
    s.lock_profile(villain, &stats, Some(1)).unwrap();
}

/// `rounds` against a model that is trusted `trust`, after some without it.
/// A lock the user set binds both villains.
fn trusting(board: &str, villain: usize, trust: f32, rounds: u32, storage: Storage) -> Solver {
    let mut s = Solver::with_storage(spot(board), storage);
    for _ in 0..30 {
        s.iterate();
    }
    model(&mut s, villain);
    let check = [PathStep::Action { index: 0 }];
    let freqs = match board {
        RIVER => vec![0.5, 0.3, 0.2], // (all-in is one more)
        _ => vec![0.5, 0.5],
    };
    s.lock_node(&check, LockMode::Range { freqs }, "IP to a check".into())
        .unwrap();
    s.set_trust(Some(trust)).unwrap();
    for _ in 0..rounds {
        s.iterate();
    }
    s
}

/// A file of this test alone, deleted when it is done.
struct File(PathBuf);

impl File {
    fn new(tag: &str) -> File {
        let name = format!("gto_save_trust_{}_{tag}.gto", std::process::id());
        File(std::env::temp_dir().join(name))
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.0).unwrap()
    }

    fn small(&self, s: &Solver) -> Vec<u8> {
        s.save_small(self.path(), Some(0.25)).unwrap();
        self.bytes()
    }

    fn full(&self, s: &mut Solver) -> Vec<u8> {
        s.save(self.path()).unwrap();
        self.bytes()
    }

    fn open(&self, storage: Storage) -> Solver {
        Solver::load_with_storage(self.path(), storage).unwrap()
    }

    /// Why a file of these bytes is refused.
    fn refused(&self, bytes: &[u8]) -> String {
        std::fs::write(&self.0, bytes).unwrap();
        let opened = Solver::load_with_storage(self.path(), Storage::Compressed);
        opened.map(drop).expect_err("the file was opened")
    }
}

impl Drop for File {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

fn pct(s: &Solver) -> f64 {
    s.exploitability() / s.spot.tree.config.starting_pot * 100.0
}

/// The largest difference of two solves' shares and the mean one, over the
/// decisions of both players and of the villain who learns.
fn apart(a: &mut Solver, b: &mut Solver) -> (f32, f64) {
    a.ensure_symmetric();
    b.ensure_symmetric();
    let shares = |sums: &Store, idx: usize, s: &Solver| {
        let node = &s.spot.tree.nodes[idx];
        let (nh, na) = (
            s.spot.hands[node.player as usize].len(),
            node.num_children as usize,
        );
        let mut v = vec![0f32; na * nh];
        unsafe { sums.read_f32(idx as u32, node.data_offset, v.len(), &mut v) };
        for h in 0..nh {
            let sum: f32 = (0..na).map(|a| v[a * nh + h]).sum();
            for a in 0..na {
                let x = &mut v[a * nh + h];
                // (a hand that never got there does everything alike)
                *x = if sum > 0.0 { *x / sum } else { 1.0 / na as f32 };
            }
        }
        v
    };
    let (mut most, mut sum, mut n) = (0f32, 0f64, 0u32);
    let mut add = |x: Vec<f32>, y: Vec<f32>| {
        for (x, y) in x.iter().zip(&y) {
            most = most.max((x - y).abs());
            sum += (x - y).abs() as f64;
            n += 1;
        }
    };
    let (villain, _, free_a) = a.free_villain().unwrap();
    let (_, _, free_b) = b.free_villain().unwrap();
    for (i, node) in a.spot.tree.nodes.iter().enumerate() {
        if node.kind != KIND_ACTION {
            continue;
        }
        let play = |s: &Solver| s.average_strategy(i as u32, node);
        add(play(a), play(b));
        if node.player as usize == villain {
            add(shares(free_a, i, a), shares(free_b, i, b));
        }
    }
    (most, sum / n as f64)
}

/// Where the header line ends.
fn header_end(file: &[u8]) -> usize {
    let ends = file.iter().enumerate().filter(|b| *b.1 == b'\n');
    ends.map(|b| b.0).nth(1).unwrap()
}

/// The file with another magic and a changed header.
fn edited(file: &[u8], magic: &[u8], edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let end = header_end(file);
    let mut header = serde_json::from_slice(&file[10..end]).unwrap();
    edit(&mut header);
    [
        magic,
        serde_json::to_string(&header).unwrap().as_bytes(),
        &file[end..],
    ]
    .concat()
}

/// The end of the list of blocks a small save's packed play starts with.
fn list_end(file: &[u8]) -> usize {
    let mut at = header_end(file) + 1;
    loop {
        let len = u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        at += 4;
        if len == u32::MAX {
            return at;
        }
        at += 4 + len as usize; // (a checksum and the block)
    }
}

/// The full kind holds everything a round needs: on the processor the loaded
/// solve goes on to the last bit as if it had never been saved.
#[test]
fn a_full_save_goes_on_as_if_it_had_never_been_saved() {
    for storage in [Storage::F32, Storage::Compressed] {
        for villain in [0, 1] {
            let file = File::new(&format!("full{storage:?}{villain}"));
            let mut s = trusting(TURN, villain, 0.5, 20, storage);
            let saved = file.full(&mut s);
            assert!(saved.starts_with(b"GTOSOLVE5\n"));
            let mut t = file.open(storage);
            assert_eq!((t.trust(), t.read_villain()), (Some(0.5), Some(villain)));
            assert_eq!(t.iteration, 20);
            assert!(file.full(&mut t) == saved, "{storage:?}: another file");
            assert_eq!(t.trust_readout().unwrap(), s.trust_readout().unwrap());
            for _ in 0..10 {
                s.iterate();
                t.iterate();
            }
            assert!(
                file.full(&mut s) == file.full(&mut t),
                "{storage:?}, villain {villain}: solving on went elsewhere"
            );
        }
    }
}

/// The small kind holds what each hand does, of the villain who learns too.
#[test]
fn a_small_save_is_the_same_game() {
    // (the second level takes more digits as an f64 than one that is read holds)
    for (board, rounds, trust) in [(TURN, 80, 0.5), (RIVER, 150, 0.46)] {
        for villain in [0, 1] {
            let file = File::new(&format!("small{board}{villain}"));
            let mut s = trusting(board, villain, trust, rounds, Storage::Compressed);
            let (before, readout) = (pct(&s), s.trust_readout().unwrap());
            s.save_small_read(file.path(), Some(before), Some(&readout))
                .unwrap();
            let saved = file.bytes();
            assert!(saved.starts_with(b"GTOSOLVEV\n"));
            let header = String::from_utf8_lossy(&saved[10..header_end(&saved)]);
            let holds = |what: String| assert!(header.contains(&what), "no {what}");
            holds(format!("\"exploit_pct\":{before}"));
            holds(serde_json::to_string(&readout).unwrap());

            let mut t = file.open(Storage::Compressed);
            assert_eq!((t.trust(), t.read_villain()), (Some(trust), Some(villain)));
            assert_eq!(t.iteration, rounds);
            let (after, again) = (pct(&t), t.trust_readout().unwrap());
            assert!((after - before).abs() < 0.02, "{before}% became {after}%");
            for (was, is) in [
                (readout.hero_ev_vs_read, again.hero_ev_vs_read),
                (readout.hero_ev_vs_mixture, again.hero_ev_vs_mixture),
                (
                    readout.villain_best_response_ev,
                    again.villain_best_response_ev,
                ),
            ] {
                assert!((was - is).abs() < 0.02, "{was} chips became {is}");
            }
            let (most, mean) = apart(&mut s, &mut t);
            assert!(
                most < 0.02 && mean < 1e-3,
                "{board}, villain {villain}: off by {most} at most, {mean} on average"
            );
            // it does not wear out, and still says what the level buys
            assert!(file.small(&t) == file.small(&s), "another file");
            let of = |file: &[u8]| -> SavedTrust {
                let header: serde_json::Value =
                    serde_json::from_slice(&file[10..header_end(file)]).unwrap();
                serde_json::from_value(header["trust"].clone()).unwrap()
            };
            let read = of(&saved).readout;
            t.save_small_read(file.path(), None, read.as_ref()).unwrap();
            assert!(of(&file.bytes()).readout.is_some());
            // and it goes on from there. (Its regrets are a stand-in, so it may
            // get a little worse first. Without the villain who learns these would
            // begin at 30 to 47% of the pot.)
            let on: Vec<f64> = (0..10)
                .map(|_| {
                    (0..5).for_each(|_| t.iterate());
                    pct(&t)
                })
                .collect();
            assert!(
                on.iter().all(|&x| x < 1.5 * before + 0.05) && on[9] < before + 0.02,
                "{board}, villain {villain}: {before}% went on as {on:?}"
            );
        }
    }
}

/// The villain who learns begins as a copy of the other one, at the first
/// round with the dial. Saved before that the file says so, and has no copy.
#[test]
fn a_dial_that_was_set_before_the_model_is_kept_too() {
    let file = File::new("early");
    let mut s = Solver::with_storage(spot(TURN), Storage::F32);
    s.set_trust(Some(0.25)).unwrap();
    for _ in 0..30 {
        s.iterate();
    }
    model(&mut s, 1);
    assert!(s.free_villain().is_none());
    let saved = file.full(&mut s);
    assert!(saved.starts_with(b"GTOSOLVE5\n"));
    let mut t = file.open(Storage::F32);
    assert_eq!(t.trust(), Some(0.25));
    assert!(t.free_villain().is_none());
    for x in [&mut s, &mut t] {
        x.restart_after_locks(x.iteration);
        (0..10).for_each(|_| x.iterate());
    }
    assert!(file.full(&mut s) == file.full(&mut t));

    // the dial just moved: the averages begin again, and so they do when loaded
    s.set_trust(Some(0.75)).unwrap();
    let small = file.small(&s);
    let t = file.open(Storage::Compressed);
    assert_eq!((t.trust(), t.iteration), (Some(0.75), 0));
    assert!(file.small(&t) == small);
}

/// Where the dial changes nothing the save is the one it always was: fully
/// trusted, or with no model to trust. Only the level is in it, for later.
#[test]
fn without_the_dial_a_save_is_what_it_was() {
    let file = File::new("plain");
    let mut s = Solver::with_storage(spot(RIVER), Storage::Compressed);
    for _ in 0..30 {
        s.iterate();
    }
    for with_model in [false, true] {
        if with_model {
            model(&mut s, 1);
            (0..10).for_each(|_| s.iterate());
        }
        let (small, full) = (file.small(&s), file.full(&mut s));
        assert!(small.starts_with(b"GTOSOLVER\n") && full.starts_with(b"GTOSOLVE2\n"));
        for idle in [None, Some(1.0), Some(0.5)] {
            if with_model && idle == Some(0.5) {
                continue; // that one is for the model
            }
            s.set_trust(idle).unwrap();
            for (was, magic) in [(&small, b"GTOSOLVER\n"), (&full, b"GTOSOLVE2\n")] {
                let kept = edited(was, magic, |h| {
                    if let Some(level) = idle {
                        h["trust"] = level.into();
                    }
                });
                let now = match magic {
                    b"GTOSOLVER\n" => file.small(&s),
                    _ => file.full(&mut s),
                };
                assert!(edited(&now, magic, |_| ()) == kept, "{idle:?}");
                assert_eq!(file.open(Storage::Compressed).trust(), idle);
            }
        }
        s.set_trust(None).unwrap();
    }
}

/// A small save of 1.127.0 with the dial, from before there were traces
/// (`pack.rs`): 30 rounds, `model` and 100 more at 50% on a small river.
const BEFORE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/small_save_trust_v1.bin"
);

/// The same solve as 1.129.0 wrote it, with traces. Of how large regrets are
/// it says one number for all hands that play alike.
const GROUPS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/small_save_trust_groups.bin"
);

/// Both go on opening as the same game, also with the lines they would have
/// had with a side game and with the seven-deuce prize (neither moves money
/// here), and are saved again in the kind of today.
#[test]
fn an_older_small_save_with_the_dial_opens() {
    let file = File::new("before");
    let [before, groups] = [BEFORE, GROUPS].map(|path| std::fs::read(path).unwrap());
    let nothing = serde_json::json!([[0.0, 0.0], [0.0, 0.0]]);
    let prize = serde_json::json!({ "gain": 5.0, "pay": 5.0 });
    // as 1.127.0 and 1.129.0 find them when they open them
    let was = [15.745078, 7.879434, 59.986211];
    let is = [15.739687, 7.876735, 59.986216];
    let side_game = || Some(("side_gains", nothing.clone()));
    let seven_deuce = || Some(("seven_deuce", prize.clone()));
    for (old, evs, line, more, now) in [
        (&before, was, b"GTOSOLVET\n", None, b"GTOSOLVEV\n"),
        (&before, was, b"GTOSOLVES\n", side_game(), b"GTOSOLVEW\n"),
        (&before, was, b"GTOSOLVED\n", seven_deuce(), b"GTOSOLVEX\n"),
        (&groups, is, b"GTOSOLVEV\n", None, b"GTOSOLVEV\n"),
        (&groups, is, b"GTOSOLVEW\n", side_game(), b"GTOSOLVEW\n"),
        (&groups, is, b"GTOSOLVEX\n", seven_deuce(), b"GTOSOLVEX\n"),
    ] {
        let old = edited(old, line, |h| {
            if let Some((key, value)) = more {
                h["config"]["tree"][key] = value;
            }
        });
        std::fs::write(file.path(), old).unwrap();
        let mut s = file.open(Storage::Compressed);
        let who = (s.trust(), s.read_villain(), s.iteration);
        assert_eq!(who, (Some(0.5), Some(1), 100));
        let is = s.trust_readout().unwrap();
        for (was, is) in evs.iter().zip([
            is.hero_ev_vs_read,
            is.hero_ev_vs_mixture,
            is.villain_best_response_ev,
        ]) {
            assert!((was - is).abs() < 1e-3, "{was} chips became {is}");
        }
        let again = file.small(&s);
        let header = String::from_utf8_lossy(&again[..header_end(&again)]);
        assert!(again.starts_with(now) && header.contains("\"regret_sizes\":true"));
        let (most, _) = apart(&mut s, &mut file.open(Storage::Compressed));
        assert!(most < 1e-6, "off by {most}");
    }
}

/// What a GTOpen from before the dial was kept wrote of such a solve: the
/// hero and the model. It opens as it did there, with the model trusted fully.
#[test]
fn an_old_save_without_the_dial_opens_as_before() {
    let file = File::new("old");
    let mut s = trusting(TURN, 1, 0.5, 20, Storage::Compressed);
    let drop_dial = |h: &mut serde_json::Value| {
        let h = h.as_object_mut().unwrap();
        h.remove("trust").unwrap();
        h.remove("free_villain");
    };
    let small = std::fs::read(BEFORE).unwrap();
    let old = edited(&small[..list_end(&small)], b"GTOSOLVE4\n", drop_dial);
    let full = file.full(&mut s);
    let free = 2 * (8 + 4 * s.spot.tree.data_size[1] as usize);
    let old_full = edited(&full[..full.len() - free], b"GTOSOLVE2\n", drop_dial);
    for old in [old, old_full] {
        std::fs::write(file.path(), old).unwrap();
        let mut t = file.open(Storage::Compressed);
        assert_eq!((t.trust(), t.read_villain()), (None, Some(1)));
        assert!(t.free_villain().is_none() && t.rnr_active().is_none());
        t.iterate();
    }
}

/// From 1.118.4 to 1.122.1 a full save had what a small one has of the dial,
/// and a line of its own. (The lines small saves had: `save_small.rs`.)
#[test]
fn a_save_from_before_the_lines_were_apart_opens() {
    let file = File::new("lines");
    let mut s = trusting(TURN, 1, 0.5, 20, Storage::Compressed);
    let full = file.full(&mut s);
    let was = |free: bool| {
        move |h: &mut serde_json::Value| {
            assert_eq!(h["free_villain"], 1);
            h.as_object_mut().unwrap().remove("free_villain");
            h["trust"] = serde_json::json!({ "level": 0.5, "free": free });
        }
    };
    std::fs::write(file.path(), edited(&full, b"GTOSOLVEU\n", was(true))).unwrap();
    let mut t = file.open(Storage::Compressed);
    assert_eq!((t.trust(), t.iteration), (Some(0.5), 20));
    assert!(file.full(&mut t) == full, "another solve");
    // (saved before the free villain had numbers)
    let free = 2 * (8 + 4 * s.spot.tree.data_size[1] as usize);
    let early = edited(&full[..full.len() - free], b"GTOSOLVEU\n", was(false));
    std::fs::write(file.path(), early).unwrap();
    let t = file.open(Storage::Compressed);
    assert!(t.trust() == Some(0.5) && t.free_villain().is_none());
}

#[test]
fn a_damaged_file_with_the_dial_is_refused() {
    let file = File::new("bad");
    let mut s = trusting(TURN, 1, 0.5, 10, Storage::Compressed);
    let (small, full) = (file.small(&s), file.full(&mut s));

    // cut short: in the play of the two players, right behind it, in that of
    // the villain who learns, and at the very end
    let (start, second) = (header_end(&small) + 1, list_end(&small));
    let t = &s.spot.tree;
    let shape = Some([t.nodes.len() as u64, t.data_size[0], t.data_size[1]]);
    let look = |mut rest: &[u8]| check_small(&s.spot, shape, true, &mut rest);
    look(&small[start..]).unwrap();
    for cut in [
        start,
        (start + second) / 2,
        second,
        second + 2,
        (second + small.len()) / 2,
        small.len() - 1,
    ] {
        let err = file.refused(&small[..cut]);
        assert!(err.contains("cut short"), "at {cut}: {err}");
        assert!(look(&small[start..cut]).is_err(), "a look at {cut}");
    }
    // a byte too many, and a header that keeps quiet about the second list
    let more = [&small[..], b"!"].concat();
    let alone = edited(&small, b"GTOSOLVEV\n", |h| {
        h["trust"]["free"] = false.into()
    });
    for bad in [&more, &alone] {
        assert!(file.refused(bad).contains("damaged"));
    }
    assert!(look(&more[start..]).is_err());
    assert!(check_small(&s.spot, shape, false, &mut &small[start..]).is_err());
    for at in (second..small.len()).step_by((small.len() - second) / 20) {
        let mut bad = small.clone();
        bad[at] ^= 16;
        file.refused(&bad);
        assert!(
            look(&bad[start..]).is_err(),
            "a look at a flipped bit, {at}"
        );
    }
    let one = 8 + 4 * t.data_size[1] as usize;
    for cut in [full.len() - 2 * one, full.len() - one, full.len() - 1] {
        file.refused(&full[..cut]);
    }

    // a header that does not say what its magic does
    let level = |x: serde_json::Value| {
        move |h: &mut serde_json::Value| match h["trust"].is_object() {
            true => h["trust"]["level"] = x,
            false => h["trust"] = x,
        }
    };
    for (whole, magic, plain) in [
        (&small, b"GTOSOLVEV\n", b"GTOSOLVER\n"),
        (&small, b"GTOSOLVEV\n", b"GTOSOLVE5\n"),
        (&small, b"GTOSOLVEV\n", b"GTOSOLVE4\n"),
        (&full, b"GTOSOLVE5\n", b"GTOSOLVE2\n"),
        (&full, b"GTOSOLVE5\n", b"GTOSOLVE4\n"),
    ] {
        assert!(whole.starts_with(magic));
        for x in [1.0.into(), (-0.5).into(), 7.into(), serde_json::Value::Null] {
            let bad = edited(whole, magic, level(x));
            assert!(file.refused(&bad).contains("bad header"));
        }
        for bad in [
            edited(whole, magic, |h| h["trust"] = serde_json::Value::Null),
            edited(whole, plain, |_| ()),
            // (no lock left that is a model's)
            edited(whole, magic, |h| h["lock_labels"] = serde_json::json!([])),
        ] {
            assert!(file.refused(&bad).contains("bad header"));
        }
    }
    // the free villain of somebody without a model
    let another = edited(&full, b"GTOSOLVE5\n", |h| h["free_villain"] = 0.into());
    assert!(file.refused(&another).contains("bad header"));
}
