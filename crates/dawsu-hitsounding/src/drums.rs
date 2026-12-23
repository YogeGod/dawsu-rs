//! Drum maps (hitsound domain design doc Responsibilities 17-20a, invariants 9 and 10; the
//! drum-map plan). Ported from the old app's `OsuHitsound.Lanes` at c81774e: `DrumMaps.cs`,
//! `DrumKitMapping.cs`, `GgdMapFile.cs`, `DrumRender.cs`, and the lane-to-note map and view rows of
//! `MainWindow.DrumVst.cs` and `ArrangeModel.DrumMaps.cs`. The module reads no file: it is given
//! a file's text and gives text back. A file that cannot be read is a refusal, an expected outcome
//! (ADR 0034 point 2), never a half-read map.

pub use crate::drums_cradle::{
    ArticulationFlags, CradleArticulation, CradleKit, CradleKitGroup, classify_articulation, parse_cradle_lua_text, parse_cradle_state_b64,
    parse_cradle_state_bytes,
};
pub use crate::drums_io::{base64_decode, base64_encode, read_dawsudrum, read_drm, write_dawsudrum};
pub use crate::drums_kind::{DrumKind, carry_row_colors, instrument_key};
pub use crate::drums_kits::{
    DRUM_FAMILY_SOUNDS, DrumFamily, GGD_HEADER, INSTRUMENT_KIT_PRESETS, default_osu_lanes, drum_family, general_midi_drum_name, general_midi_kit, ggd_invasion,
    ggd_kit, ggd_matt_garstka, ggd_p5, instrument_kit_by_name, match_instrument_kit,
};
pub use crate::drums_piece::{PieceError, clean_piece_name, same_piece};
pub use crate::drums_render::{RenderHit, drum_render_plan, render_keys};
use crate::model::{Lane, LaneSource};
use crate::rules::{read_sample_file_name, set_word, sound_word};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

// ---------------------------------------------------------------- the model (Responsibility 17)

/// One named drum map: a flat list of instrument rows, each assigned to one sample lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumMap {
    /// A GUID in its usual text form, as the old app writes it.
    pub id: String,
    pub name: String,
    /// In the order the drum-map view shows them. Several rows on one lane are aliases.
    pub rows: Vec<DrumRow>,
    /// Sample audio a portable map carries; only a `.dawsudrum` file holds any.
    pub audio: Vec<DrumAudio>,
}

/// One instrument row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumRow {
    pub id: String,
    /// The instrument's name; a display name only, never a lane's name.
    pub name: String,
    /// The lane it plays, as a lane key ([`lane_key`]); `None` is unassigned.
    pub lane: Option<String>,
    /// The drum-set sample slot the lane fills, as a lane key.
    pub slot: Option<String>,
    /// The instrument note it renders with (O-Note); `None` leaves the lane out of a render.
    pub midi_note: Option<u8>,
    /// Optional choke group (e.g. `Some(1)` = Choke Group A for Hi-Hat Closed/Pedal/Open).
    pub choke_group: Option<u8>,
    /// Optional MIDI input note (I-Note, `0..=127`); `None` follows `midi_note`.
    pub input_note: Option<u8>,
    /// Optional MIDI channel (`1..=16`); `None` displays GM drum channel `10`.
    pub midi_channel: Option<u8>,
    /// Fixed strike for taps, drawing and audition. None preserves legacy dynamics.
    pub strength: Option<u8>,
    /// Inclusive input velocity limits. None accepts all non-zero velocities.
    pub input_velocity: Option<[u8; 2]>,
    /// Optional per-row snap divisor (`1`, `2`, `3`, `4`, `6`, `8`, `12`, `16`, `32`); `None` follows map snap.
    pub snap_divisor: Option<u32>,
    /// Row-level mute state (synced with mapped osu! lanes when assigned).
    pub muted: bool,
    /// The kit piece whose sounds share one Drums lane ("Snare"); see [`crate::drums_piece`].
    pub piece: Option<String>,
    /// The instrument the row plays; new rows take [`DrumKind::from_name`].
    pub kind: DrumKind,
    /// The row's own color (`#rrggbb`); `None` shows the kind's standard color.
    pub color: Option<String>,
}

