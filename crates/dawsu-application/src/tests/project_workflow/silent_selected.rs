//! Drums picked for silent hitnormals (owner, 2026-12-29): only the hits that play one of them are
//! alone. A drawn hitnormal is always heard, and the other hits are as with the switch off.

use super::silent_normal::{export, to};
use super::*;
use crate::drum_view::{DrumView, Kit};
use dawsu_foundation::SongTime;
use dawsu_hitsounding::drums::{DrumKind, DrumMap, DrumRow};
use dawsu_hitsounding::{Decompiled, LaneSource, MomentId, decompile};
use std::fs;

const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n";
/// Circles, and a slider from 2000 to 2500.
const OBJECTS: &str = "186,85,1000,1,0,0:0:0:0:\n256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:\n256,192,4000,1,0,0:0:0:0:\n256,192,5000,1,0,0:0:0:0:\n256,192,6000,1,0,0:0:0:0:\n";
const ROWS: [(&str, &str); 3] = [("Snare", "BeatmapFile|drum-hitclap5.wav"), ("Hat", "BeatmapFile|drum-hitwhistle5.wav"), ("Skin Snare", "Skin|drum-hitclap")];

fn snare() -> SampleIdentity {
    standard(SampleSet::Drum, Hitsound::Clap, 5)
}

fn hat() -> SampleIdentity {
    standard(SampleSet::Drum, Hitsound::Whistle, 5)
}

fn skin_snare() -> SampleIdentity {
    skin(SampleSet::Drum, Hitsound::Clap)
}

struct Desk {
    scratch: Scratch,
    map: PathBuf,
    app: Application,
    drums: DrumView,
}

impl Desk {
    /// The switch is on, and `picked` are the picked drums.
    fn new(name: &str, picked: &[&str]) -> Self {
        let scratch = Scratch::new(name);
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        let map = dir.join("test [Hard].osu");
        fs::write(&map, format!("{MAP}{OBJECTS}")).unwrap();
        wav(&dir.join("drum-hitclap5.wav"), 4096);
        wav(&dir.join("drum-hitwhistle5.wav"), 2048);
        let (app, drums) = window(&scratch, &map);
        let mut desk = Self { scratch, map, app, drums };
        let rows = ROWS.iter().enumerate().map(|(at, (name, lane))| DrumRow {
            id: format!("22222222-0000-4000-8000-{:012}", at + 1),
            name: (*name).into(),
            lane: Some((*lane).into()),
            slot: None,
            midi_note: Some(38 + at as u8),
            choke_group: None,
            input_note: None,
            midi_channel: None,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
            kind: DrumKind::from_name(name),
            color: None,
        });
        let preset = DrumMap { id: "11111111-0000-4000-8000-000000000001".into(), name: "Kit".into(), rows: rows.collect(), audio: Vec::new() };
        let path = desk.app.document().unwrap().path.clone();
        desk.drums.per_diff.insert(path, Kit { preset, enabled: false, auto_detected: false });
        desk.drums.persist_per_diff(&mut desk.app);
        desk.drums.bump_revision();
        desk.app.set_silent_by_drum(&desk.drums, true).unwrap();
        desk.pick(picked, true);
        desk
    }

    fn pick(&mut self, names: &[&str], on: bool) {
        let ids: Vec<String> =
            self.app.silent_drums(&self.drums).drums.iter().filter(|drum| names.contains(&drum.name.as_str())).map(|d| d.id.clone()).collect();
        assert_eq!(ids.len(), names.len());
        self.app.pick_silent_drums(&self.drums, &ids, on).unwrap();
    }

