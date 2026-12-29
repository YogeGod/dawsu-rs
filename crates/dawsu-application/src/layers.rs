use crate::{Document, lane_name, safe_child};
use dawsu_audio::{AudioClip, decode};
use dawsu_foundation::{CustomIndex, SampleIdentity};
use dawsu_hitsounding::rules::read_sample_file_name;
use dawsu_osu_format::{HitSample, ObjectKind, OsuFile, find_case_insensitive};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

pub(super) fn create(document: &Document, defaults: &Path, lane: &SampleIdentity) -> Result<(String, Vec<u8>, Arc<AudioClip>), String> {
    let SampleIdentity::Standard { set, sound, .. } = *lane else {
        return Err("Choose a sample family to add a numbered layer.".into());
    };
    let family = SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) };
    let stem = lane_name(&family);
    let default_name = format!("{stem}.wav");
    let defaults_list = crate::pending::sample_folder(defaults);
    let no_wav = || format!("No default WAV for {stem} in the configured sample folder.");
    let source = match find_case_insensitive(&defaults_list, &default_name) {
        Some(default) => safe_child(defaults, default)?,
        // The folder plays its own .ogg or .mp3 for this sound: a layer copied from osu!'s
        // shipped sound would sound different from its main lane.
        None if ["ogg", "mp3"].iter().any(|ext| find_case_insensitive(&defaults_list, &format!("{stem}.{ext}")).is_some()) => return Err(no_wav()),
        None => crate::default_sounds::path(&default_name).ok_or_else(no_wav)?,
    };
    let clip = decode(&source)?;
    let bytes = std::fs::read(&source).map_err(|error| format!("Reading {default_name}: {error}"))?;

    let name = create_backing(document, &family, "wav", &bytes, false, false)?;
    Ok((name, bytes, clip))
}

/// The name a new sample file for `lane` takes. Nothing is written: the caller keeps the bytes as
/// a pending file, which claims the name. Names on disk, names any difficulty or storyboard uses
/// and pending names are all taken.
pub(super) fn create_backing(
    document: &Document,
    lane: &SampleIdentity,
    extension: &str,
    bytes: &[u8],
    allow_index_one: bool,
    drum: bool,
) -> Result<String, String> {
    let root = document.path.parent().ok_or("The map folder is unavailable.")?;
    let files = crate::pending::listing(root, &document.pending)?;
    let reserved = reservations(root, &files)?;
    backing_name(document, lane, extension, bytes, (allow_index_one, drum), &files, reserved)
}

/// [`create_backing`] with the `files` of the mapset and what its difficulties reserve already read.
pub(super) fn backing_name(
    document: &Document,
    lane: &SampleIdentity,
    extension: &str,
    bytes: &[u8],
    (allow_index_one, drum): (bool, bool),
    files: &[String],
    (mut indexes, references): (BTreeSet<u32>, BTreeSet<String>),
) -> Result<String, String> {
    let references = backing_names(document, references, extension);
    if !drum {
        indexes.extend(document.pending.taken_indexes());
    }
    let name = match *lane {
        SampleIdentity::Standard { set, sound, .. } => {
            for name in &references {
                if let Some(SampleIdentity::Standard { set: s, sound: h, index }) = named_sample(name)
                    && s == set
                    && h == sound
                {
                    indexes.insert(index.get());
                }
            }
            next_numbered(document, files, &indexes, set, sound, extension, allow_index_one, drum)?
        }
        SampleIdentity::File(_) => {
            let hash = dawsu_foundation::digest::sha256_hex(bytes);
            (1..=u32::MAX)
                .map(|i| format!("dawsu-sample-{}-{i}.{extension}", &hash[..12]))
                .find(|name| !references.contains(&name.to_lowercase()) && find_case_insensitive(files, name).is_none())
                .ok_or("No safe sample name is available in this mapset.")?
        }
    };
    Ok(name)
}

