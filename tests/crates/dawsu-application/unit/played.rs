use super::*;

#[test]
fn a_sound_is_found_by_its_name_with_any_ending() {
    let names = ["SB/Boom.ogg".to_owned(), "soft-hitclap2.wav".to_owned(), "boom.txt".to_owned()];
    let map = "osu file format v14\n\n[Events]\nSample,1000,0,\"sb\\boom.wav\",80\nSample,1500,0,\"gone.wav\",80\n";
    let file = OsuFile::read(map.as_bytes().to_vec()).file;
    assert_eq!(played(&file, &names), BTreeSet::from(["SB/Boom.ogg".to_owned()]));
    assert_eq!(stem("a.b/soft-hitclap2"), "a.b/soft-hitclap2");
}

#[test]
fn taiko_and_mania_play_every_sound_with_an_index_or_name_they_use() {
    let names = ["other.wav", "soft-hitclap2.wav", "soft-hitclap3.wav", "sounds/Key.ogg", "taiko-drum-hitnormal2.wav"].map(str::to_owned);
    for mode in [1, 3] {
        let map = format!(
            "osu file format v14\n\n[General]\nMode: {mode}\n\n[TimingPoints]\n0,500,4,2,2,70,1,0\n\n[HitObjects]\n64,192,1000,1,0,0:0:0:0:sounds/key.wav\n"
        );
        let sounds = played(&OsuFile::read(map.into_bytes()).file, &names);
        assert_eq!(sounds, BTreeSet::from(["soft-hitclap2.wav", "sounds/Key.ogg", "taiko-drum-hitnormal2.wav"].map(str::to_owned)), "mode {mode}");
    }
}