    fn draw(&mut self, drawn: &[(f64, &[(SampleIdentity, i32)])]) {
        self.app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| {
            for (ms, layers) in drawn {
                let id = hits.moments().iter().position(|m| m.time().ms() == *ms).unwrap();
                hits.set_moment_state(MomentId(id), 80, layers.to_vec());
            }
        });
    }

    /// The snare at 1000 and on the slider's start, the hat on its end and at 4000.
    fn draw_both(&mut self) {
        self.draw(&[(1000.0, &[(snare(), 80)]), (2000.0, &[(snare(), 80)]), (2500.0, &[(hat(), 80)]), (4000.0, &[(hat(), 80)])]);
    }

    fn save(&mut self) -> String {
        save_through_summary(&mut self.app, self.scratch.path("backups"));
        assert!(self.app.output_problems().is_empty(), "{:?}", self.app.output_problems().first().map(|problem| &problem.message));
        assert!(!self.app.is_dirty());
        fs::read_to_string(&self.map).unwrap()
    }

    fn reopen(&mut self) {
        self.app.save_session().unwrap();
        self.app = Application::headless();
        (self.app, self.drums) = window(&self.scratch, &self.map);
    }

    /// The sounds of every hit in the editor.
    fn drawn(&self) -> Vec<(f64, Vec<SampleIdentity>)> {
        let hits = self.app.document().unwrap().composer.hitsounds();
        hits.moments().iter().map(|m| (m.time().ms(), m.hits().map(|lane| hits.lane(lane).unwrap().plays_as()).collect())).collect()
    }

    /// Another difficulty with a circle at each time. The map opens again, so Export knows it.
    fn other(&mut self, version: &str, times: &[i64]) -> PathBuf {
        let path = self.map.with_file_name(format!("test [{version}].osu"));
        let circles: String = times.iter().map(|ms| format!("100,100,{ms},1,0,0:0:0:0:\n")).collect();
        fs::write(&path, format!("{}{circles}", MAP.replace("Version:Hard", &format!("Version:{version}")))).unwrap();
        self.reopen();
        path
    }

    /// The new hitsound difficulty.
    fn made(&self) -> PathBuf {
        let mut files = fs::read_dir(self.map.parent().unwrap()).unwrap().flatten().map(|e| e.path());
        files.find(|p| p.to_string_lossy().contains("[Hitsounds]")).unwrap()
    }

    fn wait_for_review(&mut self) {
        wait(&mut self.app);
        assert_eq!(self.app.error(), None);
        assert!(self.app.output_review().is_some());
    }

    fn apply(&mut self) {
        self.app.apply_output();
        wait(&mut self.app);
        assert_eq!(self.app.error(), None);
    }
}

fn window(scratch: &Scratch, map: &Path) -> (Application, DrumView) {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.set_silent_hitnormals(true);
    open(&mut app, map);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    (app, drums)
}

/// Per hit of a written difficulty with a whistle, finish or clap: the time, whether its hitnormal is
/// a blank file, and what those additions play.
fn written(path: &Path) -> Vec<(i64, bool, Vec<SampleIdentity>)> {
    let dir = path.parent().unwrap();
    let file = dawsu_osu_format::OsuFile::read(fs::read(path).unwrap()).file;
    let folder = pending::listing(dir, &pending::Pending::default()).unwrap();
    let Decompiled::Done(hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else { panic!("decompile") };
    let mut out = Vec::new();
    for moment in hits.moments() {
        let is_normal = |lane: &&SampleIdentity| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. });
        let (normals, additions): (Vec<_>, Vec<_>) = moment.hits().partition(is_normal);
        if additions.is_empty() {
            continue;
        }
        let [normal] = normals[..] else { panic!("osu! always plays one hitnormal: {normals:?}") };
        let blank = match &hits.lane(normal).unwrap().source {
            LaneSource::File(name) => fs::read(dir.join(name)).unwrap() == crate::STANDARD_SILENT_WAV,
            LaneSource::Skin => false,
        };
        out.push((moment.time().ms() as i64, blank, additions.into_iter().map(|lane| hits.lane(lane).unwrap().plays_as()).collect()));
    }
    out
}

/// The times of the hits that are alone.
fn alone(path: &Path) -> Vec<i64> {
    written(path).into_iter().filter(|(_, blank, _)| *blank).map(|(ms, ..)| ms).collect()
}

fn file(name: &str) -> SampleIdentity {
    SampleIdentity::File(name.into())
}

/// When the same addition needs both a blank and an audible normal under it, osu! requires
/// separate numbers. Check the actual sample and sound family for each copy.
fn assert_sounds(path: &Path, expected: &[(i64, bool, Vec<SampleIdentity>)]) {
    let rows = written(path);
    assert_eq!(rows.len(), expected.len(), "{rows:?}");
    let root = path.parent().unwrap();
    for ((ms, silent, sounds), (at, blank, want)) in rows.iter().zip(expected) {
        assert_eq!((ms, silent, sounds.len()), (at, blank, want.len()), "{rows:?}");
        for (sound, source) in sounds.iter().zip(want) {
            if let (SampleIdentity::File(actual), SampleIdentity::File(original)) = (sound, source) {
                let family = |name: &str| match dawsu_hitsounding::rules::read_sample_file_name(name) {
                    Some(SampleIdentity::Standard { set, sound, .. }) => (set, sound),
                    _ => panic!("expected an osu! hitsound at {ms} ms, got {name}"),
                };
                assert_eq!(family(actual), family(original));
                assert_eq!(fs::read(root.join(actual)).unwrap(), fs::read(root.join(original)).unwrap(), "{ms} ms: {actual} must play {original}");
            } else {
                assert_eq!(sound, source, "{ms} ms");
            }
        }
    }
}