/// A row retains its original slot after replacement, even if its file is gone. Protect that slot
/// and its backing throughout Undo and Redo. These extra names are for allocation only, never cleanup.
fn backing_names(document: &Document, mut names: BTreeSet<String>, extension: &str) -> BTreeSet<String> {
    names.extend(document.pending.taken_names());
    let mut rows = std::collections::HashSet::new();
    for hits in document.composer.history.states() {
        let shown = hits.lanes().iter().map(|lane| &lane.identity).filter(|lane| !hits.is_lane_hidden(lane));
        rows.extend(shown.chain(hits.lane_slots().flat_map(|(source, slot)| [source, slot])));
    }
    names.extend(rows.into_iter().filter_map(|row| match row {
        SampleIdentity::File(name) => Some(name.replace('\\', "/")),
        SampleIdentity::Standard { set, sound, index } => dawsu_hitsounding::rules::sample_file_name(*set, *sound, *index),
    }));
    // Legacy lookup tries the given name and its stem, both directly and with a sound extension.
    // A missing "kick.ogg" can therefore start playing "kick.wav" or even "kick.ogg.wav".
    let mut reserved = BTreeSet::new();
    for name in names {
        let name = name.rsplit('/').next().unwrap_or(&name).to_lowercase();
        if let Some((stem, _)) = name.rsplit_once('.') {
            reserved.insert(stem.to_owned());
            reserved.insert(format!("{stem}.{extension}"));
        }
        reserved.insert(format!("{name}.{extension}"));
        reserved.insert(name);
    }
    reserved
}

/// Whether `name` is a bare osu! sound such as `hitclap.wav` or `slidertick.ogg`. osu! falls back to
/// it from every custom index without a file of its own, so it would play in other difficulties.
fn bare_osu_name(name: &str) -> bool {
    matches!(read_sample_file_name(&format!("normal-{name}")), Some(SampleIdentity::Standard { index, .. }) if index.get() == 1)
}

/// Computes a collision-safe, non-standard custom sample filename for an external sample added as
/// a new lane. Never collides with osu! standard `<set>-<sound>` names, the bare names osu! falls
/// back to, `,`, `|`, `:`, existing disk/pending files, names rows have, or `.osu`/`.osb`
/// references. Returns `(file_name, used_hash_fallback)`.
pub(super) fn create_custom_file_name(document: &Document, source_stem: &str, extension: &str, bytes: &[u8]) -> Result<(String, bool), String> {
    let root = document.path.parent().ok_or("The map folder is unavailable.")?;
    let files = crate::pending::listing(root, &document.pending)?;
    let (_, references) = reservations(root, &files)?;
    let references = backing_names(document, references, extension);

    let sanitized: String = source_stem
        .trim()
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | ',' | '|' | '*' | '?' | '"' | '<' | '>') { '_' } else { c })
        .collect::<String>()
        .trim_matches(['.', ' '])
        .to_string();

    let is_free_custom = |candidate: &str| {
        !candidate.is_empty()
            && !matches!(read_sample_file_name(candidate), Some(SampleIdentity::Standard { .. }))
            && !bare_osu_name(candidate)
            && !references.contains(&candidate.to_lowercase())
            && find_case_insensitive(&files, candidate).is_none()
    };

    if !sanitized.is_empty() {
        let base = format!("{sanitized}.{extension}");
        // If the original name itself would parse as an osu! standard sample (e.g.
        // `normal-hitnormal.wav`), use a hash-prefixed filename so it never hijacks a standard
        // bank slot, while the caller stores `sanitized` as the display name.
        if !matches!(read_sample_file_name(&base), Some(SampleIdentity::Standard { .. })) {
            if is_free_custom(&base) {
                return Ok((base, false));
            }
            for suffix in 2..=9999u32 {
                let candidate = format!("{sanitized}-{suffix}.{extension}");
                if is_free_custom(&candidate) {
                    return Ok((candidate, false));
                }
            }
        }
    }

    let hash = dawsu_foundation::digest::sha256_hex(bytes);
    let name = (1..=u32::MAX)
        .map(|i| format!("dawsu-sample-{}-{i}.{extension}", &hash[..12]))
        .find(|name| is_free_custom(name))
        .ok_or("No safe sample name is available in this mapset.")?;
    Ok((name, true))
}

#[allow(clippy::too_many_arguments)]
fn next_numbered(
    document: &Document,
    files: &[String],
    reserved: &BTreeSet<u32>,
    set: dawsu_foundation::SampleSet,
    sound: dawsu_foundation::Sound,
    extension: &str,
    allow_index_one: bool,
    drum: bool,
) -> Result<String, String> {
    let stem = lane_name(&SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) });
    if allow_index_one && !reserved.contains(&1) {
        let index_one_taken = ["wav", "ogg", "mp3"].iter().any(|ext| find_case_insensitive(files, &format!("{stem}.{ext}")).is_some());
        if !index_one_taken {
            return Ok(format!("{stem}.{extension}"));
        }
    }
    let file_lanes = files.iter().filter_map(|name| named_sample(name));
    let lanes = document.composer.lanes.iter().cloned().chain(file_lanes);
    if drum {
        // Other families may use the same number. Sibling maps reserve the whole index.
        let mut taken = reserved.clone();
        for identity in lanes {
            if let SampleIdentity::Standard { set: s, sound: h, index } = identity
                && s == set
                && h == sound
            {
                taken.insert(index.get());
            }
        }
        let index = (2..=i32::MAX as u32).find(|n| !taken.contains(n)).ok_or("No safe drum sample index is available.")?;
        return Ok(format!("{stem}{index}.{extension}"));
    }
    let mut family_highest = 1;
    let mut file_highest = 1;
    for lane in lanes {
        if let SampleIdentity::Standard { set: other_set, sound: other_sound, index } = lane {
            file_highest = file_highest.max(index.get());
            if other_set == set && other_sound == sound {
                family_highest = family_highest.max(index.get());
            }
        }
    }

    let next_index = |current: u32| current.checked_add(1).filter(|index| *index <= i32::MAX as u32).ok_or("No safe sample index is available in this mapset.");
    let preferred = next_index(family_highest)?;
    let index = if reserved.contains(&preferred) { next_index(file_highest.max(reserved.last().copied().unwrap_or(1)))? } else { preferred };
    Ok(format!("{stem}{index}.{extension}"))
}

