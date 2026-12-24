//! Random edits and Saves, and versions of the map from osu! in between. Nothing may be lost, be
//! there twice or move, on screen, in the Undo steps and in the file.

use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};

/// Three of them play in one or two ms, as hits of one stroke that were recorded without snap.
const TIMES: [f64; 6] = [1000., 1000.25, 1000.6, 1001., 1002., 1500.];

struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        let mut random = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..8).for_each(|_| _ = random.below(1));
        random
    }

    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % end as u64) as usize
    }
}

type Heard = Vec<(i64, String, i32)>;

/// As [`mine`], in the whole ms of the file.
fn heard(app: &Application) -> Heard {
    let hits = app.document().unwrap().composer.hitsounds();
    let at = |m: &dawsu_hitsounding::Moment| m.time().ms().round_ties_even() as i64;
    let voices = hits.moments().iter().flat_map(|m| m.hits().map(move |lane| (at(m), project::lane_key(lane), m.hit_volume(lane))));
    let mut heard: Vec<_> = voices.filter(|voice| voice.0 < 9000).collect();
    heard.sort();
    heard
}

/// What plays in every Undo step, and which one is open.
fn steps(app: &mut Application) -> (Vec<Heard>, usize) {
    let can = |app: &Application, undo: bool| {
        let history = &app.document().unwrap().composer.history;
        if undo { history.can_undo() } else { history.can_redo() }
    };
    let mut open = 0;
    while can(app, true) {
        app.command("undo");
        open += 1;
    }
    let mut steps = vec![heard(app)];
    while can(app, false) {
        app.command("redo");
        steps.push(heard(app));
    }
    (open + 1..steps.len()).for_each(|_| app.command("undo"));
    (steps, open)
}

/// One edit, or a Save with or without opening the map again.
fn step(app: &mut Application, scratch: &Scratch, path: &Path, random: &mut Random) -> String {
    let moments = app.document().unwrap().composer.hitsounds().moments().iter().enumerate();
    let mut hits: Vec<_> = moments.flat_map(|(index, m)| m.hits().map(move |lane| (MomentId(index), m.time().ms(), lane.clone()))).collect();
    hits.retain(|hit| hit.1 < 9000.);
    let action = random.below(12);
    match action {
        0..=4 => {
            let (time, lane, volume) = (TIMES[random.below(6)], [KICK, SNARE][random.below(2)], [80, 40][random.below(2)]);
            // As in the editor, hits at exactly the same time belong together.
            match hits.iter().find(|hit| hit.1 == time) {
                Some((id, ..)) => edit(app, |hits| hits.add_hit_with_volume(*id, project::lane_identity(lane).unwrap(), volume)),
                None => draw(app, time, lane, volume),
            }
            format!("draw {lane} at {time}, volume {volume}")
        }
        5..=8 if !hits.is_empty() => {
            let (id, time, lane) = hits.swap_remove(random.below(hits.len()));
            edit(app, |hits| if action < 8 { hits.remove_hit(id, &lane) } else { hits.set_hit_volume(id, &lane, 55) });
            format!("{} {} at {time}", if action < 8 { "erase" } else { "volume of" }, project::lane_key(&lane))
        }
        9 if app.document().unwrap().composer.history.can_undo() => {
            app.command("undo");
            "undo".into()
        }
        10 => {
            save(app, scratch);
            format!("save, {:?} in the map", objects(path))
        }
        11 => {
            save(app, scratch);
            let saved = heard(app);
            *app = cold(scratch, path);
            assert_eq!(heard(app), saved, "after opening the map again");
            format!("save and open again, {:?} in the map", objects(path))
        }
        _ => "nothing".into(),
    }
}

fn play(seed: u64, log: &mut Vec<String>) {
    let mut random = Random::new(seed);
    let scratch = Scratch::new(&format!("keep-random-{seed}"));
    let (mut app, path) = fixture(&scratch, "1500,Ride Bow,70", false);
    for round in 0..3 {
        for _ in 0..2 + random.below(6) {
            log.push(step(&mut app, &scratch, &path, &mut random));
        }
        if !app.is_dirty() {
            // Without unsaved edits osu!'s version is just opened.
            draw(&mut app, 8000. + f64::from(round), KICK, 80);
        }
        let (now, (before, open)) = (heard(&app), steps(&mut app));
        let button = random.below(3) > 0;
        let how = if button { "Keep my edits" } else { "Live Sync" };
        log.push(format!("{how} with {:?} in the map and {now:?} here", objects(&path)));
        merge(&mut app, &path, button, |text| text + &format!("300,50,{},1,0,0:0:0:0:\n", 9000 + round * 100));
        assert_eq!(heard(&app), now, "{how}: {}", app.shell.status);
        assert!(!app.shell.status.contains("no object"), "{how}: {}", app.shell.status);
        // Live Sync's version is a step of its own, which ends Redo.
        let end = if button { before.len() } else { open + 1 };
        assert_eq!(steps(&mut app).0[..end], before[..end], "{how}, Undo steps");
    }
    save(&mut app, &scratch);
    assert_eq!(heard(&cold(&scratch, &path)), heard(&app), "after the last Save");
}

#[test]
fn random_edits_come_through_every_version_from_osu() {
    // Many more with `KEEP_CASES=2000`, after a change to the merge.
    let cases = std::env::var("KEEP_CASES").ok().and_then(|cases| cases.parse().ok()).unwrap_or(40);
    let next = AtomicU64::new(1);
    let work = || {
        let mut bad = Vec::new();
        loop {
            let seed = next.fetch_add(1, Ordering::Relaxed);
            if seed > cases {
                return bad;
            }
            let mut log = Vec::new();
            if catch_unwind(AssertUnwindSafe(|| play(seed, &mut log))).is_err() {
                bad.push(format!("Case {seed}, its message is above:\n{}", log.join("\n")));
            }
        }
    };
    // Each worker saves all the time and waits for the disk. Too many of them on a small computer slow
    // down the tests beside this one until those give up.
    let workers = std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 4).clamp(1, 8));
    let bad: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{} of {cases} cases failed.\n{}", bad.len(), bad.join("\n\n"));
}