/// Supported per-row snap divisors in Drum Map Setup.
pub const VALID_SNAP_DIVISORS: &[u32] = &[1, 2, 3, 4, 6, 8, 12, 16, 32];

/// One sample's audio in a portable drum map, base64 in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumAudio {
    pub lane: String,
    pub slot: String,
    pub bytes: Vec<u8>,
}

/// A mapset's drum maps, shared by its difficulties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumMaps {
    pub maps: Vec<DrumMap>,
    /// The id of the map in use.
    pub active: Option<String>,
    /// Whether the drum-map view is on.
    pub enabled: bool,
}

/// Why a drum file or drum map was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrumFileRefusal {
    /// The text is over the limit for its kind of file.
    TooLarge { limit_bytes: usize },
    /// The text is not the kind of file expected: not JSON, not XML, or another format.
    NotThisFormat(String),
    /// The file reads, but its content breaks a rule the old app checks.
    Invalid(String),
}

impl fmt::Display for DrumFileRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DrumFileRefusal::TooLarge { limit_bytes } => write!(f, "the file is over {} MB", limit_bytes / (1024 * 1024)),
            DrumFileRefusal::NotThisFormat(why) | DrumFileRefusal::Invalid(why) => f.write_str(why),
        }
    }
}

fn invalid(why: impl Into<String>) -> DrumFileRefusal {
    DrumFileRefusal::Invalid(why.into())
}

const MAX_NAME_UTF16: usize = 128;
const MAX_ROWS: usize = 4096;
/// Most samples a `.dawsudrum` file may carry.
pub const MAX_AUDIO: usize = 512;
/// Largest single sample a `.dawsudrum` file may carry.
pub const MAX_AUDIO_BYTES: usize = 32 * 1024 * 1024;
/// Largest total of all samples a `.dawsudrum` file may carry.
pub const MAX_AUDIO_TOTAL: usize = 64 * 1024 * 1024;
const MAX_KEY_UTF16: usize = 1100;
const MAX_MAPS: usize = 64;
const MAX_MAPSET_ROWS: usize = 16384;
/// A portable `.dawsudrum` file's limit (old `DrumMapStore.Export`/`Import`).
pub const MAX_DAWSUDRUM_BYTES: usize = 96 * 1024 * 1024;
/// Default bundled osu! kit preset name used by Path 2 (`default_12`).
pub const DEFAULT_OSU_KIT_NAME: &str = "Default osu! kit (12 skin sounds)";

macro_rules! define_builtin_drum_maps {
    ($($name:literal),* $(,)?) => {
        /// The 11 built-in drum map presets bundled into every release (`(display_name, json)`).
        pub const BUILTIN_DRUM_MAPS: &[(&str, &str)] = &[
            $(($name, include_str!(concat!("../drum-map-presets/", $name, ".dawsudrum"))),)*
        ];

        /// The same 11 built-in drum maps as `(filename, json)` pairs (`drum-map-presets/README.md`).
        pub const BUILT_IN_DRUM_MAPS: &[(&str, &str)] = &[
            $((concat!($name, ".dawsudrum"), include_str!(concat!("../drum-map-presets/", $name, ".dawsudrum"))),)*
        ];
    };
}

define_builtin_drum_maps!(
    "Full kit, all 12 samples",
    "Default osu! kit (12 skin sounds)",
    "Drum kit, kick on drum-hitnormal",
    "Drum kit, kick on normal-hitnormal",
    "Kick and snare on claps",
    "Kick and snare on hitnormals",
    "Kick on drum-hitnormal",
    "Kick on normal-hitnormal",
    "Kick on whistle (older maps)",
    "Net0 hitsound kit",
    "Two kicks",
);

