//! Worker-only projection. Keep the editable input and render the shortened one-shots
//! through the same pending sample and publication checks as every other map edit.
use crate::{
    mixes,
    pending::{self, Pending},
};
use dawsu_audio::{AudioClip, decode_bytes_bounded};
use dawsu_foundation::{CustomIndex, SampleIdentity, Sound, digest::sha256_hex};
use dawsu_hitsounding::{
    Hitsounds, MomentId, choke,
    rules::{read_sample_file_name, standard_plays},
};
use dawsu_osu_format::FolderIndex;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

/// Keep the data chunk frame-exact. A sub-frame cut needs one silent frame to decode,
/// and osu!stable skips small files, so only the RIFF container gets padding.
pub(crate) fn encode_cut(samples: &[f32], rate: u32, channels: usize) -> Result<Vec<u8>, String> {
    let pcm: &[f32] = match (samples, channels) {
        ([], 1) => &[0.],
        ([], 2) => &[0., 0.],
        _ => samples,
    };
    let mut wav = dawsu_export::mixdown::encode_sample_wav32f(pcm, rate, channels)?;
    let minimum = dawsu_export::rc_master::MIN_FILE_BYTES;
    if wav.len() < minimum {
        // Float PCM is already word-aligned. Even a four-byte deficit needs a full chunk header.
        let padding = minimum.saturating_sub(wav.len() + 8);
        wav.extend(b"JUNK");
        wav.extend((padding as u32).to_le_bytes());
        wav.resize(wav.len() + padding, 0);
        let riff_size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
    }
    Ok(wav)
}

pub(crate) struct Baked {
    pub(crate) hits: Hitsounds,
    pub(crate) pending: Pending,
    pub(crate) inputs: Vec<(PathBuf, String)>,
    pub(crate) remaps: BTreeMap<(usize, SampleIdentity), SampleIdentity>,
    pub(crate) claims: Claims,
}

/// Only claims acquired for this compile. Never release a claim of the live document.
pub(crate) struct Claims {
    pending: Pending,
    names: Vec<String>,
}

impl Drop for Claims {
    fn drop(&mut self) {
        for name in &self.names {
            self.pending.release(name);
        }
    }
}

/// Preview owns the staged bytes. A new claim between Preview and Apply wins.
pub(crate) fn check_claims(pending: &Pending, writes: &[mixes::StagedMix]) -> Result<(), String> {
    if pending.variants.is_empty() {
        return Ok(());
    }
    let claims = pending.checked_claimed_names()?;
    let indexes: BTreeSet<_> = claims
        .iter()
        .filter_map(|n| match read_sample_file_name(n)? {
            SampleIdentity::Standard { index, .. } => Some(index.get()),
            _ => None,
        })
        .collect();
    for mix in writes {
        let name = mix.path.file_name().and_then(|n| n.to_str()).ok_or("Missing variant name.")?;
        if !pending.variants.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        if mixes::name_is_reserved(name, &claims)
            || matches!(read_sample_file_name(name), Some(SampleIdentity::Standard{index,..}) if indexes.contains(&index.get()))
        {
            return Err(format!("{name} was claimed after planning. Prepare the shortened hits again."));
        }
        pending::shared::check_active_kit(&pending.active_kit, std::slice::from_ref(mix))?;
    }
    Ok(())
}

pub(crate) fn recheck(inputs: &[(PathBuf, String)]) -> Result<(), String> {
    for (path, digest) in inputs {
        if crate::document::sample_digest(path).as_ref() != Ok(digest) {
            return Err(format!("{} changed while preparing shortened hits. Reload and try again.", dawsu_foundation::display_path(path)));
        }
    }
    Ok(())
}

pub(crate) fn source(root: &Path, pending: &Pending, name: &str, digest: &str) -> Result<(PathBuf, Arc<AudioClip>), String> {
    pending::bare_name(name)?;
    let (path, bytes) = if let Some(file) = pending.get(name) {
        (file.path.clone(), file.kept_bytes()?)
    } else {
        let path = crate::safe_child(root, name)?;
        if path.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
            return Err(format!("{name} is too large to shorten."));
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("Reading {name}: {e}"))?;
        (path, bytes)
    };
    if sha256_hex(&bytes) != digest {
        return Err(format!("{name} changed. Check its Shorten hit rule before writing."));
    }
    let clip = decode_bytes_bounded(bytes, Path::new(name).extension().and_then(|e| e.to_str()), 48_000 * 30 * 2)?;
    if !(1..=2).contains(&clip.channels) || clip.sample_rate == 0 || clip.samples.is_empty() {
        return Err(format!("Cannot shorten {name}. Choose a mono or stereo sample."));
    }
    Ok((path, clip))
}

struct Slots {
    names: BTreeSet<String>,
    indexes: BTreeSet<u32>,
    owned: Vec<pending::PendingSample>,
}

impl Slots {
    fn read(root: &Path, pending: &Pending, hits: &Hitsounds) -> Result<Self, String> {
        let mut names = mixes::reserved_mix_names(root, &[], pending)?;
        names.extend(pending.checked_claimed_names()?);
        let mut indexes = mixes::occupied_indexes(root, pending)?;
        for lane in hits.lanes() {
            match &lane.identity {
                SampleIdentity::Standard { index, .. } => {
                    indexes.insert(index.get());
                }
                SampleIdentity::File(name) => {
                    names.insert(name.to_ascii_lowercase());
                }
            }
        }
        let owned = pending.ledger().map(|l| l.strict_entries()).transpose()?.unwrap_or_default();
        Ok(Self { names, indexes, owned })
    }

