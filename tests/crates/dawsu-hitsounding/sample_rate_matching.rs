mod common;

use common::{dec, plan_hits, read};
use dawsu_hitsounding::copy::CopyOptions;
use dawsu_hitsounding::reanchor::Reanchor;
use dawsu_osu_format::OsuFile;

fn difficulty(setting: &str) -> OsuFile {
    read(
        format!("osu file format v14\r\n\r\n[General]\r\n{setting}\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:0:\r\n")
            .as_bytes(),
    )
}

#[test]
fn the_sample_speed_setting_is_kept_through_edits_and_changes_from_osu_but_not_copied() {
    // Only a real edit counts.
    for (setting, original) in [("", false), ("SamplesMatchPlaybackRate: 0", false), ("SamplesMatchPlaybackRate: 1", true)] {
        let saved = dec(&difficulty(setting));
        assert_eq!(saved.samples_match_playback_rate(), original);
        assert_eq!(saved.sample_rate_override(), None);
        let mut edited = saved.clone();
        edited.set_samples_match_playback_rate(!original);
        assert_ne!(saved, edited);
        assert_eq!(edited.samples_match_playback_rate(), !original);
        assert_eq!(edited.sample_rate_override(), Some(!original));
        edited.set_samples_match_playback_rate(original);
        assert_eq!(edited.sample_rate_override(), None);
        assert_eq!(edited, saved);
    }

    // An edit stays after osu! saved the map, and does not go to copy targets.
    let source = difficulty("");
    let mut edited = dec(&source);
    edited.set_samples_match_playback_rate(true);
    let incoming = difficulty("SamplesMatchPlaybackRate: 0");
    Reanchor::new(&dec(&incoming)).apply(&mut edited);
    assert_eq!(edited.sample_rate_override(), Some(true));
    let plan = plan_hits(&edited, &incoming, &difficulty(""), &[], &CopyOptions::default());
    assert!(!plan.expected_hitsounds.samples_match_playback_rate());
    assert_eq!(plan.expected_hitsounds.sample_rate_override(), None);
    assert_eq!(plan.file.general("SamplesMatchPlaybackRate"), None);

    // The edit is compared with what osu! saved.
    let mut hits = dec(&difficulty(""));
    hits.rebase_sample_rate(true, false);
    assert!(!hits.samples_match_playback_rate());
    assert_eq!(hits.sample_rate_override(), Some(false));
    hits.rebase_sample_rate(true, true);
    assert!(hits.samples_match_playback_rate());
    assert_eq!(hits.sample_rate_override(), None);
}