impl DrumMap {
    /// The old app's `DrumMapPreset.Validate`: a GUID id, a name of 1 to 128 UTF-16 units, at most
    /// 4096 rows and 512 audio entries, unique row ids, notes 0-127, keys of the four hitsounds
    /// inside the folder, and at most 32 MiB of audio each and 64 MiB in all.
    pub fn validate(&self) -> Result<(), DrumFileRefusal> {
        check_id(&self.id, "the drum map")?;
        check_name(&self.name, "the drum map")?;
        if self.rows.len() > MAX_ROWS || self.audio.len() > MAX_AUDIO {
            return Err(invalid("a drum map holds at most 4096 rows and 512 sample files"));
        }
        let mut ids = HashSet::new();
        for r in &self.rows {
            check_id(&r.id, &format!("row \"{}\"", r.name))?;
            check_name(&r.name, "a row")?;
            if !ids.insert(&r.id) {
                return Err(invalid(format!("row id {} is used twice", r.id)));
            }
            if r.midi_note.is_some_and(|n| n > 127) {
                return Err(invalid(format!("row \"{}\" has a MIDI note over 127", r.name)));
            }
            if r.input_note.is_some_and(|n| n > 127) {
                return Err(invalid(format!("row \"{}\" has an input MIDI note over 127", r.name)));
            }
            if r.midi_channel.is_some_and(|ch| !(1..=16).contains(&ch)) {
                return Err(invalid(format!("row \"{}\" has a MIDI channel outside 1-16", r.name)));
            }
            if r.strength.is_some_and(|v| !(1..=127).contains(&v)) || r.input_velocity.is_some_and(|[lo, hi]| lo == 0 || hi > 127 || lo > hi) {
                return Err(invalid(format!("Invalid MIDI strength or input range for {}.", r.name)));
            }
            if r.snap_divisor.is_some_and(|d| !VALID_SNAP_DIVISORS.contains(&d)) {
                return Err(invalid(format!("row \"{}\" has an unsupported snap divisor", r.name)));
            }
            if r.piece.as_deref().is_some_and(|p| clean_piece_name(p).as_deref() != Some(p)) {
                return Err(invalid(format!("row \"{}\" has a kit piece name that cannot be used", r.name)));
            }
            for key in [&r.lane, &r.slot].into_iter().flatten() {
                check_key(key)?;
            }
            if r.color.as_deref().is_some_and(|c| crate::colors::normalize_hex_color(c).as_deref() != Some(c)) {
                return Err(invalid(format!("row \"{}\" has a color that is not #rrggbb", r.name)));
            }
        }
        let mut lanes = HashSet::new();
        let mut total = 0usize;
        for a in &self.audio {
            check_key(&a.lane)?;
            check_key(&a.slot)?;
            if a.bytes.is_empty() || a.bytes.len() > MAX_AUDIO_BYTES {
                return Err(invalid(format!("the audio for {} is empty or over 32 MB", a.lane)));
            }
            if !lanes.insert(&a.lane) {
                return Err(invalid(format!("{} has audio twice", a.lane)));
            }
            total += a.bytes.len();
        }
        if total > MAX_AUDIO_TOTAL {
            return Err(invalid("a drum map holds at most 64 MB of audio"));
        }
        Ok(())
    }
}

impl DrumMaps {
    /// The old app's `DrumMapCollection.Validate`: at most 64 maps and 16,384 rows in all, unique
    /// map ids, the active id naming a map, and every map valid.
    pub fn validate(&self) -> Result<(), DrumFileRefusal> {
        if self.maps.len() > MAX_MAPS || self.maps.iter().map(|m| m.rows.len()).sum::<usize>() > MAX_MAPSET_ROWS {
            return Err(invalid("a mapset holds at most 64 drum maps and 16,384 rows"));
        }
        let mut ids = HashSet::new();
        if !self.maps.iter().all(|m| ids.insert(&m.id)) {
            return Err(invalid("a drum map id is used twice"));
        }
        if self.active.as_ref().is_some_and(|a| !ids.contains(a)) {
            return Err(invalid("the active drum map is not in the mapset"));
        }
        self.maps.iter().try_for_each(DrumMap::validate)
    }
}

pub(crate) fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Validates a non-nil 8-4-4-4-12 GUID string.
pub fn is_valid_guid(id: &str) -> bool {
    check_id(id, "id").is_ok()
}

/// Validates a drum map or row display name (1..=128 UTF-16 units, non-blank).
pub fn is_valid_drum_name(name: &str) -> bool {
    check_name(name, "name").is_ok()
}