    /// An existing file is eligible only with the same role, ownership and verified bytes.
    fn stage(&mut self, root: &Path, baked: &mut Baked, lane: &SampleIdentity, bytes: &[u8]) -> Result<String, String> {
        let digest = sha256_hex(bytes);
        let stem = format!("{}{digest}-", mixes::PREFIX);
        for entry in self.owned.iter().filter(|e| e.sha256 == digest) {
            let name = &entry.name;
            let same = match (lane, read_sample_file_name(name)) {
                (SampleIdentity::File(_), None) => name.starts_with(&stem),
                (SampleIdentity::Standard { set, sound, .. }, Some(SampleIdentity::Standard { set: s, sound: r, index })) => {
                    *set == s && *sound == r && index.get() > 1
                }
                _ => false,
            };
            if !same || !name.ends_with(".wav") || baked.pending.get(name).is_some() || pending::bare_name(name).is_err() {
                continue;
            }
            if let Ok(path) = crate::safe_child(root, name)
                && std::fs::read(&path).is_ok_and(|b| b == bytes)
            {
                baked.pending.variants.insert(name.to_ascii_lowercase());
                baked.inputs.push((path, digest));
                return Ok(name.clone());
            }
        }
        let name = match lane {
            SampleIdentity::File(_) => dawsu_export::mix_index::reserve_name(&stem, "wav", &mut self.names)?,
            SampleIdentity::Standard { set, sound, .. } => {
                let index = (2..=i32::MAX as u32).find(|i| self.indexes.insert(*i)).ok_or("No free sample index for a shortened hit.")?;
                let role = SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(index) };
                format!("{}.wav", crate::lane_name(&role))
            }
        };
        let file = baked.pending.add(&name, bytes)?;
        baked.pending.variants.insert(name.to_ascii_lowercase());
        baked.claims.pending.adopt(file);
        baked.claims.names.push(name.clone());
        Ok(name)
    }
}

pub(crate) fn prepare(hits: &Hitsounds, pending: &Pending, root: &Path, cancel: &dyn Fn() -> bool) -> Result<Option<Baked>, String> {
    let rules = hits.choke_rules();
    if rules.is_empty() {
        return Ok(None);
    }
    if cancel() {
        return Err("Shortening hits cancelled.".into());
    }
    let mut baked = Baked {
        hits: hits.clone(),
        pending: pending.clone(),
        inputs: Vec::new(),
        remaps: BTreeMap::new(),
        claims: Claims { pending: pending.clone(), names: Vec::new() },
    };
    let files = pending::listing(root, pending)?;
    let folder = FolderIndex::new(&files);
    let mut clips = BTreeMap::new();
    for (name, rule) in rules {
        if cancel() {
            return Err("Shortening hits cancelled.".into());
        }
        let (path, clip) = source(root, pending, name, &rule.digest)?;
        baked.inputs.push((path, rule.digest.clone()));
        clips.insert(name, clip);
    }
    let mut slots = None;
    let mut variants = BTreeMap::new();
    for ((i, lane), cut) in choke::index(hits) {
        if cancel() {
            return Err("Shortening hits cancelled.".into());
        }
        let Some(SampleIdentity::File(name)) = hits.lane(&lane).map(|l| l.plays_as()) else { return Err("A shortened sample is unavailable.".into()) };
        let role = match &lane {
            SampleIdentity::File(_) => None,
            SampleIdentity::Standard { set, sound: Sound::Hit(role), index }
                if standard_plays(&folder, *set, *role, index.get() as i32).as_deref() == Some(&name) =>
            {
                Some((*set, *role))
            }
            _ => return Err(format!("The row for {name} no longer plays the expected sample.")),
        };
        let original = &clips[&name];
        let frames = dawsu_audio::choke::frames(cut.after_ms, original.sample_rate);
        if frames >= original.samples.len() / original.channels {
            continue;
        }
        let key = (name, role, frames);
        let variant = if let Some(v) = variants.get(&key) {
            SampleIdentity::clone(v)
        } else {
            let clip = dawsu_sample_editor::hit_tail::cut_for_trigger(original, cut.after_ms)?;
            let bytes = crate::choke_bake::encode_cut(&clip.samples, clip.sample_rate, clip.channels)?;
            if slots.is_none() {
                slots = Some(Slots::read(root, pending, hits)?);
            }
            let file = slots.as_mut().unwrap().stage(root, &mut baked, &lane, &bytes)?;
            let variant = read_sample_file_name(&file).unwrap_or_else(|| SampleIdentity::File(file.clone()));
            baked.hits.add_folder_samples(&[file]);
            variants.insert(key, variant.clone());
            variant
        };
        let id = MomentId(i);
        if baked.hits.moment(id).has_hit(&variant) {
            return Err("Two shortened sounds would occupy the same row at the same time.".into());
        }
        let moment = hits.moment(id);
        baked.hits.remove_hit(id, &lane);
        baked.hits.add_hit_with_volume(id, variant.clone(), moment.hit_volume(&lane));
        if let Some(strike) = moment.strike(&lane) {
            baked.hits.set_strike(id, &variant, strike.clone());
        }
        baked.remaps.insert((i, lane), variant);
    }
    // A downstream render must never apply a rule a second time.
    baked.hits.set_choke_rules(Default::default());
    if cancel() {
        return Err("Shortening hits cancelled.".into());
    }
    recheck(&baked.inputs)?;
    Ok(Some(baked))
}
