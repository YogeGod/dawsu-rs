use dawsu_editor::tempo::SnapMode;
use dawsu_foundation::{SampleIdentity, SampleSet};
use dawsu_foundation::{
    digest::sha256_hex,
    safe_write::{self, BackupPolicy, WriteOutcome},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub(crate) mod choke;
mod ownership;
mod source_backup;

pub(crate) use ownership::{HsCircleOwnership, circle_points, circles_by_time};

const VERSION: u32 = 1;
const SOURCE_MOMENTS_VERSION: u32 = 2;
/// The drums picked for Silent hitnormals: an older build would drop them with its next save.
const SILENT_ROWS_VERSION: u32 = 3;
const CHOKE_RULES_VERSION: u32 = 4;

fn file_version(settings: &SessionSettings) -> u32 {
    if settings.has_stop_rules() {
        return CHOKE_RULES_VERSION;
    }
    if settings.silent_rows.is_some() {
        return SILENT_ROWS_VERSION;
    }
    if settings.gain_recovery.as_ref().is_some_and(|r| r.has_collisions()) { SOURCE_MOMENTS_VERSION } else { VERSION }
}
const MAX_PROJECT_BYTES: u64 = 192 * 1024 * 1024;
const MAX_LEGACY_BYTES: u64 = 192 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HsStarterMode {
    CustomOnly,
    Default12,
    Vst3Kit,
}

impl HsStarterMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CustomOnly => "custom_only",
            Self::Default12 => "default_12",
            Self::Vst3Kit => "vst3_kit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedSnapMode {
    Grid,
    GridRelative,
    Objects,
}

impl From<SnapMode> for SavedSnapMode {
    fn from(mode: SnapMode) -> Self {
        match mode {
            SnapMode::Grid => Self::Grid,
            SnapMode::GridRelative => Self::GridRelative,
            SnapMode::Objects => Self::Objects,
        }
    }
}