/// A name the old app accepts: not blank and at most 128 UTF-16 units (.NET's string length).
fn check_name(name: &str, what: &str) -> Result<(), DrumFileRefusal> {
    if name.trim().is_empty() || utf16_len(name) > MAX_NAME_UTF16 {
        return Err(invalid(format!("{what} needs a name of 1 to 128 characters")));
    }
    Ok(())
}

/// A GUID in its usual 8-4-4-4-12 text form and not the nil GUID: the form System.Text.Json reads.
pub(crate) fn check_id(id: &str, what: &str) -> Result<(), DrumFileRefusal> {
    let groups: Vec<&str> = id.split('-').collect();
    let shape = groups.len() == 5 && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
    if !shape || id.bytes().all(|b| b == b'0' || b == b'-') {
        return Err(invalid(format!("{what} has an id that is not a GUID")));
    }
    Ok(())
}

// ---------------------------------------------------------------- lane keys

/// The old app's text for a lane, `Source|Name`, which drum-map rows store: `Skin|drum-hitnormal`
/// for a skin sound, `BeatmapFile|drum-hitclap2.wav` for a file in the folder. A lane whose file
/// is missing from the folder keeps the key the old app gave it: a named file stays
/// `BeatmapFile|<name>`. A numbered file that is missing is a lane of its own here (Responsibility
/// 3), which the old app folded into the skin's sound; it gets `Skin|<set>-<sound><index>`, which
/// no old row names (an assumption of the drum-map plan).
pub fn lane_key(lane: &Lane) -> String {
    match (&lane.source, &lane.identity) {
        (LaneSource::File(name), _) | (LaneSource::Skin, SampleIdentity::File(name)) => format!("BeatmapFile|{name}"),
        (LaneSource::Skin, SampleIdentity::Standard { set, sound, index }) => match index.get() {
            0 => format!("Skin|{}-{}", set_word(*set), sound_word(*sound)),
            n => format!("Skin|{}-{}{n}", set_word(*set), sound_word(*sound)),
        },
    }
}

/// The lane a drum-map row's key names, as an index into `lanes`: the lane with that key, or else,
/// for a key naming a file in the folder, the lane of the file osu! plays for that sample when the
/// named file is not there. osu! looks a sample's name up in any case, with `/` or `\`
/// (`find_case_insensitive`), as it is and then with `.wav`, `.mp3` and `.ogg` added, in that
/// order (R12, `rules::beatmap_file`). So a row written for `soft-hitclap.wav` finds a pack saved
/// as `Soft-HitClap.ogg`, and in a folder with `kick.mp3` and `kick.ogg` a row for `kick.wav`
/// finds `kick.mp3`. A sample whose file is missing plays the skin's sound, so only its own key
/// names its lane. `None` when no lane matches.
pub fn lane_for_key(key: &str, lanes: &[Lane]) -> Option<usize> {
    LaneKeys::new(lanes).find(key)
}

/// The lanes' keys and the names of their folder files, ready for many lookups.
struct LaneKeys {
    keys: Vec<String>,
    files: Vec<Option<String>>,
}

impl LaneKeys {
    fn new(lanes: &[Lane]) -> Self {
        let file = |lane: &Lane| match &lane.source {
            LaneSource::File(name) => Some(folder_name(name)),
            LaneSource::Skin => None,
        };
        Self { keys: lanes.iter().map(lane_key).collect(), files: lanes.iter().map(file).collect() }
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.keys.iter().position(|k| k == key).or_else(|| {
            let name = folder_name(key.strip_prefix("BeatmapFile|").or_else(|| numbered_file(key))?);
            let sample = [".wav", ".mp3", ".ogg"].iter().find_map(|ending| name.strip_suffix(ending)).unwrap_or(&name);
            // R12: the sample's name as it is, then with each ending, as `rules::beatmap_file` tries them.
            ["", ".wav", ".mp3", ".ogg"].iter().find_map(|ending| {
                let wanted = format!("{sample}{ending}");
                self.files.iter().position(|f| f.as_deref() == Some(wanted.as_str()))
            })
        })
    }
}

