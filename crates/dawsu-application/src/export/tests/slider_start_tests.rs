//! Export onto the start of a slider that plays at another volume than the hit.

use super::*;
use dawsu_foundation::safe_write::{BackupPolicy, replace, write_new};
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::{Decompiled, Hitsounds, MomentId, decompile};

fn lane(set: SampleSet, role: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(role), index: CustomIndex::new(5) }
}

/// Exports one hit of `sounds` at 70 % onto the start of a slider at 40 %; a second Export changes
/// nothing. Gives back what the difficulty plays then, and the difficulty itself: as exported, with
/// every 70 % put back to 40 % by the mapper, and after an Export that may replace that change.
/// Without that choice the change stays.
fn exported(scratch: &Scratch, sounds: &[SampleIdentity]) -> (Hitsounds, [String; 3]) {
    let header = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:Test\n[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,0,40,1,0\n[HitObjects]\n";
    let (source, target) = (scratch.path("source.osu"), scratch.path("target.osu"));
    write_new(&source, format!("{header}256,192,1000,1,0,2:0:0:70:\n").as_bytes()).unwrap();
    write_new(&target, format!("{header}100,100,1000,2,0,L|200:100,1,100,0|0,2:0|2:0,2:0:0:0:\n").as_bytes()).unwrap();
    for sound in sounds {
        let name = format!("{}.wav", crate::lane_name(sound));
        write_new(&scratch.path(&name), &dawsu_export::mixdown::encode_wav16(&[0.25; 4096]).unwrap()).unwrap();
    }
    let (source, target) = (source.canonicalize().unwrap(), target.canonicalize().unwrap());
    let mut app = opened(&source);
    app.doc_session.document.as_mut().unwrap().composer.apply("One hit", |h| {
        h.set_moment_state(MomentId(0), 70, sounds.iter().map(|sound| (sound.clone(), 70)));
    });
    let mut written: Vec<String> = Vec::new();
    let mut edited = String::new();
    for run in 0..4 {
        if run == 2 {
            edited = written[0].replace(",70,", ",40,");
            assert_ne!(edited, written[0]);
            replace(&target, written[1].as_bytes(), edited.as_bytes(), &BackupPolicy::new(scratch.path("backups"), 1)).unwrap();
        }
        let own = OwnChoices { drop_all: (run == 3).then(|| target.clone()).into_iter().collect(), ..OwnChoices::default() };
        let id = app.request_export_preview(ExportOptions { targets: vec![target.clone()], own, ..ExportOptions::default() }).unwrap();
        wait_preview(&mut app);
        let status = app.export_status();
        assert_eq!(status.error, None, "{:?}", problem_parts(status.problems));
        app.run_export(id).unwrap();
        wait_main(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        written.push(std::fs::read_to_string(&target).unwrap());
    }
    assert_eq!(written[0], written[1], "a second Export changes nothing");
    assert_eq!(written[2], edited, "the mapper's volume stays");
    let listing = crate::pending::sample_folder(&scratch.path(""));
    let file = dawsu_osu_format::OsuFile::read(written[0].clone().into_bytes()).file;
    let Decompiled::Done(hits) = decompile(&file, &listing, &|| false, &mut |_, _| {}) else { panic!() };
    (hits, [written.swap_remove(0), edited, written.swap_remove(0)])
}

/// Copy volumes gives the slider the clap's volume, and Silent puts a blank hitnormal beside the
/// clap: both belong on the slider's start, so Export must not refuse the difficulty.
#[test]
fn a_lone_custom_clap_lands_on_a_slider_start_of_another_volume() {
    let scratch = Scratch::new("export-clap-slider-start");
    let clap = lane(SampleSet::Soft, Hitsound::Clap);
    let (hits, [first, _, last]) = exported(&scratch, std::slice::from_ref(&clap));
    assert_eq!(first, last, "the start changes back to 70 %, and the slider with it");
    let start = &hits.moments()[0];
    assert_eq!((start.hits().cloned().collect::<Vec<_>>(), start.volume()), (vec![lane(SampleSet::Soft, Hitsound::Normal), clap], 70));
    assert_eq!(hits.bodies()[0].volume(), 70, "the slider follows its start, as for a hit with a hitnormal");
    assert_eq!(std::fs::read(scratch.path("soft-hitnormal5.wav")).unwrap(), dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV);
}

/// Two hitnormals become one file that plays at 100 %, and the slider still gets its 70 %. When
/// the start plays that file already, the slider keeps the volume the mapper gave it since.
#[test]
fn a_mix_on_a_slider_start_leaves_the_slider_at_the_hits_volume() {
    let scratch = Scratch::new("export-mix-slider-start");
    let (hits, [_, edited, last]) = exported(&scratch, &[lane(SampleSet::Soft, Hitsound::Normal), lane(SampleSet::Drum, Hitsound::Normal)]);
    assert_eq!(edited, last);
    let volumes: Vec<_> = hits.moments().iter().map(|m| (m.hits().count(), m.volume())).collect();
    assert_eq!((volumes, hits.bodies()[0].volume()), (vec![(1, 100), (1, 40)], 70));
}