impl From<SavedSnapMode> for SnapMode {
    fn from(mode: SavedSnapMode) -> Self {
        match mode {
            SavedSnapMode::Grid => Self::Grid,
            SavedSnapMode::GridRelative => Self::GridRelative,
            SavedSnapMode::Objects => Self::Objects,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SessionSettings {
    #[serde(default, with = "choke", skip_serializing_if = "BTreeMap::is_empty")]
    pub choke_rules: dawsu_hitsounding::choke::Rules,
    pub song_offset: f64,
    /// `Some(true)` once saved by a build after the retired `-22.0` default (older projects with
    /// it get [`crate::DEFAULT_SONG_OFFSET_MS`] on load; later `-22.0` values persist).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_offset_v2: Option<bool>,
    /// `Some(true)` once saved by a build after the retired 0 ms default, which moves to
    /// [`crate::DEFAULT_SONG_OFFSET_MS`] the same way; a 0 ms chosen later persists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_offset_v3: Option<bool>,
    pub locator_left: f64,
    pub locator_right: Option<f64>,
    pub cycle: bool,
    pub zoom: Option<f64>,
    pub row_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_tool: Option<String>,
    pub view_start: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bookmarks: Option<Vec<ProjectBookmark>>,
    pub unanchored: Option<Vec<ProjectHit>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lane_layout: Option<LaneLayout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lane_slots: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_lanes: Option<BTreeSet<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hs_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_mode: Option<HsStarterMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap_mode: Option<SavedSnapMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hs_circle_ownership: Option<HsCircleOwnership>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gain_recovery: Option<super::gain_recovery::Recovery>,
    /// The moments the last Save left out of the `.osu` (F052). Older builds ignore the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unwritten: Option<super::unwritten::Unwritten>,
    /// The sound set links of the last Save. Older builds ignore the field: the links are lost, the hits stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound_sets: Option<super::sound_sets::Links>,
    /// The pending files the last Save left out of the mapset that its hits still play (mix
    /// sources, left-out moments, loose hits). Older builds ignore the field: those lanes play the
    /// skin's sound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_samples: Option<Vec<super::pending::PendingSample>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_signatures: Option<Vec<super::EditorTimeSignature>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_settings: Option<super::ExportSettings>,
    /// What the Export window last chose for this map. Older builds ignore the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_choices: Option<super::ExportChoices>,
    /// Per-map Drum VST3 instrument selection, toggle, and saved preset state. Older builds ignore it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drum_vst: Option<DrumVstSession>,
    /// Per-diff active Drum Map serialized as `.dawsudrum` JSON (no embedded audio). Older builds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_map_json: Option<String>,
    /// Per-diff Drums view toggle state paired with `drum_map_json`. Older builds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_view_enabled: Option<bool>,
    /// The drums picked for Silent hitnormals. Older builds do not open a session that has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silent_rows: Option<super::silent_rows::SavedSilentRows>,
    /// Per-map mixer strip VST3 insert chains, A/B states, and wet/dry settings. Older builds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixer_fx: Option<super::mixer_fx::MixerFxSession>,
    /// Optional drum stem audio path for instant Song <-> Stem monitoring. Older builds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_stem_path: Option<String>,
    /// Persistent map of mix content SHA-256 hex -> assigned custom index so re-exports keep custom
    /// indices stable across sessions. Older builds ignore the field.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub export_index_schema: BTreeMap<String, u32>,
    /// Explicit per-hit event color overrides (`#rrggbb`). Older builds ignore the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_colors: Option<Vec<ProjectHitColor>>,
    /// The Song row's vertical waveform zoom (0.25x to 8x). Older builds ignore the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave_gain: Option<f32>,
    /// Per-lane Mixer fader gains (`project::lane_key` -> linear gain in `0.0..=2.0`, omitting unity `1.0`). Older builds ignore the field.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lane_gains: BTreeMap<String, f32>,
    /// Lowercased filenames in `pending_samples` that intentionally overwrite an existing slot file in place on Save.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pending_overwrites: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ProjectHitColor {
    pub time: f64,
    pub lane: String,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moment_ordinal: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrumVstSession {
    pub plugin_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_uid: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_b64: Option<String>,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            choke_rules: Default::default(),
            song_offset: crate::DEFAULT_SONG_OFFSET_MS,
            song_offset_v2: None,
            song_offset_v3: None,
            locator_left: 0.0,
            locator_right: None,
            cycle: false,
            zoom: None,
            row_height: None,
            active_slot: None,
            active_tool: None,
            view_start: 0.0,
            bookmarks: None,
            unanchored: None,
            lane_layout: None,
            lane_slots: None,
            hidden_lanes: None,
            hs_mode: None,
            starter_mode: None,
            snap_mode: None,
            hs_circle_ownership: None,
            gain_recovery: None,
            unwritten: None,
            sound_sets: None,
            pending_samples: None,
            time_signatures: None,
            export_settings: None,
            export_choices: None,
            drum_vst: None,
            drum_map_json: None,
            drum_view_enabled: None,
            silent_rows: None,
            mixer_fx: None,
            drum_stem_path: None,
            export_index_schema: BTreeMap::new(),
            hit_colors: None,
            wave_gain: None,
            lane_gains: BTreeMap::new(),
            pending_overwrites: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaneLayout {
    pub folder_order: Vec<String>,
    pub collapsed_folders: BTreeSet<String>,
    pub collapsed_families: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lane_colours: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub folder_colours: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lane_names: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lane_order: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain_list: bool,
}

/// A folded drum piece among [`LaneLayout::collapsed_families`]: this, then its name in lower case.
pub(crate) const PIECE_FOLD_PREFIX: &str = "drum:";

const SAMPLE_FOLDERS: [&str; 3] = ["normal", "soft", "drum"];

impl LaneLayout {
    pub(crate) fn normalise(&mut self) {
        self.lane_colours.retain(|key, colour| {
            lane_identity(key).is_some() && colour.len() == 7 && colour.starts_with('#') && colour.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        });
        self.folder_colours.retain(|group, colour| {
            SAMPLE_FOLDERS.contains(&group.as_str()) && colour.len() == 7 && colour.starts_with('#') && colour.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        });
        self.lane_names = std::mem::take(&mut self.lane_names)
            .into_iter()
            .filter_map(|(key, name)| {
                let lane = lane_identity(&key)?;
                let name = name.trim();
                (!name.is_empty() && name.chars().count() <= 120 && !name.chars().any(char::is_control) && name != super::lane_name(&lane))
                    .then(|| (lane_key(&lane), name.to_owned()))
            })
            .collect();
        let mut ordered = BTreeSet::new();
        self.lane_order = self
            .lane_order
            .iter()
            .filter_map(|key| {
                let key = lane_key(&lane_identity(key)?);
                ordered.insert(key.clone()).then_some(key)
            })
            .collect();
        let mut seen = BTreeSet::new();
        self.folder_order.retain(|group| SAMPLE_FOLDERS.contains(&group.as_str()) && seen.insert(group.clone()));
        self.folder_order.extend(SAMPLE_FOLDERS.into_iter().filter(|group| !seen.contains(*group)).map(str::to_string));
        // "other" is the timeline's "Other lanes in this map" group.
        self.collapsed_folders.retain(|group| SAMPLE_FOLDERS.contains(&group.as_str()) || group == "other");
        let family = |family: &String| match family.strip_prefix(PIECE_FOLD_PREFIX) {
            Some(piece) => dawsu_hitsounding::drums::clean_piece_name(piece).map(|_| family.to_lowercase()),
            None => lane_identity(&format!("Skin|{family}")).map(|lane| super::lane_name(&lane)),
        };
        self.collapsed_families = self.collapsed_families.iter().filter_map(family).collect();
    }
}

pub fn lane_key(lane: &SampleIdentity) -> String {
    dawsu_hitsounding::rules::project_lane_key(lane)
}

pub(crate) fn lane_identity(key: &str) -> Option<SampleIdentity> {
    dawsu_hitsounding::rules::lane_identity(key)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ProjectBookmark {
    pub time: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ProjectHit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_volume: Option<i32>,
    pub lane: String,
    pub time: f64,
    pub volume: Option<i32>,
}

#[derive(Serialize, Deserialize)]
struct FileData {
    version: u32,
    /// The full path of the map, as `Document::path` has it: the file name is only its hash. Never
    /// in a project file ([`encode`]). Older builds ignore the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    map: Option<String>,
    settings: SessionSettings,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<SessionSettings, String> {
    #[derive(Deserialize)]
    struct Header {
        version: u64,
    }
    let header: Header = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if header.version > u64::from(CHOKE_RULES_VERSION) {
        return Err(format!("Unsupported session file version {}", header.version));
    }
    let data: FileData = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if data.version != file_version(&data.settings) {
        return Err(format!("Unsupported session file version {}", data.version));
    }
    Ok(data.settings)
}

/// The bytes of a session file, without the path of its map.
pub(crate) fn encode(settings: &SessionSettings) -> Result<Vec<u8>, String> {
    encode_for(None, settings)
}

fn encode_for(map: Option<&Path>, settings: &SessionSettings) -> Result<Vec<u8>, String> {
    let map = map.and_then(Path::to_str).map(str::to_owned);
    let bytes = serde_json::to_vec_pretty(&FileData { version: file_version(settings), map, settings: settings.clone() }).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_PROJECT_BYTES { Err("Session exceeds the supported size limit".into()) } else { Ok(bytes) }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct LegacyProject {
    version: u32,
    lane_order: Vec<String>,
    lane_names: BTreeMap<String, String>,
    collapsed_families: Vec<String>,
    lane_slots: Option<BTreeMap<String, String>>,
    hidden_lanes: Option<BTreeSet<String>>,
    unanchored: Vec<ProjectHit>,
    locator_left: Option<f64>,
    locator_right: Option<f64>,
    cycle: bool,
    song_offset: f64,
    hs_mode: Option<LegacyHsMode>,
    time_signatures: Option<Vec<LegacyTimeSignature>>,
    export_settings: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyHsMode {
    enabled: bool,
    file_hash: Option<String>,
    moments: Option<Vec<LegacyHsMoment>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyHsMoment {
    object_index: Option<i64>,
    node: Option<i64>,
    #[serde(default)]
    owned: bool,
}

impl LegacyHsMode {
    fn ownership(&self) -> Option<HsCircleOwnership> {
        let object_ordinals = self
            .moments
            .as_ref()?
            .iter()
            .filter(|moment| moment.owned && moment.node == Some(0))
            .filter_map(|moment| usize::try_from(moment.object_index?).ok())
            .collect::<Vec<_>>();
        if object_ordinals.is_empty() {
            return None;
        }
        Some(HsCircleOwnership { map_digest: self.file_hash.clone()?, object_ordinals, times: None })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyTimeSignature {
    bar: i32,
    numerator: i32,
    denominator: i32,
}

#[derive(Clone)]
pub(crate) struct Project {
    path: PathBuf,
    map: PathBuf,
    expected: Option<Vec<u8>>,
    pub has_saved_file: bool,
    pub settings: SessionSettings,
    /// Sound set links the last open could not put back; each Save writes them again (M3).
    pub kept_links: Vec<super::sound_sets::PlacementRecord>,
    /// Library versions the mapper chose Keep for this session, by set id; each Save writes
    /// them on the set's placements without an edit to the document.
    pub accepted_versions: std::collections::BTreeMap<String, String>,
}

impl Project {
    pub fn load(root: &Path, legacy_root: Option<&Path>, map: &Path) -> Result<Self, String> {
        let path = root.join(format!("{}.json", path_digest(map)));
        let expected = read_bounded(&path, MAX_PROJECT_BYTES)?;
        let offset_saved_before = OFFSET_MARKERS.map(|marker| path.with_extension(marker).exists());
        let (settings, has_saved_file) = if let Some(bytes) = &expected {
            let mut settings = parse(bytes)?;
            if let Some(record) = &mut settings.gain_recovery {
                record.resolve_rules(map, &mut settings.choke_rules)?;
            }
            migrate_song_offset(&mut settings, offset_saved_before);
            if let Some(root) = legacy_root
                && (settings.unanchored.is_none()
                    || settings.lane_layout.is_none()
                    || settings.lane_slots.is_none()
                    || settings.hidden_lanes.is_none()
                    || settings.hs_mode.is_none()
                    || settings.hs_circle_ownership.is_none()
                    || settings.time_signatures.is_none()
                    || settings.export_settings.is_none())
            {
                let legacy = legacy_settings(root, map);
                // The older sidecar was already optional once a native project saved its hits.
                // A malformed copy should not block opening the native project for new view metadata.
                let legacy = if settings.unanchored.is_none() { legacy? } else { legacy.ok().flatten() };
                if let Some(legacy) = legacy {
                    settings.unanchored = settings.unanchored.or(legacy.unanchored);
                    settings.lane_layout = settings.lane_layout.or(legacy.lane_layout);
                    settings.lane_slots = settings.lane_slots.or(legacy.lane_slots);
                    settings.hidden_lanes = settings.hidden_lanes.or(legacy.hidden_lanes);
                    settings.hs_mode = settings.hs_mode.or(legacy.hs_mode);
                    settings.hs_circle_ownership = settings.hs_circle_ownership.or(legacy.hs_circle_ownership);
                    settings.time_signatures = settings.time_signatures.or(legacy.time_signatures);
                    settings.export_settings = settings.export_settings.or(legacy.export_settings);
                }
            }
            (settings, true)
        } else if let Some(root) = legacy_root {
            match legacy_settings(root, map)? {
                Some(mut legacy) => {
                    // The marker vouches only for a project file this build saved, not for the sidecar.
                    migrate_song_offset(&mut legacy, [false; 2]);
                    (legacy, true)
                }
                None => (SessionSettings::default(), false),
            }
        } else {
            (SessionSettings::default(), false)
        };
        Ok(Self { path, map: map.to_owned(), expected, has_saved_file, settings, kept_links: Vec::new(), accepted_versions: Default::default() })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Every file a save of the session of `map` makes.
    pub(crate) fn files(root: &Path, map: &Path) -> Vec<PathBuf> {
        let path = root.join(format!("{}.json", path_digest(map)));
        let markers = OFFSET_MARKERS.map(|marker| path.with_extension(marker));
        std::iter::once(path).chain(markers).collect()
    }

    /// The map a session file belongs to, read from its first lines. None for a file of an older
    /// build, and for one that does not have the name of the map it gives.
    pub(crate) fn map_of(file: &Path) -> Option<PathBuf> {
        let mut head = Vec::new();
        File::open(file).ok()?.take(4096).read_to_end(&mut head).ok()?;
        let head = String::from_utf8_lossy(&head);
        let (before, map) = head.split_once("\"map\":")?;
        let map = serde_json::Deserializer::from_str(map).into_iter::<String>().next()?.ok()?;
        let map = PathBuf::from(map);
        (!before.contains("\"settings\"") && file.file_stem()?.to_str()? == path_digest(&map)).then_some(map)
    }

    /// A valid older session may lack a map name. A damaged one cannot rule out any mapset.
    pub(crate) fn check_unnamed(file: &Path) -> Result<(), String> {
        if let Some(bytes) = read_bounded(file, MAX_PROJECT_BYTES)? {
            parse(&bytes)?;
        }
        Ok(())
    }

    /// After the session of a renamed map got the name of `map`: writes down which map it is for now.
    /// Everything else in the file stays as it is, also what only a newer dawsu! knows.
    pub(crate) fn set_map(root: &Path, map: &Path) -> Result<(), String> {
        let file = Self::files(root, map).swap_remove(0);
        let Some(text) = read_bounded(&file, MAX_PROJECT_BYTES)?.and_then(|bytes| String::from_utf8(bytes).ok()) else { return Ok(()) };
        // A file of an older build has none and gets it with its next save.
        let Some((before, rest)) = text.split_once("\"map\":").filter(|(before, _)| !before.contains("\"settings\"")) else { return Ok(()) };
        let mut values = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let (Some(Ok(_)), Some(name)) = (values.next(), map.to_str()) else { return Ok(()) };
        let Some(after) = rest.get(values.byte_offset()..) else { return Ok(()) };
        let name = serde_json::to_string(name).map_err(|e| e.to_string())?;
        safe_write::write_new(&file, format!("{before}\"map\": {name}{after}").as_bytes()).map_err(|e| e.to_string())
    }

    /// A file that is gone is current: it holds nothing to protect, and `save` makes it again.
    pub(super) fn check_current(&self) -> Result<(), String> {
        let on_disk = read_bounded(&self.path, MAX_PROJECT_BYTES)?;
        if on_disk.is_some() && on_disk != self.expected {
            return Err("The session file changed on disk. Reopen the latest session before saving.".into());
        }
        Ok(())
    }

    pub fn save(&mut self, settings: SessionSettings) -> Result<(), String> {
        self.save_and_finish(settings, || Ok(()))
    }

    /// The starter's map and session form one operation. Delay the offset
    /// marker until the map is recorded, and keep any concurrent session edit.
    pub(super) fn save_and_finish(&mut self, mut settings: SessionSettings, finish: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        settings.song_offset_v2 = Some(true);
        settings.song_offset_v3 = Some(true);
        let gone = self.expected.is_some() && matches!(self.path.try_exists(), Ok(false));
        if self.settings == settings && !gone {
            return finish();
        }
        let bytes = encode_for(Some(&self.map), &settings)?;
        let folder = self.path.parent().expect("project path has a folder");
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        if let Some(expected) = self.expected.as_ref().filter(|_| !gone) {
            match safe_write::replace(&self.path, expected, &bytes, &BackupPolicy::new(folder.join("backups"), 5)).map_err(|e| e.to_string())? {
                WriteOutcome::Saved { .. } => {}
                WriteOutcome::ChangedOnDisk => {
                    return Err("The session file changed on disk. Use Revert to last saved to discard local changes and load the latest settings.".into());
                }
            }
        } else {
            safe_write::create(&self.path, &bytes).map_err(|e| e.to_string())?;
        }
        if let Err(error) = finish() {
            let backup = BackupPolicy::new(folder.join("backups"), 5);
            let restored = match &self.expected {
                Some(old) => matches!(safe_write::replace(&self.path, &bytes, old, &backup), Ok(WriteOutcome::Saved { .. })),
                None => {
                    crate::original_snapshot::recovery_set::optional(&self.path).is_ok_and(|v| v.as_ref() == Some(&bytes))
                        && fs::remove_file(&self.path).is_ok()
                }
            };
            return Err(if restored { error } else { format!("{error} Could not safely restore {}. Check the session before retrying.", self.path.display()) });
        }
        self.expected = Some(bytes);
        self.has_saved_file = true;
        self.settings = settings;
        // Older builds drop the `song_offset_v…` fields when they save; these files next to the
        // project keep the record that its offset is a later choice. A failed write only means an
        // intentional -22 or 0 ms could be migrated again after an older build saves.
        for marker in OFFSET_MARKERS.map(|marker| self.path.with_extension(marker)) {
            if !marker.exists() {
                let _ = safe_write::create(&marker, b"");
            }
        }
        Ok(())
    }
}

/// `<digest>.offset-v2` and `.offset-v3` beside the project file: present once a build after the
/// -22 ms and the 0 ms default saved the project.
const OFFSET_MARKERS: [&str; 2] = ["offset-v2", "offset-v3"];

/// The retired -22 ms and 0 ms defaults become the current default once. A project saved after a
/// default was retired keeps that offset, also when an older build has since dropped the field.
fn migrate_song_offset(settings: &mut SessionSettings, saved_after: [bool; 2]) {
    let fields = [&mut settings.song_offset_v2, &mut settings.song_offset_v3];
    for ((field, saved), retired) in fields.into_iter().zip(saved_after).zip([-22.0, 0.0]) {
        if *field != Some(true) && !saved && (settings.song_offset - retired).abs() < 1e-6 {
            settings.song_offset = crate::DEFAULT_SONG_OFFSET_MS;
        }
        *field = Some(true);
    }
}

fn read_bounded(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("Session file exceeds the size limit: {}", path.display()));
    }
    Ok(Some(bytes))
}

fn legacy_path_key(path: &Path) -> String {
    dawsu_foundation::display_path(path).to_lowercase()
}

pub(super) fn path_digest(path: &Path) -> String {
    if cfg!(windows) { sha256_hex(legacy_path_key(path).as_bytes()) } else { sha256_hex(path.as_os_str().as_encoded_bytes()) }
}

fn legacy_settings(root: &Path, map: &Path) -> Result<Option<SessionSettings>, String> {
    let digest = sha256_hex(legacy_path_key(map).as_bytes());
    let suffix = format!("-{}.json", digest[..12].to_uppercase());
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut found = None;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_string_lossy().ends_with(&suffix) {
            if found.is_some() {
                return Err("More than one legacy project matches this difficulty".into());
            }
            found = Some(entry.path());
        }
    }
    let Some(path) = found else {
        return Ok(None);
    };
    let Some(bytes) = read_bounded(&path, MAX_LEGACY_BYTES)? else {
        return Ok(None);
    };
    let legacy: LegacyProject = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let mut layout = LaneLayout::default();
    if legacy.version >= 3 {
        let slot_for = |key: &String| legacy.lane_slots.as_ref().and_then(|slots| slots.get(key)).unwrap_or(key).clone();
        layout.lane_names = legacy.lane_names.iter().map(|(key, name)| (slot_for(key), name.clone())).collect();
        layout.lane_order = legacy.lane_order.iter().map(slot_for).collect();
        for key in &legacy.lane_order {
            let slot = legacy.lane_slots.as_ref().and_then(|slots| slots.get(key)).unwrap_or(key);
            if let Some(SampleIdentity::Standard { set, .. }) = lane_identity(slot) {
                layout.folder_order.push(
                    match set {
                        SampleSet::Normal => "normal",
                        SampleSet::Soft => "soft",
                        SampleSet::Drum => "drum",
                    }
                    .into(),
                );
            }
        }
    }
    layout.collapsed_families = legacy
        .collapsed_families
        .iter()
        .filter_map(|family| {
            let (set, sound) = family.split_once(':')?;
            Some(format!("{}-{}", set.to_ascii_lowercase(), sound.to_ascii_lowercase()))
        })
        .collect();
    let lane_layout = if layout == LaneLayout::default() {
        None
    } else {
        layout.normalise();
        Some(layout)
    };
    Ok(Some(SessionSettings {
        unanchored: Some(legacy.unanchored),
        lane_layout,
        lane_slots: legacy.lane_slots,
        hidden_lanes: legacy.hidden_lanes,
        hs_circle_ownership: legacy.hs_mode.as_ref().and_then(LegacyHsMode::ownership),
        hs_mode: legacy.hs_mode.map(|state| state.enabled),
        export_settings: legacy
            .export_settings
            .and_then(|value| serde_json::from_value::<super::ExportSettings>(value).ok())
            .filter(|settings| settings.validate().is_ok()),
        time_signatures: legacy.time_signatures.map(|signatures| {
            signatures
                .into_iter()
                .filter_map(|signature| {
                    let signature = super::EditorTimeSignature {
                        bar: signature.bar.try_into().ok()?,
                        numerator: signature.numerator.try_into().ok()?,
                        denominator: signature.denominator.try_into().ok()?,
                    };
                    signature.valid().then_some(signature)
                })
                .collect()
        }),
        song_offset: legacy.song_offset,
        locator_left: legacy.locator_left.unwrap_or_default(),
        locator_right: legacy.locator_right,
        cycle: legacy.cycle,
        ..SessionSettings::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn legacy_path_key_is_pinned_for_canonical_drive_unc_and_plain_paths() {
        // Session file names hash this key: it must never change for paths canonicalize gives.
        for (raw, expected) in [
            (r"\\?\E:\Maps\Song\Hard.osu", r"e:\maps\song\hard.osu"),
            (r"\\?\UNC\Server\Share\Song\Hard.osu", r"\\server\share\song\hard.osu"),
            (r"E:\Maps\Song\Hard.osu", r"e:\maps\song\hard.osu"),
            (r"\\Server\Share\Hard.osu", r"\\server\share\hard.osu"),
            ("/home/user/Songs/Hard.osu", "/home/user/songs/hard.osu"),
        ] {
            assert_eq!(legacy_path_key(Path::new(raw)), expected, "{raw}");
        }
    }

    #[test]
    fn legacy_session_is_read_then_saved_separately() {
        let scratch = Scratch::new("legacy-project");
        let legacy_root = scratch.path("legacy");
        let project_root = scratch.path("current");
        let map = Path::new(r"\\?\E:\Maps\Song\Hard.osu");
        let expected_key = r"e:\maps\song\hard.osu";
        let hash = sha256_hex(expected_key.as_bytes());
        let legacy = legacy_root.join(format!("Hard-{}.json", hash[..12].to_uppercase()));
        fs::create_dir(&legacy_root).unwrap();
        let contents = br#"{"Version":3,"LocatorLeft":21,"LocatorRight":400,"SongOffset":-3.5,"Cycle":true,"Unanchored":[{"Lane":"Skin|soft-hitclap","Time":250}],"LaneOrder":["BeatmapFile|soft-hitclap2.wav","Skin|normal-hitnormal"],"CollapsedFamilies":["Soft:hitclap"],"HiddenLanes":["BeatmapFile|replacement.wav"],"LaneSlots":{"BeatmapFile|replacement.wav":"BeatmapFile|soft-hitclap2.wav"},"HsMode":{"Enabled":true},"TimeSignatures":[{"Bar":2,"Numerator":7,"Denominator":8}]}"#;
        fs::write(&legacy, contents).unwrap();
        let mut project = Project::load(&project_root, Some(&legacy_root), map).unwrap();
        assert_eq!(project.settings.song_offset, -3.5);
        assert_eq!(project.settings.hs_mode, Some(true));
        assert_eq!(project.settings.time_signatures.as_deref(), Some(&[super::super::EditorTimeSignature { bar: 2, numerator: 7, denominator: 8 }][..]));
        let layout = project.settings.lane_layout.as_ref().unwrap();
        assert_eq!(layout.folder_order, ["soft", "normal", "drum"]);
        assert!(layout.collapsed_families.contains("soft-hitclap"));
        assert_eq!(project.settings.hidden_lanes.as_ref().unwrap(), &BTreeSet::from(["BeatmapFile|replacement.wav".to_owned()]));
        assert_eq!(project.settings.lane_slots.as_ref().unwrap().get("BeatmapFile|replacement.wav").unwrap(), "BeatmapFile|soft-hitclap2.wav",);
        assert_eq!(project.settings.locator_left, 21.0);
        assert_eq!(project.settings.locator_right, Some(400.0));
        assert!(project.settings.cycle);
        let settings = SessionSettings { song_offset: 9.5, ..project.settings.clone() };
        project.save(settings.clone()).unwrap();
        assert_eq!(fs::read(legacy).unwrap(), contents);
        let expected = SessionSettings { song_offset_v2: Some(true), song_offset_v3: Some(true), ..settings };
        assert_eq!(Project::load(&project_root, Some(&legacy_root), map).unwrap().settings, expected);
    }

    #[test]
    fn legacy_hs_ownership_requires_the_exact_digest_and_valid_circle_ordinals() {
        use dawsu_osu_format::OsuFile;
        let bytes = b"osu file format v14\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n256,192,1000,1,0,0:0:0:67:voice.wav\n128,192,2000,1,0,0:0:0:0:\n";
        let file = OsuFile::read(bytes.to_vec()).file;
        let legacy: LegacyHsMode = serde_json::from_value(serde_json::json!({
            "Enabled": true, "FileHash": sha256_hex(bytes).to_uppercase(),
            "Moments": [
                {"ObjectIndex":0,"Node":0,"Owned":false},
                {"ObjectIndex":1,"Node":0,"Owned":true},
                {"ObjectIndex":2,"Node":1,"Owned":true},
                {"ObjectIndex":-1,"Node":0,"Owned":true}
            ]
        }))
        .unwrap();
        let ownership = legacy.ownership().unwrap();
        let objects = file.hit_objects();
        assert_eq!(ownership.verified_lines(&file), BTreeSet::from([objects[1].line()]));
        let mut mismatch = bytes.to_vec();
        mismatch.extend_from_slice(b"// same objects, different exact bytes\n");
        let changed = OsuFile::read(mismatch).file;
        assert!(ownership.verified_lines(&changed).is_empty());

        for ordinal in [2, 3] {
            let invalid = HsCircleOwnership { map_digest: sha256_hex(bytes), object_ordinals: vec![1, ordinal], times: None };
            assert!(invalid.verified_lines(&file).is_empty());
        }
    }

    #[test]
    fn a_project_file_without_left_out_moments_loads_and_the_record_round_trips() {
        let scratch = Scratch::new("project-left-out");
        let map = scratch.path("map.osu");
        let path = scratch.dir().join(format!("{}.json", path_digest(&map)));
        // A project an older build wrote has no `unwritten` field.
        fs::write(&path, br#"{"version":1,"settings":{"song_offset":3.0,"unanchored":null}}"#).unwrap();
        let mut project = Project::load(scratch.dir(), None, &map).unwrap();
        assert_eq!(project.settings.song_offset, 3.0);
        assert!(project.settings.unwritten.is_none());
        project.save(SessionSettings { song_offset: 4.0, ..project.settings.clone() }).unwrap();
        assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("unwritten"), "no record, no field");
        let unwritten: super::super::unwritten::Unwritten = serde_json::from_value(serde_json::json!({
            "current": {"map_digest": "abc", "moments": [{"object": 1, "node": 1, "time_bits": 0, "default_volume": 80,
                "hits": [{"lane": "Skin|soft-hitclap", "volume": 80}, {"lane": "Skin|drum-hitclap", "volume": 80}]}]},
            "pending": null, "before": null,
        }))
        .unwrap();
        project.save(SessionSettings { unwritten: Some(unwritten.clone()), ..project.settings.clone() }).unwrap();
        let reloaded = Project::load(scratch.dir(), None, &map).unwrap();
        assert_eq!(reloaded.settings.unwritten, Some(unwritten));
        let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(file["version"], 1);
    }

    #[test]
    fn a_saved_session_names_its_map_and_an_old_one_still_loads() {
        let scratch = Scratch::new("project-map");
        let map = scratch.path("mäp [Hard].osu");
        fs::write(&map, b"osu file format v14\n").unwrap();
        let map = map.canonicalize().unwrap();
        let path = scratch.dir().join(format!("{}.json", path_digest(&map)));
        fs::write(&path, br#"{"version":1,"settings":{"song_offset":3.0,"unanchored":null}}"#).unwrap();
        assert_eq!(Project::map_of(&path), None, "a session of an older dawsu!");
        let mut project = Project::load(scratch.dir(), None, &map).unwrap();
        assert_eq!(project.settings.song_offset, 3.0);
        project.save(SessionSettings { song_offset: 4.0, ..project.settings.clone() }).unwrap();
        let bytes = fs::read(&path).unwrap();
        let file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(file["map"].as_str(), map.to_str(), "exactly as Document::path has it");
        assert_eq!(file["version"], 1);
        assert_eq!(Project::map_of(&path), Some(map.clone()));
        assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 4.0);
        assert!(!String::from_utf8(encode(&project.settings).unwrap()).unwrap().contains("\"map\""), "a project file gets no path");

        // The session of another map, copied to a new name, does not say whose it is.
        let other = scratch.dir().join(format!("{}.json", path_digest(&scratch.path("other.osu"))));
        fs::write(&other, &bytes).unwrap();
        assert_eq!(Project::map_of(&other), None);
        assert_eq!(Project::map_of(&scratch.path("none.json")), None);
    }

    #[test]
    fn a_session_file_that_vanished_is_made_again_by_the_next_save() {
        let scratch = Scratch::new("project-vanished");
        let map = scratch.path("map.osu");
        let mut project = Project::load(scratch.dir(), None, &map).unwrap();
        project.save(SessionSettings { song_offset: 5.0, ..SessionSettings::default() }).unwrap();
        fs::remove_file(project.path()).unwrap();
        project.check_current().expect("Save hitsounds goes on, too");
        project.save(SessionSettings { song_offset: 6.0, ..project.settings.clone() }).unwrap();
        assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 6.0);
        project.save(SessionSettings { song_offset: 7.0, ..project.settings.clone() }).unwrap();
        assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 7.0);
    }

    #[test]
    fn a_session_file_that_vanished_is_made_again_when_nothing_changed() {
        let scratch = Scratch::new("project-vanished-unchanged");
        let map = scratch.path("map.osu");
        let mut project = Project::load(scratch.dir(), None, &map).unwrap();
        project.save(SessionSettings { song_offset: 5.0, ..SessionSettings::default() }).unwrap();
        fs::remove_file(project.path()).unwrap();
        project.save(project.settings.clone()).unwrap();
        assert!(project.path().exists(), "the session file is back");
        assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 5.0);
    }

    #[test]
    fn stale_sessions_cannot_overwrite_current_settings() {
        let scratch = Scratch::new("project-conflict");
        let map = scratch.path("map.osu");
        let mut first = Project::load(scratch.dir(), None, &map).unwrap();
        let mut stale_create = Project::load(scratch.dir(), None, &map).unwrap();
        first.save(SessionSettings { song_offset: 5.0, ..SessionSettings::default() }).unwrap();
        assert!(stale_create.save(SessionSettings { song_offset: 10.0, ..SessionSettings::default() }).is_err());
        let mut stale_update = Project::load(scratch.dir(), None, &map).unwrap();
        first.save(SessionSettings { song_offset: 15.0, ..SessionSettings::default() }).unwrap();
        assert!(stale_update.save(SessionSettings { song_offset: -5.0, ..SessionSettings::default() }).is_err());
        assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 15.0);
    }
}

#[cfg(test)]
mod lane_layout_tests {
    use super::LaneLayout;
    use serde_json::json;

    #[test]
    fn lane_names_and_order_survive_layout_round_trip() {
        let mut layout: LaneLayout = serde_json::from_value(json!({
            "lane_names": {"Skin|normal-hitclap": "  Snare  ", "not a lane": "Invalid"},
            "lane_order": ["Skin|normal-hitclap", "Skin|normal-hitnormal", "Skin|normal-hitclap", "bad"]
        }))
        .unwrap();
        layout.normalise();
        let result = serde_json::to_value(layout).unwrap();
        assert_eq!(result["lane_names"], json!({"Skin|normal-hitclap": "Snare"}));
        assert_eq!(result["lane_order"], json!(["Skin|normal-hitclap", "Skin|normal-hitnormal"]));
    }
}

#[cfg(test)]
mod removed_feature_tests {
    use super::SessionSettings;

    /// Projects saved before drum hit detection and the node graph were removed still load.
    #[test]
    fn session_with_removed_drum_detection_and_node_graph_keys_still_loads() {
        let settings: SessionSettings = serde_json::from_str(
            r#"{"song_offset":-3.5,"drum_lanes":{"kick":"Skin|normal-hitnormal","snare":"Skin|normal-hitclap"},"node_graph_bindings":{"out1":"Skin|normal-hitclap"},"drum_stem_path":"stems/drums.ogg","drum_vst":{"plugin_path":"C:/VST3/Kit.vst3","enabled":true},"drum_map_json":"{\"rows\":[]}"}"#,
        )
        .unwrap();
        assert_eq!(settings.song_offset, -3.5);
        assert_eq!(settings.drum_stem_path.as_deref(), Some("stems/drums.ogg"));
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(saved.get("drum_lanes").is_none() && saved.get("node_graph_bindings").is_none());
        assert_eq!(saved["drum_vst"]["plugin_path"], "C:/VST3/Kit.vst3");
        assert_eq!(saved["drum_map_json"], r#"{"rows":[]}"#);
        assert_eq!(saved["drum_stem_path"], "stems/drums.ogg");
    }

    #[test]
    fn legacy_minus_22_offset_migrates_once_while_custom_and_explicit_offsets_persist() {
        let scratch = dawsu_test_support::Scratch::new("offset-migration");
        let map_legacy = scratch.path("Legacy.osu");
        let path_legacy = scratch.path(&format!("{}.json", super::path_digest(&map_legacy)));
        std::fs::write(&path_legacy, br#"{"version":1,"settings":{"song_offset":-22.0,"unanchored":null}}"#).unwrap();
        let mut loaded = super::Project::load(scratch.dir(), None, &map_legacy).unwrap();
        assert_eq!(loaded.settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS, "the old -22 ms default becomes the current one");
        assert_eq!(loaded.settings.song_offset_v2, Some(true));

        // Intentionally setting -22 ms afterwards persists across reloads.
        loaded.save(SessionSettings { song_offset: -22.0, ..loaded.settings.clone() }).unwrap();
        let reloaded = super::Project::load(scratch.dir(), None, &map_legacy).unwrap();
        assert_eq!(reloaded.settings.song_offset, -22.0, "intentional -22 ms after migration is preserved");

        // Old project with a custom non-default offset keeps its custom offset.
        let map_custom = scratch.path("Custom.osu");
        let path_custom = scratch.path(&format!("{}.json", super::path_digest(&map_custom)));
        std::fs::write(&path_custom, br#"{"version":1,"settings":{"song_offset":-3.5,"unanchored":null}}"#).unwrap();
        let custom = super::Project::load(scratch.dir(), None, &map_custom).unwrap();
        assert_eq!(custom.settings.song_offset, -3.5);
    }

    #[test]
    fn the_retired_0_ms_offset_moves_once_and_a_0_ms_chosen_later_stays() {
        let scratch = dawsu_test_support::Scratch::new("offset-migration-zero");
        let map = scratch.path("Hard.osu");
        let path = scratch.path(&format!("{}.json", super::path_digest(&map)));
        let load = || super::Project::load(scratch.dir(), None, &map).unwrap();
        // Saved by 2.4.0: the field and its marker are there.
        std::fs::write(path.with_extension("offset-v2"), b"").unwrap();
        for (saved, opened) in [("0.0", -25.0), ("-23.0", -23.0), ("-22.0", -22.0), ("-3.5", -3.5)] {
            std::fs::write(&path, format!(r#"{{"version":1,"settings":{{"song_offset":{saved},"song_offset_v2":true,"unanchored":null}}}}"#)).unwrap();
            assert_eq!(load().settings.song_offset, opened, "{saved}");
        }
        let mut project = load();
        project.save(SessionSettings { song_offset: 0.0, ..project.settings.clone() }).unwrap();
        assert_eq!(load().settings.song_offset, 0.0, "a later choice");

        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["settings"].as_object_mut().unwrap().remove("song_offset_v3");
        std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();
        assert_eq!(load().settings.song_offset, 0.0, "also after a save by an older build");
    }

    #[test]
    fn a_legacy_sidecar_minus_22_offset_migrates_too() {
        let scratch = dawsu_test_support::Scratch::new("offset-migration-legacy");
        let legacy_root = scratch.path("legacy");
        let project_root = scratch.path("current");
        let map = std::path::Path::new(r"\\?\E:\Maps\Song\Hard.osu");
        let hash = super::sha256_hex(r"e:\maps\song\hard.osu".as_bytes());
        std::fs::create_dir(&legacy_root).unwrap();
        std::fs::write(legacy_root.join(format!("Hard-{}.json", hash[..12].to_uppercase())), br#"{"Version":3,"SongOffset":-22}"#).unwrap();
        let mut project = super::Project::load(&project_root, Some(&legacy_root), map).unwrap();
        assert_eq!(project.settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS, "also in a legacy sidecar");

        // Its first save writes the migrated offset, so the next open does not read -22 as a choice.
        project.save(SessionSettings { cycle: true, ..project.settings.clone() }).unwrap();
        assert_eq!(super::Project::load(&project_root, Some(&legacy_root), map).unwrap().settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS);
    }

    #[test]
    fn an_intentional_minus_22_survives_a_save_by_an_older_build() {
        let scratch = dawsu_test_support::Scratch::new("offset-migration-old-build");
        let map = scratch.path("Hard.osu");
        let path = scratch.path(&format!("{}.json", super::path_digest(&map)));
        std::fs::write(&path, br#"{"version":1,"settings":{"song_offset":-3.5,"unanchored":null}}"#).unwrap();
        let mut project = super::Project::load(scratch.dir(), None, &map).unwrap();
        project.save(SessionSettings { song_offset: -22.0, ..project.settings.clone() }).unwrap();

        // An older build keeps the offset but drops the field it does not know.
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["settings"].as_object_mut().unwrap().remove("song_offset_v2");
        std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

        let reloaded = super::Project::load(scratch.dir(), None, &map).unwrap();
        assert_eq!(reloaded.settings.song_offset, -22.0, "a -22 ms chosen in this build is not migrated again");
    }

    #[test]
    fn a_marker_left_without_its_project_file_does_not_keep_a_legacy_minus_22() {
        // The marker vouches only for the project file beside it; with that file gone, the legacy
        // sidecar's -22 ms is still the retired default.
        let scratch = dawsu_test_support::Scratch::new("offset-migration-orphan-marker");
        let legacy_root = scratch.path("legacy");
        let project_root = scratch.path("current");
        let map = std::path::Path::new(r"E:\Maps\Song\Hard.osu");
        let hash = super::sha256_hex(r"e:\maps\song\hard.osu".as_bytes());
        std::fs::create_dir(&legacy_root).unwrap();
        std::fs::create_dir(&project_root).unwrap();
        std::fs::write(legacy_root.join(format!("Hard-{}.json", hash[..12].to_uppercase())), br#"{"Version":3,"SongOffset":-22}"#).unwrap();
        std::fs::write(project_root.join(format!("{}.offset-v2", super::path_digest(map))), b"").unwrap();
        let project = super::Project::load(&project_root, Some(&legacy_root), map).unwrap();
        assert_eq!(project.settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS);
    }
}
