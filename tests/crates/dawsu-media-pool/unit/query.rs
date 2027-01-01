use super::*;

pub(crate) fn dated(rel: &str, mtime_ms: i128) -> MediaSampleEntry {
    MediaSampleEntry {
        title: None,
        rel_path: rel.into(),
        file_name: rel.rsplit(['/', '\\']).next().unwrap().into(),
        size_bytes: 0,
        mtime_ms,
        duration_ms: 0.0,
        sample_rate: 44_100,
        bit_depth: None,
        channels: 1,
        codec: crate::AudioCodec::Wav,
    }
}

#[test]
fn the_sample_search_knows_drum_names_folders_and_wildcards() {
    let entries = [
        dated("Studio/BD_R.wav", 0),
        dated("Studio/HH-Closed-Tip.wav", 0),
        dated("Studio/SD_Rim.wav", 0),
        dated("Other/kick.wav", 0),
        dated("Studio/shh.wav", 0),
    ];
    let search = |s: &str| {
        let q = MediaQuery { search: s.into(), ..Default::default() };
        matching_media_entries(&entries, &q, 0).map(|(i, _)| i).collect::<Vec<_>>()
    };
    assert_eq!(search("studio kick"), [0]);
    assert_eq!(search("studio hi-hat tip"), [1]);
    assert_eq!(search("snare rim"), [2]);
    assert_eq!(search("bd"), [0, 3]);
    assert_eq!(search("*kick*"), [3]);
    assert!(search("Studio/kick").is_empty());

    // In one folder.
    let entries = [dated("Kit/kick.wav", 0), dated("Kit/Sub/snare.wav", 0), dated("Kitchen/pan.wav", 0), dated("root.wav", 0), dated("kit/hat.wav", 0)];
    let names = |q: &MediaQuery| matching_media_entries(&entries, q, 0).map(|(_, e)| e.rel_path.clone()).collect::<Vec<_>>();
    let mut q = MediaQuery { folder: Some("Kit".into()), ..MediaQuery::default() };
    assert_eq!(names(&q), ["Kit/kick.wav", "Kit/Sub/snare.wav", "kit/hat.wav"], "a prefix of another folder name is not inside it");
    q.folder_only = true;
    assert_eq!(names(&q), ["Kit/kick.wav", "kit/hat.wav"]);
    q.folder = Some("/Kit/Sub/".into());
    assert_eq!(names(&q), ["Kit/Sub/snare.wav"], "slashes around the folder are ignored");
    q.folder = Some(String::new());
    assert_eq!(names(&q).len(), 5, "an empty folder is the whole place");
    assert_eq!(q.active_filter_count(), 0, "the folder is navigation, not a filter");
    assert!(in_folder("Ü-Pack\\ä.wav", "Ü-Pack", true), "backslashes and non-ASCII names");
    assert!(!in_folder("Ü", "Ü-Pack", false), "a shorter path never panics");

    // Wildcards.
    assert!(wildcard_match("*snare*", "snare_tight_04.wav"));
    assert!(wildcard_match("*SNARE*", "Acoustic_Snare.ogg"));
    assert!(!wildcard_match("*snare*", "kick_01.wav"));
    assert!(wildcard_match("kick_??.wav", "kick_04.wav"));
    assert!(!wildcard_match("kick_??.wav", "kick_4.wav"));
    assert!(wildcard_match("soft-*clap*", "soft-hitclap2.wav"));
    assert!(wildcard_match("snare", "tight_snare_04.wav"));
    // Adversarial repeated stars must finish in microseconds, never exponential.
    let pat = "*a*a*a*a*a*a*a*a*a*a*b";
    let cand = "a".repeat(200);
    assert!(!wildcard_match(pat, &cand));
}
