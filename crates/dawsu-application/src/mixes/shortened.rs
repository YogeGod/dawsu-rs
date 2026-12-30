//! A shortened one-shot may have to share an osu! index with other sounds. Keep
//! native single-file copies. For the other roles compensate for the gain of
//! the destination slot, without shifting attacks or padding shortened tails.
use super::Assets;
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_export::{
    mixdown::{self, RenderedRoleMerge},
    rc_master::{self, MixNotes},
};
use dawsu_foundation::{CustomIndex, SampleIdentity, Sound};
use dawsu_hitsounding::{Hitsounds, Lane, compile::RoleMerge, listen::gain};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

pub(super) fn contains(source: &Hitsounds, pending: &crate::pending::Pending, layers: &[(SampleIdentity, i32)]) -> bool {
    !pending.variants.is_empty() && layers.iter().any(|(lane,_)| {
        matches!(source.lane(lane).map(Lane::plays_as), Some(SampleIdentity::File(name)) if pending.variants.contains(&name.to_ascii_lowercase()))
    })
}

pub(super) fn wave(cues: Vec<ScheduledSound>, cancel: &dyn Fn() -> bool) -> Result<mixdown::RenderedMix, String> {
    let bytes = match cues.as_slice() {
        [] => crate::STANDARD_SILENT_WAV.to_vec(),
        [cue] => {
            let samples: Vec<_> = cue.clip.samples.iter().map(|sample| sample * cue.gain).collect();
            crate::choke_bake::encode_cut(&samples, cue.clip.sample_rate, cue.clip.channels)?
        }
        _ => {
            let samples = rc_master::mix_unclamped(cues, cancel)?;
            crate::choke_bake::encode_cut(&samples, mixdown::MIX_SAMPLE_RATE, mixdown::MIX_CHANNELS)?
        }
    };
    Ok(mixdown::RenderedMix { bytes, extension: "wav", with_margin: None, notes: MixNotes::default() })
}

pub(super) fn layers(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    layers: &[(SampleIdentity, i32)],
    out_gain: f64,
    resolve: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    cancel: &dyn Fn() -> bool,
) -> Result<mixdown::RenderedMix, String> {
    let mut cues = Vec::new();
    for (lane, volume) in layers {
        let clip = mixdown::load_clip(source, target, lane, resolve, clips, None, cancel)?;
        cues.push(ScheduledSound { at_ms: 0., end_ms: None, gain: (gain(lane, *volume) / out_gain) as f32, clip, strip_id: 0, shape: Default::default() });
    }
    wave(cues, cancel)
}

pub(super) fn role_gain(role: dawsu_foundation::Hitsound, volume: i32) -> f64 {
    gain(&SampleIdentity::Standard { set: dawsu_foundation::SampleSet::Normal, sound: Sound::Hit(role), index: CustomIndex::new(1) }, volume)
}

pub(super) fn render(
    assets: &Assets,
    target: &Hitsounds,
    merge: &RoleMerge,
    resolve: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    skip_skin: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<RenderedRoleMerge, String> {
    let mut copies = RoleMerge { volume: merge.volume, files: Vec::new() };
    let mut original = Vec::new();
    let mut mixes = Vec::new();
    for (i, file) in merge.files.iter().enumerate() {
        let out_gain = role_gain(file.role, merge.volume);
        if matches!(file.layers.as_slice(), [(lane, v)] if *v == merge.volume && gain(lane, *v) == out_gain) {
            original.push(i);
            copies.files.push(file.clone());
            continue;
        }
        let bytes = layers(assets.source, Some(target), &file.layers, out_gain, resolve, clips, cancel)?.bytes;
        mixes.push((i, (file.set, file.role, "wav".to_owned(), bytes)));
    }
    let mut rendered = mixdown::render_role_merge(assets.source, target, &copies, resolve, clips, skip_skin, &assets.folder_index, cancel)?;
    for (i, _) in &mut rendered.files {
        *i = original[*i];
    }
    rendered.files.extend(mixes);
    rendered.files.sort_by_key(|(i, _)| *i);
    // The passthrough branch above only makes bit-for-bit copies or implicit skin slots.
    rendered.with_margin.resize(rendered.files.len(), None);
    rendered.notes.resize(rendered.files.len(), MixNotes::default());
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review406_shortened_single_and_layered_waves_keep_exact_pcm_at_padding_boundary() {
        for count in [1, 2] {
            let cues = (0..count)
                .map(|_| ScheduledSound {
                    at_ms: 0.,
                    end_ms: None,
                    gain: 0.5,
                    clip: Arc::new(AudioClip { samples: vec![0.25; 244], channels: 2, sample_rate: 48_000 }),
                    strip_id: 0,
                    shape: Default::default(),
                })
                .collect();
            let bytes = wave(cues, &|| false).unwrap().bytes;
            // 122 stereo frames leave a four-byte deficit. An empty chunk still needs eight bytes.
            assert_eq!(&bytes[1020..], b"JUNK\0\0\0\0");
            let decoded = dawsu_audio::decode_bytes_bounded(bytes, Some("wav"), 1024).unwrap();
            assert_eq!((decoded.channels, decoded.sample_rate, decoded.samples.len()), (2, 48_000, 244));
            assert!((decoded.samples[0] - 0.125 * count as f32).abs() < 1e-5);
        }
    }
}