/// The snare and the hat have the same number, and osu!'s own snare has none.
#[test]
fn a_save_leaves_only_the_picked_drums_alone_and_opens_as_drawn() {
    let mut desk = Desk::new("silent-selected-save", &["Snare", "Skin Snare"]);
    desk.draw_both();
    desk.draw(&[(5000.0, &[(snare(), 80), (skin(SampleSet::Soft, Hitsound::Normal), 80)]), (6000.0, &[(skin_snare(), 80)])]);
    let drawn = desk.drawn();
    let first = desk.save();
    let (clap, whistle) = (file("drum-hitclap5.wav"), file("drum-hitwhistle5.wav"));
    let expected = [
        (1000, true, vec![clap.clone()]),
        (2000, true, vec![clap.clone()]),
        (2500, false, vec![whistle.clone()]),
        (4000, false, vec![whistle]),
        (5000, false, vec![clap]),
        (6000, true, vec![skin_snare()]),
    ];
    assert_sounds(&desk.map, &expected);
    assert!(desk.app.status().contains("3 hits play alone, with a silent hitnormal."), "{}", desk.app.status());

    desk.reopen();
    assert_eq!(desk.drawn(), drawn);
    assert!(!desk.app.is_dirty());
    assert_eq!(desk.save(), first);
}

#[test]
fn other_picks_rewrite_the_hits_without_an_edit() {
    let mut desk = Desk::new("silent-selected-change", &["Snare"]);
    desk.draw_both();
    let snare_alone = desk.save();
    assert_eq!(alone(&desk.map), [1000, 2000]);
    for reopen in [false, true] {
        desk.pick(&["Snare"], false);
        desk.pick(&["Hat"], true);
        assert!(desk.app.is_dirty());
        desk.save();
        assert_eq!(alone(&desk.map), [2500, 4000]);
        if reopen {
            desk.reopen();
        }
        desk.pick(&["Hat"], false);
        desk.pick(&["Snare"], true);
        assert_eq!(desk.save(), snare_alone, "reopen {reopen}");
    }
}

#[test]
fn a_skin_addition_drawn_before_the_first_pick_stays_editable_after_reopening() {
    let mut desk = Desk::new("silent-skin-later", &[]);
    desk.app.set_silent_by_drum(&desk.drums, false).unwrap();
    desk.draw(&[(1000.0, &[(skin_snare(), 80)])]);
    let drawn = desk.drawn();
    desk.save();
    assert!(alone(&desk.map).is_empty(), "the legacy switch leaves a skin addition alone");
    desk.reopen();
    assert_eq!(desk.drawn(), drawn, "the automatic skin hitnormal must not turn into a drawn note");
    desk.app.set_silent_by_drum(&desk.drums, true).unwrap();
    desk.pick(&["Skin Snare"], true);
    desk.save();
    assert_eq!(alone(&desk.map), [1000]);
    desk.reopen();
    assert_eq!(desk.drawn(), drawn);
}

/// Every hit is the rule from before there were picks: a file of the mapper's own is needed.
#[test]
fn no_pick_every_hit_and_the_switch_off_are_three_things() {
    let mut desk = Desk::new("silent-selected-modes", &[]);
    desk.draw_both();
    desk.draw(&[(6000.0, &[(skin_snare(), 80)])]);
    let none = desk.save();
    assert_eq!(alone(&desk.map), [0; 0]);
    desk.app.set_silent_by_drum(&desk.drums, false).unwrap();
    desk.save();
    assert_eq!(alone(&desk.map), [1000, 2000, 2500, 4000]);
    desk.app.set_silent_hitnormals(false);
    desk.pick(&["Snare", "Skin Snare"], true);
    assert_eq!(desk.save(), none, "off, the picks wait");
    desk.app.set_silent_hitnormals(true);
    assert!(desk.app.is_dirty());
    desk.save();
    assert_eq!(alone(&desk.map), [1000, 2000, 6000]);
}

#[test]
fn hitsounds_mode_makes_circles_by_the_picked_drums() {
    let mut desk = Desk::new("silent-selected-hs", &["Snare"]);
    let document = desk.app.doc_session.document.as_mut().unwrap();
    document.hs_mode = true;
    document.composer.apply("Hits", |hits| {
        for (ms, lane) in [(7000.0, snare()), (8000.0, hat())] {
            let moment = hits.add_moment(SongTime::from_ms(ms), 80);
            hits.add_hit(moment, lane);
        }
    });
    desk.save();
    assert_eq!(written(&desk.map).iter().map(|(ms, blank, _)| (*ms, *blank)).collect::<Vec<_>>(), [(7000, true), (8000, false)]);
    assert!(desk.app.status().contains("1 hit plays alone, with a silent hitnormal."), "{}", desk.app.status());
}