/// The file of a numbered sample whose key was made while the file was missing: `soft-hitclap2` for
/// `Skin|soft-hitclap2`, and `soft-hitclap` for index 1, whose file has no number. The row keeps
/// its lane when the file arrives. The skin's own sound (`Skin|soft-hitclap`) never names a file.
fn numbered_file(key: &str) -> Option<&str> {
    let name = key.strip_prefix("Skin|").filter(|name| name.ends_with(|c: char| c.is_ascii_digit()))?;
    let is_sample = |name: &str| read_sample_file_name(&format!("{name}.wav")).is_some();
    if is_sample(name) { Some(name) } else { name.strip_suffix('1').filter(|name| is_sample(name)) }
}

/// A file name as the folder lookup reads it (`find_case_insensitive`): in lower case, with `/`
/// for `\`.
fn folder_name(name: &str) -> String {
    name.replace('\\', "/").to_lowercase()
}

/// The old app's `ValidKey`: a known source other than a storyboard file, a name inside the folder
/// (`check_map_path`, which follows the old `MapFolder.IsInside`), and, when the name is a sample's
/// name, one of the four hitsounds.
fn check_key(key: &str) -> Result<(), DrumFileRefusal> {
    let bad = || Err(invalid(format!("\"{key}\" is not a lane dawsu! can assign")));
    if utf16_len(key) > MAX_KEY_UTF16 {
        return bad();
    }
    let Some((source, name)) = key.split_once('|') else { return bad() };
    // A skin sound's name has no extension; read it as its file would be named.
    let sample = match source {
        "Skin" => read_sample_file_name(&format!("{name}.wav")),
        "BeatmapFile" => read_sample_file_name(name),
        _ => return bad(),
    };
    if dawsu_osu_format::check_map_path(name).is_err() {
        return bad();
    }
    match sample {
        Some(SampleIdentity::Standard { sound: Sound::Slider(_), .. }) => bad(),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------- the .dawsudrum file (Responsibility 18)

/// The General MIDI note an instrument name starts with (old `DrumMapMidi.DefaultNote`); a row in
/// an old file with no note field gets it.
pub fn default_note(name: &str) -> Option<u8> {
    Some(match name {
        "Kick" => 36,
        "Snare" | "Ghost Notes" => 38,
        "T1" => 50,
        "T2" => 48,
        "T3" => 45,
        "T4" => 41,
        "Tight Tip" | "Tight Edge" | "Closed Tip" | "Closed Edge" => 42,
        "Hi-Hat Open 1" | "Hi-Hat Open 2" | "Hi-Hat Open 3" => 46,
        "Ride Bell" => 53,
        "Bow Ride (Low)" => 51,
        "Bow Ride (High)" | "Ride Crash" => 59,
        "Right Crash" => 49,
        "Left Crash" => 57,
        "China" | "Stack" => 52,
        "Mini Stack Left" | "Mini Stack Right" | "Splash" => 55,
        _ => return None,
    })
}

/// The old app's two starter kits, every lane unassigned; the first is active and the view is off.
pub fn default_drum_maps(new_id: &mut dyn FnMut() -> String) -> DrumMaps {
    const EXPANDED: [&str; 25] = [
        "Kick",
        "Snare",
        "Ghost Notes",
        "T1",
        "T2",
        "T3",
        "T4",
        "Tight Tip",
        "Tight Edge",
        "Closed Tip",
        "Closed Edge",
        "Hi-Hat Open 1",
        "Hi-Hat Open 2",
        "Hi-Hat Open 3",
        "Ride Bell",
        "Bow Ride (Low)",
        "Bow Ride (High)",
        "Right Crash",
        "Left Crash",
        "Ride Crash",
        "China",
        "Stack",
        "Mini Stack Left",
        "Mini Stack Right",
        "Splash",
    ];
    const SIMPLE: [&str; 18] = [
        "Kick",
        "Snare",
        "T1",
        "T2",
        "T3",
        "T4",
        "Tight Tip",
        "Tight Edge",
        "Closed Tip",
        "Closed Edge",
        "Hi-Hat Open 1",
        "Hi-Hat Open 2",
        "Hi-Hat Open 3",
        "Ride Bell",
        "Right Crash",
        "Left Crash",
        "Ride Crash",
        "China",
    ];
    let mut make = |name: &str, names: &[&str]| DrumMap {
        id: new_id(),
        name: name.into(),
        rows: names
            .iter()
            .map(|n| DrumRow {
                id: new_id(),
                name: (*n).into(),
                lane: None,
                slot: None,
                midi_note: default_note(n),
                choke_group: None,
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                piece: None,
                kind: DrumKind::from_name(n),
                color: None,
            })
            .collect(),
        audio: Vec::new(),
    };
    let maps = vec![make("Yoge Expanded Kit", &EXPANDED), make("Yoge Simple Kit", &SIMPLE)];
    DrumMaps { active: Some(maps[0].id.clone()), maps, enabled: false }
}

/// The built-in drum maps ([`BUILT_IN_DRUM_MAPS`]), read, in that order.
pub fn built_in_drum_maps() -> Vec<DrumMap> {
    BUILT_IN_DRUM_MAPS.iter().map(|(file, text)| read_dawsudrum(text).unwrap_or_else(|e| panic!("the built-in drum map {file}: {e}"))).collect()
}

// ---------------------------------------------------------------- rows from a kit (Responsibility 19)

/// One articulation as a drum instrument lists it: its group ("SNARE"), its item ("Flam",
/// "Rack Tom 1: Hit") and its note, `None` when the instrument leaves it unmapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Articulation {
    pub group: String,
    pub item: String,
    pub note: Option<u8>,
}

/// An instrument row made from a kit: the row's name, its note and the osu! hitsound it goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitRow {
    pub name: String,
    pub note: u8,
    pub sound: Hitsound,
}