fn named_sample(name: &str) -> Option<SampleIdentity> {
    read_sample_file_name(name.rsplit(['/', '\\']).next()?)
}

#[derive(Default)]
struct Reservations {
    indexes: BTreeSet<u32>,
    names: BTreeSet<String>,
}

impl Reservations {
    fn remember_name(&mut self, name: &str) {
        let filename = name.rsplit(['/', '\\']).next().unwrap_or(name);
        self.names.insert(filename.to_ascii_lowercase());
        if let Some(SampleIdentity::Standard { index, .. }) = named_sample(filename) {
            self.indexes.insert(index.get());
        }
    }

    fn remember_sample(&mut self, sample: &HitSample) {
        if sample.index > 0 {
            self.indexes.insert(sample.index as u32);
        }
        if let Some(name) = &sample.filename {
            self.remember_name(name);
        }
    }
}

/// The difficulty and storyboard files among `files`, read once. A file that can't be read fails.
pub(super) fn read_beatmap_files(root: &Path, files: &[String]) -> Result<Vec<(String, dawsu_osu_format::Read)>, String> {
    let mut out = Vec::new();
    for name in files {
        let Some(ext) = Path::new(name).extension() else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("osu") && !ext.eq_ignore_ascii_case("osb") {
            continue;
        }
        let path = safe_child(root, name)?;
        let bytes = std::fs::read(path).map_err(|error| format!("Checking sample indexes in {name}: {error}"))?;
        out.push((name.clone(), OsuFile::read(bytes)));
    }
    Ok(out)
}

pub(super) fn reservations(root: &Path, files: &[String]) -> Result<(BTreeSet<u32>, BTreeSet<String>), String> {
    let read = read_beatmap_files(root, files)?;
    reservations_in(read.iter().map(|(name, read)| (name.as_str(), read)))
}

/// The indexes and names the read difficulties and storyboards use.
pub(super) fn reservations_in<'a>(files: impl IntoIterator<Item = (&'a str, &'a dawsu_osu_format::Read)>) -> Result<(BTreeSet<u32>, BTreeSet<String>), String> {
    let mut reserved = Reservations::default();
    let mut difficulties = Vec::new();
    let mut storyboards = Vec::new();
    for (name, read) in files {
        let difficulty = Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu"));
        if let Some(warning) = read.warnings.iter().find(|warning| matches!(warning.section.as_str(), "TimingPoints" | "HitObjects" | "Events")) {
            return Err(format!("Cannot check sample indexes in {name} at line {}.", warning.line_number));
        }
        let file = &read.file;
        if difficulty {
            if let Some(song) = file.general("AudioFilename") {
                reserved.remember_name(song.trim().trim_matches('"'));
            }
            reserved.indexes.extend(file.timing_points().iter().filter_map(|point| point.sample_index()).filter(|index| *index > 0).map(|index| index as u32));
            for object in file.hit_objects() {
                if let Some(sample) = object.hit_sample() {
                    reserved.remember_sample(sample);
                }
                if let ObjectKind::Slider(slider) = object.kind()
                    && let Some(edges) = &slider.edge_sets
                {
                    for edge in edges.iter().flatten() {
                        reserved.remember_sample(edge);
                    }
                }
            }
        }
        for sample in file.storyboard_samples() {
            reserved.remember_name(&sample.path);
        }
        if difficulty {
            difficulties.push(file);
        } else {
            storyboards.push(file);
        }
    }
    for storyboard in storyboards {
        for file in &difficulties {
            for sample in storyboard.storyboard_samples_after(file) {
                reserved.remember_name(&sample.path);
            }
        }
    }
    Ok((reserved.indexes, reserved.names))
}
