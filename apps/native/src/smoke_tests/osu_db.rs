//! A small osu!.db (format 20211103, osu! mode stars only) for tests and pictures of the song list.

/// One difficulty in osu!.db.
pub(crate) struct DbMap<'a> {
    pub(crate) artist: &'a str,
    pub(crate) title: &'a str,
    pub(crate) creator: &'a str,
    pub(crate) version: &'a str,
    pub(crate) folder: &'a str,
    /// The .osu file's name.
    pub(crate) file: &'a str,
    pub(crate) stars: f64,
    /// 0 when osu! does not know it.
    pub(crate) bpm: f64,
    pub(crate) length_ms: i32,
}

impl Default for DbMap<'_> {
    fn default() -> Self {
        Self { artist: "Artist", title: "Song", creator: "m", version: "diff", folder: "", file: "", stars: 0.0, bpm: 0.0, length_ms: 0 }
    }
}

pub(crate) fn osu_db(maps: &[DbMap<'_>]) -> Vec<u8> {
    fn string(out: &mut Vec<u8>, s: &str) {
        out.push(0x0b);
        out.push(u8::try_from(s.len()).expect("short test string"));
        out.extend_from_slice(s.as_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(&20211103i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes()); // folder count
    out.push(1); // account unlocked
    out.extend_from_slice(&0i64.to_le_bytes()); // unlock date
    string(&mut out, "player");
    out.extend_from_slice(&i32::try_from(maps.len()).unwrap().to_le_bytes());
    for (i, map) in maps.iter().enumerate() {
        for s in [map.artist, map.artist, map.title, map.title, map.creator, map.version, "audio.mp3", "md5", map.file] {
            string(&mut out, s);
        }
        out.push(0); // ranked status
        out.extend_from_slice(&[0u8; 6]); // circle, slider, spinner counts
        out.extend_from_slice(&0i64.to_le_bytes()); // last modified
        out.extend_from_slice(&[0u8; 16]); // AR, CS, HP, OD (f32)
        out.extend_from_slice(&1.4f64.to_le_bytes()); // slider velocity
        out.extend_from_slice(&1i32.to_le_bytes()); // osu! mode: one (mods, stars) pair
        out.push(0x08);
        out.extend_from_slice(&0i32.to_le_bytes());
        out.push(0x0d);
        out.extend_from_slice(&map.stars.to_le_bytes());
        out.extend_from_slice(&[0u8; 12]); // taiko, catch, mania: no stars
        out.extend_from_slice(&(map.length_ms / 1000).to_le_bytes()); // drain, in seconds
        out.extend_from_slice(&map.length_ms.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // preview
        out.extend_from_slice(&1i32.to_le_bytes()); // one timing point: ms per beat, start, red
        out.extend_from_slice(&(if map.bpm > 0.0 { 60_000.0 / map.bpm } else { 0.0 }).to_le_bytes());
        out.extend_from_slice(&0f64.to_le_bytes());
        out.push(u8::from(map.bpm > 0.0));
        out.extend_from_slice(&(100 + i32::try_from(i).unwrap()).to_le_bytes()); // beatmap id
        out.extend_from_slice(&1i32.to_le_bytes()); // set id
        out.extend_from_slice(&0i32.to_le_bytes()); // thread id
        out.extend_from_slice(&[9u8; 4]); // grades
        out.extend_from_slice(&[0u8; 6]); // local offset, stack leniency
        out.push(0); // mode
        string(&mut out, "source");
        string(&mut out, "tags");
        out.extend_from_slice(&0i16.to_le_bytes()); // online offset
        out.push(0x00); // title font
        out.push(1); // unplayed
        out.extend_from_slice(&0i64.to_le_bytes()); // last played
        out.push(0); // osz2
        string(&mut out, map.folder);
        out.extend_from_slice(&[0u8; 18]);
    }
    out
}