#[test]
fn export_writes_every_difficulty_by_the_picked_drums() {
    let mut desk = Desk::new("silent-selected-export", &["Snare"]);
    let (easy, insane) = (desk.other("Easy", &[1000, 4000]), desk.other("Insane", &[1000, 2000, 2500, 4000]));
    desk.draw_both();
    desk.save();
    export(&mut desk.app, &desk.scratch, crate::ExportOptions { base: true, ..to(&[&easy, &insane]) }).unwrap();
    assert_eq!((alone(&easy), alone(&insane), alone(&desk.made())), (vec![1000], vec![1000, 2000], vec![1000, 2000]));
    assert_eq!(written(&easy).len(), 2, "the hat is there, over a hitnormal");

    // Only the picks are other ones now.
    desk.pick(&["Snare"], false);
    desk.pick(&["Hat"], true);
    desk.save();
    export(&mut desk.app, &desk.scratch, to(&[&easy, &insane])).unwrap();
    assert_eq!((alone(&easy), alone(&insane)), (vec![4000], vec![2500, 4000]));
}

#[test]
fn export_leaves_osu_s_own_snare_alone_when_it_is_picked() {
    let mut desk = Desk::new("silent-selected-export-skin", &["Skin Snare"]);
    let easy = desk.other("Easy", &[1000, 4000]);
    desk.draw(&[(1000.0, &[(skin_snare(), 80)]), (4000.0, &[(snare(), 80)])]);
    desk.save();
    export(&mut desk.app, &desk.scratch, to(&[&easy])).unwrap();
    assert_sounds(&easy, &[(1000, true, vec![skin_snare()]), (4000, false, vec![file("drum-hitclap5.wav")])]);
}

/// Two hits of other volumes on one circle are a new sound file. The picked one of them decides.
#[test]
fn hits_that_export_puts_together_are_alone_when_one_of_them_is_picked() {
    for (picked, expected) in [("Snare", vec![1000]), ("Skin Snare", vec![])] {
        let mut desk = Desk::new("silent-selected-merge", &[picked]);
        fs::write(&desk.map, format!("{MAP}{}", OBJECTS.replacen("186,85,1000,1,0,0:0:0:0:\n", "186,85,1000,1,0,0:0:0:0:\n186,85,1003,1,0,0:0:0:0:\n", 1)))
            .unwrap();
        desk.reopen();
        let easy = desk.other("Easy", &[1000]);
        desk.draw(&[(1000.0, &[(snare(), 80)]), (1003.0, &[(hat(), 40)])]);
        desk.save();
        export(&mut desk.app, &desk.scratch, to(&[&easy])).unwrap();
        assert_eq!(alone(&easy), expected, "{picked}: {:?}", written(&easy));
    }
}

#[test]
fn a_changed_pick_makes_the_export_preview_old() {
    let mut desk = Desk::new("silent-selected-stale", &["Snare"]);
    let easy = desk.other("Easy", &[1000, 4000]);
    desk.draw_both();
    desk.save();
    export(&mut desk.app, &desk.scratch, to(&[&easy])).unwrap();
    let id = desk.app.request_export_preview(to(&[&easy])).unwrap();
    until(&mut desk.app, "the preview", |app| !app.export_status().running && !app.export_status().waiting);
    assert!(!desk.app.export_status().stale);
    let before = fs::read(&easy).unwrap();
    desk.pick(&["Hat"], true);
    assert!(desk.app.export_status().stale);
    assert!(desk.app.run_export_in(id, desk.scratch.path("backups")).is_err());
    assert_eq!(fs::read(&easy).unwrap(), before);
}

#[test]
fn an_export_with_the_save_follows_the_picks_it_saved() {
    let mut desk = Desk::new("silent-selected-on-save", &["Snare"]);
    let easy = desk.other("Easy", &[1000, 4000]);
    desk.app.set_export_on_save(true);
    assert!(desk.app.export_on_save() && desk.app.error().is_none(), "{:?}", desk.app.error());
    let save = |desk: &mut Desk| {
        desk.app.save();
        until(&mut desk.app, "the export after the Save", |app| !app.is_busy() && !app.exports_after_save());
        assert_eq!(desk.app.error(), None);
    };
    desk.draw_both();
    save(&mut desk);
    assert_eq!((alone(&desk.map), alone(&easy)), (vec![1000, 2000], vec![1000]));
    desk.pick(&["Snare"], false);
    desk.pick(&["Hat"], true);
    save(&mut desk);
    assert_eq!((alone(&desk.map), alone(&easy)), (vec![2500, 4000], vec![4000]));
}

