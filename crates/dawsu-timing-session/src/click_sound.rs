//! Original mono metronome one-shots. The player applies level and slot gain.
use dawsu_audio::AudioClip;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod synth;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClickKit {
    #[default]
    Classic,
    Block,
    Clave,
    Rim,
    Oak,
    Stick,
    Spring,
    Bell,
    Hat,
    Shaker,
    Tambourine,
    DrumKit,
    Tom,
    Digital,
    Pulse,
}

impl ClickKit {
    pub const ALL: [Self; 15] = [
        Self::Classic,
        Self::Block,
        Self::Clave,
        Self::Rim,
        Self::Oak,
        Self::Stick,
        Self::Spring,
        Self::Bell,
        Self::Hat,
        Self::Shaker,
        Self::Tambourine,
        Self::DrumKit,
        Self::Tom,
        Self::Digital,
        Self::Pulse,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Block => "Woodblock",
            Self::Clave => "Soft clave",
            Self::Rim => "Rimshot",
            Self::Oak => "Hard wood",
            Self::Stick => "Sticks",
            Self::Spring => "Mechanical",
            Self::Bell => "Cowbell",
            Self::Hat => "Closed hat",
            Self::Shaker => "Shaker",
            Self::Tambourine => "Tambourine",
            Self::DrumKit => "Pocket kit",
            Self::Tom => "Low tom",
            Self::Digital => "Digital",
            Self::Pulse => "Short pulse",
        }
    }

    pub fn voice_name(self, level: u8) -> &'static str {
        let names = match self {
            Self::Classic => ["Low tick", "Tick", "High tick", "Bright tick"],
            Self::Block => ["Low block", "Mid block", "High block", "Bright block"],
            Self::Clave => ["Low clave", "Round clave", "High clave", "Bright clave"],
            Self::Rim => ["Rim tap", "Side stick", "Rim crack", "Rimshot"],
            Self::Oak => ["Low knock", "Knock", "High knock", "Hard knock"],
            Self::Stick => ["Tip tap", "Stick tap", "Cross sticks", "Stick crack"],
            Self::Spring => ["Low spring", "Spring", "High spring", "Bright spring"],
            Self::Bell => ["Low bell", "Mid bell", "High bell", "Bright bell"],
            Self::Hat => ["Hat pedal", "Tight hat", "Hat tip", "Hat edge"],
            Self::Shaker => ["Fine shake", "Shake", "Coarse shake", "Hard shake"],
            Self::Tambourine => ["Soft jingle", "Jingle", "Double jingle", "Ringing slap"],
            Self::DrumKit => ["Snare", "Open hat", "Closed hat", "Kick"],
            Self::Tom => ["Tom tap", "Tom hit", "Tom accent", "Hard tom hit"],
            Self::Digital => ["Low blip", "Blip", "High blip", "Bright blip"],
            Self::Pulse => ["Low pulse", "Pulse", "High pulse", "Bright pulse"],
        };
        names[usize::from(level.clamp(1, 4) - 1)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClickSlot {
    pub kit: ClickKit,
    pub pitch: i8,
    pub volume: u8,
}

impl Default for ClickSlot {
    fn default() -> Self {
        Self { kit: ClickKit::Classic, pitch: 0, volume: 100 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClickSetup {
    pub slots: [ClickSlot; 4],
}

impl ClickSetup {
    pub fn preset(kit: ClickKit) -> Self {
        Self { slots: [ClickSlot { kit, ..Default::default() }; 4] }
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn preset_kit(&self) -> Option<ClickKit> {
        let kit = self.slots[0].kit;
        (*self == Self::preset(kit)).then_some(kit)
    }
    pub fn validate(&self) -> Result<(), String> {
        for slot in self.slots {
            if !(-12..=12).contains(&slot.pitch) {
                return Err("Choose a click pitch between −12 and +12 semitones.".into());
            }
            if slot.volume > 100 {
                return Err("Choose a click volume between 0 and 100%.".into());
            }
        }
        Ok(())
    }
}

pub(crate) fn sample(slot: ClickSlot, level: u8) -> Arc<AudioClip> {
    let n = usize::from(level.clamp(1, 4) - 1);
    let pitch = 2_f32.powf(f32::from(slot.pitch.clamp(-12, 12)) / 12.);
    let samples = if slot.kit == ClickKit::Classic {
        let hz = [800., 1100., 1400., 1760.][n] * pitch;
        (0..960)
            .map(|i| {
                let t = i as f32 / 48000.;
                0.55 * (std::f32::consts::TAU * hz * t).cos() * (-280. * t).exp() * (1. - t * 50.)
            })
            .collect()
    } else {
        synth::render(slot.kit, n, pitch)
    };
    Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 })
}