/// Articulations from the names an instrument reports for its notes, in note order; notes
/// outside 0-127 and blank names are left out.
pub fn kit_from_note_names(names: &BTreeMap<i32, String>) -> Vec<Articulation> {
    names
        .iter()
        .filter(|(n, name)| (0..=127).contains(*n) && !name.trim().is_empty())
        .map(|(n, name)| Articulation { group: String::new(), item: name.trim().into(), note: Some(*n as u8) })
        .collect()
}

pub fn is_choke(a: &Articulation) -> bool {
    a.item.to_lowercase().contains("choke")
}

/// The row's name: "Hit" alone is its group ("Kick"), "Choke" alone is "China Choke", "Rack Tom
/// 1: Hit" is "Rack Tom 1", "Main Crash L: Choke" is "Main Crash L Choke", and any other
/// articulation keeps its own name ("Flam").
pub fn label(a: &Articulation) -> String {
    let item = a.item.trim();
    if item.eq_ignore_ascii_case("hit") {
        return title(&a.group);
    }
    if item.eq_ignore_ascii_case("choke") {
        return format!("{} Choke", title(&a.group)).trim().to_string();
    }
    if let Some(colon) = item.rfind(':').filter(|&c| c > 0) {
        let (head, tail) = (item[..colon].trim(), item[colon + 1..].trim());
        return if tail.eq_ignore_ascii_case("hit") { head.to_string() } else { format!("{head} {tail}") };
    }
    item.to_string()
}

/// The hitsound an instrument goes to, as hitsounders usually map a kit: kick and toms on
/// hitnormal, the snare and its articulations on hitclap, hats and ride on hitwhistle, crashes,
/// splashes, china and stack on hitfinish.
pub fn kit_sound(a: &Articulation) -> Hitsound {
    let text = format!("{} {}", a.group, a.item).to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["crash", "splash", "china", "stack", "cymbal"]) {
        Hitsound::Finish
    } else if has(&["hat", "ride", "bell", "tip", "edge", "open", "pedal", "cc"]) {
        Hitsound::Whistle
    } else if has(&["snare", "flam", "ruff", "rim", "sidestick", "side stick", "wires", "stick", "clap", "aux"]) {
        Hitsound::Clap
    } else {
        Hitsound::Normal
    }
}

/// The rows to make, in the kit's order: mapped notes only, chokes only when asked for, one row
/// per name (a repeated name gets its group in front, or is left out).
pub fn kit_rows(kit: &[Articulation], include_chokes: bool) -> Vec<KitRow> {
    let mut rows = Vec::new();
    let mut names = HashSet::new();
    for a in kit {
        let Some(note) = a.note.filter(|n| *n <= 127) else { continue };
        if !include_chokes && is_choke(a) {
            continue;
        }
        let mut name = label(a);
        if name.is_empty() || utf16_len(&name) > MAX_NAME_UTF16 {
            continue;
        }
        if !names.insert(name.to_lowercase()) {
            if a.group.is_empty() {
                continue;
            }
            name = format!("{} {name}", title(&a.group));
            if !names.insert(name.to_lowercase()) {
                continue;
            }
        }
        rows.push(KitRow { name, note, sound: kit_sound(a) });
    }
    rows
}