#[test]
fn copy_and_generate_go_by_the_picked_drums() {
    let mut desk = Desk::new("silent-selected-copy", &["Snare"]);
    let easy = desk.other("Easy", &[1000, 4000]);
    desk.draw_both();
    desk.save();
    let targets = || to(&[&easy]).targets;
    // "Never create silent hitnormals" goes before the picks.
    let never = dawsu_hitsounding::copy::CopyOptions { never_silent_hitnormals: true, ..Default::default() };
    for (options, expected) in [(never, vec![]), (Default::default(), vec![1000])] {
        desk.app.copy_hitsounds(targets(), options);
        desk.wait_for_review();
        desk.apply();
        assert_eq!((alone(&easy), written(&easy).len()), (expected, 2));
    }
    desk.app.generate();
    desk.wait_for_review();
    desk.apply();
    assert_eq!(alone(&desk.made()), [1000, 2000]);
}

#[test]
fn base_and_target_export_keep_unpicked_additions_with_both_merge_settings() {
    for pair_samples in [false, true] {
        let mut desk = Desk::new("silent-selected-export-preset", &["Snare"]);
        let easy = desk.other("Easy", &[1000, 4000]);
        desk.app.set_export_settings(ExportSettings { pair_samples, ..Default::default() }).unwrap();
        desk.draw_both();
        desk.save();
        export(&mut desk.app, &desk.scratch, crate::ExportOptions { base: true, ..to(&[&easy]) }).unwrap();
        assert_eq!(alone(&desk.made()), [1000, 2000], "pairing {pair_samples}");
        assert_eq!(alone(&easy), [1000], "pairing {pair_samples}");
        assert_eq!(written(&easy).len(), 2);
    }
}

#[test]
fn generate_with_a_merge_preset_keeps_the_unpicked_hats_automatic_normal() {
    for pair_samples in [false, true] {
        let mut desk = Desk::new("silent-selected-preset", &["Snare"]);
        desk.app.set_export_settings(ExportSettings { pair_samples, ..Default::default() }).unwrap();
        desk.draw_both();
        desk.save();
        desk.app.generate();
        desk.wait_for_review();
        desk.apply();
        assert_eq!(alone(&desk.made()), [1000, 2000], "pairing {pair_samples}");
    }
}

/// The Copy dialog's explicit opt-out must also work before the mapper picks any drums.
#[test]
fn copy_never_creates_a_blank_even_when_the_master_switch_is_on_for_every_hit() {
    let mut desk = Desk::new("silent-never-all", &[]);
    let easy = desk.other("Easy", &[1000, 4000]);
    desk.app.set_silent_by_drum(&desk.drums, false).unwrap();
    desk.draw_both();
    let never = dawsu_hitsounding::copy::CopyOptions { never_silent_hitnormals: true, ..Default::default() };
    desk.app.copy_hitsounds(to(&[&easy]).targets, never);
    desk.wait_for_review();
    desk.apply();
    assert_eq!(written(&easy).len(), 2);
    assert!(alone(&easy).is_empty(), "Never create silent hitnormals applies to Every hit too");
}

/// A review was made for the picks and the switch of its time.
#[test]
fn a_copy_review_from_before_a_change_writes_nothing() {
    let mut desk = Desk::new("silent-selected-review", &["Snare"]);
    let easy = desk.other("Easy", &[1000, 4000]);
    desk.draw_both();
    desk.save();
    let before = fs::read(&easy).unwrap();
    desk.app.copy_hitsounds(to(&[&easy]).targets, Default::default());
    desk.wait_for_review();
    desk.pick(&["Hat"], true);
    desk.app.apply_output();
    wait(&mut desk.app);
    assert_eq!(fs::read(&easy).unwrap(), before);

    desk.app.copy_hitsounds(to(&[&easy]).targets, Default::default());
    desk.wait_for_review();
    desk.app.set_silent_hitnormals(false);
    desk.app.apply_output();
    wait(&mut desk.app);
    assert!(desk.app.error().is_some_and(|error| error.contains("Silent hitnormals setting changed")), "{:?}", desk.app.error());
    assert_eq!(fs::read(&easy).unwrap(), before);
}

mod listen_drum_save;