/// The kit row an existing drum-map row stands for: the same name; else the starter names' usual
/// kit names (T1, Right Crash, Ghost Notes...); else the same words in any order, ignoring
/// "hi-hat" (Tight Tip and Tip Tight, Hi-Hat Open 1 and Open 1). `None` when the kit has nothing.
pub fn match_row<'a>(row_name: &str, kit: &'a [KitRow]) -> Option<&'a KitRow> {
    let named = |name: &str| kit.iter().find(|k| k.name.to_lowercase() == name.to_lowercase());
    let row = row_name.trim();
    if let Some(k) = named(row) {
        return Some(k);
    }
    let aliases: &[&str] = match row.to_lowercase().as_str() {
        "kick" => &["Kick", "Kick R", "Bass Drum"],
        "ghost notes" => &["Snare"],
        "t1" => &["Rack Tom 1", "Tom 1", "High Tom"],
        "t2" => &["Rack Tom 2", "Tom 2", "Mid Tom"],
        "t3" => &["Floor Tom 1", "Tom 3", "Low Tom"],
        "t4" => &["Floor Tom 2", "Tom 4", "Floor Tom"],
        "ride bell" => &["Bell", "Ride Bell"],
        "bow ride (low)" | "bow ride (high)" => &["Ride", "Ride Bow"],
        "right crash" => &["Main Crash R", "Crash R", "Crash 2"],
        "left crash" => &["Main Crash L", "Crash L", "Crash 1"],
        "splash" => &["Splash L", "Splash C", "Splash"],
        "mini stack left" | "mini stack right" => &["Stack"],
        _ => &[],
    };
    if let Some(k) = aliases.iter().find_map(|a| named(a)) {
        return Some(k);
    }
    let words = words(row_name);
    if words.is_empty() {
        return None;
    }
    kit.iter().find(|k| self::words(&k.name) == words)
}

fn words(name: &str) -> HashSet<String> {
    name.to_lowercase()
        .replace("hi-hat", " ")
        .replace("hihat", " ")
        .split([' ', '-', '(', ')'])
        .filter(|w| !w.is_empty() && *w != "hat" && *w != "hats")
        .map(String::from)
        .collect()
}

fn title(group: &str) -> String {
    group
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match (c.next(), w.chars().count()) {
                (Some(first), n) if n > 1 => first.to_uppercase().chain(c.as_str().to_lowercase().chars()).collect::<String>(),
                _ => w.to_uppercase(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_hihat_row(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("hat")
        || lower.contains("pedal")
        || lower.contains("tip tight")
        || lower.contains("edge tight")
        || lower.contains("tip closed")
        || lower.contains("edge closed")
        || lower.starts_with("open ")
        || lower == "hh"
        || lower == "chh"
        || lower == "ohh"
}

fn is_tom_row(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "tom" || w == "toms") && !lower.contains("choke") && !lower.contains("rim")
}

/// Builds a validated `DrumMap` from a kit's articulations (from VST3 note names, `.nka`, or a
/// bundled instrument preset), numbering toms sequentially (`Tom 1`..`Tom N`) and assigning
/// Hi-Hat Choke Group A (`Some(1)`) automatically.
pub fn drum_map_from_kit(name: &str, kit: &[Articulation], include_chokes: bool, new_id: &mut dyn FnMut() -> String) -> DrumMap {
    let map_name = {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            "Instrument kit".to_string()
        } else {
            let mut out = String::new();
            let mut units = 0usize;
            for ch in trimmed.chars() {
                let len = ch.len_utf16();
                if units + len > MAX_NAME_UTF16 {
                    break;
                }
                out.push(ch);
                units += len;
            }
            out
        }
    };
    let mut tom_num = 0usize;
    let rows = kit_rows(kit, include_chokes)
        .into_iter()
        .take(MAX_ROWS)
        .map(|row| {
            let display_name = if is_tom_row(&row.name) {
                tom_num += 1;
                format!("Tom {tom_num}")
            } else {
                row.name
            };
            DrumRow {
                id: new_id(),
                kind: DrumKind::from_name(&display_name),
                color: None,
                choke_group: is_hihat_row(&display_name).then_some(1),
                name: display_name,
                lane: None,
                slot: None,
                midi_note: Some(row.note),
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                piece: None,
            }
        })
        .collect();
    DrumMap { id: new_id(), name: map_name, rows, audio: Vec::new() }
}
// ---------------------------------------------------------------- the view rows (invariant 9)

/// One row of the drum-map view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrumViewRow<'a> {
    /// A drum-map row and the lane it plays, shown under the row's name.
    Instrument { row: &'a DrumRow, lane: &'a Lane },
    /// A row whose lane is not among the lanes: shown, and no lane is made for it.
    Unassigned(&'a DrumRow),
    /// A lane no row names, after the rows, so no sample or hit is ever out of reach.
    Other(&'a Lane),
}

/// The drum-map view's rows for `lanes`: every row of the map in its order, then every lane no
/// row names, in the lanes' own order. A row names its lane as [`lane_for_key`] finds it. Applying
/// a drum map never adds, removes or renames a lane (invariant 9): the view's lanes are exactly
/// `lanes`, and turning the map off (`None`) shows the lanes as they are. A lane several rows name
/// (an alias) is listed here once per row; the editor's view (`apps/tauri/src/drum_view.rs`)
/// shows it once, at the first such row, under the joined names ("Kick / Subkick") (Yoge,
/// 2026-11-19).
pub fn drum_rows<'a>(map: Option<&'a DrumMap>, lanes: &'a [Lane]) -> Vec<DrumViewRow<'a>> {
    let keys = LaneKeys::new(lanes);
    let find = |key: &Option<String>| key.as_deref().and_then(|k| keys.find(k));
    let rows = map.map_or(&[][..], |m| &m.rows);
    let mut named = vec![false; lanes.len()];
    let mut out: Vec<DrumViewRow<'a>> = rows
        .iter()
        .map(|row| match find(&row.lane) {
            Some(i) => {
                named[i] = true;
                DrumViewRow::Instrument { row, lane: &lanes[i] }
            }
            None => DrumViewRow::Unassigned(row),
        })
        .collect();
    out.extend(lanes.iter().zip(named).filter(|(_, n)| !n).map(|(l, _)| DrumViewRow::Other(l)));
    out
}

// ---------------------------------------------------------------- the render plan (Responsibility 20)

/// The instrument note each lane renders with: a skin lane's sound starts on its General MIDI
/// note (hitnormal 36, hitclap 38, hitwhistle 42, hitfinish 49), then the map's rows override
/// it; the first row on a lane wins, so aliases play one sound, and a row with no note takes its
/// lane out of the render (old `MainWindow.DrumVstNotes`). A row names its lane as
/// [`lane_for_key`] finds it.
pub fn render_notes(map: Option<&DrumMap>, lanes: &[Lane]) -> BTreeMap<SampleIdentity, u8> {
    let mut notes = BTreeMap::new();
    for lane in lanes {
        if let (LaneSource::Skin, SampleIdentity::Standard { sound: Sound::Hit(h), .. }) = (&lane.source, &lane.identity) {
            let note = match h {
                Hitsound::Normal => 36,
                Hitsound::Clap => 38,
                Hitsound::Whistle => 42,
                Hitsound::Finish => 49,
            };
            notes.insert(lane.identity.clone(), note);
        }
    }
    let keys = LaneKeys::new(lanes);
    let mut assigned = HashSet::new();
    for row in map.map_or(&[][..], |m| &m.rows) {
        let Some(i) = row.lane.as_deref().and_then(|k| keys.find(k)) else { continue };
        if !assigned.insert(i) {
            continue;
        }
        match row.midi_note {
            Some(n) => notes.insert(lanes[i].identity.clone(), n),
            None => notes.remove(&lanes[i].identity),
        };
    }
    notes
}
